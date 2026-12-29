//! Capture of the VRChat window with Windows.Graphics.Capture.
//!
//! It is the system's screen capture API: it reads what the window already
//! shows, without touching the game's process. A "free-threaded" frame pool is
//! used, which is polled and needs no message queue.
//!
//! The image arrives as 8-bit BGRA, with the window frame included.

use crate::t;
use std::ffi::c_void;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_FLAG, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClientRect, IsIconic, IsWindow};
use windows::core::{HSTRING, Interface, PCWSTR, factory};

/// Declares the process aware of the display scale, so that window
/// measurements are real pixels.
pub fn init_dpi() {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Initializes the WinRT environment on the thread that is going to capture.
pub fn init_thread() {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

/// Both things, for a single-threaded program.
pub fn init_process() {
    init_dpi();
    init_thread();
}

/// Finds a top-level window by class and title. Empty = any.
pub fn find_window(class: &str, title: &str) -> Option<HWND> {
    let class_w = HSTRING::from(class);
    let title_w = HSTRING::from(title);
    let class_p = if class.is_empty() { PCWSTR::null() } else { PCWSTR(class_w.as_ptr()) };
    let title_p = if title.is_empty() { PCWSTR::null() } else { PCWSTR(title_w.as_ptr()) };
    unsafe { FindWindowW(class_p, title_p).ok().filter(|h| !h.is_invalid()) }
}

/// Where the client area of a window is inside its captured frame: `(x, y, width, height)`.
pub fn client_area(hwnd: HWND) -> Option<(usize, usize, usize, usize)> {
    unsafe {
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut bounds as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .ok()?;
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).ok()?;
        let mut origin = POINT::default();
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
        let x = origin.x - bounds.left;
        let y = origin.y - bounds.top;
        if x < 0 || y < 0 || client.right <= 0 || client.bottom <= 0 {
            return None;
        }
        Some((x as usize, y as usize, client.right as usize, client.bottom as usize))
    }
}

/// A captured frame. The data lives in the `WindowCapture` that delivered it.
pub struct Captured<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

pub struct WindowCapture {
    hwnd: HWND,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    winrt_device: IDirect3DDevice,
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    buf: Vec<u8>,
    size: (usize, usize),
    pub frames: u64,
}

fn create_device(driver: D3D_DRIVER_TYPE) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

impl WindowCapture {
    pub fn open(hwnd: HWND) -> Result<WindowCapture, String> {
        WindowCapture::open_inner(hwnd).map_err(|e| {
            t!("could not start capturing the window: {e}", "no se pudo iniciar la captura de la ventana: {e}", "ウィンドウのキャプチャを開始できませんでした: {e}")
        })
    }

    fn open_inner(hwnd: HWND) -> windows::core::Result<WindowCapture> {
        let (device, context) = create_device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create_device(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt_device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
        let pool_size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            pool_size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        // The cursor would cover data. These two options do not exist in old
        // versions of Windows; if they fail, the capture carries on the same.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(WindowCapture {
            hwnd,
            context,
            device,
            winrt_device,
            _item: item,
            pool,
            session,
            pool_size,
            staging: None,
            buf: Vec::new(),
            size: (0, 0),
            frames: 0,
        })
    }

    pub fn is_alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd).as_bool() }
    }

    /// Crop of the client area inside the captured frame: `(x, y, width, height)`.
    pub fn client_hint(&self) -> Option<(usize, usize, usize, usize)> {
        client_area(self.hwnd)
    }

    /// Delivers the most recent frame if any arrived since the last call.
    pub fn latest(&mut self) -> Result<Option<Captured<'_>>, String> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _: windows::core::Result<()> = old.Close();
            }
        }
        let Some(frame) = newest else { return Ok(None) };
        let result = self.read(&frame);
        let _ = frame.Close();
        match result {
            Ok(true) => {
                self.frames += 1;
                Ok(Some(Captured { data: &self.buf, width: self.size.0, height: self.size.1, stride: self.size.0 * 4 }))
            }
            Ok(false) => Ok(None),
            Err(e) => Err(t!("error reading the captured frame: {e}", "error al leer el cuadro capturado: {e}", "キャプチャしたフレームの読み取りエラー: {e}")),
        }
    }

    fn read(&mut self, frame: &windows::Graphics::Capture::Direct3D11CaptureFrame) -> windows::core::Result<bool> {
        let content = frame.ContentSize()?;
        if content.Width != self.pool_size.Width || content.Height != self.pool_size.Height {
            // The window changed size: the next frame arrives with the new one.
            self.pool_size = content;
            self.pool.Recreate(&self.winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, content)?;
            return Ok(false);
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let reuse = matches!(&self.staging, Some((_, w, h)) if *w == desc.Width && *h == desc.Height);
        if !reuse {
            let mut staging_desc = desc;
            staging_desc.Usage = D3D11_USAGE_STAGING;
            staging_desc.BindFlags = D3D11_BIND_FLAG(0).0 as u32;
            staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            staging_desc.MiscFlags = 0;
            staging_desc.MipLevels = 1;
            staging_desc.ArraySize = 1;
            let mut staging = None;
            unsafe { self.device.CreateTexture2D(&staging_desc, None, Some(&mut staging))? };
            self.staging = Some((staging.unwrap(), desc.Width, desc.Height));
        }
        let staging = &self.staging.as_ref().unwrap().0;
        let width = (content.Width.max(0) as usize).min(desc.Width as usize);
        let height = (content.Height.max(0) as usize).min(desc.Height as usize);
        unsafe {
            self.context.CopyResource(staging, &texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            self.buf.resize(width * height * 4, 0);
            let pitch = mapped.RowPitch as usize;
            let src = mapped.pData as *const u8;
            for y in 0..height {
                std::ptr::copy_nonoverlapping(src.add(y * pitch), self.buf.as_mut_ptr().add(y * width * 4), width * 4);
            }
            self.context.Unmap(staging, 0);
        }
        self.size = (width, height);
        Ok(true)
    }
}

impl Drop for WindowCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
