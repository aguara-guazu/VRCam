//! Connection with SteamVR through OpenVR: controller haptics and the app's
//! own tab in the SteamVR dashboard.
//!
//! `openvr_api.dll` is loaded at run time and the C function tables
//! `IVRSystem_022` and `IVROverlay_026` (OpenVR 1.23.7) are used. The position
//! of each function comes from that version's `openvr_capi.h`, and the
//! meanings, from the comments in `openvr.h`. SteamVR keeps the earlier
//! interfaces, so a fixed version avoids depending on the installed one.
//!
//! The app has to stay open with or without SteamVR, without starting it or
//! preventing it from closing. That is why it connects as a background
//! application (`VRApplication_Background`: "should not start SteamVR if it's
//! not already running, and should not keep it running if everything else
//! quits", according to `openvr.h`), only if the SteamVR server is already
//! open, and releases the connection as soon as SteamVR says it is closing:
//! `openvr.h` implies that SteamVR kills the processes that do not react to
//! that notice ("This extends the timeout until the process is killed"). It is
//! the same scheme used by OyasumiVR, another desktop app with a dashboard tab
//! (github.com/Raphiiko/OyasumiVR, `src-core/src/openvr/mod.rs`).

use crate::phone::math::{Pose, Quat};
use crate::{t, ts};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SYSTEM_INTERFACE: &str = "FnTable:IVRSystem_022";
const OVERLAY_INTERFACE: &str = "FnTable:IVROverlay_026";

// Positions in `VR_IVRSystem_FnTable`.
const SYS_GET_RECOMMENDED_RENDER_TARGET_SIZE: usize = 0;
const SYS_GET_EYE_TO_HEAD: usize = 4;
const SYS_GET_DEVICE_POSES: usize = 11;
const SYS_GET_RAW_TO_STANDING: usize = 13;
const SYS_GET_INDEX_FOR_ROLE: usize = 17;
const SYS_GET_DEVICE_CLASS: usize = 19;
const SYS_IS_CONNECTED: usize = 20;
const SYS_POLL_NEXT_EVENT: usize = 29;
const SYS_TRIGGER_HAPTIC_PULSE: usize = 35;

// Positions in `VR_IVROverlay_FnTable`.
const OVR_DESTROY_OVERLAY: usize = 2;
const OVR_ERROR_NAME: usize = 7;
const OVR_SET_WIDTH_IN_METERS: usize = 21;
const OVR_POLL_NEXT_OVERLAY_EVENT: usize = 48;
const OVR_SET_INPUT_METHOD: usize = 50;
const OVR_SET_MOUSE_SCALE: usize = 52;
const OVR_SET_RAW: usize = 62;
const OVR_CREATE_DASHBOARD_OVERLAY: usize = 67;
const OVR_IS_ACTIVE_DASHBOARD_OVERLAY: usize = 69;

const INPUT_METHOD_MOUSE: i32 = 1;
const EVENT_MOUSE_MOVE: u32 = 300;
const EVENT_MOUSE_DOWN: u32 = 301;
const EVENT_MOUSE_UP: u32 = 302;
const EVENT_FOCUS_LEAVE: u32 = 304;
const EVENT_IMAGE_FAILED: u32 = 517;
const EVENT_QUIT: u32 = 700;
const MOUSE_BUTTON_LEFT: u32 = 1;

const INVALID_DEVICE: u32 = 0xFFFF_FFFF;
const MOST_DEVICES: usize = 64;
/// `TrackingUniverseRawAndUncalibrated`: it does not move when the user
/// recenters the view.
const UNIVERSE_RAW: i32 = 2;
/// `TrackingResult_Running_OK`: neither lost nor guessed from the last movement.
const TRACKING_OK: i32 = 200;
/// A pulse lasts at most 3999 µs; a sustained vibration is built by repeating it.
const MAX_PULSE_MICROS: f32 = 3999.0;
const PULSE_PERIOD: Duration = Duration::from_millis(5);

/// `EVRApplicationType::VRApplication_Background`: neither starts SteamVR nor keeps it open.
const APPLICATION_BACKGROUND: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Left = 1,
    Right = 2,
}

/// `VREvent_t` on Windows: three 32-bit fields, padding up to 16 bytes and a
/// 48-byte union whose first use here is the pointer data.
#[repr(C)]
#[derive(Default)]
struct Event {
    kind: u32,
    device: u32,
    age: f32,
    _pad: u32,
    data: [u64; 6],
}

