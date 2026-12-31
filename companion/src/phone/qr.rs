//! The codes that are shown on the monitor.
//!
//! There are two. The one to connect carries the key of the link. The mark
//! carries nothing secret: the phone looks at it from several places to know
//! where the monitor is (see "Calibration" in `docs/phone-link.md`), and for
//! that it is always drawn at the same place and with the same size.
//!
//! The window does not take the focus from the game and has a thread of its
//! own, so that it does not matter who asks for it.

use super::calibrate::CodeShape;
use super::secure::{Identity, base64url};
use crate::{ts, ui};
use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};
use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GdiFlush, GetMonitorInfoW, GetStockObject, HBRUSH, HDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI, MDT_RAW_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HTCLIENT, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("VRCamCompanionCode");
/// The app closes the window: nobody has to be told.
const DISMISS: u32 = WM_APP + 1;
/// White around the code, in modules, so that it can be told apart from the rest.
const QUIET: usize = 4;
/// Part of the height of the monitor that the code takes.
const TAKES: f64 = 0.5;
/// Inches per meter.
const INCH: f64 = 0.0254;

/// A code, as black and white squares.
pub struct Code {
    qr: QrCode,
}

impl Code {
    /// From version 2 on, a code has the alignment pattern that the
    /// calibration uses.
    fn new(text: &str) -> Option<Code> {
        let segments = QrSegment::make_segments(text);
        let qr = QrCode::encode_segments_advanced(&segments, QrCodeEcc::Low, Version::new(2), Version::MAX, None::<Mask>, true).ok()?;
        Some(Code { qr })
    }

    pub fn modules(&self) -> usize {
        self.qr.size() as usize
    }

    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.qr.get_module(x as i32, y as i32)
    }
}

/// What the code to connect says: who the companion is, its key and where it may be.
pub fn pairing(identity: &Identity, port: u16, addresses: &[Ipv4Addr]) -> String {
    let list: Vec<String> = addresses.iter().map(Ipv4Addr::to_string).collect();
    format!("vrcam://pair?v=1&i={}&k={}&p={port}&a={}", base64url(&identity.id), base64url(&identity.key), list.join(","))
}

/// What the mark says. It is only recognized by the phones of this companion.
pub fn mark(identity: &Identity) -> String {
    format!("vrcam://mark?i={}", base64url(&identity.id))
}

/// Addresses of this computer where the phone may find it, the likeliest first.
pub fn addresses(listen: SocketAddr) -> Vec<Ipv4Addr> {
    match listen.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => return vec![ip],
        _ => {}
    }
    // Which one goes out to the Internet: Windows looks it up without sending anything.
    let way_out = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).ok().map(|a| a.ip());
    let mut list: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| if let IpAddr::V4(ip) = i.ip() { Some(ip) } else { None })
        .filter(|ip| !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified())
        .collect();
    list.sort_by_key(|ip| (Some(IpAddr::V4(*ip)) != way_out, !ip.is_private()));
    list.dedup();
    list.truncate(4);
    list
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Connect,
    Mark,
}

impl Purpose {
    fn title(self) -> &'static str {
        match self {
            Purpose::Connect => ts!("Scan this code with the Nitro Cam app", "Escanee este código con la app Nitro Cam", "Nitro Camアプリでこのコードを読み取ってください"),
            Purpose::Mark => ts!("Look at this code with the phone", "Mire este código con el celular", "スマホでこのコードを写してください"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Purpose::Connect => ts!(
                "The phone and the computer have to be on the same network. Do not show this code to others: it lets a phone move your camera.",
                "El celular y la computadora deben estar en la misma red. No muestre este código a otras personas: permite mover su cámara.",
                "スマホとパソコンを同じネットワークに接続してください。このコードがあればカメラを操作できるため、他の人に見せないでください。"
            ),
            Purpose::Mark => ts!(
                "Move around it slowly, about half a meter away. This window closes by itself.",
                "Muévase despacio a su alrededor, a medio metro. Esta ventana se cierra sola.",
                "50cmほど離れて、周りをゆっくり動いてください。このウィンドウは自動的に閉じます。"
            ),
        }
    }
}

