//! Drawing of the interface: a single surface that serves both the desktop
//! window and the SteamVR dashboard tab.
//!
//! Shapes are painted straight onto the pixels; text is drawn by GDI, which
//! brings the system's fonts. Measurements are in logical units (one pixel at
//! scale 1) and each surface multiplies them by its scale.

use crate::i18n::{self, Lang};
use crate::status::{Action, Light, Row, Snapshot, Status, Thumb};
use crate::{t, ts};
use std::ffi::{OsString, c_void};
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_PATH_ELLIPSIS, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, FW_SEMIBOLD, GdiFlush, HBITMAP, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Logical size of the interface.
pub const WIDTH: i32 = 720;
pub const HEIGHT: i32 = 636;

const BUTTONS: [Action; 4] = [Action::OpenFolder, Action::OpenLast, Action::ReadNow, Action::HapticTest];
const LOG_ROWS: usize = 3;

/// Text of a control, in the language in use.
fn label(action: Action, s: &Snapshot) -> &'static str {
    match action {
        Action::OpenFolder => ts!("Photo folder", "Carpeta de fotos", "写真フォルダー"),
        Action::OpenLast => ts!("Open last photo", "Abrir última foto", "最後の写真を開く"),
        Action::ReadNow => ts!("Read held photo", "Leer foto retenida", "保持中の写真を読込"),
        Action::HapticTest => ts!("Test haptics", "Probar vibración", "振動テスト"),
        Action::OpenRaws => ts!("Open", "Abrir", "開く"),
        Action::ChooseRaws => ts!("Change…", "Cambiar…", "変更…"),
        Action::ToggleAutostart => ts!("Start with Windows", "Iniciar con Windows", "Windows起動時に実行"),
        Action::ConnectPhone => ts!("Connect phone…", "Conectar celular…", "スマホを接続…"),
        Action::ForgetPhones => ts!("Forget", "Olvidar", "解除"),
        Action::ToggleFeed if s.feed_on => ts!("Turn off", "Desactivar", "オフにする"),
        Action::ToggleFeed => ts!("Turn on", "Activar", "オンにする"),
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Rgb(u8, u8, u8);

const BACKGROUND: Rgb = Rgb(0x14, 0x16, 0x1A);
const PANEL: Rgb = Rgb(0x1D, 0x20, 0x26);
const WELL: Rgb = Rgb(0x10, 0x12, 0x15);
const LINE: Rgb = Rgb(0x2E, 0x33, 0x3C);
const TEXT: Rgb = Rgb(0xE8, 0xEA, 0xED);
const MUTED: Rgb = Rgb(0x9A, 0xA0, 0xA6);
const FAINT: Rgb = Rgb(0x5F, 0x63, 0x68);
const ACCENT: Rgb = Rgb(0xF2, 0xA3, 0x3A);
const GOOD: Rgb = Rgb(0x3F, 0xB9, 0x50);
const WARN: Rgb = Rgb(0xD2, 0x99, 0x22);
const BAD: Rgb = Rgb(0xF8, 0x51, 0x49);
const BUTTON: Rgb = Rgb(0x2A, 0x2E, 0x36);
const BUTTON_HOVER: Rgb = Rgb(0x36, 0x3C, 0x47);
const BUTTON_PRESSED: Rgb = Rgb(0x44, 0x4B, 0x58);

/// Rectangle in logical units.
#[derive(Clone, Copy)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

fn button_rect(index: usize) -> R {
    let gap = 8.0;
    let width = (WIDTH as f32 - 32.0 - gap * (BUTTONS.len() as f32 - 1.0)) / BUTTONS.len() as f32;
    r(16.0 + index as f32 * (width + gap), 344.0, width, 40.0)
}

/// "Start with Windows" checkbox, in the header: the area that responds to
/// the pointer. The box and the text are drawn inside it.
const AUTOSTART: R = r(444.0, 14.0, 168.0, 30.0);

/// Row of the RAW folder, between the buttons and the log, with its two
/// buttons on the right.
const RAW_ROW: R = r(16.0, 396.0, 688.0, 40.0);
const RAW_BUTTONS: [(R, Action); 2] = [(r(510.0, 402.0, 78.0, 28.0), Action::OpenRaws), (r(596.0, 402.0, 96.0, 28.0), Action::ChooseRaws)];

/// Row of the phone that acts as the camera, laid out like the one above.
const PHONE_ROW: R = r(16.0, 448.0, 688.0, 40.0);
const PHONE_BUTTONS: [(R, Action); 2] = [(r(462.0, 454.0, 142.0, 28.0), Action::ConnectPhone), (r(612.0, 454.0, 80.0, 28.0), Action::ForgetPhones)];

/// Row of the virtual camera of the PC.
const FEED_ROW: R = r(16.0, 500.0, 688.0, 40.0);
const FEED_BUTTONS: [(R, Action); 1] = [(r(596.0, 506.0, 96.0, 28.0), Action::ToggleFeed)];
const LOG: R = r(16.0, 552.0, 688.0, 72.0);

fn inside(at: R, x: f32, y: f32) -> bool {
    x >= at.x && x < at.x + at.w && y >= at.y && y < at.y + at.h
}

/// Control at that point, in logical units.
pub fn hit(x: f32, y: f32) -> Option<Action> {
    if inside(AUTOSTART, x, y) {
        return Some(Action::ToggleAutostart);
    }
    if let Some((_, action)) = RAW_BUTTONS.iter().chain(&PHONE_BUTTONS).chain(&FEED_BUTTONS).find(|(at, _)| inside(*at, x, y)) {
        return Some(*action);
    }
    BUTTONS.iter().enumerate().find_map(|(i, action)| inside(button_rect(i), x, y).then_some(*action))
}

#[derive(Clone, Copy)]
enum Font {
    Title = 0,
    Label = 1,
    Body = 2,
    Small = 3,
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
    /// Several lines, broken at words.
    Wrap,
    /// A path: if it does not fit, it is shortened in the middle and the end is kept.
    Path,
}

pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
    scale: f32,
    fonts: [HFONT; 4],
    /// Language the fonts were made for.
    font_lang: Lang,
}