/// `HmdMatrix34_t`: three rows; the axes in the first three columns and the
/// place in the last one. Right-handed, with Z backward.
type Matrix = [[f32; 4]; 3];

/// The same as a value that is returned: C hands back structures, not arrays.
#[repr(C)]
#[derive(Clone, Copy)]
struct Matrix34 {
    m: Matrix,
}

/// `TrackedDevicePose_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawPose {
    matrix: Matrix,
    velocity: [f32; 3],
    turning: [f32; 3],
    result: i32,
    valid: bool,
    connected: bool,
}

type GetRecommendedRenderTargetSize = unsafe extern "system" fn(*mut u32, *mut u32);
type GetEyeToHead = unsafe extern "system" fn(i32) -> Matrix34;
type GetDevicePoses = unsafe extern "system" fn(i32, f32, *mut RawPose, u32);
type GetRawToStanding = unsafe extern "system" fn() -> Matrix34;
type GetDeviceClass = unsafe extern "system" fn(u32) -> i32;
type GetIndexForRole = unsafe extern "system" fn(i32) -> u32;
type IsConnected = unsafe extern "system" fn(u32) -> bool;
type PollNextEvent = unsafe extern "system" fn(*mut Event, u32) -> bool;
type TriggerHapticPulse = unsafe extern "system" fn(u32, u32, u16);

type DestroyOverlay = unsafe extern "system" fn(u64) -> i32;
type ErrorName = unsafe extern "system" fn(i32) -> *const c_char;
type SetWidthInMeters = unsafe extern "system" fn(u64, f32) -> i32;
type PollNextOverlayEvent = unsafe extern "system" fn(u64, *mut Event, u32) -> bool;
type SetInputMethod = unsafe extern "system" fn(u64, i32) -> i32;
type SetMouseScale = unsafe extern "system" fn(u64, *const [f32; 2]) -> i32;
type SetRaw = unsafe extern "system" fn(u64, *const c_void, u32, u32, u32) -> i32;
type CreateDashboardOverlay = unsafe extern "system" fn(*const c_char, *const c_char, *mut u64, *mut u64) -> i32;
type IsActiveDashboardOverlay = unsafe extern "system" fn(u64) -> bool;

struct SystemTable {
    get_recommended_render_target_size: GetRecommendedRenderTargetSize,
    get_eye_to_head: GetEyeToHead,
    get_device_poses: GetDevicePoses,
    get_raw_to_standing: GetRawToStanding,
    get_device_class: GetDeviceClass,
    get_index_for_role: GetIndexForRole,
    is_connected: IsConnected,
    poll_next_event: PollNextEvent,
    trigger_haptic_pulse: TriggerHapticPulse,
}

// OpenVR functions can be called from any thread.
unsafe impl Send for SystemTable {}
unsafe impl Sync for SystemTable {}

struct OverlayTable {
    destroy_overlay: DestroyOverlay,
    error_name: ErrorName,
    set_width_in_meters: SetWidthInMeters,
    poll_next_overlay_event: PollNextOverlayEvent,
    set_input_method: SetInputMethod,
    set_mouse_scale: SetMouseScale,
    set_raw: SetRaw,
    create_dashboard_overlay: CreateDashboardOverlay,
    is_active_dashboard_overlay: IsActiveDashboardOverlay,
}

/// What a device of SteamVR is, among those that move with the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceClass {
    Headset,
    Controller,
    Tracker,
}

impl DeviceClass {
    fn from_code(code: i32) -> Option<DeviceClass> {
        match code {
            1 => Some(DeviceClass::Headset),
            2 => Some(DeviceClass::Controller),
            3 => Some(DeviceClass::Tracker),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DeviceClass::Headset => "headset",
            DeviceClass::Controller => "controller",
            DeviceClass::Tracker => "tracker",
        }
    }
}

/// Where a device is in the raw space of SteamVR, in Unity's axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevicePose {
    pub index: u32,
    pub class: DeviceClass,
    pub pose: Pose,
    /// For a headset, the middle of the eyes from its own origin: the game
    /// looks from there.
    pub eyes: [f64; 3],
}

