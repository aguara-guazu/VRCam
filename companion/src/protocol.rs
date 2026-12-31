//! Format of the readout pages the prop draws and the app captures.
//!
//! This file and `Assets/VRCam/Shaders/VRCamProtocol.cginc` describe the same
//! thing. A change in one requires the same change in the other and bumping
//! `VERSION`. The exception is a new value at the end of the list of floats
//! whose zero means "as before": whoever does not know it reads the same as
//! always, so the number stays. That is how `field::TURN` was added.
//!
//! A page is an 8-bit RGB image the size of the output surface (the VRChat
//! window or a photo from its camera). A margin of `MARGIN` pixels is left on
//! the four edges, because Windows 11 rounds the corners of windows and alters
//! those pixels. Inside the margin:
//!
//! ```text
//! rows 0..4   header: 64 pixels = 192 bytes, the same row repeated 4 times
//! rows 4..8   calibration ramp: proves that the bytes arrive unaltered
//! rows 8..    data: one tile of the sensor, one sensor pixel per pixel
//! ```
//!
//! The sensor is split into tiles that fit the surface. Each tile travels in
//! three pages: high bytes of the color, low bytes of the color and depth.

use crate::{t, ts};
use std::fmt;

pub const MAGIC: [u8; 4] = *b"VRCM";
pub const VERSION: u8 = 1;

/// Border without data around the page, in pixels.
pub const MARGIN: usize = 16;
pub const HEADER_ROWS: usize = 4;
pub const RAMP_ROWS: usize = 4;
pub const TOP_ROWS: usize = HEADER_ROWS + RAMP_ROWS;
pub const HEADER_PIXELS: usize = 64;
pub const HEADER_BYTES: usize = HEADER_PIXELS * 3;
pub const FLOAT_BASE: usize = 32;
pub const FLOAT_COUNT: usize = 38;
pub const CHECKSUM_OFFSET: usize = 190;
/// The ramp needs 256 columns to go through every value of a byte.
pub const MIN_PAGE_WIDTH: usize = 256;
pub const PAGES_PER_TILE: usize = 3;
/// `VRCam/Page` travels as the decimal number `page / 100`.
pub const MAX_PAGES: usize = 99;

/// Indices of the float values of the header.
pub mod field {
    pub const EXPOSURE_TIME: usize = 0;
    pub const F_NUMBER: usize = 1;
    pub const ISO: usize = 2;
    pub const EV_COMP: usize = 3;
    pub const FOCAL_LENGTH_MM: usize = 4;
    pub const FOCUS_DISTANCE_M: usize = 5;
    pub const SCENE_EV: usize = 6;
    pub const GAIN: usize = 7;
    pub const NOISE_S: usize = 8;
    pub const NOISE_O: usize = 9;
    pub const DEPTH_NEAR_M: usize = 10;
    /// 0 means infinity.
    pub const DEPTH_FAR_M: usize = 11;
    pub const POS_X: usize = 12;
    pub const POS_Y: usize = 13;
    pub const POS_Z: usize = 14;
    pub const FWD_X: usize = 15;
    pub const FWD_Y: usize = 16;
    pub const FWD_Z: usize = 17;
    pub const UP_X: usize = 18;
    pub const UP_Y: usize = 19;
    pub const UP_Z: usize = 20;
    pub const METERED_EV: usize = 21;
    pub const TIME_S: usize = 22;
    pub const SENSOR_WIDTH_MM: usize = 23;
    pub const EXPOSURE_ACTUAL_S: usize = 24;
    pub const FRAMES: usize = 25;
    /// The prop's clock when the page was drawn; with `TIME_S` it gives the age of the capture.
    pub const NOW_S: usize = 26;
    /// How the phone was held: quarter turns, clockwise, that leave the shot
    /// upright (0 to 3). A prop from before this value existed sends 0.
    pub const TURN: usize = 27;
}

pub mod flag {
    pub const AF_LOCKED: u8 = 1 << 0;
    pub const LEFT_HANDED: u8 = 1 << 1;
    pub const AUTO_ISO: u8 = 1 << 2;
}

