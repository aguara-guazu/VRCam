//! The messages between the phone and the companion, once decrypted: a byte
//! with the type and the body, with little-endian numbers (see "Link" in
//! `docs/phone-link.md`). The other end is
//! `android/app/src/main/java/app/vrcam/phone/link/Wire.kt`; both are checked
//! against `android/app/src/test/resources/wire-vectors.txt`.

use super::math::{Pose, Quat, V3};

pub const POSE: u8 = 0x01;
pub const PING: u8 = 0x02;
pub const TEXT: u8 = 0x03;
pub const CODE: u8 = 0x04;
pub const SEEN: u8 = 0x05;
pub const PONG: u8 = 0x82;
pub const EVENT: u8 = 0x83;
pub const VIDEO: u8 = 0x90;
pub const FILE: u8 = 0x91;

/// Flags of a piece of video.
pub mod video {
    pub const KEY: u8 = 1;
    pub const CONFIGURATION: u8 = 2;
    pub const SELFIE: u8 = 4;
    /// The phone did not place the camera for this image.
    pub const LOOSE: u8 = 8;
}

/// How much the phone knows about where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking {
    Lost,
    /// Only how it is turned.
    Turning,
    Full,
}

/// Where the phone was at a moment of its own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhonePose {
    pub time_ns: u64,
    pub tracking: Tracking,
    pub pose: Pose,
    /// Meters per second.
    pub velocity: V3,
    /// Radians per second, around the axes of the phone.
    pub turning: V3,
}

/// The code on the monitor, as the camera of the phone saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeSeen {
    pub time_ns: u64,
    pub camera: Pose,
    pub focal: [f64; 2],
    pub center: [f64; 2],
    /// Pixels of the centers of the finder patterns (top left, top right,
    /// bottom left) and of the alignment pattern, which may not be there.
    pub corners: [Option<[f64; 2]>; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub enum FromPhone {
    Pose(PhonePose),
    Ping { number: u32, time_ns: u64 },
    Text(String),
    Code(CodeSeen),
    /// The numbers of the last image that arrived and of the last one it showed.
    Seen { arrived: u32, shown: u32 },
}

/// Reads numbers one after the other.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn real(&mut self) -> Option<f64> {
        self.take().map(|b| f32::from_le_bytes(b) as f64)
    }

    fn reals<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.real()?;
        }
        Some(out)
    }

    fn pose(&mut self) -> Option<Pose> {
        let at = self.reals::<3>()?;
        let turn = self.reals::<4>()?;
        let size = turn.iter().map(|v| v * v).sum::<f64>().sqrt();
        // A phone that says nonsense is not followed.
        if !at.iter().all(|v| v.is_finite() && v.abs() < 1.0e5) || !((size - 1.0).abs() < 0.05) {
            return None;
        }
        Some(Pose::new(at, Quat::new(turn)))
    }
}

pub fn decode(message: &[u8]) -> Option<FromPhone> {
    let mut r = Reader(message);
    match r.u8()? {
        POSE => {
            let time_ns = r.u64()?;
            let tracking = match r.u8()? {
                0 => Tracking::Lost,
                1 => Tracking::Turning,
                2 => Tracking::Full,
                _ => return None,
            };
            let pose = r.pose()?;
            let (velocity, turning) = (r.reals::<3>()?, r.reals::<3>()?);
            let sane = |v: &V3, most: f64| v.iter().all(|x| x.is_finite() && x.abs() < most);
            if !sane(&velocity, 100.0) || !sane(&turning, 200.0) {
                return None;
            }
            Some(FromPhone::Pose(PhonePose { time_ns, tracking, pose, velocity, turning }))
        }
        PING => Some(FromPhone::Ping { number: r.u32()?, time_ns: r.u64()? }),
        TEXT => String::from_utf8(r.0.to_vec()).ok().map(FromPhone::Text),
        SEEN => Some(FromPhone::Seen { arrived: r.u32()?, shown: r.u32()? }),
        CODE => {
            let time_ns = r.u64()?;
            let camera = r.pose()?;
            let [fx, fy, cx, cy] = r.reals::<4>()?;
            if !(fx > 50.0 && fy > 50.0 && fx < 2.0e4 && fy < 2.0e4 && cx.is_finite() && cy.is_finite()) {
                return None;
            }
            let mut corners = [None; 4];
            for (i, corner) in corners.iter_mut().enumerate() {
                let at = r.reals::<2>()?;
                let seen = at.iter().all(|v| v.is_finite());
                // Only the alignment pattern may be missing.
                if !seen && i < 3 {
                    return None;
                }
                *corner = seen.then_some(at);
            }
            Some(FromPhone::Code(CodeSeen { time_ns, camera, focal: [fx, fy], center: [cx, cy], corners }))
        }
        _ => None,
    }
}

pub fn pong(number: u32, sent_ns: u64, arrived_ns: u64, answered_ns: u64) -> Vec<u8> {
    let mut out = vec![PONG];
    out.extend_from_slice(&number.to_le_bytes());
    for time in [sent_ns, arrived_ns, answered_ns] {
        out.extend_from_slice(&time.to_le_bytes());
    }
    out
}

pub fn event(json: &serde_json::Value) -> Vec<u8> {
    let mut out = vec![EVENT];
    out.extend_from_slice(json.to_string().as_bytes());
    out
}