/// From OpenVR's axes to Unity's: Z the other way.
fn unity_pose(m: &Matrix) -> Pose {
    let v = |column: usize, sign: f64| [m[0][column] as f64 * sign, m[1][column] as f64 * sign, -m[2][column] as f64 * sign];
    Pose::new(v(3, 1.0), Quat::from_axes(v(0, 1.0), v(1, 1.0), v(2, -1.0)))
}

/// Access to where the devices are, for a thread other than the one that keeps
/// the connection. It says nothing while there is no connection.
#[derive(Clone, Default)]
pub struct Poses(Arc<Mutex<PoseSource>>);

#[derive(Default)]
enum PoseSource {
    #[default]
    None,
    SteamVr(Arc<SystemTable>),
    /// For the tests: whoever makes them up adds them to the list.
    Simulated(Box<dyn FnMut(&mut Vec<DevicePose>) + Send>),
}

impl Poses {
    pub fn simulated(source: impl FnMut(&mut Vec<DevicePose>) + Send + 'static) -> Poses {
        Poses(Arc::new(Mutex::new(PoseSource::Simulated(Box::new(source)))))
    }

    fn set(&self, table: Option<Arc<SystemTable>>) {
        let mut source = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // The simulated ones stay, even if the real SteamVR is open.
        if !matches!(*source, PoseSource::Simulated(_)) {
            *source = table.map_or(PoseSource::None, PoseSource::SteamVr);
        }
    }

    /// The devices that are being tracked now, and how the raw space sits on
    /// the floor. `false` if SteamVR is not there.
    pub fn read(&self, list: &mut Vec<DevicePose>, floor: &mut Option<Pose>) -> bool {
        list.clear();
        // The lock is kept while SteamVR is being asked: that way the
        // connection is not closed in the middle.
        let mut source = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let table = match &mut *source {
            PoseSource::None => return false,
            PoseSource::SteamVr(table) => table,
            PoseSource::Simulated(source) => {
                source(list);
                *floor = Some(Pose::IDENTITY);
                return true;
            }
        };
        let mut raw = [RawPose::default(); MOST_DEVICES];
        unsafe {
            (table.get_device_poses)(UNIVERSE_RAW, 0.0, raw.as_mut_ptr(), MOST_DEVICES as u32);
            *floor = Some(unity_pose(&(table.get_raw_to_standing)().m));
        }
        for (index, raw) in raw.iter().enumerate() {
            if !raw.valid || !raw.connected || raw.result != TRACKING_OK {
                continue;
            }
            let Some(class) = DeviceClass::from_code(unsafe { (table.get_device_class)(index as u32) }) else { continue };
            let eyes = if class == DeviceClass::Headset {
                let [left, right] = [0, 1].map(|eye| unity_pose(&unsafe { (table.get_eye_to_head)(eye) }.m).at);
                std::array::from_fn(|i| (left[i] + right[i]) / 2.0)
            } else {
                [0.0; 3]
            };
            let pose = unity_pose(&raw.matrix);
            if pose.is_finite() {
                list.push(DevicePose { index: index as u32, class, pose, eyes });
            }
        }
        true
    }
}

/// What the SteamVR pointer does over the tab. Coordinates go from 0 to 1,
/// with the origin at the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent {
    Move { x: f32, y: f32 },
    Press { x: f32, y: f32 },
    Release { x: f32, y: f32 },
    Leave,
    /// SteamVR could not load the last image sent.
    ImageFailed,
}

/// The app's tab in the SteamVR dashboard.
pub struct Panel {
    main: u64,
    thumbnail: u64,
    size: (u32, u32),
}

pub struct Session {
    // The order matters: the tables point to memory of the library.
    system: Arc<SystemTable>,
    overlay: Option<OverlayTable>,
    shutdown: unsafe extern "system" fn(),
    busy: [Arc<AtomicBool>; 2],
    poses: Poses,
    _lib: Library,
}

fn steamvr_runtime_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let path = PathBuf::from(local).join("openvr").join("openvrpaths.vrpath");
        if let Ok(text) = std::fs::read_to_string(path) {
            // The file is JSON; reading the "runtime" list is enough.
            if let Some(i) = text.find("\"runtime\"") {
                if let Some(open) = text[i..].find('[') {
                    let rest = &text[i + open + 1..];
                    let end = rest.find(']').unwrap_or(rest.len());
                    for item in rest[..end].split(',') {
                        let item = item.trim().trim_matches('"');
                        if !item.is_empty() {
                            dirs.push(PathBuf::from(item.replace("\\\\", "\\")));
                        }
                    }
                }
            }
        }
    }
    dirs
}

