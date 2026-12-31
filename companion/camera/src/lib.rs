//! The virtual camera of Nitro Cam: what the camera of the avatar sees, as one
//! more camera of the PC, for OBS and for any other program that uses cameras.
//!
//! As a library (`vrcam_camera.dll`) Windows loads it inside the programs that
//! open the camera; it has to be registered once, which the installer does.
//! The companion uses the other half, `shared`, to give it its pictures.

// What the linker says of the four functions below is about libraries that
// other programs are linked with, and nobody links with this one.
#![allow(linker_messages)]

pub mod camera;
pub mod picture;
pub mod shared;

use camera::{CLSID, Camera, NAME};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Media::DirectShow::*;
use windows::Win32::Media::MediaFoundation::{CLSID_FilterMapper2, CLSID_VideoInputDeviceCategory, MEDIASUBTYPE_NV12, MEDIASUBTYPE_YUY2, MEDIATYPE_Video, PIN_CATEGORY_CAPTURE};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Ref, Result, implement, w};

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || object.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { object.write(std::ptr::null_mut()) };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        unsafe { Camera::create()?.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Windows calls it, as the documentation of COM says.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, object: *mut *mut c_void) -> HRESULT {
    if class.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    unsafe {
        object.write(std::ptr::null_mut());
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        IClassFactory::from(Factory).query(iid, object)
    }
}

/// It stays until the program closes: a library that leaves while one of its
/// threads is ending takes the program with it.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    own_path().and_then(|path| register(&path, Whose::Everyone)).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    unregister(Whose::Everyone).into()
}

/// Where this library is.
fn own_path() -> Result<PathBuf> {
    let mut path = [0u16; 1024];
    let size = unsafe {
        let mut module = HMODULE::default();
        let here = PCWSTR(DllCanUnloadNow as *const () as *const u16);
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, here, &mut module)?;
        GetModuleFileNameW(Some(module), &mut path) as usize
    };
    if size == 0 || size >= path.len() {
        return Err(E_FAIL.into());
    }
    Ok(String::from_utf16_lossy(&path[..size]).into())
}

/// Who sees the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// All the users of the PC. It needs an administrator.
    Everyone,
    /// Only this one, for development: no permission is needed, but the
    /// programs that are opened as administrator do not see it.
    User,
}

fn class_key() -> String {
    format!(r"CLSID\{{{CLSID:?}}}")
}

/// While it exists, what this process writes among the classes is only for this user.
struct OnlyMine(HKEY);

impl OnlyMine {
    fn new() -> Result<OnlyMine> {
        unsafe {
            let mut key = HKEY::default();
            RegCreateKeyW(HKEY_CURRENT_USER, w!(r"Software\Classes"), &mut key).ok()?;
            let mine = OnlyMine(key);
            RegOverridePredefKey(HKEY_CLASSES_ROOT, Some(key)).ok()?;
            Ok(mine)
        }
    }
}

impl Drop for OnlyMine {
    fn drop(&mut self) {
        unsafe {
            let _ = RegOverridePredefKey(HKEY_CLASSES_ROOT, None);
            let _ = RegCloseKey(self.0);
        }
    }
}

fn mapper() -> Result<IFilterMapper2> {
    unsafe {
        // It may be initialized already, in another way: it works the same.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_FilterMapper2, None, CLSCTX_INPROC_SERVER)
    }
}

/// Adds the camera to the ones of the PC.
pub fn register(library: &Path, whose: Whose) -> Result<()> {
    let _mine = (whose == Whose::User).then(OnlyMine::new).transpose()?;
    let set = |key: &str, name: Option<&str>, value: &str| {
        let (key, name, value) = (HSTRING::from(key), name.map(HSTRING::from), HSTRING::from(value));
        let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
        unsafe { RegSetKeyValueW(HKEY_CLASSES_ROOT, &key, name, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() as u32 + 1) * 2).ok() }
    };
    let (class, server) = (class_key(), format!(r"{}\InprocServer32", class_key()));
    set(&class, None, NAME)?;
    set(&server, None, &library.to_string_lossy())?;
    set(&server, Some("ThreadingModel"), "Both")?;
    let types = [&MEDIASUBTYPE_NV12, &MEDIASUBTYPE_YUY2].map(|subtype| REGPINTYPES { clsMajorType: &MEDIATYPE_Video, clsMinorType: subtype });
    let pin = REGFILTERPINS2 {
        dwFlags: REG_PINFLAG_B_OUTPUT.0 as u32,
        cInstances: 1,
        nMediaTypes: types.len() as u32,
        lpMediaType: types.as_ptr(),
        clsPinCategory: &PIN_CATEGORY_CAPTURE,
        ..Default::default()
    };
    let filter = REGFILTER2 {
        dwVersion: 2,
        dwMerit: MERIT_DO_NOT_USE.0 as u32,
        Anonymous: REGFILTER2_0 { Anonymous2: REGFILTER2_0_1 { cPins2: 1, rgPins2: &pin } },
    };
    unsafe { mapper()?.RegisterFilter(&CLSID, &HSTRING::from(NAME), None, &CLSID_VideoInputDeviceCategory, PCWSTR::null(), &filter) }
}

pub fn unregister(whose: Whose) -> Result<()> {
    let _mine = (whose == Whose::User).then(OnlyMine::new).transpose()?;
    // What is not there is not an error: it is how it has to be left.
    unsafe {
        let _ = mapper()?.UnregisterFilter(&CLSID_VideoInputDeviceCategory, PCWSTR::null(), &CLSID);
        match RegDeleteTreeW(HKEY_CLASSES_ROOT, &HSTRING::from(class_key())) {
            ERROR_FILE_NOT_FOUND | ERROR_SUCCESS => Ok(()),
            error => error.ok(),
        }
    }
}

/// The library that is registered as the camera, if it is there.
pub fn installed() -> Option<PathBuf> {
    let key = HSTRING::from(format!(r"{}\InprocServer32", class_key()));
    let mut path = [0u16; 1024];
    let mut size = size_of_val(&path) as u32;
    unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &key, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).ok().ok()? };
    let path = String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]);
    Some(PathBuf::from(path)).filter(|p| p.is_file())
}