pub mod phase {
    pub const IDLE: u8 = 0;
    pub const EXPOSING: u8 = 1;
    pub const LATCHED: u8 = 2;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PageKind {
    Idle = 0,
    ColorHi = 1,
    ColorLo = 2,
    Depth = 3,
}

impl PageKind {
    pub fn from_u8(v: u8) -> Option<PageKind> {
        match v {
            0 => Some(PageKind::Idle),
            1 => Some(PageKind::ColorHi),
            2 => Some(PageKind::ColorLo),
            3 => Some(PageKind::Depth),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    TooSmall,
    NoMagic,
    BadVersion(u8),
    BadChecksum,
    BadField(&'static str),
    /// The header is valid but the bytes do not arrive exact.
    Inexact { ramp_errors: usize },
    Mismatch(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            DecodeError::TooSmall => t!("the image is smaller than a page", "la imagen es más pequeña que una página", "画像が1ページ分より小さいです"),
            DecodeError::NoMagic => t!("there is no Nitro Cam page in the image", "no hay una página de Nitro Cam en la imagen", "画像にNitro Camのページがありません"),
            DecodeError::BadVersion(v) => {
                t!("protocol version {v} is not supported", "versión de protocolo {v} no soportada", "プロトコルのバージョン {v} には対応していません")
            }
            DecodeError::BadChecksum => t!("the header does not pass the check", "la cabecera no pasa la verificación", "ヘッダーの検証に失敗しました"),
            DecodeError::BadField(n) => t!("invalid header field: {n}", "campo de cabecera inválido: {n}", "ヘッダーの項目が正しくありません: {n}"),
            DecodeError::Inexact { ramp_errors } => t!(
                "the data does not arrive exact ({ramp_errors} values of the ramp altered)",
                "los datos no llegan exactos ({ramp_errors} valores de la rampa alterados)",
                "データが正確に届いていません（ランプの値が {ramp_errors} 個変化しています）"
            ),
            DecodeError::Mismatch(n) => {
                t!("the page does not belong to the capture: {n}", "la página no corresponde a la captura: {n}", "ページがこの撮影のものではありません: {n}")
            }
        };
        f.write_str(&text)
    }
}

impl std::error::Error for DecodeError {}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub kind: PageKind,
    /// 1..=page_count; 0 at rest.
    pub page: u8,
    pub page_count: u8,
    pub tiles_x: u8,
    pub tiles_y: u8,
    pub tile_index: u8,
    pub phase: u8,
    pub sensor_w: u16,
    pub sensor_h: u16,
    pub tile_x: u16,
    pub tile_y: u16,
    pub tile_w: u16,
    pub tile_h: u16,
    pub capture_id: u32,
    /// 0 P, 1 A, 2 S, 3 M.
    pub exposure_mode: u8,
    /// 0 AF-S, 1 AF-C, 2 MF.
    pub af_mode: u8,
    /// 0 spot, 1 wide.
    pub af_area: u8,
    pub flags: u8,
    pub floats: [f32; FLOAT_COUNT],
}

impl Default for Header {
    fn default() -> Self {
        Header {
            kind: PageKind::Idle,
            page: 0,
            page_count: 0,
            tiles_x: 0,
            tiles_y: 0,
            tile_index: 0,
            phase: phase::IDLE,
            sensor_w: 0,
            sensor_h: 0,
            tile_x: 0,
            tile_y: 0,
            tile_w: 0,
            tile_h: 0,
            capture_id: 0,
            exposure_mode: 3,
            af_mode: 0,
            af_area: 0,
            flags: 0,
            floats: [0.0; FLOAT_COUNT],
        }
    }
}

fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn get_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

pub fn checksum(bytes: &[u8]) -> u16 {
    let mut s: u32 = 0;
    for &v in &bytes[..CHECKSUM_OFFSET] {
        s = (s + v as u32) & 0xFFFF;
    }
    s as u16
}

impl Header {
    pub fn f(&self, index: usize) -> f32 {
        self.floats[index]
    }

    /// Quarter turns, clockwise, that leave the shot upright (`field::TURN`).
    pub fn turn(&self) -> u8 {
        let v = self.f(field::TURN);
        if v.is_finite() && (0.5..3.5).contains(&v) { v.round() as u8 } else { 0 }
    }

    pub fn to_bytes(&self) -> [u8; HEADER_BYTES] {
        let mut b = [0u8; HEADER_BYTES];
        b[0..4].copy_from_slice(&MAGIC);
        b[4] = VERSION;
        b[5] = self.kind as u8;
        b[6] = self.page;
        b[7] = self.page_count;
        b[8] = self.tiles_x;
        b[9] = self.tiles_y;
        b[10] = self.tile_index;
        b[11] = self.phase;
        put_u16(&mut b, 12, self.sensor_w);
        put_u16(&mut b, 14, self.sensor_h);
        put_u16(&mut b, 16, self.tile_x);
        put_u16(&mut b, 18, self.tile_y);
        put_u16(&mut b, 20, self.tile_w);
        put_u16(&mut b, 22, self.tile_h);
        b[24..28].copy_from_slice(&self.capture_id.to_le_bytes());
        b[28] = self.exposure_mode;
        b[29] = self.af_mode;
        b[30] = self.af_area;
        b[31] = self.flags;
        for (i, v) in self.floats.iter().enumerate() {
            let at = FLOAT_BASE + i * 4;
            b[at..at + 4].copy_from_slice(&v.to_bits().to_le_bytes());
        }
        let c = checksum(&b);
        put_u16(&mut b, CHECKSUM_OFFSET, c);
        b
    }