/// Where everything goes, in pixels of the window.
struct Page {
    code: Code,
    purpose: Purpose,
    /// Pixels per module.
    unit: i32,
    /// Top left corner of the code.
    at: (i32, i32),
    size: (i32, i32),
    /// Pixels per logical unit, for the texts.
    scale: f64,
    title: RECT,
    hint: RECT,
    close: RECT,
    /// The user closed it.
    closed: Option<Box<dyn FnOnce() + Send>>,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// The monitor where the code is shown.
#[derive(Clone, Copy)]
struct Monitor {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    scale: f64,
    /// Meters per pixel, as far as Windows knows.
    pitch: f64,
}

impl Monitor {
    fn primary() -> Option<Monitor> {
        unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let dots = |kind| {
                let (mut x, mut y) = (0u32, 0u32);
                GetDpiForMonitor(monitor, kind, &mut x, &mut y).ok().map(|_| x as f64)
            };
            // The size a monitor declares may be nonsense; the usual one, then.
            let raw = dots(MDT_RAW_DPI).filter(|d| (40.0..500.0).contains(d)).unwrap_or(94.0);
            let area = info.rcMonitor;
            Some(Monitor {
                left: area.left,
                top: area.top,
                width: area.right - area.left,
                height: area.bottom - area.top,
                scale: dots(MDT_EFFECTIVE_DPI).unwrap_or(96.0) / 96.0,
                pitch: INCH / raw,
            })
        }
    }
}

impl Page {
    /// The window around the code, and where the code is on the monitor.
    fn new(code: Code, purpose: Purpose, monitor: &Monitor) -> (Page, (i32, i32)) {
        let modules = code.modules() as i32;
        let unit = ((monitor.height as f64 * TAKES / modules as f64) as i32).max(3);
        let side = modules * unit;
        let quiet = QUIET as i32 * unit;
        let px = |v: f64| (v * monitor.scale).round() as i32;
        let width = (side + 2 * quiet).max(px(420.0)).min(monitor.width);
        let (title, hint, button) = (px(56.0), px(76.0), px(36.0));
        let at = ((width - side) / 2, title + quiet / 2);
        let below = at.1 + side + quiet / 2;
        let size = (width, below + hint + button + px(20.0));
        let margin = px(20.0);
        let middle = width / 2;
        let page = Page {
            code,
            purpose,
            unit,
            at,
            size,
            scale: monitor.scale,
            title: RECT { left: margin, top: 0, right: width - margin, bottom: title },
            hint: RECT { left: margin, top: below, right: width - margin, bottom: below + hint },
            close: RECT { left: middle - px(70.0), top: below + hint, right: middle + px(70.0), bottom: below + hint + button },
            closed: None,
        };
        // It is the code that stays at the middle of the monitor, whatever the
        // window needs around it: that place is remembered.
        let corner = (monitor.left + (monitor.width - side) / 2 - at.0, monitor.top + (monitor.height - side) / 2 - at.1);
        (page, corner)
    }

