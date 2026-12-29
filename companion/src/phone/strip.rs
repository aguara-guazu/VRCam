//! The strip of data the window of the game carries while a real phone moves
//! the camera.
//!
//! This file and `Assets/VRCam/Shaders/VRCamPhone.cginc` describe the same
//! thing (see `docs/phone-link.md`). A change in one requires the same change
//! in the other and a new version number. `tests/phone_strip.rs` runs the
//! shader and reads what it draws with this.

use super::math::{Pose, Quat, V3};

pub const MAGIC: u32 = 0x5043_5256;
pub const VERSION: u32 = 1;
/// First pixel of the strip, from the left of the client area.
pub const X: usize = 80;
/// First of its four equal rows.
pub const Y: usize = 16;
pub const ROWS: usize = 4;
pub const PIXELS: usize = 64;
pub const BYTES: usize = PIXELS * 3;
pub const WORDS: usize = BYTES / 4;
/// The image starts at this row.
pub const IMAGE_Y: usize = 24;

pub mod flag {
    pub const FOCUS_LOCKED: u16 = 1;
    pub const LEFT_HANDED: u16 = 2;
    pub const AUTO_ISO: u16 = 4;
    pub const SELFIE: u16 = 8;
    pub const EXPOSING: u16 = 16;
    pub const HOLDING: u16 = 32;
    pub const FOLLOWING: u16 = 64;
    pub const IN_SIGHT: u16 = 128;
    pub const HALF: u16 = 256;
    pub const LINK: u16 = 512;
    pub const REVIEW: u16 = 1024;
}

/// A rectangle in pixels, from the top left of the client area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub flags: u16,
    /// 0 P, 1 A, 2 S, 3 M.
    pub exposure_mode: u8,
    /// 0 AF-S, 1 AF-C, 2 MF.
    pub focus_mode: u8,
    /// Clock of the game, in milliseconds since 1970.
    pub utc_ms: u64,
    pub capture: u16,
    /// Where the main camera of the game was. `None` if the game does not say.
    pub head: Option<Pose>,
    /// Where the camera of the prop was, looking out of its lens.
    pub camera: Pose,
    /// Scale of the prop, which is the one of the stage.
    pub scale: f64,
    /// The six parameters as this frame applied them.
    pub place: [f32; 6],
    /// The image. Empty while a page of a photo takes its place.
    pub image: Area,
    pub focal_mm: f32,
    pub focus_m: f32,
    pub shutter: u8,
    pub aperture: u8,
    pub iso: u8,
    pub page: u8,
    pub meter_ev: f32,
    pub compensation_ev: f32,
    /// Where what the focus follows is, from 0 to 1.
    pub followed: [f32; 2],
}

/// Reads the 192 bytes of a row.
pub fn decode(bytes: &[u8; BYTES]) -> Option<Strip> {
    let word = |i: usize| u32::from_le_bytes([bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2], bytes[i * 4 + 3]]);
    if word(0) != MAGIC || word(1) & 255 != VERSION {
        return None;
    }
    let sum: u32 = bytes[..(WORDS - 1) * 4].iter().map(|&b| b as u32).sum();
    if sum != word(WORDS - 1) {
        return None;
    }
    let real = |i: usize| f32::from_bits(word(i));
    let three = |i: usize| -> V3 { [real(i) as f64, real(i + 1) as f64, real(i + 2) as f64] };
    let turn = [real(7) as f64, real(8) as f64, real(9) as f64, real(10) as f64];
    let size = turn.iter().map(|v| v * v).sum::<f64>().sqrt();
    let head = ((size - 1.0).abs() < 0.01).then(|| Pose::new(three(4), Quat::new(turn))).filter(|p| p.is_finite());
    let camera = Pose::new(three(17), Quat::from_right_up(three(11), three(14))?);
    let scale = real(20) as f64;
    if !camera.is_finite() || !(scale > 1.0e-4 && scale < 1.0e4) {
        return None;
    }
    Some(Strip {
        flags: (word(1) >> 8) as u16,
        exposure_mode: (word(1) >> 24 & 15) as u8,
        focus_mode: (word(1) >> 28) as u8,
        utc_ms: word(2) as u64 * 1000 + (word(3) & 0xFFFF) as u64,
        capture: (word(3) >> 16) as u16,
        head,
        camera,
        scale,
        place: std::array::from_fn(|i| real(21 + i)),
        image: Area { x: word(27) & 0xFFFF, y: word(27) >> 16, width: word(28) & 0xFFFF, height: word(28) >> 16 },
        focal_mm: real(29),
        focus_m: real(30),
        shutter: word(31) as u8,
        aperture: (word(31) >> 8) as u8,
        iso: (word(31) >> 16) as u8,
        page: (word(31) >> 24) as u8,
        meter_ev: real(32),
        compensation_ev: real(33),
        followed: [(word(34) & 0xFFFF) as f32 / 65535.0, (word(34) >> 16) as f32 / 65535.0],
    })
}