    pub fn from_bytes(b: &[u8]) -> Result<Header, DecodeError> {
        if b.len() < HEADER_BYTES {
            return Err(DecodeError::TooSmall);
        }
        if b[0..4] != MAGIC {
            return Err(DecodeError::NoMagic);
        }
        if b[4] != VERSION {
            return Err(DecodeError::BadVersion(b[4]));
        }
        if checksum(b) != get_u16(b, CHECKSUM_OFFSET) {
            return Err(DecodeError::BadChecksum);
        }
        let kind = PageKind::from_u8(b[5]).ok_or(DecodeError::BadField(ts!("page kind", "tipo de página", "ページの種類")))?;
        let mut floats = [0f32; FLOAT_COUNT];
        for (i, v) in floats.iter_mut().enumerate() {
            let at = FLOAT_BASE + i * 4;
            *v = f32::from_bits(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
        }
        Ok(Header {
            kind,
            page: b[6],
            page_count: b[7],
            tiles_x: b[8],
            tiles_y: b[9],
            tile_index: b[10],
            phase: b[11],
            sensor_w: get_u16(b, 12),
            sensor_h: get_u16(b, 14),
            tile_x: get_u16(b, 16),
            tile_y: get_u16(b, 18),
            tile_w: get_u16(b, 20),
            tile_h: get_u16(b, 22),
            capture_id: u32::from_le_bytes([b[24], b[25], b[26], b[27]]),
            exposure_mode: b[28],
            af_mode: b[29],
            af_area: b[30],
            flags: b[31],
            floats,
        })
    }
}

/// Value of the calibration ramp at column `x`.
pub fn ramp(x: usize) -> [u8; 3] {
    let v = (x & 255) as u8;
    [v, 255 - v, ((x * 7 + 13) & 255) as u8]
}

/// Split of the sensor into tiles for a given surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sensor_w: usize,
    pub sensor_h: usize,
    pub cap_w: usize,
    pub cap_h: usize,
    pub tiles_x: usize,
    pub tiles_y: usize,
}

impl Layout {
    pub fn new(sensor_w: usize, sensor_h: usize, page_w: usize, page_h: usize) -> Option<Layout> {
        if page_w < MIN_PAGE_WIDTH + 2 * MARGIN || page_h <= TOP_ROWS + 2 * MARGIN || sensor_w == 0 || sensor_h == 0 {
            return None;
        }
        let cap_w = page_w - 2 * MARGIN;
        let cap_h = page_h - 2 * MARGIN - TOP_ROWS;
        let l = Layout {
            sensor_w,
            sensor_h,
            cap_w,
            cap_h,
            tiles_x: sensor_w.div_ceil(cap_w),
            tiles_y: sensor_h.div_ceil(cap_h),
        };
        if l.page_count() > MAX_PAGES { None } else { Some(l) }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles_x * self.tiles_y
    }

    pub fn page_count(&self) -> usize {
        self.tile_count() * PAGES_PER_TILE
    }

    /// Rectangle `(x, y, width, height)` of the tile in sensor pixels.
    pub fn tile_rect(&self, tile: usize) -> (usize, usize, usize, usize) {
        let tx = tile % self.tiles_x;
        let ty = tile / self.tiles_x;
        let x = tx * self.cap_w;
        let y = ty * self.cap_h;
        (x, y, self.cap_w.min(self.sensor_w - x), self.cap_h.min(self.sensor_h - y))
    }
}

/// Tile and kind of page `page` (1..=page_count).
pub fn page_target(page: usize) -> (usize, PageKind) {
    let i = page - 1;
    let kind = match i % PAGES_PER_TILE {
        0 => PageKind::ColorHi,
        1 => PageKind::ColorLo,
        _ => PageKind::Depth,
    };
    (i / PAGES_PER_TILE, kind)
}

/// Complete raw image: 16-bit linear color and 16-bit depth.
#[derive(Clone, Debug, PartialEq)]
pub struct RawImage {
    pub width: usize,
    pub height: usize,
    /// Interleaved RGB, top row first.
    pub rgb: Vec<u16>,
    /// 0 = near distance, 65535 = far distance (inverse encoding).
    pub depth: Vec<u16>,
    /// Third byte of the depth page: 255 where there is no geometry.
    pub sky: Vec<u8>,
}

impl RawImage {
    pub fn new(width: usize, height: usize) -> RawImage {
        RawImage {
            width,
            height,
            rgb: vec![0; width * height * 3],
            depth: vec![0; width * height],
            sky: vec![0; width * height],
        }
    }