/// Typeface of the interface. Segoe UI has no Japanese glyphs, and which font
/// Windows substitutes for them depends on the system's language; Yu Gothic UI
/// has them.
pub(crate) fn font_face(lang: Lang) -> PCWSTR {
    i18n::pick(lang, w!("Segoe UI"), w!("Segoe UI"), w!("Yu Gothic UI"))
}

/// The four fonts of the interface (see `Font`), at that scale.
fn make_fonts(scale: f32, lang: Lang) -> [HFONT; 4] {
    let font = |size: f32, weight: i32| unsafe {
        CreateFontW(
            -((size * scale).round() as i32),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            font_face(lang),
        )
    };
    [font(21.0, FW_SEMIBOLD.0 as i32), font(14.5, FW_SEMIBOLD.0 as i32), font(13.5, FW_NORMAL.0 as i32), font(12.5, FW_NORMAL.0 as i32)]
}

fn light_color(light: Light) -> Rgb {
    match light {
        Light::Off => FAINT,
        Light::Warn => WARN,
        Light::Good => GOOD,
        Light::Bad => BAD,
    }
}

fn surface_problem() -> String {
    t!("could not create the drawing surface", "no se pudo crear la superficie de dibujo", "描画用のサーフェスを作成できませんでした")
}

impl Canvas {
    /// Creates the surface. `scale` is the number of pixels per logical unit.
    pub fn new(scale: f32) -> Result<Canvas, String> {
        let width = (WIDTH as f32 * scale).round() as i32;
        let height = (HEIGHT as f32 * scale).round() as i32;
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(surface_problem());
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => bitmap,
                _ => {
                    let _ = DeleteDC(dc);
                    return Err(surface_problem());
                }
            };
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            SetBkMode(dc, TRANSPARENT);
            let font_lang = i18n::lang();
            let fonts = make_fonts(scale, font_lang);
            Ok(Canvas { dc, bitmap, previous, bits: bits as *mut u8, width, height, scale, fonts, font_lang })
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height * 4) as usize) }
    }

    /// BGRA pixels, top row first.
    pub fn bgra(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize) }
    }

    /// Copy in opaque RGBA, as SteamVR wants it.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.rgba_into(&mut out);
        out
    }

    /// The same, into a buffer that is reused from one image to the next.
    pub fn rgba_into(&self, out: &mut Vec<u8>) {
        let source = self.bgra();
        out.resize(source.len(), 255);
        for (target, pixel) in out.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            target.copy_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }

    /// Copies the surface to the window.
    pub fn blit(&self, target: HDC) {
        unsafe {
            let _ = BitBlt(target, 0, 0, self.width, self.height, Some(self.dc), 0, 0, SRCCOPY);
        }
    }

    fn clear(&mut self, color: Rgb) {
        for p in self.pixels().chunks_exact_mut(4) {
            p.copy_from_slice(&[color.2, color.1, color.0, 255]);
        }
    }

    /// Rounded rectangle with an antialiased edge.
    fn shape(&mut self, at: R, radius: f32, color: Rgb) {
        let s = self.scale;
        let (x0, y0, x1, y1) = (at.x * s, at.y * s, (at.x + at.w) * s, (at.y + at.h) * s);
        let radius = (radius * s).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0 - radius, (y1 - y0) / 2.0 - radius);
        let (width, height) = (self.width, self.height);
        let (px0, px1) = ((x0.floor() as i32).max(0), (x1.ceil() as i32).min(width));
        let (py0, py1) = ((y0.floor() as i32).max(0), (y1.ceil() as i32).min(height));
        let solid = [color.2, color.1, color.0, 255];
        let pixels = self.pixels();
        for py in py0..py1 {
            // Part of the row that is fully covered: it is filled without per-pixel
            // math. Only the edges and the corners need the antialiasing.
            let fy = py as f32 + 0.5;
            let (from, to) = if fy < y0 + 0.5 || fy > y1 - 0.5 {
                (0, 0)
            } else if (fy - cy).abs() <= hy {
                ((x0 + 0.5 - 0.5).ceil() as i32, (x1 - 0.5 - 0.5).floor() as i32 + 1)
            } else {
                ((x0 + radius - 0.5).ceil() as i32, (x1 - radius - 0.5).floor() as i32 + 1)
            };
            let (from, to) = (from.clamp(px0, px1), to.clamp(px0, px1));
            if from < to {
                let row = (py * width) as usize * 4;
                for p in pixels[row + from as usize * 4..row + to as usize * 4].chunks_exact_mut(4) {
                    p.copy_from_slice(&solid);
                }
            }
            for px in (px0..from.max(px0)).chain(to.max(from)..px1) {
                // Signed distance to the edge of the shape.
                let qx = (px as f32 + 0.5 - cx).abs() - hx;
                let qy = fy - cy;
                let qy = qy.abs() - hy;
                let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let distance = outside + qx.max(qy).min(0.0) - radius;
                let cover = (0.5 - distance).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = ((py * width + px) * 4) as usize;
                    let p = &mut pixels[i..i + 4];
                    for (channel, value) in [color.2, color.1, color.0].into_iter().enumerate() {
                        p[channel] = (p[channel] as f32 + (value as f32 - p[channel] as f32) * cover).round() as u8;
                    }
                }
            }
        }
    }

    fn text(&mut self, at: R, text: &str, font: Font, color: Rgb, align: Align) {
        if text.is_empty() {
            return;
        }
        let s = self.scale;
        let mut rect = RECT {
            left: (at.x * s).round() as i32,
            top: (at.y * s).round() as i32,
            right: ((at.x + at.w) * s).round() as i32,
            bottom: ((at.y + at.h) * s).round() as i32,
        };
        let format: DRAW_TEXT_FORMAT = match align {
            Align::Left => DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            Align::Center => DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            Align::Right => DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            Align::Wrap => DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            Align::Path => DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS,
        } | DT_NOPREFIX;
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let previous = SelectObject(self.dc, HGDIOBJ(self.fonts[font as usize].0));
            SetTextColor(self.dc, COLORREF(color.0 as u32 | (color.1 as u32) << 8 | (color.2 as u32) << 16));
            DrawTextW(self.dc, &mut wide, &mut rect, format);
            SelectObject(self.dc, previous);
            // GDI may defer the drawing; the pixels are touched by hand afterwards.
            let _ = GdiFlush();
        }
    }

    /// Draws the thumbnail inside the rectangle, without distorting it.
    fn picture(&mut self, at: R, thumb: &Thumb) {
        if thumb.width == 0 || thumb.height == 0 {
            return;
        }
        let s = self.scale;
        let fit = (at.w * s / thumb.width as f32).min(at.h * s / thumb.height as f32);
        let (w, h) = ((thumb.width as f32 * fit).round() as i32, (thumb.height as f32 * fit).round() as i32);
        let x0 = ((at.x + at.w / 2.0) * s - w as f32 / 2.0).round() as i32;
        let y0 = ((at.y + at.h / 2.0) * s - h as f32 / 2.0).round() as i32;
        let (width, height) = (self.width, self.height);
        let pixels = self.pixels();
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x0 + x, y0 + y);
                if px < 0 || py < 0 || px >= width || py >= height {
                    continue;
                }
                // Bilinear sampling.
                let fx = ((x as f32 + 0.5) / fit - 0.5).clamp(0.0, thumb.width as f32 - 1.0);
                let fy = ((y as f32 + 0.5) / fit - 0.5).clamp(0.0, thumb.height as f32 - 1.0);
                let (ix, iy) = (fx as usize, fy as usize);
                let (jx, jy) = ((ix + 1).min(thumb.width - 1), (iy + 1).min(thumb.height - 1));
                let (tx, ty) = (fx - ix as f32, fy - iy as f32);
                let at = |x: usize, y: usize, c: usize| thumb.bgra[(y * thumb.width + x) * 4 + c] as f32;
                let i = ((py * width + px) * 4) as usize;
                for c in 0..3 {
                    let top = at(ix, iy, c) + (at(jx, iy, c) - at(ix, iy, c)) * tx;
                    let bottom = at(ix, jy, c) + (at(jx, jy, c) - at(ix, jy, c)) * tx;
                    pixels[i + c] = (top + (bottom - top) * ty).round() as u8;
                }
                pixels[i + 3] = 255;
            }
        }
    }

    fn status_row(&mut self, y: f32, name: &str, row: &Row) {
        self.shape(r(32.0, y + 5.0, 12.0, 12.0), 6.0, light_color(row.light));
        self.text(r(56.0, y, 248.0, 22.0), name, Font::Label, TEXT, Align::Left);
        self.text(r(56.0, y + 22.0, 248.0, 20.0), &row.text, Font::Body, MUTED, Align::Left);
    }

    /// Buttons inside a row. The ones that make no sense now are not offered.
    fn row_buttons(&mut self, buttons: &[(R, Action)], s: &Snapshot, hover: Option<Action>, pressed: Option<Action>) {
        for &(at, action) in buttons {
            if !s.enabled(action) {
                continue;
            }
            let fill = match (pressed == Some(action), hover == Some(action)) {
                (true, true) => BUTTON_PRESSED,
                (_, true) => BUTTON_HOVER,
                _ => BUTTON,
            };
            self.shape(at, 6.0, fill);
            self.text(at, label(action, s), Font::Small, TEXT, Align::Center);
        }
    }

    /// Draws the whole interface. `hover` and `pressed` are the button under the pointer.
    pub fn draw(&mut self, s: &Snapshot, hover: Option<Action>, pressed: Option<Action>) {
        // The fonts follow the language, which can change while the app is open.
        let lang = i18n::lang();
        if lang != self.font_lang {
            for font in std::mem::replace(&mut self.fonts, make_fonts(self.scale, lang)) {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
            self.font_lang = lang;
        }
        self.clear(BACKGROUND);
        self.shape(r(20.0, 20.0, 4.0, 18.0), 2.0, ACCENT);
        self.text(r(34.0, 4.0, 400.0, 50.0), "Nitro Cam Companion", Font::Title, TEXT, Align::Left);
        let version = t!("version {}", "versión {}", "v{}", env!("CARGO_PKG_VERSION"));
        self.text(r(WIDTH as f32 - 104.0, 4.0, 84.0, 50.0), &version, Font::Small, FAINT, Align::Right);
        if let Some(on) = s.autostart {
            // Checkbox: a box with a border, filled when it is on.
            let over = hover == Some(Action::ToggleAutostart);
            let down = over && pressed == Some(Action::ToggleAutostart);
            let (x, y) = (AUTOSTART.x + 8.0, AUTOSTART.y + 7.0);
            self.shape(r(x, y, 16.0, 16.0), 4.0, if over { MUTED } else { FAINT });
            self.shape(r(x + 1.5, y + 1.5, 13.0, 13.0), 3.0, if down { BUTTON_PRESSED } else { BACKGROUND });
            if on {
                self.shape(r(x + 4.0, y + 4.0, 8.0, 8.0), 2.0, ACCENT);
            }
            let color = if on || over { TEXT } else { MUTED };
            self.text(r(x + 24.0, AUTOSTART.y, AUTOSTART.w - 34.0, AUTOSTART.h), label(Action::ToggleAutostart, s), Font::Small, color, Align::Left);
        }

        // Status.
        self.shape(r(16.0, 60.0, 300.0, 272.0), 10.0, PANEL);
        self.status_row(74.0, "VRChat", &s.vrchat);
        self.status_row(130.0, ts!("Camera", "Cámara", "カメラ"), &s.camera);
        self.status_row(186.0, "SteamVR", &s.steamvr);
        self.shape(r(32.0, 242.0, 268.0, 1.0), 0.0, LINE);
        if let Some(problem) = &s.fatal {
            self.text(r(32.0, 250.0, 268.0, 22.0), ts!("Cannot work", "No puede trabajar", "動作できません"), Font::Label, BAD, Align::Left);
            self.text(r(32.0, 272.0, 268.0, 54.0), problem, Font::Small, MUTED, Align::Wrap);
        } else {
            let counts = t!("Photos saved: {}   ·   Failed: {}", "Fotos guardadas: {}   ·   Fallidas: {}", "保存: {} 枚   ·   失敗: {} 枚", s.saved, s.failed);
            match &s.activity {
                Some(activity) => {
                    self.text(r(32.0, 250.0, 268.0, 22.0), &activity.text, Font::Label, ACCENT, Align::Left);
                    self.shape(r(32.0, 280.0, 268.0, 8.0), 4.0, WELL);
                    if let Some(progress) = activity.progress {
                        let width = 268.0 * progress.clamp(0.0, 1.0);
                        if width >= 8.0 {
                            self.shape(r(32.0, 280.0, width, 8.0), 4.0, ACCENT);
                        }
                    }
                    self.text(r(32.0, 298.0, 268.0, 20.0), &counts, Font::Small, MUTED, Align::Left);
                }
                None => {
                    let ready = ts!("Ready to save photos", "Lista para guardar fotos", "写真を保存できます");
                    self.text(r(32.0, 250.0, 268.0, 22.0), ready, Font::Label, TEXT, Align::Left);
                    self.text(r(32.0, 274.0, 268.0, 20.0), &counts, Font::Body, MUTED, Align::Left);
                    if let Some(sensor) = &s.sensor {
                        self.text(r(32.0, 298.0, 268.0, 20.0), sensor, Font::Small, MUTED, Align::Left);
                    }
                }
            }
        }

        // Last photo.
        self.shape(r(328.0, 60.0, 376.0, 272.0), 10.0, PANEL);
        self.text(r(344.0, 66.0, 344.0, 24.0), ts!("Last photo", "Última foto", "最後の写真"), Font::Small, MUTED, Align::Left);
        let frame = r(344.0, 92.0, 344.0, 186.0);
        self.shape(frame, 6.0, WELL);
        match &s.last {
            Some(last) => {
                match &last.thumb {
                    Some(thumb) => self.picture(frame, thumb),
                    None => self.text(frame, ts!("No preview", "Sin vista previa", "プレビューなし"), Font::Body, FAINT, Align::Center),
                }
                self.text(r(344.0, 284.0, 344.0, 20.0), &last.summary, Font::Body, TEXT, Align::Left);
                let name = last.dng.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.text(r(344.0, 304.0, 344.0, 20.0), &name, Font::Small, MUTED, Align::Left);
            }
            None => {
                let none = ts!("No photos in this session yet", "Todavía no hay fotos en esta sesión", "このセッションの写真はまだありません");
                self.text(frame, none, Font::Body, FAINT, Align::Center);
            }
        }

        // Buttons.
        for (i, action) in BUTTONS.iter().enumerate() {
            let enabled = s.enabled(*action);
            let fill = match (enabled, pressed == Some(*action), hover == Some(*action)) {
                (false, _, _) => PANEL,
                (true, true, true) => BUTTON_PRESSED,
                (true, _, true) => BUTTON_HOVER,
                _ => BUTTON,
            };
            self.shape(button_rect(i), 8.0, fill);
            self.text(button_rect(i), label(*action, s), Font::Label, if enabled { TEXT } else { FAINT }, Align::Center);
        }

        // RAW folder: where they are saved, and the buttons to open it and change it.
        self.shape(RAW_ROW, 10.0, PANEL);
        self.text(r(30.0, RAW_ROW.y, 118.0, RAW_ROW.h), ts!("RAW folder", "Carpeta de los RAW", "RAWフォルダー"), Font::Small, MUTED, Align::Left);
        let folder = s.raws.to_string_lossy();
        self.text(r(158.0, RAW_ROW.y, 340.0, RAW_ROW.h), &folder, Font::Body, TEXT, Align::Path);
        // Without a desktop window there is nowhere to show the dialog to change it.
        self.row_buttons(&RAW_BUTTONS, s, hover, pressed);

        // The phone that acts as the camera.
        self.shape(PHONE_ROW, 10.0, PANEL);
        self.text(r(30.0, PHONE_ROW.y, 118.0, PHONE_ROW.h), ts!("Phone as camera", "Celular", "スマホカメラ"), Font::Small, MUTED, Align::Left);
        self.shape(r(158.0, PHONE_ROW.y + 15.0, 10.0, 10.0), 5.0, light_color(s.phone.light));
        self.text(r(176.0, PHONE_ROW.y, 278.0, PHONE_ROW.h), &s.phone.text, Font::Body, TEXT, Align::Left);
        self.row_buttons(&PHONE_BUTTONS, s, hover, pressed);

        // What the camera sees, as one more camera of the PC.
        self.shape(FEED_ROW, 10.0, PANEL);
        self.text(r(30.0, FEED_ROW.y, 118.0, FEED_ROW.h), ts!("Virtual camera", "Cámara virtual", "仮想カメラ"), Font::Small, MUTED, Align::Left);
        self.shape(r(158.0, FEED_ROW.y + 15.0, 10.0, 10.0), 5.0, light_color(s.feed.light));
        self.text(r(176.0, FEED_ROW.y, 412.0, FEED_ROW.h), &s.feed.text, Font::Body, TEXT, Align::Left);
        self.row_buttons(&FEED_BUTTONS, s, hover, pressed);

        // Log: the last lines, the newest at the bottom.
        self.shape(LOG, 10.0, PANEL);
        let first = s.log.len().saturating_sub(LOG_ROWS);
        for (row, line) in s.log.iter().skip(first).enumerate() {
            let newest = first + row + 1 == s.log.len();
            self.text(r(30.0, LOG.y + 6.0 + row as f32 * 20.0, 660.0, 20.0), line, Font::Small, if newest { TEXT } else { MUTED }, Align::Left);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            for font in self.fonts {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The app's icon: 8-bit BGRA with transparency, top row first.
pub fn icon_bgra(size: usize) -> Vec<u8> {
    let n = size as f32;
    let mut out = vec![0u8; size * size * 4];
    let cover = |distance: f32| (0.5 - distance).clamp(0.0, 1.0);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) / n - 0.5, (y as f32 + 0.5) / n - 0.5);
            // Body: rounded rectangle. Lens: ring and glass.
            let (qx, qy) = (px.abs() - 0.30, (py - 0.03).abs() - 0.20);
            let body = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 0.14;
            let center = (px.powi(2) + (py - 0.03).powi(2)).sqrt();
            let mut color = [36.0f32, 40.0, 48.0];
            let mix = |color: &mut [f32; 3], to: Rgb, amount: f32| {
                for (c, t) in color.iter_mut().zip([to.0, to.1, to.2]) {
                    *c += (t as f32 - *c) * amount;
                }
            };
            mix(&mut color, ACCENT, cover((center - 0.24) * n));
            mix(&mut color, BACKGROUND, cover((center - 0.16) * n));
            mix(&mut color, Rgb(0x4A, 0x52, 0x60), cover((center - 0.07) * n));
            let i = (y * size + x) * 4;
            out[i..i + 4].copy_from_slice(&[color[2] as u8, color[1] as u8, color[0] as u8, (cover(body * n) * 255.0) as u8]);
        }
    }
    out
}

