//! What an engine was given and what it said, in a file: to go through it again
//! on another computer. It has everything the camera saw: only who uses the phone
//! can decide to keep it, and to give it to somebody.

use crate::bundle::Rig;
use crate::geometry::{Nanos, Pose, V3};
use crate::image::Image;
use crate::store::{self, In, Out};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

/// How it begins. The last one is the version.
const MARK: &[u8; 8] = b"VRCTAPE\x01";
/// What a tape can take, in bytes: some three minutes.
const MOST: usize = 2_000_000_000;
/// What waits for the disk. An image that finds this full is left out.
const WAITING: usize = 400;

#[derive(Clone, Debug)]
pub enum Item {
    /// The engine begins, and this is what is believed of its camera.
    Rig(Rig),
    Gyro(Nanos, V3),
    Accel(Nanos, V3),
    Image(Nanos, Image),
    /// What it answered about a moment: where the motion sensors were.
    Place(Nanos, Pose),
    /// Anything else that is good to know.
    Note(String),
    /// Seconds that the light came in for in the images after this.
    Light(f64),
}

impl Item {
    fn write(&self) -> Vec<u8> {
        let mut out = Out(Vec::new());
        let mut moment = |kind: u8, t: &Nanos| {
            out.0.push(kind);
            out.0.extend(t.to_le_bytes());
        };
        match self {
            Item::Rig(rig) => {
                out.0.push(0);
                store::write_rig(&mut out, rig);
            }
            Item::Gyro(t, v) => {
                moment(1, t);
                out.short(v.iter().copied());
            }
            Item::Accel(t, v) => {
                moment(2, t);
                out.short(v.iter().copied());
            }
            Item::Image(t, image) => {
                moment(3, t);
                out.whole(image.width as u32);
                out.whole(image.height as u32);
                out.0.extend(&image.data);
            }
            Item::Place(t, pose) => {
                moment(4, t);
                out.exact(pose.turn.iter().chain(pose.at.iter()).copied());
            }
            Item::Note(text) => {
                out.0.push(5);
                out.whole(text.len() as u32);
                out.0.extend(text.as_bytes());
            }
            Item::Light(open) => {
                out.0.push(6);
                out.exact([*open]);
            }
        }
        out.0
    }

    fn read(from: &mut In) -> Option<Item> {
        let kind = from.take(1)?[0];
        let mut t = 0;
        if (1..=4).contains(&kind) {
            t = Nanos::from_le_bytes(from.take(8)?.try_into().ok()?);
        }
        Some(match kind {
            0 => Item::Rig(store::read_rig(from)?),
            1 => Item::Gyro(t, from.place()?),
            2 => Item::Accel(t, from.place()?),
            3 => {
                let (width, height) = (from.whole()? as usize, from.whole()? as usize);
                Item::Image(t, Image { width, height, data: from.take(width.checked_mul(height)?)?.to_vec() })
            }
            4 => Item::Place(t, from.pose()?),
            5 => {
                let length = from.whole()? as usize;
                Item::Note(String::from_utf8_lossy(from.take(length)?).into_owned())
            }
            6 => Item::Light(f64::from_le_bytes(from.take(8)?.try_into().ok()?)),
            _ => return None,
        })
    }
}

/// A tape that is recording. When it is let go of, what waits is written.
pub struct Tape {
    to: SyncSender<Vec<u8>>,
    size: usize,
    left_out: usize,
}

impl Tape {
    pub fn new(path: &Path) -> io::Result<Tape> {
        let mut file = BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
        file.write_all(MARK)?;
        let (to, from) = sync_channel::<Vec<u8>>(WAITING);
        std::thread::Builder::new().name("tape".into()).spawn(move || {
            for item in from {
                if file.write_all(&item).is_err() {
                    // The disk is full: whoever sends will find nobody.
                    return;
                }
            }
            let _ = file.flush();
        })?;
        Ok(Tape { to, size: 0, left_out: 0 })
    }

    /// `false` once it cannot take any more.
    pub fn put(&mut self, item: &Item) -> bool {
        let bytes = item.write();
        self.size += bytes.len();
        match self.to.try_send(bytes) {
            Ok(()) => {
                if self.left_out > 0 && matches!(item, Item::Image(..)) {
                    let text = format!("{} things were left out before this image", self.left_out);
                    self.left_out = 0;
                    self.put(&Item::Note(text));
                }
                self.size < MOST
            }
            Err(TrySendError::Full(_)) => {
                self.left_out += 1;
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
}

/// Everything that is in a tape, up to where it was cut if it was.
pub fn read(path: &Path) -> io::Result<Vec<Item>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut bytes)?;
    let rest = bytes.strip_prefix(MARK).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a tape"))?;
    let mut from = In(rest);
    Ok(std::iter::from_fn(|| Item::read(&mut from)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::exp;
    use crate::sim::Eye;

    #[test]
    fn what_was_recorded_is_there() {
        let eye = Eye::small();
        let rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.001, sweep: 0.02, gravity: 9.8, skew: 0.003 };
        let items = [
            Item::Rig(rig),
            Item::Gyro(5, V3::new(0.5, 0.25, -1.0)),
            Item::Accel(6, V3::new(1.5, 9.25, -1.0)),
            Item::Image(7, Image { width: 3, height: 2, data: vec![1, 2, 3, 4, 5, 6] }),
            Item::Place(8, Pose::new(exp(&V3::new(0.1, 0.2, 0.3)), V3::new(1.0, 2.0, 3.0))),
            Item::Note("día".into()),
            Item::Light(0.0125),
        ];
        let path = std::env::temp_dir().join(format!("vrcam-{}.tape", std::process::id()));
        let mut tape = Tape::new(&path).unwrap();
        assert!(items.iter().all(|i| tape.put(i)));
        drop(tape);
        // Its thread may still be writing.
        let whole: usize = 8 + items.iter().map(|i| i.write().len()).sum::<usize>();
        while std::fs::metadata(&path).unwrap().len() < whole as u64 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let read = super::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.len(), items.len());
        // Turns are put in order again as they are read: the last digit may change.
        let (Item::Rig(r), Item::Place(8, p)) = (&read[0], &read[4]) else { panic!("{read:?}") };
        assert_eq!(r.camera.numbers, rig.camera.numbers);
        assert!(r.mount.apart(&rig.mount).0 < 1.0e-9 && r.mount.at == rig.mount.at && (r.delay, r.sweep, r.skew) == (0.001, 0.02, 0.003));
        assert!((p.turn - exp(&V3::new(0.1, 0.2, 0.3))).norm() < 1.0e-9 && p.at == V3::new(1.0, 2.0, 3.0));
        for i in [1, 2, 3, 5, 6] {
            assert_eq!(format!("{:?}", items[i]), format!("{:?}", read[i]));
        }
    }
}