    /// The image turned `quarters` quarter turns clockwise, with its depth:
    /// a shot taken with the phone standing up comes out upright.
    pub fn turned(self, quarters: u8) -> RawImage {
        let q = quarters % 4;
        if q == 0 {
            return self;
        }
        let (w, h) = (self.width, self.height);
        let (out_w, out_h) = if q == 2 { (w, h) } else { (h, w) };
        let mut out = RawImage::new(out_w, out_h);
        for y in 0..out_h {
            for x in 0..out_w {
                // Where this pixel was before the turn.
                let (sx, sy) = match q {
                    1 => (y, h - 1 - x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (w - 1 - y, x),
                };
                let (s, d) = (sy * w + sx, y * out_w + x);
                out.rgb[d * 3..d * 3 + 3].copy_from_slice(&self.rgb[s * 3..s * 3 + 3]);
                out.depth[d] = self.depth[s];
                out.sky[d] = self.sky[s];
            }
        }
        out
    }
}

/// 8-bit image as it arrives from the capture or from a PNG.
pub struct Frame<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    /// Bytes per row.
    pub stride: usize,
    /// Bytes per pixel (3 or 4).
    pub bpp: usize,
    /// `true` if the order is blue, green, red.
    pub bgr: bool,
}

/// Crop of a `Frame`, optionally flipped vertically.
pub struct View<'a> {
    pub frame: &'a Frame<'a>,
    pub x0: usize,
    pub y0: usize,
    pub width: usize,
    pub height: usize,
    pub flip_y: bool,
}

impl<'a> View<'a> {
    #[cfg(test)]
    pub fn full(frame: &'a Frame<'a>) -> View<'a> {
        View { frame, x0: 0, y0: 0, width: frame.width, height: frame.height, flip_y: false }
    }

    #[inline]
    pub fn px(&self, x: usize, y: usize) -> [u8; 3] {
        let yy = if self.flip_y { self.height - 1 - y } else { y };
        let at = (self.y0 + yy) * self.frame.stride + (self.x0 + x) * self.frame.bpp;
        let d = self.frame.data;
        if self.frame.bgr { [d[at + 2], d[at + 1], d[at]] } else { [d[at], d[at + 1], d[at + 2]] }
    }
}

/// A page read from an image.
#[derive(Clone, Debug)]
pub struct Page {
    pub header: Header,
    /// Number of ramp values that do not match. 0 = exact data.
    pub ramp_errors: usize,
    /// RGB bytes of the tile, top row first. Empty at rest.
    pub payload: Vec<u8>,
    pub flipped: bool,
}

fn read_header_row(view: &View, row: usize) -> [u8; HEADER_BYTES] {
    let mut b = [0u8; HEADER_BYTES];
    for x in 0..HEADER_PIXELS {
        let p = view.px(x, row);
        b[x * 3..x * 3 + 3].copy_from_slice(&p);
    }
    b
}

fn read_header(view: &View) -> Result<Header, DecodeError> {
    let mut last = DecodeError::NoMagic;
    for row in 0..HEADER_ROWS {
        match Header::from_bytes(&read_header_row(view, row)) {
            Ok(h) => return Ok(h),
            Err(e) => {
                // An error with the magic present says more than "no magic".
                if last == DecodeError::NoMagic {
                    last = e;
                }
            }
        }
    }
    Err(last)
}

fn count_ramp_errors(view: &View) -> usize {
    let mut errors = 0;
    for row in HEADER_ROWS..TOP_ROWS {
        for x in 0..view.width {
            let got = view.px(x, row);
            let want = ramp(x);
            errors += (0..3).filter(|&c| got[c] != want[c]).count();
        }
    }
    errors
}

