//! DNG writer: 16-bit linear image, depth map, Exif and XMP.
//!
//! Follows the Digital Negative specification 1.7.1.0 (September 2023):
//! - main image with `PhotometricInterpretation` 34892 (LinearRaw);
//! - depth map in a SubIFD with `NewSubFileType` 8 and
//!   `PhotometricInterpretation` 51177, described by the `DepthFormat`,
//!   `DepthNear`, `DepthFar`, `DepthUnits` and `DepthMeasureType` tags of
//!   IFD 0 (added in DNG 1.5.0.0);
//! - `NoiseProfile` with the same noise model the camera applies.

use crate::nominal;
use crate::protocol::{field, flag, Header, RawImage};
use std::io::Write;
use std::path::Path;

const BYTE: u16 = 1;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;
const SRATIONAL: u16 = 10;
const DOUBLE: u16 = 12;

pub const MAKE: &str = "Nitro Cam";
pub const MODEL: &str = "Nitro Cam Mk I";
pub const LENS_MODEL: &str = "Nitro Cam 16-200mm F1.4";
/// The app's own namespace inside the XMP. Provisional until a definitive one is defined.
pub const XMP_NS_VRCAM: &str = "urn:vrcam:ns:1.0#";
/// Namespace VRChat uses in the XMP of its photos.
pub const XMP_NS_VRC: &str = "http://ns.vrchat.com/vrc/1.0/";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
    /// Difference from UTC in minutes (for example -180).
    pub utc_offset_min: i16,
}

impl Timestamp {
    /// `2026:12:06 18:20:11`, Exif format.
    pub fn exif(&self) -> String {
        format!(
            "{:04}:{:02}:{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `-03:00`.
    pub fn offset(&self) -> String {
        let sign = if self.utc_offset_min < 0 { '-' } else { '+' };
        let m = self.utc_offset_min.unsigned_abs();
        format!("{sign}{:02}:{:02}", m / 60, m % 60)
    }

    /// `2026-12-06T18:20:11.123-03:00`, XMP format.
    pub fn iso(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.millis,
            self.offset()
        )
    }

    /// `2026-12-06_18-20-11.123`, for file names.
    pub fn file_stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.{:03}",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.millis
        )
    }
}

/// Where the photo was taken, according to VRChat's log.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldInfo {
    pub name: Option<String>,
    pub id: Option<String>,
    pub instance: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Metadata {
    pub header: Header,
    pub time: Timestamp,
    pub world: WorldInfo,
    pub software: String,
}

fn even(n: usize) -> usize {
    n + (n & 1)
}

struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    data: Vec<u8>,
}

#[derive(Default)]
struct Ifd {
    entries: Vec<Entry>,
}

impl Ifd {
    fn put(&mut self, tag: u16, typ: u16, count: usize, data: Vec<u8>) {
        self.entries.retain(|e| e.tag != tag);
        self.entries.push(Entry { tag, typ, count: count as u32, data });
    }

    fn bytes(&mut self, tag: u16, v: &[u8]) {
        self.put(tag, BYTE, v.len(), v.to_vec());
    }

    fn undefined(&mut self, tag: u16, v: &[u8]) {
        self.put(tag, UNDEFINED, v.len(), v.to_vec());
    }

    fn ascii(&mut self, tag: u16, v: &str) {
        let mut d: Vec<u8> = v.bytes().map(|b| if b.is_ascii() && b != 0 { b } else { b'?' }).collect();
        d.push(0);
        self.put(tag, ASCII, d.len(), d);
    }

    fn shorts(&mut self, tag: u16, v: &[u16]) {
        self.put(tag, SHORT, v.len(), v.iter().flat_map(|x| x.to_le_bytes()).collect());
    }

    fn longs(&mut self, tag: u16, v: &[u32]) {
        self.put(tag, LONG, v.len(), v.iter().flat_map(|x| x.to_le_bytes()).collect());
    }

    fn rationals(&mut self, tag: u16, v: &[(u32, u32)]) {
        let d = v.iter().flat_map(|(n, d)| n.to_le_bytes().into_iter().chain(d.to_le_bytes())).collect();
        self.put(tag, RATIONAL, v.len(), d);
    }

    fn srationals(&mut self, tag: u16, v: &[(i32, i32)]) {
        let d = v.iter().flat_map(|(n, d)| n.to_le_bytes().into_iter().chain(d.to_le_bytes())).collect();
        self.put(tag, SRATIONAL, v.len(), d);
    }