/// The same icon in RGBA, as SteamVR wants it.
pub fn icon_rgba(size: usize) -> Vec<u8> {
    icon_bgra(size).chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
}

/// Sizes of the icon inside the `.ico` file: the ones Windows uses in lists,
/// the taskbar and the Start menu, at the usual scales.
const ICO_SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// The icon as an `.ico` file. It is the one embedded in the executables
/// (see `build.rs`) and the one the installer uses.
pub fn icon_ico() -> Result<Vec<u8>, String> {
    let mut images = Vec::new();
    for size in ICO_SIZES {
        let mut data = Vec::new();
        if size >= 256 {
            // The large size is compressed as PNG, which is the usual way.
            let mut encoder = png::Encoder::new(&mut data, size as u32, size as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&icon_rgba(size)).map_err(|e| e.to_string())?;
            writer.finish().map_err(|e| e.to_string())?;
        } else {
            // 32-bit bitmap: 40-byte header (with twice the height, because of
            // the mask), rows from the bottom up and a mask of zeros, because
            // the transparency comes from the alpha channel.
            let bgra = icon_bgra(size);
            for field in [40, size as u32, 2 * size as u32, 1 | 32 << 16, 0, (size * size * 4) as u32, 0, 0, 0, 0] {
                data.extend_from_slice(&field.to_le_bytes());
            }
            for row in bgra.chunks_exact(size * 4).rev() {
                data.extend_from_slice(row);
            }
            data.resize(data.len() + size.div_ceil(32) * 4 * size, 0);
        }
        images.push((size, data));
    }
    // Directory: one 16-byte entry per image, and then the images.
    let mut ico = Vec::new();
    for field in [0u16, 1, images.len() as u16] {
        ico.extend_from_slice(&field.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len();
    for (size, data) in &images {
        // In the directory, 256 is written as 0.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in &images {
        ico.extend_from_slice(data);
    }
    Ok(ico)
}

/// Opens a file, a folder or a program. Explorer wants COM in single-threaded
/// mode, so it is done on a thread of its own: it works from the window and
/// from the main loop, and holds up neither.
pub(crate) fn shell_run(file: OsString, arguments: Option<String>) {
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let file = HSTRING::from(file.as_os_str());
        let arguments = arguments.map(HSTRING::from);
        let arguments = arguments.as_ref().map(|a| PCWSTR(a.as_ptr())).unwrap_or(PCWSTR::null());
        ShellExecuteW(None, w!("open"), &file, arguments, PCWSTR::null(), SW_SHOWNORMAL);
        if com.is_ok() {
            CoUninitialize();
        }
    });
}