fn decode_oriented(view: &View) -> Result<Page, DecodeError> {
    if view.width < MIN_PAGE_WIDTH || view.height <= TOP_ROWS {
        return Err(DecodeError::TooSmall);
    }
    let header = read_header(view)?;
    let ramp_errors = count_ramp_errors(view);
    let mut payload = Vec::new();
    if header.kind != PageKind::Idle {
        let (tw, th) = (header.tile_w as usize, header.tile_h as usize);
        if tw == 0 || th == 0 || tw > view.width || th > view.height - TOP_ROWS {
            return Err(DecodeError::BadField(ts!("tile size", "tamaño de tesela", "タイルのサイズ")));
        }
        if header.tile_x as usize + tw > header.sensor_w as usize
            || header.tile_y as usize + th > header.sensor_h as usize
        {
            return Err(DecodeError::BadField(ts!("tile position", "posición de tesela", "タイルの位置")));
        }
        payload.reserve_exact(tw * th * 3);
        for y in 0..th {
            for x in 0..tw {
                payload.extend_from_slice(&view.px(x, TOP_ROWS + y));
            }
        }
    }
    Ok(Page { header, ramp_errors, payload, flipped: view.flip_y })
}

/// Reads a page from a crop. Tries the normal orientation and the flipped
/// one, because depending on the output path the image can arrive inverted.
pub fn decode_page(view: &View) -> Result<Page, DecodeError> {
    if view.width < MIN_PAGE_WIDTH + 2 * MARGIN || view.height <= TOP_ROWS + 2 * MARGIN {
        return Err(DecodeError::TooSmall);
    }
    // The content lives inside the margin, in either orientation.
    let inner = |flip_y: bool| View {
        frame: view.frame,
        x0: view.x0 + MARGIN,
        y0: view.y0 + MARGIN,
        width: view.width - 2 * MARGIN,
        height: view.height - 2 * MARGIN,
        flip_y,
    };
    let normal = decode_oriented(&inner(view.flip_y));
    if normal.is_ok() {
        return normal;
    }
    match decode_oriented(&inner(!view.flip_y)) {
        Ok(p) => Ok(p),
        Err(_) => normal,
    }
}

/// Finds the page inside an image that may have borders around it (for
/// example the window's title bar). `hint` is the expected crop.
pub fn find_page(frame: &Frame, hint: Option<(usize, usize, usize, usize)>) -> Result<Page, DecodeError> {
    let mut first_err = DecodeError::NoMagic;
    let mut try_rect = |x0: usize, y0: usize, w: usize, h: usize| -> Option<Page> {
        if w == 0 || h == 0 || x0 + w > frame.width || y0 + h > frame.height {
            return None;
        }
        let view = View { frame, x0, y0, width: w, height: h, flip_y: false };
        match decode_page(&view) {
            Ok(p) => Some(p),
            Err(e) => {
                if first_err == DecodeError::NoMagic {
                    first_err = e;
                }
                None
            }
        }
    };
    if let Some((x, y, w, h)) = hint {
        if let Some(p) = try_rect(x, y, w, h) {
            return Ok(p);
        }
    }
    if let Some(p) = try_rect(0, 0, frame.width, frame.height) {
        return Ok(p);
    }
    // Symmetric borders at the sides and bottom, title bar on top.
    for border in 0..=16usize {
        for top in 0..=80usize {
            if frame.width <= 2 * (border + MARGIN) || frame.height <= top + border + 2 * MARGIN {
                continue;
            }
            // Quick filter: the magic at the corner of the content, top or bottom.
            let probe = View {
                frame,
                x0: border + MARGIN,
                y0: top + MARGIN,
                width: frame.width - 2 * (border + MARGIN),
                height: frame.height - top - border - 2 * MARGIN,
                flip_y: false,
            };
            let a = probe.px(0, 0);
            let b = probe.px(0, probe.height - 1);
            let m = [MAGIC[0], MAGIC[1], MAGIC[2]];
            if a != m && b != m {
                continue;
            }
            if let Some(p) = try_rect(border, top, frame.width - 2 * border, frame.height - top - border) {
                return Ok(p);
            }
        }
    }
    Err(first_err)
}