    fn doubles(&mut self, tag: u16, v: &[f64]) {
        self.put(tag, DOUBLE, v.len(), v.iter().flat_map(|x| x.to_le_bytes()).collect());
    }

    fn table_size(&self) -> usize {
        2 + 12 * self.entries.len() + 4
    }

    fn total_size(&self) -> usize {
        self.table_size() + self.entries.iter().filter(|e| e.data.len() > 4).map(|e| even(e.data.len())).sum::<usize>()
    }

    /// Writes the directory and its data. `offset` is the position of the
    /// directory inside the file.
    fn write(&mut self, out: &mut Vec<u8>, offset: usize) {
        debug_assert_eq!(out.len(), offset);
        self.entries.sort_by_key(|e| e.tag);
        let mut extra = offset + self.table_size();
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        for e in &self.entries {
            out.extend_from_slice(&e.tag.to_le_bytes());
            out.extend_from_slice(&e.typ.to_le_bytes());
            out.extend_from_slice(&e.count.to_le_bytes());
            if e.data.len() <= 4 {
                let mut v = [0u8; 4];
                v[..e.data.len()].copy_from_slice(&e.data);
                out.extend_from_slice(&v);
            } else {
                out.extend_from_slice(&(extra as u32).to_le_bytes());
                extra += even(e.data.len());
            }
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        for e in &self.entries {
            if e.data.len() > 4 {
                out.extend_from_slice(&e.data);
                if e.data.len() & 1 == 1 {
                    out.push(0);
                }
            }
        }
        debug_assert_eq!(out.len(), offset + self.total_size());
    }
}

/// Reasonable unsigned fraction for a positive value.
pub fn urat(v: f64) -> (u32, u32) {
    if !v.is_finite() || v <= 0.0 {
        return (0, 1);
    }
    for den in [1u32, 10, 100, 1000, 10_000, 100_000, 1_000_000] {
        let n = v * den as f64;
        if n <= u32::MAX as f64 && (n - n.round()).abs() <= 1e-7 * n.max(1.0) {
            return (n.round() as u32, den);
        }
    }
    let den: u32 = if v >= 4000.0 { 1 } else { 1_000_000 };
    ((v * den as f64).round().min(u32::MAX as f64) as u32, den)
}

pub fn srat(v: f64) -> (i32, i32) {
    let (n, d) = urat(v.abs());
    (if v < 0.0 { -(n as i32) } else { n as i32 }, d as i32)
}

/// Exposure time as cameras record it: `1/250`, `2.5`.
pub fn exposure_rat(t: f64) -> (u32, u32) {
    if t.is_finite() && t > 0.0 && t < 0.26 {
        let d = (1.0 / t).round();
        if d >= 1.0 && (1.0 / d - t).abs() <= t * 0.02 {
            return (1, d as u32);
        }
    }
    urat(t)
}

fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

fn exposure_program(mode: u8) -> u16 {
    // Exif: 1 manual, 2 normal program, 3 aperture priority, 4 shutter priority.
    match mode {
        0 => 2,
        1 => 3,
        2 => 4,
        _ => 1,
    }
}

pub fn build_xmp(meta: &Metadata) -> String {
    let h = &meta.header;
    let mut x = String::new();
    x.push_str("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    x.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n");
    x.push_str(" <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    x.push_str("  <rdf:Description rdf:about=\"\"\n");
    x.push_str("    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n");
    x.push_str("    xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"\n");
    x.push_str("    xmlns:Iptc4xmpCore=\"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/\"\n");
    x.push_str(&format!("    xmlns:vrc=\"{XMP_NS_VRC}\"\n"));
    x.push_str(&format!("    xmlns:vrcam=\"{XMP_NS_VRCAM}\"\n"));
    let mut attr = |name: &str, value: &str| {
        x.push_str(&format!("    {name}=\"{}\"\n", xml_escape(value)));
    };
    attr("xmp:CreatorTool", &meta.software);
    attr("xmp:CreateDate", &meta.time.iso());
    attr("xmp:ModifyDate", &meta.time.iso());
    attr("photoshop:DateCreated", &meta.time.iso());
    if let Some(name) = &meta.world.name {
        attr("Iptc4xmpCore:Location", name);
        attr("vrc:WorldDisplayName", name);
    }
    if let Some(id) = &meta.world.id {
        attr("vrc:WorldID", id);
    }
    if let Some(instance) = &meta.world.instance {
        attr("vrcam:Instance", instance);
    }
    attr("vrcam:CaptureId", &h.capture_id.to_string());
    attr(
        "vrcam:Position",
        &format!("{:.4} {:.4} {:.4}", h.f(field::POS_X), h.f(field::POS_Y), h.f(field::POS_Z)),
    );
    attr(
        "vrcam:Forward",
        &format!("{:.5} {:.5} {:.5}", h.f(field::FWD_X), h.f(field::FWD_Y), h.f(field::FWD_Z)),
    );
    attr("vrcam:Up", &format!("{:.5} {:.5} {:.5}", h.f(field::UP_X), h.f(field::UP_Y), h.f(field::UP_Z)));
    // Quarter turns, clockwise, already applied to the pixels so that the photo is
    // upright. `Forward` and `Up` are those of the sensor, before that turn.
    attr("vrcam:Turn", &h.turn().to_string());
    attr("vrcam:ExposureTime", &format!("{:.8}", h.f(field::EXPOSURE_TIME)));
    attr("vrcam:ExposureActual", &format!("{:.6}", h.f(field::EXPOSURE_ACTUAL_S)));
    attr("vrcam:Frames", &format!("{:.0}", h.f(field::FRAMES)));
    attr("vrcam:FNumber", &format!("{:.4}", h.f(field::F_NUMBER)));
    attr("vrcam:ISO", &format!("{:.1}", h.f(field::ISO)));
    attr("vrcam:FocalLength", &format!("{:.3}", h.f(field::FOCAL_LENGTH_MM)));
    attr("vrcam:FocusDistance", &format!("{:.4}", h.f(field::FOCUS_DISTANCE_M)));
    attr("vrcam:SceneEV", &format!("{:.3}", h.f(field::SCENE_EV)));
    attr("vrcam:MeteredEV", &format!("{:.3}", h.f(field::METERED_EV)));
    attr("vrcam:Gain", &format!("{:.6}", h.f(field::GAIN)));
    attr("vrcam:DepthNear", &format!("{:.4}", h.f(field::DEPTH_NEAR_M)));
    attr("vrcam:DepthFar", &format!("{:.4}", h.f(field::DEPTH_FAR_M)));
    attr("vrcam:ExposureMode", ["P", "A", "S", "M"].get(h.exposure_mode as usize).copied().unwrap_or("M"));
    attr("vrcam:FocusMode", ["AF-S", "AF-C", "MF"].get(h.af_mode as usize).copied().unwrap_or("AF-S"));
    attr("vrcam:FocusArea", ["Spot", "Wide"].get(h.af_area as usize).copied().unwrap_or("Spot"));
    attr("vrcam:FocusLocked", if h.flags & flag::AF_LOCKED != 0 { "True" } else { "False" });
    attr("vrcam:AutoISO", if h.flags & flag::AUTO_ISO != 0 { "True" } else { "False" });
    x.push_str("  />\n </rdf:RDF>\n</x:xmpmeta>\n");
    x.push_str("<?xpacket end=\"w\"?>");
    x
}

/// Builds the complete DNG file in memory.
pub fn build_dng(img: &RawImage, meta: &Metadata) -> Vec<u8> {
    let h = &meta.header;
    let (w, hgt) = (img.width as u32, img.height as u32);
    let raw_bytes = img.width * img.height * 6;
    let depth_bytes = img.width * img.height * 2;

    let exposure = nominal::snap(h.f(field::EXPOSURE_TIME) as f64, nominal::SHUTTER);
    let f_number = nominal::snap(h.f(field::F_NUMBER) as f64, nominal::F_NUMBER);
    let iso = nominal::snap(h.f(field::ISO) as f64, nominal::ISO).round().max(1.0);
    let focal = (h.f(field::FOCAL_LENGTH_MM) as f64).max(1.0);
    let sensor_w = if h.f(field::SENSOR_WIDTH_MM) > 0.0 { h.f(field::SENSOR_WIDTH_MM) as f64 } else { 36.0 };
    let depth_near = if h.f(field::DEPTH_NEAR_M) > 0.0 { h.f(field::DEPTH_NEAR_M) as f64 } else { 0.1 };
    let depth_far = h.f(field::DEPTH_FAR_M) as f64;
    let noise_s = if h.f(field::NOISE_S) > 0.0 { h.f(field::NOISE_S) as f64 } else { 2.0e-5 * iso / 100.0 };
    let noise_o = (h.f(field::NOISE_O) as f64).max(0.0);

    // --- Exif ---
    let mut exif = Ifd::default();
    exif.rationals(33434, &[exposure_rat(exposure)]);
    exif.rationals(33437, &[urat(f_number)]);
    exif.shorts(34850, &[exposure_program(h.exposure_mode)]);
    exif.shorts(34855, &[iso.min(65535.0) as u16]);
    exif.shorts(34864, &[3]); // SensitivityType: ISO speed
    exif.longs(34867, &[iso as u32]);
    exif.undefined(36864, b"0231");
    exif.ascii(36867, &meta.time.exif());
    exif.ascii(36868, &meta.time.exif());
    exif.ascii(36880, &meta.time.offset());
    exif.ascii(36881, &meta.time.offset());
    exif.srationals(37380, &[srat((h.f(field::EV_COMP) as f64 * 3.0).round() / 3.0)]);
    let focus = h.f(field::FOCUS_DISTANCE_M) as f64;
    if focus.is_finite() && focus > 0.0 && focus < 1.0e5 {
        exif.rationals(37382, &[urat((focus * 100.0).round() / 100.0)]);
    } else {
        exif.rationals(37382, &[(u32::MAX, 1)]); // infinity, according to Exif
    }
    exif.shorts(37383, &[2]); // center-weighted metering
    exif.rationals(37386, &[urat((focal * 10.0).round() / 10.0)]);
    exif.ascii(37520, &format!("{:03}", meta.time.millis));
    exif.ascii(37521, &format!("{:03}", meta.time.millis));
    exif.shorts(41986, &[if h.exposure_mode == 3 { 1 } else { 0 }]);
    exif.shorts(41989, &[(focal * 36.0 / sensor_w).round().clamp(1.0, 65535.0) as u16]);
    exif.rationals(42034, &[(16, 1), (200, 1), (14, 10), (14, 10)]);
    exif.ascii(42035, MAKE);
    exif.ascii(42036, LENS_MODEL);

    // --- Depth map ---
    let mut depth = Ifd::default();
    depth.longs(254, &[8]);
    depth.longs(256, &[w]);
    depth.longs(257, &[hgt]);
    depth.shorts(258, &[16]);
    depth.shorts(259, &[1]);
    depth.shorts(262, &[51177]);
    depth.longs(273, &[0]);
    depth.shorts(277, &[1]);
    depth.longs(278, &[hgt]);
    depth.longs(279, &[depth_bytes as u32]);
    depth.shorts(284, &[1]);

    // --- IFD 0: main image ---
    let xmp = build_xmp(meta);
    let mut ifd0 = Ifd::default();
    ifd0.longs(254, &[0]);
    ifd0.longs(256, &[w]);
    ifd0.longs(257, &[hgt]);
    ifd0.shorts(258, &[16, 16, 16]);
    ifd0.shorts(259, &[1]);
    ifd0.shorts(262, &[34892]);
    if let Some(name) = &meta.world.name {
        ifd0.ascii(270, name);
    }
    ifd0.ascii(271, MAKE);
    ifd0.ascii(272, MODEL);
    ifd0.longs(273, &[0]);
    ifd0.shorts(274, &[1]);
    ifd0.shorts(277, &[3]);
    ifd0.longs(278, &[hgt]);
    ifd0.longs(279, &[raw_bytes as u32]);
    ifd0.shorts(284, &[1]);
    ifd0.ascii(305, &meta.software);
    ifd0.ascii(306, &meta.time.exif());
    ifd0.longs(330, &[0]);
    ifd0.bytes(700, xmp.as_bytes());
    ifd0.longs(34665, &[0]);
    ifd0.bytes(50706, &[1, 5, 0, 0]);
    ifd0.bytes(50707, &[1, 1, 0, 0]);
    ifd0.ascii(50708, MODEL);
    ifd0.shorts(50714, &[0, 0, 0]);
    ifd0.longs(50717, &[65535, 65535, 65535]);
    // XYZ (D65) -> linear sRGB: the data is in the primaries Unity renders with.
    ifd0.srationals(
        50721,
        &[
            (32404542, 10000000),
            (-15371385, 10000000),
            (-4985314, 10000000),
            (-9692660, 10000000),
            (18760108, 10000000),
            (415560, 10000000),
            (556434, 10000000),
            (-2040259, 10000000),
            (10572252, 10000000),
        ],
    );
    ifd0.rationals(50728, &[(1, 1), (1, 1), (1, 1)]);
    ifd0.srationals(50730, &[(0, 1)]);
    ifd0.rationals(50736, &[(16, 1), (200, 1), (14, 10), (14, 10)]);
    ifd0.shorts(50778, &[21]); // D65
    ifd0.doubles(51041, &[noise_s, noise_o]);
    ifd0.shorts(51177, &[2]); // inverse encoding
    ifd0.rationals(51178, &[urat(depth_near)]);
    ifd0.rationals(51179, &[if depth_far > 0.0 && depth_far.is_finite() { urat(depth_far) } else { (1, 0) }]);
    ifd0.shorts(51180, &[1]); // meters
    ifd0.shorts(51181, &[1]); // measured along the optical axis

    let off_ifd0 = 8usize;
    let off_exif = off_ifd0 + ifd0.total_size();
    let off_depth = off_exif + exif.total_size();
    let off_raw = off_depth + depth.total_size();
    let off_depth_data = off_raw + raw_bytes;

    ifd0.longs(273, &[off_raw as u32]);
    ifd0.longs(330, &[off_depth as u32]);
    ifd0.longs(34665, &[off_exif as u32]);
    depth.longs(273, &[off_depth_data as u32]);

    let mut out = Vec::with_capacity(off_depth_data + depth_bytes);
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&(off_ifd0 as u32).to_le_bytes());
    ifd0.write(&mut out, off_ifd0);
    exif.write(&mut out, off_exif);
    depth.write(&mut out, off_depth);
    debug_assert_eq!(out.len(), off_raw);
    for v in &img.rgb {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in &img.depth {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

pub fn write_dng(path: &Path, img: &RawImage, meta: &Metadata) -> std::io::Result<()> {
    let bytes = build_dng(img, meta);
    let mut f = std::fs::File::create(path)?;
    f.write_all(&bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::phase;
    use std::collections::HashMap;

    struct Parsed {
        tags: HashMap<u16, (u16, u32, Vec<u8>)>,
    }

    fn type_size(t: u16) -> usize {
        match t {
            BYTE | ASCII | UNDEFINED => 1,
            SHORT => 2,
            LONG => 4,
            RATIONAL | SRATIONAL | DOUBLE => 8,
            _ => panic!("tipo {t}"),
        }
    }

    fn parse_ifd(file: &[u8], at: usize) -> Parsed {
        let n = u16::from_le_bytes([file[at], file[at + 1]]) as usize;
        let mut tags = HashMap::new();
        let mut last = 0u16;
        for i in 0..n {
            let e = &file[at + 2 + i * 12..at + 14 + i * 12];
            let tag = u16::from_le_bytes([e[0], e[1]]);
            assert!(tag > last, "tags must be in increasing order");
            last = tag;
            let typ = u16::from_le_bytes([e[2], e[3]]);
            let count = u32::from_le_bytes([e[4], e[5], e[6], e[7]]);
            let len = type_size(typ) * count as usize;
            let data = if len <= 4 {
                e[8..8 + len].to_vec()
            } else {
                let off = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
                assert_eq!(off & 1, 0, "data must start at an even position");
                file[off..off + len].to_vec()
            };
            tags.insert(tag, (typ, count, data));
        }
        Parsed { tags }
    }

    impl Parsed {
        fn long(&self, tag: u16) -> u32 {
            let d = &self.tags[&tag].2;
            u32::from_le_bytes([d[0], d[1], d[2], d[3]])
        }
        fn short(&self, tag: u16) -> u16 {
            let d = &self.tags[&tag].2;
            u16::from_le_bytes([d[0], d[1]])
        }
        fn rational(&self, tag: u16) -> (u32, u32) {
            let d = &self.tags[&tag].2;
            (u32::from_le_bytes([d[0], d[1], d[2], d[3]]), u32::from_le_bytes([d[4], d[5], d[6], d[7]]))
        }
        fn text(&self, tag: u16) -> String {
            String::from_utf8_lossy(&self.tags[&tag].2).trim_end_matches('\0').to_string()
        }
    }

    fn sample() -> (RawImage, Metadata) {
        let mut img = RawImage::new(5, 3);
        for (i, v) in img.rgb.iter_mut().enumerate() {
            *v = (i * 1500) as u16;
        }
        for (i, v) in img.depth.iter_mut().enumerate() {
            *v = (i * 4000) as u16;
        }
        let mut header = Header { capture_id: 7, phase: phase::LATCHED, exposure_mode: 1, ..Header::default() };
        header.floats[field::EXPOSURE_TIME] = 0.003984; // 1/251, recorded as 1/250
        header.floats[field::F_NUMBER] = 2.83;
        header.floats[field::ISO] = 406.0;
        header.floats[field::FOCAL_LENGTH_MM] = 50.0;
        header.floats[field::FOCUS_DISTANCE_M] = 2.5;
        header.floats[field::DEPTH_NEAR_M] = 0.1;
        header.floats[field::NOISE_S] = 8.0e-5;
        header.floats[field::NOISE_O] = 3.6e-6;
        let meta = Metadata {
            header,
            time: Timestamp {
                year: 2026,
                month: 12,
                day: 6,
                hour: 18,
                minute: 20,
                second: 11,
                millis: 42,
                utc_offset_min: -180,
            },
            world: WorldInfo {
                name: Some("Two <of> Us & co".into()),
                id: Some("wrld_x".into()),
                instance: Some("12345".into()),
            },
            software: "Nitro Cam Companion test".into(),
        };
        (img, meta)
    }

    #[test]
    fn structure_is_valid_tiff() {
        let (img, meta) = sample();
        let f = build_dng(&img, &meta);
        assert_eq!(&f[0..4], &[b'I', b'I', 42, 0]);
        let ifd0 = parse_ifd(&f, u32::from_le_bytes([f[4], f[5], f[6], f[7]]) as usize);
        assert_eq!(ifd0.long(256), 5);
        assert_eq!(ifd0.long(257), 3);
        assert_eq!(ifd0.short(262), 34892);
        assert_eq!(ifd0.tags[&50706].2, vec![1, 5, 0, 0]);
        assert_eq!(ifd0.text(272), MODEL);
        assert_eq!(ifd0.short(51177), 2);
        assert_eq!(ifd0.rational(51178), (1, 10));
        assert_eq!(ifd0.rational(51179), (1, 0));

        // The image data comes back identical.
        let off = ifd0.long(273) as usize;
        assert_eq!(ifd0.long(279) as usize, 5 * 3 * 6);
        for (i, v) in img.rgb.iter().enumerate() {
            assert_eq!(u16::from_le_bytes([f[off + i * 2], f[off + i * 2 + 1]]), *v);
        }

        let d = parse_ifd(&f, ifd0.long(330) as usize);
        assert_eq!(d.long(254), 8);
        assert_eq!(d.short(262), 51177);
        let doff = d.long(273) as usize;
        assert_eq!(doff + 5 * 3 * 2, f.len());
        for (i, v) in img.depth.iter().enumerate() {
            assert_eq!(u16::from_le_bytes([f[doff + i * 2], f[doff + i * 2 + 1]]), *v);
        }

        let e = parse_ifd(&f, ifd0.long(34665) as usize);
        assert_eq!(e.rational(33434), (1, 250));
        assert_eq!(e.rational(33437), (28, 10));
        assert_eq!(e.short(34855), 400);
        assert_eq!(e.short(34850), 3);
        assert_eq!(e.text(36867), "2026:12:06 18:20:11");
        assert_eq!(e.text(36880), "-03:00");
        assert_eq!(e.rational(37386), (50, 1));
    }

    #[test]
    fn xmp_escapes_and_carries_world() {
        let (_, meta) = sample();
        let x = build_xmp(&meta);
        assert!(x.contains("Iptc4xmpCore:Location=\"Two &lt;of&gt; Us &amp; co\""));
        assert!(x.contains("vrc:WorldID=\"wrld_x\""));
        assert!(x.contains("xmp:CreateDate=\"2026-12-06T18:20:11.042-03:00\""));
        assert!(x.contains("vrcam:Turn=\"0\""));
    }

    #[test]
    fn xmp_says_how_the_shot_was_turned() {
        let (_, mut meta) = sample();
        meta.header.floats[field::TURN] = 3.0;
        assert!(build_xmp(&meta).contains("vrcam:Turn=\"3\""));
    }

    #[test]
    fn rationals() {
        assert_eq!(exposure_rat(1.0 / 8000.0), (1, 8000));
        assert_eq!(exposure_rat(0.5), (5, 10));
        assert_eq!(exposure_rat(2.5), (25, 10));
        assert_eq!(exposure_rat(30.0), (30, 1));
        assert_eq!(urat(1.4), (14, 10));
        assert_eq!(srat(-0.5), (-5, 10));
    }
}