fn candidate_dlls() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("openvr_api.dll"));
        }
    }
    for dir in steamvr_runtime_dirs() {
        v.push(dir.join("bin").join("win64").join("openvr_api.dll"));
    }
    v
}

/// Development builds only: `VRCAM_OPENVR_DLL` points to a library that
/// simulates SteamVR (`tools/dev/openvr-mock`), to test the haptics and the
/// tab without a headset. The release build does not look at the variable.
fn simulated_runtime() -> Option<PathBuf> {
    if cfg!(debug_assertions) { std::env::var_os("VRCAM_OPENVR_DLL").map(PathBuf::from) } else { None }
}

/// Process id of the SteamVR server (`vrserver.exe`), if it is open. It is
/// used to tell a SteamVR that is closing from the one opened afterwards.
pub fn server_pid() -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    if simulated_runtime().is_some() {
        return Some(0);
    }
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("vrserver.exe") {
                found = Some(entry.th32ProcessID);
                break;
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

unsafe fn entry<T: Copy>(table: *const *const c_void, index: usize) -> T {
    debug_assert_eq!(size_of::<T>(), size_of::<*const c_void>());
    unsafe { std::mem::transmute_copy::<*const c_void, T>(&*table.add(index)) }
}

impl Session {
    /// Connects to SteamVR if it is already open. Returns a text with the reason if it cannot.
    pub fn connect() -> Result<Session, String> {
        if let Some(dll) = simulated_runtime() {
            return Session::connect_with(&dll);
        }
        if server_pid().is_none() {
            return Err(ts!("SteamVR is not running", "SteamVR no está abierto", "SteamVRが起動していません").into());
        }
        let dll = candidate_dlls()
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| {
                t!(
                    "openvr_api.dll was not found (is SteamVR installed?)",
                    "no se encontró openvr_api.dll (¿SteamVR instalado?)",
                    "openvr_api.dll が見つかりません（SteamVRはインストールされていますか？）"
                )
            })?;
        Session::connect_with(&dll)
    }

    pub fn connect_with(dll: &Path) -> Result<Session, String> {
        unsafe {
            let lib = Library::new(dll).map_err(|e| t!("could not load {}: {e}", "no se pudo cargar {}: {e}", "{} を読み込めませんでした: {e}", dll.display()))?;
            let init: unsafe extern "system" fn(*mut i32, i32) -> isize =
                *lib.get(b"VR_InitInternal\0").map_err(|e| e.to_string())?;
            let shutdown: unsafe extern "system" fn() = *lib.get(b"VR_ShutdownInternal\0").map_err(|e| e.to_string())?;
            let get_interface: unsafe extern "system" fn(*const c_char, *mut i32) -> isize =
                *lib.get(b"VR_GetGenericInterface\0").map_err(|e| e.to_string())?;
            let describe: Option<unsafe extern "system" fn(i32) -> *const c_char> =
                lib.get(b"VR_GetVRInitErrorAsEnglishDescription\0").ok().map(|s| *s);
            let explain = |code: i32| -> String {
                let text = describe
                    .map(|f| f(code))
                    .filter(|p| !p.is_null())
                    .map(|p| CStr::from_ptr(p).to_string_lossy().into_owned())
                    .unwrap_or_default();
                t!("OpenVR error {code}: {text}", "error {code} de OpenVR: {text}", "OpenVRエラー {code}: {text}")
            };

            let mut err = 0i32;
            init(&mut err, APPLICATION_BACKGROUND);
            if err != 0 {
                return Err(explain(err));
            }
            let name = CString::new(SYSTEM_INTERFACE).unwrap();
            let ptr = get_interface(name.as_ptr(), &mut err);
            if err != 0 || ptr == 0 {
                shutdown();
                return Err(explain(err));
            }
            let fns = ptr as *const *const c_void;
            let system = SystemTable {
                get_recommended_render_target_size: entry(fns, SYS_GET_RECOMMENDED_RENDER_TARGET_SIZE),
                get_eye_to_head: entry(fns, SYS_GET_EYE_TO_HEAD),
                get_device_poses: entry(fns, SYS_GET_DEVICE_POSES),
                get_raw_to_standing: entry(fns, SYS_GET_RAW_TO_STANDING),
                get_device_class: entry(fns, SYS_GET_DEVICE_CLASS),
                get_index_for_role: entry(fns, SYS_GET_INDEX_FOR_ROLE),
                is_connected: entry(fns, SYS_IS_CONNECTED),
                poll_next_event: entry(fns, SYS_POLL_NEXT_EVENT),
                trigger_haptic_pulse: entry(fns, SYS_TRIGGER_HAPTIC_PULSE),
            };
            // Without the overlay interface the haptics keep working.
            let name = CString::new(OVERLAY_INTERFACE).unwrap();
            let mut overlay_err = 0i32;
            let ptr = get_interface(name.as_ptr(), &mut overlay_err);
            let overlay = (overlay_err == 0 && ptr != 0).then(|| {
                let fns = ptr as *const *const c_void;
                OverlayTable {
                    destroy_overlay: entry(fns, OVR_DESTROY_OVERLAY),
                    error_name: entry(fns, OVR_ERROR_NAME),
                    set_width_in_meters: entry(fns, OVR_SET_WIDTH_IN_METERS),
                    poll_next_overlay_event: entry(fns, OVR_POLL_NEXT_OVERLAY_EVENT),
                    set_input_method: entry(fns, OVR_SET_INPUT_METHOD),
                    set_mouse_scale: entry(fns, OVR_SET_MOUSE_SCALE),
                    set_raw: entry(fns, OVR_SET_RAW),
                    create_dashboard_overlay: entry(fns, OVR_CREATE_DASHBOARD_OVERLAY),
                    is_active_dashboard_overlay: entry(fns, OVR_IS_ACTIVE_DASHBOARD_OVERLAY),
                }
            });
            Ok(Session {
                system: Arc::new(system),
                overlay,
                shutdown,
                busy: [Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false))],
                poses: Poses::default(),
                _lib: lib,
            })
        }
    }

    /// Gives access to the poses through `poses` for as long as the connection lasts.
    pub fn share_poses(&mut self, poses: &Poses) {
        self.poses = poses.clone();
        poses.set(Some(self.system.clone()));
    }

    /// Size, in pixels, of the image SteamVR recommends rendering for each eye
    /// (`GetRecommendedRenderTargetSize`: "Suggested size for the intermediate
    /// render target that the distortion pulls from", according to
    /// `openvr.h`). It includes SteamVR's overall resolution scale.
    pub fn render_size(&self) -> Option<(u32, u32)> {
        let (mut width, mut height) = (0u32, 0u32);
        unsafe { (self.system.get_recommended_render_target_size)(&mut width, &mut height) };
        (width > 0 && height > 0).then_some((width, height))
    }

    /// Index of that hand's controller, if it is connected.
    pub fn device(&self, hand: Hand) -> Option<u32> {
        unsafe {
            let index = (self.system.get_index_for_role)(hand as i32);
            if index == INVALID_DEVICE || !(self.system.is_connected)(index) { None } else { Some(index) }
        }
    }

    /// Vibrates for `millis` with a strength from 0 to 1. Does not block.
    /// If that hand is already vibrating, the new vibration is dropped.
    pub fn buzz(&self, hand: Hand, millis: u32, strength: f32) -> bool {
        let Some(index) = self.device(hand) else { return false };
        let busy = self.busy[hand as usize - 1].clone();
        if busy.swap(true, Ordering::AcqRel) {
            return false;
        }
        let table = self.system.clone();
        let micros = (strength.clamp(0.0, 1.0) * MAX_PULSE_MICROS) as u16;
        std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_millis(millis as u64);
            loop {
                unsafe { (table.trigger_haptic_pulse)(index, 0, micros) };
                if Instant::now() + PULSE_PERIOD > end {
                    break;
                }
                std::thread::sleep(PULSE_PERIOD);
            }
            busy.store(false, Ordering::Release);
        });
        true
    }

    /// Two short ticks: focus confirmation.
    pub fn double_tick(&self, hand: Hand, strength: f32) {
        if !self.buzz(hand, 18, strength) {
            return;
        }
        let Some(index) = self.device(hand) else { return };
        let table = self.system.clone();
        let micros = (strength.clamp(0.0, 1.0) * MAX_PULSE_MICROS) as u16;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(70));
            for _ in 0..4 {
                unsafe { (table.trigger_haptic_pulse)(index, 0, micros) };
                std::thread::sleep(PULSE_PERIOD);
            }
        });
    }

    /// Handles SteamVR's notices. Returns `true` when SteamVR is closing: the
    /// connection has to be released right away. `AcknowledgeQuit_Exiting` is
    /// not called: that function says the process is ending, and this one
    /// stays open.
    pub fn quitting(&self) -> bool {
        let mut event = Event::default();
        let mut quit = false;
        unsafe {
            while (self.system.poll_next_event)(&mut event, size_of::<Event>() as u32) {
                quit |= event.kind == EVENT_QUIT;
            }
        }
        quit
    }

    fn overlay_error(&self, table: &OverlayTable, code: i32) -> String {
        let name = unsafe {
            let p = (table.error_name)(code);
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        };
        t!("SteamVR error {code} ({name})", "error {code} de SteamVR ({name})", "SteamVRエラー {code} ({name})")
    }

    /// Creates the dashboard tab. `key` identifies it; `name` is the visible text.
    pub fn create_panel(&self, key: &str, name: &str, width_m: f32) -> Result<Panel, String> {
        let table = self.overlay.as_ref().ok_or(ts!(
            "this version of SteamVR does not offer the overlay interface",
            "esta versión de SteamVR no ofrece la interfaz de paneles",
            "このバージョンのSteamVRにはオーバーレイのインターフェースがありません"
        ))?;
        let key = CString::new(key).map_err(|e| e.to_string())?;
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let (mut main, mut thumbnail) = (0u64, 0u64);
        unsafe {
            let code = (table.create_dashboard_overlay)(key.as_ptr(), name.as_ptr(), &mut main, &mut thumbnail);
            if code != 0 {
                return Err(self.overlay_error(table, code));
            }
            (table.set_width_in_meters)(main, width_m);
            (table.set_input_method)(main, INPUT_METHOD_MOUSE);
        }
        Ok(Panel { main, thumbnail, size: (0, 0) })
    }

    /// Is the dashboard open and showing this tab?
    pub fn panel_active(&self, panel: &Panel) -> bool {
        match &self.overlay {
            Some(table) => unsafe { (table.is_active_dashboard_overlay)(panel.main) },
            None => false,
        }
    }

    /// Sends the tab's image: 8-bit RGBA, top row first.
    pub fn panel_image(&self, panel: &mut Panel, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
        let table = self.overlay.as_ref().ok_or_else(no_overlay)?;
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        unsafe {
            if panel.size != (width, height) {
                // The pointer is reported in pixels of this image.
                (table.set_mouse_scale)(panel.main, &[width as f32, height as f32]);
                panel.size = (width, height);
            }
            let code = (table.set_raw)(panel.main, rgba.as_ptr() as *const c_void, width, height, 4);
            if code != 0 {
                return Err(self.overlay_error(table, code));
            }
        }
        Ok(())
    }

    /// Sends the icon that identifies the tab in the dashboard bar.
    pub fn panel_icon(&self, panel: &Panel, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
        let table = self.overlay.as_ref().ok_or_else(no_overlay)?;
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        let code = unsafe { (table.set_raw)(panel.thumbnail, rgba.as_ptr() as *const c_void, width, height, 4) };
        if code != 0 { Err(self.overlay_error(table, code)) } else { Ok(()) }
    }

    /// Gathers what the pointer did over the tab since the last call.
    pub fn panel_events(&self, panel: &Panel, out: &mut Vec<PanelEvent>) {
        let Some(table) = &self.overlay else { return };
        let (w, h) = (panel.size.0.max(1) as f32, panel.size.1.max(1) as f32);
        let mut event = Event::default();
        unsafe {
            while (table.poll_next_overlay_event)(panel.main, &mut event, size_of::<Event>() as u32) {
                // Pointer data: x, y (origin at the bottom left) and button.
                let x = f32::from_bits(event.data[0] as u32) / w;
                let y = 1.0 - f32::from_bits((event.data[0] >> 32) as u32) / h;
                let left = event.data[1] as u32 == MOUSE_BUTTON_LEFT;
                match event.kind {
                    EVENT_MOUSE_MOVE => out.push(PanelEvent::Move { x, y }),
                    EVENT_MOUSE_DOWN if left => out.push(PanelEvent::Press { x, y }),
                    EVENT_MOUSE_UP if left => out.push(PanelEvent::Release { x, y }),
                    EVENT_FOCUS_LEAVE => out.push(PanelEvent::Leave),
                    EVENT_IMAGE_FAILED => out.push(PanelEvent::ImageFailed),
                    _ => {}
                }
            }
        }
    }

    pub fn destroy_panel(&self, panel: Panel) {
        if let Some(table) = &self.overlay {
            // The thumbnail belongs to the tab and goes away with it.
            unsafe { (table.destroy_overlay)(panel.main) };
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Whoever is reading the poses finishes first.
        self.poses.set(None);
        // Vibrations in progress end within milliseconds; they are given time
        // before closing the connection they use.
        let end = Instant::now() + Duration::from_millis(300);
        while self.busy.iter().any(|b| b.load(Ordering::Acquire)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        unsafe { (self.shutdown)() };
    }
}

fn no_overlay() -> String {
    ts!("no overlay interface", "sin interfaz de paneles", "オーバーレイのインターフェースがありません").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_layout_matches_openvr() {
        // `VREvent_t` on Windows: data at byte 16, 64 bytes in total.
        assert_eq!(size_of::<Event>(), 64);
        assert_eq!(std::mem::offset_of!(Event, data), 16);
    }

    #[test]
    fn poses_are_taken_to_unity_axes() {
        // `TrackedDevicePose_t`: 12 + 3 + 3 numbers, the result and two booleans.
        assert_eq!((size_of::<RawPose>(), std::mem::offset_of!(RawPose, result), std::mem::offset_of!(RawPose, valid)), (80, 72, 76));
        // A quarter turn to the left seen from above (right-handed, around Y)
        // looks to -X in both; one meter ahead is -Z there and +Z in Unity.
        let pose = unity_pose(&[[0.0, 0.0, 1.0, 2.0], [0.0, 1.0, 0.0, 1.5], [-1.0, 0.0, 0.0, -1.0]]);
        assert_eq!(pose.at, [2.0, 1.5, 1.0]);
        let ahead = pose.turn.rotate([0.0, 0.0, 1.0]);
        assert!((ahead[0] + 1.0).abs() < 1.0e-9 && ahead[2].abs() < 1.0e-9, "{ahead:?}");
        let mut list = vec![DevicePose { index: 1, class: DeviceClass::Tracker, pose, eyes: [0.0; 3] }];
        assert!(!Poses::default().read(&mut list, &mut None) && list.is_empty());
    }

    /// Against the simulated SteamVR of `tools/dev/openvr-mock`, which is built
    /// with the official header: that each function is where it is looked for.
    #[test]
    #[ignore = "needs the library of tools/dev/openvr-mock in VRCAM_OPENVR_DLL"]
    fn simulated_steamvr_gives_the_poses() {
        let mut session = Session::connect_with(Path::new(&std::env::var("VRCAM_OPENVR_DLL").unwrap())).unwrap();
        let (poses, mut list, mut floor) = (Poses::default(), Vec::new(), None);
        session.share_poses(&poses);
        assert!(poses.read(&mut list, &mut floor));
        assert_eq!(list.iter().map(|d| (d.index, d.class)).collect::<Vec<_>>(), [(0, DeviceClass::Headset), (4, DeviceClass::Controller)]);
        let close = |a: f64, b: f64| (a - b).abs() < 1.0e-6;
        assert!((list[0].pose.at[1] - 1.62).abs() < 0.011 && close(list[1].pose.at[2], 0.3), "{list:?}");
        assert!(close(list[0].eyes[0], 0.0) && close(list[0].eyes[2], 0.015), "{:?}", list[0].eyes);
        assert!(floor.unwrap().turn.angle_to(crate::phone::math::Quat::IDENTITY) < 1.0e-6);
        drop(session);
        assert!(!poses.read(&mut list, &mut floor));
    }

    #[test]
    fn pointer_data_is_decoded_with_the_origin_at_the_top() {
        // x = 30 of 120, y = 20 of 80 measured from the bottom, left button.
        let data0 = (30.0f32.to_bits() as u64) | ((20.0f32.to_bits() as u64) << 32);
        let x = f32::from_bits(data0 as u32) / 120.0;
        let y = 1.0 - f32::from_bits((data0 >> 32) as u32) / 80.0;
        assert_eq!((x, y), (0.25, 0.75));
    }
}