/// Draws page `page` of an image. It is the reference for what the shader
/// does; it is used in the tests and in the capture self-test.
pub fn encode_page(img: &RawImage, template: &Header, page: usize, page_w: usize, page_h: usize) -> Option<Vec<u8>> {
    let layout = Layout::new(img.width, img.height, page_w, page_h)?;
    let mut out = vec![0u8; page_w * page_h * 3];
    let mut header = template.clone();
    header.sensor_w = img.width as u16;
    header.sensor_h = img.height as u16;
    header.tiles_x = layout.tiles_x as u8;
    header.tiles_y = layout.tiles_y as u8;
    header.page_count = layout.page_count() as u8;
    header.page = page as u8;
    let mut tile = (0usize, 0usize, 0usize, 0usize);
    if page == 0 || page > layout.page_count() {
        header.kind = PageKind::Idle;
        header.page = 0;
        header.tile_index = 0;
        header.tile_x = 0;
        header.tile_y = 0;
        header.tile_w = 0;
        header.tile_h = 0;
    } else {
        let (t, kind) = page_target(page);
        tile = layout.tile_rect(t);
        header.kind = kind;
        header.tile_index = t as u8;
        header.tile_x = tile.0 as u16;
        header.tile_y = tile.1 as u16;
        header.tile_w = tile.2 as u16;
        header.tile_h = tile.3 as u16;
    }
    // Position in `out` of pixel (x, row) counted from inside the margin.
    let at_inner = |x: usize, row: usize| ((MARGIN + row) * page_w + MARGIN + x) * 3;
    let hb = header.to_bytes();
    for row in 0..HEADER_ROWS {
        let at = at_inner(0, row);
        out[at..at + HEADER_BYTES].copy_from_slice(&hb);
    }
    for row in HEADER_ROWS..TOP_ROWS {
        for x in 0..layout.cap_w {
            let at = at_inner(x, row);
            out[at..at + 3].copy_from_slice(&ramp(x));
        }
    }
    if header.kind != PageKind::Idle {
        let (tx, ty, tw, th) = tile;
        for y in 0..th {
            for x in 0..tw {
                let s = (ty + y) * img.width + tx + x;
                let px = match header.kind {
                    PageKind::ColorHi => [
                        (img.rgb[s * 3] >> 8) as u8,
                        (img.rgb[s * 3 + 1] >> 8) as u8,
                        (img.rgb[s * 3 + 2] >> 8) as u8,
                    ],
                    PageKind::ColorLo => [img.rgb[s * 3] as u8, img.rgb[s * 3 + 1] as u8, img.rgb[s * 3 + 2] as u8],
                    _ => [(img.depth[s] >> 8) as u8, img.depth[s] as u8, img.sky[s]],
                };
                let at = at_inner(x, TOP_ROWS + y);
                out[at..at + 3].copy_from_slice(&px);
            }
        }
    }
    Some(out)
}

/// Gathers the pages of a capture until the image is complete.
pub struct Assembler {
    pub header: Header,
    image: RawImage,
    hi: Vec<u8>,
    lo: Vec<u8>,
    received: Vec<bool>,
}

impl Assembler {
    /// Starts a capture from its first valid page.
    pub fn new(first: &Header) -> Result<Assembler, DecodeError> {
        let (w, h) = (first.sensor_w as usize, first.sensor_h as usize);
        if w == 0 || h == 0 {
            return Err(DecodeError::BadField(ts!("sensor size", "tamaño del sensor", "センサーのサイズ")));
        }
        let pages = first.page_count as usize;
        let tiles = first.tiles_x as usize * first.tiles_y as usize;
        if pages == 0 || pages != tiles * PAGES_PER_TILE || pages > MAX_PAGES {
            return Err(DecodeError::BadField(ts!("page count", "cantidad de páginas", "ページ数")));
        }
        Ok(Assembler {
            header: first.clone(),
            image: RawImage::new(w, h),
            hi: vec![0; w * h * 3],
            lo: vec![0; w * h * 3],
            received: vec![false; pages],
        })
    }

    pub fn page_count(&self) -> usize {
        self.received.len()
    }

    /// First missing page, or `None` if the capture is complete.
    pub fn next_missing(&self) -> Option<usize> {
        self.received.iter().position(|r| !r).map(|i| i + 1)
    }

    pub fn is_complete(&self) -> bool {
        self.next_missing().is_none()
    }