fn shell_open(target: &Path) {
    shell_run(target.as_os_str().to_owned(), None);
}

/// Opens an output folder. If there are no photos yet, it creates the folder
/// so that Explorer has something to show.
fn open_folder(folder: &Path) {
    let _ = std::fs::create_dir_all(folder);
    shell_open(folder);
}

/// Carries out what a button asked for. What concerns the prop is left as a
/// request for the main loop; opening folders and files is done here.
pub fn perform(status: &Status, action: Action) {
    let snapshot = status.snapshot();
    if !snapshot.enabled(action) {
        return;
    }
    match action {
        Action::OpenFolder => open_folder(&snapshot.pictures),
        Action::OpenRaws => open_folder(&snapshot.raws),
        // The dialog is shown by the desktop window, on its own thread.
        Action::ChooseRaws => status.request_choose_raws(),
        Action::OpenLast => {
            let Some(last) = &snapshot.last else { return };
            match last.picture.as_ref().filter(|p| p.is_file()) {
                Some(picture) => shell_open(picture),
                None => {
                    // Without a developed photo: the DNG is shown selected in its folder.
                    shell_run("explorer.exe".into(), Some(format!("/select,\"{}\"", last.dng.display())));
                }
            }
        }
        Action::ReadNow | Action::HapticTest | Action::ConnectPhone | Action::ForgetPhones | Action::ToggleFeed => status.request(action),
        Action::ToggleAutostart => {
            let Some(entry) = crate::autostart::current() else { return };
            let want = !entry.enabled();
            match entry.set(want) {
                Ok(()) if want => crate::app::log(&t!(
                    "Start with Windows enabled: the app will open in the tray when you sign in.",
                    "Inicio con Windows activado: la aplicación se abrirá en la bandeja al iniciar sesión.",
                    "Windows起動時の実行を有効にしました。サインインするとトレイで起動します。"
                )),
                Ok(()) => crate::app::log(&t!("Start with Windows disabled.", "Inicio con Windows desactivado.", "Windows起動時の実行を無効にしました。")),
                Err(e) => crate::app::log(&t!(
                    "Could not change start with Windows: {e}.",
                    "No se pudo cambiar el inicio con Windows: {e}.",
                    "Windows起動時の実行を変更できませんでした: {e}。"
                )),
            }
            // What is shown is what ended up in the registry, not what was intended.
            let now = entry.enabled();
            status.update(|s| s.autostart = Some(now));
        }
    }
}