/// What the phone has to know about a frame to show it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInfo {
    pub flags: u8,
    pub number: u32,
    /// How the phone was turned, in its own space, when the frame was drawn.
    pub turn: Quat,
    pub focal_mm: f32,
    pub width: u16,
    pub height: u16,
}

pub fn frame(info: &FrameInfo, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 30);
    out.push(VIDEO);
    out.push(info.flags);
    out.extend_from_slice(&info.number.to_le_bytes());
    for v in info.turn.array() {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
    out.extend_from_slice(&info.focal_mm.to_le_bytes());
    out.extend_from_slice(&info.width.to_le_bytes());
    out.extend_from_slice(&info.height.to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// Bytes of a file that go in one message: small enough not to hold up the video.
pub const FILE_PIECE: usize = 32 * 1024;

pub fn file(number: u32, offset: u32, total: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 13);
    out.push(FILE);
    for v in [number, offset, total] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(data);
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What the phone sends, for the tests that take its place.
    pub fn encode_pose(p: &PhonePose) -> Vec<u8> {
        let mut out = vec![POSE];
        out.extend_from_slice(&p.time_ns.to_le_bytes());
        out.push(match p.tracking {
            Tracking::Lost => 0,
            Tracking::Turning => 1,
            Tracking::Full => 2,
        });
        for v in p.pose.at.iter().chain(&p.pose.turn.array()).chain(&p.velocity).chain(&p.turning) {
            out.extend_from_slice(&(*v as f32).to_le_bytes());
        }
        out
    }

    pub fn encode_seen(arrived: u32, shown: u32) -> Vec<u8> {
        [&[SEEN][..], &arrived.to_le_bytes(), &shown.to_le_bytes()].concat()
    }

    pub fn encode_code(c: &CodeSeen) -> Vec<u8> {
        let mut out = vec![CODE];
        out.extend_from_slice(&c.time_ns.to_le_bytes());
        for v in c.camera.at.iter().chain(&c.camera.turn.array()).chain(&c.focal).chain(&c.center) {
            out.extend_from_slice(&(*v as f32).to_le_bytes());
        }
        for corner in c.corners {
            for v in corner.unwrap_or([f64::NAN; 2]) {
                out.extend_from_slice(&(v as f32).to_le_bytes());
            }
        }
        out
    }

    fn vectors() -> Vec<(String, Vec<u8>)> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../android/app/src/test/resources/wire-vectors.txt");
        let text = std::fs::read_to_string(path).expect(path);
        text.lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .map(|line| {
                let (name, hex) = line.split_once('=').expect(line);
                let hex = hex.trim();
                (name.trim().to_string(), (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect())
            })
            .collect()
    }

    pub fn vector(name: &str) -> Vec<u8> {
        vectors().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no vector {name}")).1
    }

    fn sample_pose() -> PhonePose {
        PhonePose {
            time_ns: 123_456_789_012,
            tracking: Tracking::Full,
            pose: Pose::new([0.5, 1.25, -2.0], Quat { x: 0.5, y: -0.5, z: 0.5, w: 0.5 }),
            velocity: [0.25, 0.0, -0.5],
            turning: [1.0, -2.0, 0.125],
        }
    }

    #[test]
    fn shared_vectors_are_read_and_written() {
        let pose = sample_pose();
        assert_eq!(encode_pose(&pose), vector("pose"));
        assert_eq!(decode(&vector("pose")), Some(FromPhone::Pose(pose)));
        assert_eq!(decode(&vector("ping")), Some(FromPhone::Ping { number: 7, time_ns: 5_000_000_000 }));
        assert_eq!(pong(7, 5_000_000_000, 9_000_000_100, 9_000_000_200), vector("pong"));
        assert_eq!(decode(&vector("text")), Some(FromPhone::Text(r#"{"do":"shoot"}"#.into())));
        assert_eq!(encode_seen(258, 256), vector("seen"));
        assert_eq!(decode(&vector("seen")), Some(FromPhone::Seen { arrived: 258, shown: 256 }));
        let code = CodeSeen {
            time_ns: 77,
            camera: pose.pose,
            focal: [500.0, 501.0],
            center: [320.0, 240.5],
            corners: [Some([100.0, 50.5]), Some([200.0, 51.0]), Some([99.5, 150.0]), None],
        };
        assert_eq!(decode(&vector("code")), Some(FromPhone::Code(code)));
        let info = FrameInfo { flags: video::KEY | video::CONFIGURATION, number: 9, turn: pose.pose.turn, focal_mm: 50.0, width: 1080, height: 720 };
        assert_eq!(frame(&info, &[0, 0, 0, 1, 0x67]), vector("video"));
        assert_eq!(file(3, 32768, 70000, &[1, 2, 3]), vector("file"));
    }

    #[test]
    fn nonsense_is_dropped() {
        let good = encode_pose(&sample_pose());
        assert_eq!(decode(&good[..good.len() - 1]), None);
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&[0x55, 1, 2]), None);
        let mut lost = good.clone();
        lost[9] = 9;
        assert_eq!(decode(&lost), None);
        // A place that is not a number, and a rotation that is not one.
        let mut nan = good.clone();
        nan[10..14].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(decode(&nan), None);
        let mut long = good;
        long[22..26].copy_from_slice(&3.0f32.to_le_bytes());
        assert_eq!(decode(&long), None);
        assert_eq!(decode(&[TEXT, 0xFF, 0xFE]), None);
    }
}