    pub fn add(&mut self, page: &Page) -> Result<(), DecodeError> {
        let h = &page.header;
        if page.ramp_errors != 0 {
            return Err(DecodeError::Inexact { ramp_errors: page.ramp_errors });
        }
        if h.capture_id != self.header.capture_id {
            return Err(DecodeError::Mismatch(ts!("capture identifier", "identificador de captura", "撮影ID")));
        }
        if h.sensor_w != self.header.sensor_w || h.sensor_h != self.header.sensor_h {
            return Err(DecodeError::Mismatch(ts!("sensor size", "tamaño del sensor", "センサーのサイズ")));
        }
        if h.page_count != self.header.page_count {
            return Err(DecodeError::Mismatch(ts!("page count", "cantidad de páginas", "ページ数")));
        }
        if h.kind == PageKind::Idle || h.page == 0 || h.page as usize > self.received.len() {
            return Err(DecodeError::Mismatch(ts!("page number", "número de página", "ページ番号")));
        }
        let (tile, kind) = page_target(h.page as usize);
        if kind != h.kind || tile != h.tile_index as usize {
            return Err(DecodeError::Mismatch(ts!("page kind", "tipo de página", "ページの種類")));
        }
        let (tx, ty, tw, th) = (h.tile_x as usize, h.tile_y as usize, h.tile_w as usize, h.tile_h as usize);
        if page.payload.len() != tw * th * 3 {
            return Err(DecodeError::Mismatch(ts!("data size", "tamaño de los datos", "データのサイズ")));
        }
        let w = self.image.width;
        for y in 0..th {
            for x in 0..tw {
                let s = (ty + y) * w + tx + x;
                let p = &page.payload[(y * tw + x) * 3..(y * tw + x) * 3 + 3];
                match kind {
                    PageKind::ColorHi => self.hi[s * 3..s * 3 + 3].copy_from_slice(p),
                    PageKind::ColorLo => self.lo[s * 3..s * 3 + 3].copy_from_slice(p),
                    _ => {
                        self.image.depth[s] = ((p[0] as u16) << 8) | p[1] as u16;
                        self.image.sky[s] = p[2];
                    }
                }
            }
        }
        self.received[h.page as usize - 1] = true;
        Ok(())
    }