/// The bytes of a strip, as the shader writes them. For the simulation and the tests.
pub fn encode(s: &Strip) -> [u8; BYTES] {
    let mut words = [0u32; WORDS];
    let (right, up) = (s.camera.turn.rotate([1.0, 0.0, 0.0]), s.camera.turn.rotate([0.0, 1.0, 0.0]));
    words[0] = MAGIC;
    words[1] = VERSION | (s.flags as u32) << 8 | (s.exposure_mode as u32) << 24 | (s.focus_mode as u32) << 28;
    words[2] = (s.utc_ms / 1000) as u32;
    words[3] = (s.utc_ms % 1000) as u32 | (s.capture as u32) << 16;
    let mut reals = |at: usize, values: &[f64]| {
        for (i, v) in values.iter().enumerate() {
            words[at + i] = (*v as f32).to_bits();
        }
    };
    if let Some(head) = s.head {
        reals(4, &head.at);
        reals(7, &head.turn.array());
    }
    reals(11, &right);
    reals(14, &up);
    reals(17, &s.camera.at);
    reals(20, &[s.scale]);
    reals(29, &[s.focal_mm as f64, s.focus_m as f64]);
    reals(32, &[s.meter_ev as f64, s.compensation_ev as f64]);
    for (i, v) in s.place.iter().enumerate() {
        words[21 + i] = v.to_bits();
    }
    words[27] = s.image.x | s.image.y << 16;
    words[28] = s.image.width | s.image.height << 16;
    words[31] = u32::from_le_bytes([s.shutter, s.aperture, s.iso, s.page]);
    words[34] = (s.followed[0] * 65535.0).round() as u32 | ((s.followed[1] * 65535.0).round() as u32) << 16;
    words[WORDS - 1] = words[..WORDS - 1].iter().flat_map(|w| w.to_le_bytes()).map(|b| b as u32).sum();
    let mut bytes = [0u8; BYTES];
    for (to, word) in bytes.chunks_exact_mut(4).zip(words) {
        to.copy_from_slice(&word.to_le_bytes());
    }
    bytes
}

/// Pixels of a window: 8-bit BGRA.
pub struct Pixels<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

impl Pixels<'_> {
    /// The strip that starts at that pixel, if there is one.
    pub fn read(&self, x: usize, y: usize) -> Option<Strip> {
        if x + PIXELS > self.width || y >= self.height {
            return None;
        }
        let row = self.data.get(y * self.stride + x * 4..y * self.stride + (x + PIXELS) * 4)?;
        // Most of the places it is looked for at do not even start like one.
        if row[..4] != [b'C', b'R', b'V', row[3]] {
            return None;
        }
        let mut bytes = [0u8; BYTES];
        for (to, from) in bytes.chunks_exact_mut(3).zip(row.chunks_exact(4)) {
            to.copy_from_slice(&[from[2], from[1], from[0]]);
        }
        decode(&bytes)
    }

    /// Looks for the strip around a pixel. Gives where its first row starts.
    pub fn find(&self, x: usize, y: usize, reach: usize) -> Option<(usize, usize, Strip)> {
        (y.saturating_sub(reach)..=y + reach)
            .find_map(|row| (x.saturating_sub(reach)..=x + reach).find_map(|column| self.read(column, row).map(|strip| (column, row, strip))))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample() -> Strip {
        Strip {
            flags: flag::LINK | flag::AUTO_ISO,
            exposure_mode: 1,
            focus_mode: 1,
            utc_ms: 1_798_454_000_789,
            capture: 41,
            head: Some(Pose::new([3.0, 1.5, -2.0], Quat::from_unity_angles(77.0, 12.0, -5.0))),
            camera: Pose::new([3.25, 1.25, -1.5], Quat::from_unity_angles(-20.0, 5.0, 90.0)),
            scale: 1.25,
            place: [0.0123, 0.0171, -0.0214, 0.6, 0.44, 0.54],
            image: Area { x: 96, y: 24, width: 1044, height: 696 },
            focal_mm: 50.0,
            focus_m: 2.5,
            shutter: 36,
            aperture: 12,
            iso: 3,
            page: 0,
            meter_ev: 11.5,
            compensation_ev: -0.33,
            followed: [0.25, 0.75],
        }
    }

    fn paint(strip: &Strip, x: usize, y: usize) -> (Vec<u8>, usize, usize) {
        let (width, height) = (320, 60);
        let mut data = vec![7u8; width * height * 4];
        let bytes = encode(strip);
        for row in 0..ROWS {
            for (i, p) in bytes.chunks_exact(3).enumerate() {
                let at = ((y + row) * width + x + i) * 4;
                data[at..at + 4].copy_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        (data, width, height)
    }

    #[test]
    fn strip_is_read_back() {
        let strip = sample();
        let read = decode(&encode(&strip)).unwrap();
        assert!(read.camera.turn.angle_to(strip.camera.turn) < 1.0e-6);
        assert!(read.head.unwrap().turn.angle_to(strip.head.unwrap().turn) < 1.0e-6);
        assert!((read.followed[0] - 0.25).abs() < 1.0e-4);
        let same = Strip { camera: strip.camera, head: strip.head, followed: strip.followed, ..read };
        assert_eq!(same, strip);
    }

    #[test]
    fn altered_or_foreign_bytes_are_rejected() {
        let good = encode(&sample());
        for at in [0, 5, 70, 100, 150, 188] {
            let mut bad = good;
            bad[at] ^= 1;
            assert_eq!(decode(&bad), None, "byte {at}");
        }
        assert_eq!(decode(&[0; BYTES]), None);
        // Without a main camera (the game draws none) the rest still holds.
        let blind = Strip { head: None, ..sample() };
        assert_eq!(decode(&encode(&blind)).unwrap().head, None);
    }

    #[test]
    fn strip_is_found_a_few_pixels_off() {
        let (data, width, height) = paint(&sample(), X + 3, Y + 5);
        let pixels = Pixels { data: &data, width, height, stride: width * 4 };
        let (x, y, strip) = pixels.find(X, Y, 8).unwrap();
        assert_eq!((x, y), (X + 3, Y + 5));
        assert_eq!(strip.capture, 41);
        assert!(pixels.find(X, Y, 2).is_none());
        assert!(pixels.read(width - 3, 20).is_none());
    }
}