/// Sample state to review the look of the interface without VRChat, in the
/// language in use.
pub fn sample_snapshot() -> Snapshot {
    use crate::status::{Activity, LastCapture};
    let image = crate::demo::image(360, 240, 2);
    let mut s = Snapshot {
        vrchat: Row::new(Light::Good, t!("Open · OSC via OSCQuery", "Abierto · OSC por OSCQuery", "起動中 · OSCQuery経由のOSC")),
        camera: Row::new(Light::Good, t!("Detected on the avatar · on", "Detectada en el avatar · encendida", "アバターで検出 · 電源オン")),
        steamvr: Row::new(Light::Good, t!("Connected: haptics and tab", "Conectado: vibración y pestaña", "接続済み: 振動とタブ")),
        haptics_ready: true,
        activity: Some(Activity {
            text: t!("Reading the photo · page 7 of 12", "Leyendo la foto · página 7 de 12", "写真を読み込み中 · 7/12 ページ"),
            progress: Some(7.0 / 12.0),
        }),
        last: Some(LastCapture {
            summary: "1/250 s  f/2.8  ISO 400  50 mm".into(),
            dng: "NitroCam_2026-12-06_19-21-41.572_2160x1440.dng".into(),
            picture: None,
            thumb: Some(std::sync::Arc::new(Thumb::from_raw(&image, 360))),
        }),
        saved: 12,
        failed: 1,
        autostart: Some(true),
        pictures: r"C:\Users\user\Pictures\Nitro Cam\pictures".into(),
        raws: r"C:\Users\user\Pictures\Nitro Cam\raws".into(),
        can_choose_raws: true,
        phone: Row::new(Light::Good, t!("Pixel 9 · is the camera", "Pixel 9 · es la cámara", "Pixel 9 · カメラとして動作中")),
        phone_on: true,
        feed: Row::new(Light::Good, ts!("In use by another program", "En uso por otro programa", "ほかのアプリで使用中")),
        feed_on: true,
        feed_there: true,
        ..Default::default()
    };
    for line in [
        t!(
            "[19:21:40] SteamVR: connected (haptics and dashboard tab).",
            "[19:21:40] SteamVR: conectado (vibración y pestaña en el tablero).",
            "[19:21:40] SteamVR: 接続しました（振動、ダッシュボードのタブ）。"
        ),
        t!(
            "[19:21:43] Capture 7: 1/250 s  f/2.8  ISO 400  50 mm  (2160 × 1440, 12 pages in 1.31 s)",
            "[19:21:43] Captura 7: 1/250 s  f/2.8  ISO 400  50 mm  (2160 × 1440, 12 páginas en 1.31 s)",
            "[19:21:43] 撮影 7: 1/250 s  f/2.8  ISO 400  50 mm  (2160 × 1440、12 ページ、1.31 秒)"
        ),
        "[19:21:43]   C:\\Users\\user\\Pictures\\Nitro Cam\\raws\\2026-12\\NitroCam_2026-12-06_19-21-41.572_2160x1440.dng".to_string(),
        t!(
            "[19:22:10] Reading the held photo, requested from the interface.",
            "[19:22:10] Lectura de la foto retenida, pedida desde la interfaz.",
            "[19:22:10] 保持中の写真を読み込みます（画面から要求）。"
        ),
    ] {
        s.log.push_back(line);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(canvas: &Canvas, x: f32, y: f32) -> [u8; 3] {
        let (px, py) = ((x * canvas.scale()) as i32, (y * canvas.scale()) as i32);
        let i = ((py * canvas.width() + px) * 4) as usize;
        let p = &canvas.bgra()[i..i + 3];
        [p[2], p[1], p[0]]
    }

    #[test]
    fn buttons_are_hit_where_they_are_drawn() {
        for (i, action) in BUTTONS.iter().enumerate() {
            let b = button_rect(i);
            assert_eq!(hit(b.x + b.w / 2.0, b.y + b.h / 2.0), Some(*action));
        }
        assert_eq!(hit(4.0, 4.0), None);
        // The checkbox in the header does not overlap the title or the version.
        assert_eq!(hit(AUTOSTART.x + 16.0, AUTOSTART.y + 15.0), Some(Action::ToggleAutostart));
        assert_eq!(hit(AUTOSTART.x + AUTOSTART.w - 1.0, AUTOSTART.y + 1.0), Some(Action::ToggleAutostart));
        assert_eq!(hit(AUTOSTART.x - 2.0, AUTOSTART.y + 15.0), None);
        assert_eq!(hit(AUTOSTART.x + AUTOSTART.w + 2.0, AUTOSTART.y + 15.0), None);
        assert!(AUTOSTART.x + AUTOSTART.w <= WIDTH as f32 - 104.0);
        assert_eq!(hit(button_rect(0).x + button_rect(0).w + 4.0, 360.0), None);
        // The buttons fit in the surface.
        let last = button_rect(BUTTONS.len() - 1);
        assert!(last.x + last.w <= WIDTH as f32 - 15.9);
        // The ones of the RAW folder and of the phone are inside their row, after
        // its text, and do not overlap.
        for (row, buttons, text_end) in
            [(RAW_ROW, &RAW_BUTTONS[..], 158.0 + 340.0), (PHONE_ROW, &PHONE_BUTTONS, 176.0 + 278.0), (FEED_ROW, &FEED_BUTTONS, 176.0 + 412.0)]
        {
            for &(at, action) in buttons {
                assert_eq!(hit(at.x + at.w / 2.0, at.y + at.h / 2.0), Some(action));
                assert!(at.x >= text_end && at.x + at.w <= row.x + row.w - 8.0);
                assert!(at.y >= row.y && at.y + at.h <= row.y + row.h);
            }
            assert!(buttons.windows(2).all(|pair| pair[0].0.x + pair[0].0.w < pair[1].0.x));
            assert_eq!(hit(row.x + 200.0, row.y + 20.0), None);
        }
        // The bands do not overlap and the log fits in the surface.
        assert!(button_rect(0).y + button_rect(0).h < RAW_ROW.y && RAW_ROW.y + RAW_ROW.h < PHONE_ROW.y);
        assert!(PHONE_ROW.y + PHONE_ROW.h < FEED_ROW.y && FEED_ROW.y + FEED_ROW.h < LOG.y);
        assert!(LOG_ROWS as f32 * 20.0 + 12.0 <= LOG.h);
        assert!(LOG.y + LOG.h <= HEIGHT as f32 - 12.0);
    }

    #[test]
    fn raw_folder_row_follows_the_state() {
        let mut canvas = Canvas::new(1.0).unwrap();
        let panel = [PANEL.0, PANEL.1, PANEL.2];
        let button = [BUTTON.0, BUTTON.1, BUTTON.2];
        let middle = |at: R| (at.x + 6.0, at.y + at.h / 2.0);
        let (open, choose) = (middle(RAW_BUTTONS[0].0), middle(RAW_BUTTONS[1].0));
        let ink = |canvas: &Canvas| (150..498).any(|x| (400..432).any(|y| pixel(canvas, x as f32, y as f32) != panel));
        // Without a folder there is no path; "Open" is always there and "Change…" only if choosing is possible.
        let mut snapshot = Snapshot::default();
        canvas.draw(&snapshot, None, None);
        assert!(!ink(&canvas));
        assert_eq!(pixel(&canvas, open.0, open.1), button);
        assert_eq!(pixel(&canvas, choose.0, choose.1), panel);
        snapshot.raws = r"D:\VR photos\raw files".into();
        snapshot.can_choose_raws = true;
        canvas.draw(&snapshot, None, None);
        assert!(ink(&canvas));
        assert_eq!(pixel(&canvas, choose.0, choose.1), button);
        // "Forget" only when there is something to forget; the light, the one of the phone.
        let (connect, forget) = (middle(PHONE_BUTTONS[0].0), middle(PHONE_BUTTONS[1].0));
        assert_eq!((pixel(&canvas, connect.0, connect.1), pixel(&canvas, forget.0, forget.1)), (button, panel));
        snapshot.phone_on = true;
        snapshot.phone = Row::new(Light::Good, "Pixel 9");
        canvas.draw(&snapshot, None, None);
        assert_eq!(pixel(&canvas, forget.0, forget.1), button);
        assert_eq!(pixel(&canvas, 163.0, PHONE_ROW.y + 20.0), [GOOD.0, GOOD.1, GOOD.2]);
        // The virtual camera: its button, only if Windows has it.
        let toggle = middle(FEED_BUTTONS[0].0);
        assert_eq!(pixel(&canvas, toggle.0, toggle.1), panel);
        snapshot.feed_there = true;
        snapshot.feed = Row::new(Light::Warn, "On");
        canvas.draw(&snapshot, None, None);
        assert_eq!(pixel(&canvas, toggle.0, toggle.1), button);
        assert_eq!(pixel(&canvas, 163.0, FEED_ROW.y + 20.0), [WARN.0, WARN.1, WARN.2]);
        // The button under the pointer changes color.
        canvas.draw(&snapshot, Some(Action::ChooseRaws), None);
        assert_eq!(pixel(&canvas, choose.0, choose.1), [BUTTON_HOVER.0, BUTTON_HOVER.1, BUTTON_HOVER.2]);
        assert_eq!(pixel(&canvas, open.0, open.1), button);
        // A very long path is shortened: it does not run into the buttons.
        snapshot.raws = format!(r"D:\{}\raw files", "a very long folder\\".repeat(12)).into();
        canvas.draw(&snapshot, None, None);
        assert!(ink(&canvas));
        assert!((499..509).all(|x| (400..432).all(|y| pixel(&canvas, x as f32, y as f32) == panel)));
    }

    #[test]
    fn interface_is_drawn_at_both_scales() {
        for scale in [1.0f32, 1.5] {
            let mut canvas = Canvas::new(scale).unwrap();
            assert_eq!(canvas.width(), (WIDTH as f32 * scale) as i32);
            let sample = sample_snapshot();
            canvas.draw(&sample, None, None);
            assert_eq!(pixel(&canvas, 4.0, 4.0), [BACKGROUND.0, BACKGROUND.1, BACKGROUND.2]);
            assert_eq!(pixel(&canvas, 20.0, 200.0), [PANEL.0, PANEL.1, PANEL.2]);
            // The light of the first row is green.
            assert_eq!(pixel(&canvas, 38.0, 85.0), [GOOD.0, GOOD.1, GOOD.2]);
            // The title left bright pixels: the text was drawn.
            let bright = (34..230).any(|x| (16..42).any(|y| pixel(&canvas, x as f32, y as f32)[0] > 0xC0));
            assert!(bright, "the title was not drawn at scale {scale}");
            // The thumbnail fills its frame.
            assert_ne!(pixel(&canvas, 516.0, 185.0), [WELL.0, WELL.1, WELL.2]);
            // The button under the pointer changes color.
            let b = button_rect(0);
            let before = pixel(&canvas, b.x + 6.0, b.y + b.h / 2.0);
            canvas.draw(&sample, Some(Action::OpenFolder), None);
            assert_ne!(pixel(&canvas, b.x + 6.0, b.y + b.h / 2.0), before);
            assert_eq!(canvas.rgba().len(), canvas.bgra().len());
        }
    }

    #[test]
    fn autostart_box_and_sensor_line_follow_the_state() {
        let mut canvas = Canvas::new(1.0).unwrap();
        let center = (AUTOSTART.x + 16.0, AUTOSTART.y + 15.0);
        let background = [BACKGROUND.0, BACKGROUND.1, BACKGROUND.2];
        let mut snapshot = Snapshot::default();
        // Without the option available nothing is drawn in that place.
        canvas.draw(&snapshot, None, None);
        assert_eq!(pixel(&canvas, center.0, center.1), background);
        assert_eq!(pixel(&canvas, AUTOSTART.x + 9.0, center.1), background);
        // Off: the border and an empty center. On: the center filled.
        snapshot.autostart = Some(false);
        canvas.draw(&snapshot, None, None);
        assert_eq!(pixel(&canvas, center.0, center.1), background);
        assert_ne!(pixel(&canvas, AUTOSTART.x + 8.5, center.1), background);
        snapshot.autostart = Some(true);
        canvas.draw(&snapshot, None, None);
        assert_eq!(pixel(&canvas, center.0, center.1), [ACCENT.0, ACCENT.1, ACCENT.2]);
        // The sensor line leaves text below the counters.
        let ink = |canvas: &Canvas| (32..300).any(|x| (300..316).any(|y| pixel(canvas, x as f32, y as f32) != [PANEL.0, PANEL.1, PANEL.2]));
        assert!(!ink(&canvas));
        snapshot.sensor = Some("Sensor: 2700 × 1800, from the headset".into());
        canvas.draw(&snapshot, None, None);
        assert!(ink(&canvas));
    }

    #[test]
    fn japanese_text_is_drawn_with_real_glyphs() {
        // If the typeface lacked them, every character would be the same empty
        // box and two different texts of equal length would look alike.
        let draw = |text: &str| {
            let mut canvas = Canvas::new(1.0).unwrap();
            for font in std::mem::replace(&mut canvas.fonts, make_fonts(1.0, Lang::Ja)) {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
            canvas.clear(BACKGROUND);
            canvas.text(r(10.0, 10.0, 300.0, 40.0), text, Font::Title, TEXT, Align::Left);
            canvas.bgra().to_vec()
        };
        let blank = draw(" ");
        let (first, second) = (draw("写真を保存中"), draw("設定を開く前"));
        assert_ne!(first, blank);
        assert_ne!(first, second);
    }

    #[test]
    fn icon_is_opaque_in_the_middle_and_clear_in_the_corners() {
        let icon = icon_bgra(32);
        assert_eq!(icon[3], 0);
        assert_eq!(icon[(16 * 32 + 16) * 4 + 3], 255);
        assert_eq!(icon_rgba(32)[(16 * 32 + 16) * 4 + 3], 255);
    }

    #[test]
    fn ico_file_lists_every_size() {
        let ico = icon_ico().unwrap();
        let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]) as usize;
        let u32_at = |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]) as usize;
        assert_eq!((u16_at(0), u16_at(2), u16_at(4)), (0, 1, ICO_SIZES.len()));
        let mut expected = 6 + 16 * ICO_SIZES.len();
        for (index, size) in ICO_SIZES.into_iter().enumerate() {
            let entry = 6 + 16 * index;
            assert_eq!(ico[entry] as usize, size % 256);
            assert_eq!((u16_at(entry + 4), u16_at(entry + 6)), (1, 32));
            let (length, offset) = (u32_at(entry + 8), u32_at(entry + 12));
            // The images follow one another, without gaps.
            assert_eq!(offset, expected);
            expected += length;
            if size >= 256 {
                assert_eq!(&ico[offset..offset + 8], b"\x89PNG\r\n\x1a\n");
            } else {
                assert_eq!(length, 40 + size * size * 4 + size.div_ceil(32) * 4 * size);
                assert_eq!((u32_at(offset), u32_at(offset + 4), u32_at(offset + 8)), (40, size, 2 * size));
                // Rows go from the bottom up: the first one stored is the last one of the icon.
                let bgra = icon_bgra(size);
                assert_eq!(&ico[offset + 40..offset + 40 + size * 4], &bgra[(size - 1) * size * 4..]);
            }
        }
        assert_eq!(expected, ico.len());
    }
}