    pub fn finish(mut self) -> Option<(Header, RawImage)> {
        if !self.is_complete() {
            return None;
        }
        for i in 0..self.image.rgb.len() {
            self.image.rgb[i] = ((self.hi[i] as u16) << 8) | self.lo[i] as u16;
        }
        Some((self.header, self.image))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample_header() -> Header {
        let mut h = Header { capture_id: 0xC0FFEE, phase: phase::LATCHED, exposure_mode: 1, ..Header::default() };
        h.flags = flag::AF_LOCKED;
        h.floats[field::EXPOSURE_TIME] = 1.0 / 250.0;
        h.floats[field::F_NUMBER] = 2.8;
        h.floats[field::ISO] = 400.0;
        h.floats[field::FOCAL_LENGTH_MM] = 50.0;
        h.floats[field::FOCUS_DISTANCE_M] = 2.37;
        h.floats[field::DEPTH_NEAR_M] = 0.1;
        h.floats[field::NOISE_S] = 8.0e-5;
        h.floats[field::NOISE_O] = 3.6e-6;
        h
    }

    pub fn sample_image(w: usize, h: usize) -> RawImage {
        let mut img = RawImage::new(w, h);
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for v in img.rgb.iter_mut() {
            *v = next() as u16;
        }
        for v in img.depth.iter_mut() {
            *v = next() as u16;
        }
        for v in img.sky.iter_mut() {
            *v = if next() & 7 == 0 { 255 } else { 0 };
        }
        img
    }

    fn round_trip(sw: usize, sh: usize, pw: usize, ph: usize, flip: bool, border: (usize, usize)) {
        let img = sample_image(sw, sh);
        let hdr = sample_header();
        let layout = Layout::new(sw, sh, pw, ph).unwrap();
        let mut asm: Option<Assembler> = None;
        for page in 1..=layout.page_count() {
            let mut rgb = encode_page(&img, &hdr, page, pw, ph).unwrap();
            if flip {
                let mut f = vec![0u8; rgb.len()];
                for y in 0..ph {
                    f[y * pw * 3..(y + 1) * pw * 3].copy_from_slice(&rgb[(ph - 1 - y) * pw * 3..(ph - y) * pw * 3]);
                }
                rgb = f;
            }
            // It is embedded in a BGRA image with borders, like a window capture.
            let (bx, by) = border;
            let (fw, fh) = (pw + 2 * bx, ph + by + bx);
            let mut bgra = vec![77u8; fw * fh * 4];
            for y in 0..ph {
                for x in 0..pw {
                    let s = (y * pw + x) * 3;
                    let d = ((y + by) * fw + x + bx) * 4;
                    bgra[d] = rgb[s + 2];
                    bgra[d + 1] = rgb[s + 1];
                    bgra[d + 2] = rgb[s];
                    bgra[d + 3] = 255;
                }
            }
            let frame = Frame { data: &bgra, width: fw, height: fh, stride: fw * 4, bpp: 4, bgr: true };
            let p = find_page(&frame, None).unwrap();
            assert_eq!(p.ramp_errors, 0);
            assert_eq!(p.flipped, flip);
            assert_eq!(p.header.page as usize, page);
            let a = asm.get_or_insert_with(|| Assembler::new(&p.header).unwrap());
            a.add(&p).unwrap();
        }
        let (h2, out) = asm.unwrap().finish().unwrap();
        assert_eq!(out, img);
        assert_eq!(h2.capture_id, hdr.capture_id);
        assert_eq!(h2.f(field::F_NUMBER), 2.8);
    }

    #[test]
    fn header_round_trip() {
        let h = sample_header();
        let b = h.to_bytes();
        assert_eq!(Header::from_bytes(&b).unwrap(), h);
        let mut bad = b;
        bad[40] ^= 1;
        assert_eq!(Header::from_bytes(&bad), Err(DecodeError::BadChecksum));
    }

    #[test]
    fn single_tile() {
        round_trip(300, 200, 352, 256, false, (0, 0));
    }

    #[test]
    fn several_tiles_with_window_borders() {
        round_trip(700, 500, 352, 256, false, (8, 31));
    }

    #[test]
    fn flipped_page() {
        round_trip(300, 200, 352, 256, true, (0, 0));
    }

    #[test]
    fn altered_bytes_are_detected() {
        let img = sample_image(300, 200);
        let mut rgb = encode_page(&img, &sample_header(), 1, 352, 256).unwrap();
        // Simulates a color correction: every value below the header goes up by one.
        for v in rgb[(MARGIN + HEADER_ROWS) * 352 * 3..].iter_mut() {
            *v = v.saturating_add(1);
        }
        let frame = Frame { data: &rgb, width: 352, height: 256, stride: 352 * 3, bpp: 3, bgr: false };
        let p = decode_page(&View::full(&frame)).unwrap();
        assert!(p.ramp_errors > 0);
        let mut a = Assembler::new(&p.header).unwrap();
        assert!(matches!(a.add(&p), Err(DecodeError::Inexact { .. })));
    }

    #[test]
    fn turned_image_is_upright() {
        // 3 x 2, each pixel with its own number:
        //   0 1 2
        //   3 4 5
        let mut img = RawImage::new(3, 2);
        for i in 0..6 {
            img.rgb[i * 3] = i as u16;
            img.rgb[i * 3 + 1] = 100 + i as u16;
            img.rgb[i * 3 + 2] = 200 + i as u16;
            img.depth[i] = 1000 + i as u16;
            img.sky[i] = i as u8;
        }
        let reds = |im: &RawImage| im.rgb.iter().step_by(3).copied().collect::<Vec<u16>>();
        assert_eq!(img.clone().turned(0), img);
        assert_eq!(img.clone().turned(4), img);
        // A quarter clockwise: the left edge ends up on top.
        let one = img.clone().turned(1);
        assert_eq!((one.width, one.height), (2, 3));
        assert_eq!(reds(&one), vec![3, 0, 4, 1, 5, 2]);
        // The three channels, the depth and the sky travel together.
        assert_eq!(&one.rgb[..3], &[3, 103, 203]);
        assert_eq!((one.depth[0], one.sky[0]), (1003, 3));
        let two = img.clone().turned(2);
        assert_eq!((two.width, two.height), (3, 2));
        assert_eq!(reds(&two), vec![5, 4, 3, 2, 1, 0]);
        // Three quarters: the right edge ends up on top.
        let three = img.clone().turned(3);
        assert_eq!((three.width, three.height), (2, 3));
        assert_eq!(reds(&three), vec![2, 5, 1, 4, 0, 3]);
        // Turning the rest of the way gives the image back.
        assert_eq!(one.turned(3), img);
        assert_eq!(three.turned(1), img);
        assert_eq!(two.turned(2), img);
    }

    #[test]
    fn turn_of_the_header() {
        let mut h = sample_header();
        assert_eq!(h.turn(), 0);
        for (value, turn) in [(1.0, 1), (2.0, 2), (3.0, 3), (0.2, 0), (4.0, 0), (-1.0, 0), (f32::NAN, 0)] {
            h.floats[field::TURN] = value;
            assert_eq!(h.turn(), turn, "{value}");
        }
        // It travels in the header like any other value.
        h.floats[field::TURN] = 3.0;
        assert_eq!(Header::from_bytes(&h.to_bytes()).unwrap().turn(), 3);
    }

    #[test]
    fn idle_page_has_no_payload() {
        let img = sample_image(300, 200);
        let rgb = encode_page(&img, &sample_header(), 0, 352, 256).unwrap();
        let frame = Frame { data: &rgb, width: 352, height: 256, stride: 352 * 3, bpp: 3, bgr: false };
        let p = decode_page(&View::full(&frame)).unwrap();
        assert_eq!(p.header.kind, PageKind::Idle);
        assert!(p.payload.is_empty());
    }
}