    fn paint(&self, dc: HDC) {
        let fill = |rect: RECT, brush: HBRUSH| unsafe {
            FillRect(dc, &rect, brush);
        };
        unsafe {
            let (black, white) = (HBRUSH(GetStockObject(BLACK_BRUSH).0), HBRUSH(GetStockObject(WHITE_BRUSH).0));
            fill(RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 }, white);
            for y in 0..self.code.modules() {
                let mut x = 0;
                while x < self.code.modules() {
                    let start = x;
                    while x < self.code.modules() && self.code.dark(x, y) {
                        x += 1;
                    }
                    if x > start {
                        let (left, top) = (self.at.0 + start as i32 * self.unit, self.at.1 + y as i32 * self.unit);
                        fill(RECT { left, top, right: left + (x - start) as i32 * self.unit, bottom: top + self.unit }, black);
                    }
                    x += 1;
                }
            }
            let button = CreateSolidBrush(COLORREF(0x00EB_E8E6));
            fill(self.close, button);
            let _ = DeleteObject(HGDIOBJ(button.0));
            SetBkMode(dc, TRANSPARENT);
            let one_line = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
            self.write(dc, self.title, self.purpose.title(), 20.0, true, 0x0020_1A16, one_line);
            self.write(dc, self.hint, self.purpose.hint(), 14.0, false, 0x0060_5A55, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            self.write(dc, self.close, ts!("Close", "Cerrar", "閉じる"), 14.0, true, 0x0020_1A16, one_line);
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn write(&self, dc: HDC, at: RECT, text: &str, size: f64, bold: bool, color: u32, format: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT) {
        unsafe {
            let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL }.0 as i32;
            let height = -(size * self.scale).round() as i32;
            let face = ui::font_face(crate::i18n::lang());
            let font = CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, face);
            let previous = SelectObject(dc, HGDIOBJ(font.0));
            SetTextColor(dc, COLORREF(color));
            let mut rect = at;
            DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<u16>>(), &mut rect, format);
            SelectObject(dc, previous);
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                PAGE.with_borrow(|page| {
                    if let Some(page) = page {
                        page.paint(dc);
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            // The game keeps the keyboard.
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP => {
                let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, (lparam.0 >> 16 & 0xFFFF) as i16 as i32);
                let on_button = PAGE.with_borrow(|page| page.as_ref().is_some_and(|p| x >= p.close.left && x < p.close.right && y >= p.close.top && y < p.close.bottom));
                if on_button {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let closed = PAGE.with_borrow_mut(|page| page.as_mut().and_then(|p| p.closed.take()));
                if let Some(closed) = closed {
                    closed();
                }
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            DISMISS => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// A code on the monitor, for as long as this exists.
pub struct CodeWindow {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
    pub purpose: Purpose,
    pub shape: CodeShape,
}

impl CodeWindow {
    /// Shows a code. `closed` is called if the user closes it, not when it is
    /// this value that goes away.
    pub fn open(text: &str, purpose: Purpose, closed: impl FnOnce() + Send + 'static) -> Option<CodeWindow> {
        let code = Code::new(text)?;
        let monitor = Monitor::primary()?;
        let modules = code.modules();
        let (mut page, corner) = Page::new(code, purpose, &monitor);
        let between = (modules as i32 - 7) * page.unit;
        let shape = CodeShape::new(between as f64 * monitor.pitch, modules);
        page.closed = Some(Box::new(closed));
        let (tx, rx) = channel();
        let thread = std::thread::spawn(move || unsafe {
            let size = page.size;
            PAGE.set(Some(page));
            let window = GetModuleHandleW(None).and_then(|instance| {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                };
                // The second time it is already registered.
                RegisterClassW(&class);
                let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let title = HSTRING::from(purpose.title());
                CreateWindowExW(style, CLASS, &title, WS_POPUP, corner.0, corner.1, size.0, size.1, None, None, Some(instance.into()), None)
            });
            let Ok(window) = window else {
                PAGE.set(None);
                return;
            };
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let _ = tx.send(window.0 as isize);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            PAGE.set(None);
        });
        match rx.recv() {
            Ok(hwnd) => Some(CodeWindow { hwnd, thread: Some(thread), purpose, shape }),
            Err(_) => None,
        }
    }
}

impl Drop for CodeWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), DISMISS, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The window with a made-up code, as it would look on a common monitor: to
/// review it without opening it. Width, height and RGBA pixels.
pub fn preview(purpose: Purpose) -> Option<(usize, usize, Vec<u8>)> {
    let nobody = Identity { id: [7; 8], key: [7; 32] };
    let text = match purpose {
        Purpose::Connect => pairing(&nobody, 29570, &[Ipv4Addr::new(192, 0, 2, 20)]),
        Purpose::Mark => mark(&nobody),
    };
    let monitor = Monitor { left: 0, top: 0, width: 1920, height: 1080, scale: 1.0, pitch: INCH / 94.0 };
    let (page, _) = Page::new(Code::new(&text)?, purpose, &monitor);
    let (width, height) = (page.size.0 as usize, page.size.1 as usize);
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: page.size.0,
        biHeight: -page.size.1,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(None);
        let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
        page.paint(dc);
        let _ = GdiFlush();
        let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), width * height * 4);
        let rgba = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        SelectObject(dc, previous);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        Some((width, height, rgba))
    }
}

/// The code as a picture, for the tests: 8-bit gray, `unit` pixels per module.
pub fn picture(text: &str, unit: usize) -> Option<(usize, Vec<u8>)> {
    let code = Code::new(text)?;
    let side = (code.modules() + 2 * QUIET) * unit;
    let mut out = vec![255u8; side * side];
    for (i, p) in out.iter_mut().enumerate() {
        let (x, y) = ((i % side) / unit, (i / side) / unit);
        let inside = |v: usize| (QUIET..QUIET + code.modules()).contains(&v);
        if inside(x) && inside(y) && code.dark(x - QUIET, y - QUIET) {
            *p = 0;
        }
    }
    Some((side, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity { id: [7; 8], key: std::array::from_fn(|i| i as u8) }
    }

    #[test]
    fn texts_say_what_the_phone_needs() {
        let addresses = [Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(10, 0, 0, 5)];
        assert_eq!(
            pairing(&identity(), 29570, &addresses),
            "vrcam://pair?v=1&i=BwcHBwcHBwc&k=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8&p=29570&a=192.168.1.20,10.0.0.5"
        );
        // The mark stays in sight for a long time, and it has no secrets.
        assert_eq!(mark(&identity()), "vrcam://mark?i=BwcHBwcHBwc");
        assert_eq!(super::addresses("127.0.0.1:0".parse().unwrap()), [Ipv4Addr::LOCALHOST]);
        assert!(super::addresses("0.0.0.0:0".parse().unwrap()).len() <= 4);
    }

    #[test]
    fn codes_have_their_patterns_where_the_calibration_looks_for_them() {
        for text in [mark(&identity()), pairing(&identity(), 29570, &[Ipv4Addr::new(192, 168, 100, 200); 4])] {
            let code = Code::new(&text).unwrap();
            let n = code.modules();
            assert!((25..=57).contains(&n), "{n}");
            // Centers of the three finder patterns and of the alignment one, with the ring around it.
            for (x, y) in [(3, 3), (n - 4, 3), (3, n - 4), (n - 7, n - 7)] {
                assert!(code.dark(x, y));
            }
            assert!(!code.dark(n - 8, n - 7) && !code.dark(n - 7, n - 8) && code.dark(n - 9, n - 7));
            let shape = CodeShape::new(1.0, n);
            assert!((shape.alignment * (n as f64 - 7.0) + 3.0 - (n as f64 - 7.0)).abs() < 1.0e-9);
        }
    }

    #[test]
    fn code_is_always_at_the_middle_of_the_monitor() {
        for (width, height, scale) in [(1920, 1080, 1.0), (3840, 2160, 1.5), (1366, 768, 1.25)] {
            let monitor = Monitor { left: 100, top: 50, width, height, scale, pitch: 0.000_27 };
            for (purpose, text) in [(Purpose::Mark, mark(&identity())), (Purpose::Connect, pairing(&identity(), 29570, &[Ipv4Addr::LOCALHOST]))] {
                let (page, corner) = Page::new(Code::new(&text).unwrap(), purpose, &monitor);
                let side = page.code.modules() as i32 * page.unit;
                let middle = (corner.0 + page.at.0 + side / 2, corner.1 + page.at.1 + side / 2);
                assert!((middle.0 - 100 - width / 2).abs() <= 1 && (middle.1 - 50 - height / 2).abs() <= 1, "{middle:?}");
                // It fits, with its button.
                assert!(corner.1 >= 50 && corner.1 + page.size.1 <= 50 + height, "{purpose:?} in {width} x {height}");
                assert!(page.close.bottom <= page.size.1 && page.close.top >= page.at.1 + side);
            }
        }
    }
}
