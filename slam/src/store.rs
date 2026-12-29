//! A finished map as bytes, to be kept from one day to another.
//!
//! Numbers go in little endian. At the end there is a sum of everything, so that
//! a file that was cut or changed is not taken for a map.

use crate::bundle::Rig;
use crate::camera::{Camera, Lens, NUMBERS};
use crate::geometry::{M3, Pose, V2, V3, tidy};
use crate::map::{Face, Map, NONE, Point, PointId, Tally};
use crate::patch::Look;
use std::sync::Arc;

/// How it begins. The last one is the version.
const MARK: &[u8; 8] = b"VRCSLAM\x03";

/// FNV-1a.
fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |s, b| (s ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

pub(crate) struct Out(pub Vec<u8>);

impl Out {
    pub fn whole(&mut self, x: u32) {
        self.0.extend(x.to_le_bytes());
    }

    pub fn exact(&mut self, x: impl IntoIterator<Item = f64>) {
        x.into_iter().for_each(|x| self.0.extend(x.to_le_bytes()));
    }

    pub fn short(&mut self, x: impl IntoIterator<Item = f64>) {
        x.into_iter().for_each(|x| self.0.extend((x as f32).to_le_bytes()));
    }
}

pub(crate) struct In<'a>(pub &'a [u8]);

impl<'a> In<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(now)
    }

    pub fn whole(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn exact(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?)).filter(|x| x.is_finite())
    }

    fn short(&mut self) -> Option<f64> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?) as f64).filter(|x| x.is_finite())
    }

    fn many<const N: usize>(&mut self, one: impl Fn(&mut Self) -> Option<f64>) -> Option<[f64; N]> {
        let mut all = [0.0; N];
        for x in &mut all {
            *x = one(self)?;
        }
        Some(all)
    }

    pub fn place(&mut self) -> Option<V3> {
        self.many::<3>(Self::short).map(V3::from)
    }

    pub fn pose(&mut self) -> Option<Pose> {
        let turn = tidy(&M3::from_iterator(self.many::<9>(Self::exact)?));
        Some(Pose::new(turn, V3::from(self.many::<3>(Self::exact)?)))
    }
}

pub(crate) fn write_rig(out: &mut Out, rig: &Rig) {
    out.whole(rig.camera.width);
    out.whole(rig.camera.height);
    out.whole((rig.camera.lens == Lens::Wide) as u32);
    out.exact(rig.camera.numbers);
    out.exact([rig.camera.span()]);
    out.exact(rig.mount.turn.iter().chain(rig.mount.at.iter()).copied());
    out.exact([rig.delay, rig.sweep, rig.gravity, rig.skew]);
}

pub(crate) fn read_rig(from: &mut In) -> Option<Rig> {
    let (width, height) = (from.whole()?, from.whole()?);
    let lens = if from.whole()? == 1 { Lens::Wide } else { Lens::Plain };
    let numbers = from.many::<NUMBERS>(In::exact)?;
    let camera = Camera::kept(width, height, numbers, from.exact()?, lens);
    let mount = from.pose()?;
    let [delay, sweep, gravity, skew] = from.many::<4>(In::exact)?;
    Some(Rig { camera, mount, delay, sweep, gravity, skew })
}

/// Only what does not depend on the keys is written: the map has to be finished.
pub fn write(map: &Map) -> Vec<u8> {
    let mut out = Out(MARK.to_vec());
    write_rig(&mut out, &map.rig);
    out.exact(map.offs.0.iter().chain(map.offs.1.iter()).copied());
    out.exact(map.doubts);
    let points: Vec<(&PointId, &Point)> = map.points.iter().filter(|(_, p)| p.host == NONE && p.faces.iter().any(|f| f.eye.is_some())).collect();
    out.whole(points.len() as u32);
    for (id, p) in points {
        out.whole(*id);
        out.short(p.at.iter().chain(p.eye.iter()).copied());
        out.short([p.near, p.blur]);
        out.whole(p.known);
        out.short(p.normal.unwrap_or_default().iter().copied());
        let faces: Vec<(&Look, Pose)> = p.faces.iter().filter_map(|f| Some((&*f.look, f.eye?))).collect();
        out.whole(faces.len() as u32);
        for (look, eye) in faces {
            // Exact: where the squares begin depends on it.
            out.exact(look.px.iter().copied());
            out.short(look.streak.iter().copied());
            out.short(eye.turn.iter().chain(eye.at.iter()).copied());
            out.whole(look.sizes as u32);
            look.bytes().for_each(|b| out.0.extend(b));
        }
    }
    let sum = sum(&out.0);
    out.0.extend(sum.to_le_bytes());
    out.0
}

/// `None` when it is not a whole map of this version.
pub fn read(bytes: &[u8]) -> Option<Map> {
    let (bytes, end) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if !bytes.starts_with(MARK) || sum(bytes) != u64::from_le_bytes(end.try_into().ok()?) {
        return None;
    }
    let mut from = In(&bytes[MARK.len()..]);
    let rig = read_rig(&mut from)?;
    let offs = (V3::from(from.many::<3>(In::exact)?), V3::from(from.many::<3>(In::exact)?));
    let mut map = Map::new(rig);
    map.offs = offs;
    map.doubts = from.many(In::exact)?;
    for _ in 0..from.whole()? {
        let id = from.whole()?;
        let (at, eye) = (from.place()?, from.place()?);
        let [near, blur] = from.many::<2>(In::short)?;
        let known = from.whole()?;
        let normal = Some(from.place()?).filter(|n| n.norm() > 0.5);
        let mut faces = Vec::new();
        for _ in 0..from.whole()? {
            let px = V2::from(from.many::<2>(In::exact)?);
            let streak = V2::from(from.many::<2>(In::short)?);
            let turn = tidy(&M3::from_iterator(from.many::<9>(In::short)?));
            let eye = Pose::new(turn, from.place()?);
            let mut sizes = Vec::new();
            for _ in 0..from.whole()? {
                sizes.push(from.take(Look::BYTES)?);
            }
            faces.push(Face { key: NONE, look: Arc::new(Look::from_bytes(px, streak, &sizes)?), eye: Some(eye) });
        }
        map.restore(id, Point { host: NONE, px: faces.first()?.look.px, near, blur, at, eye, faces: Arc::new(faces), seen: Vec::new(), known, tally: Tally::default(), normal });
    }
    from.0.is_empty().then_some(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Dice, exp};
    use crate::image::{Image, Pyramid};

    fn map() -> Map {
        let mut dice = Dice::new(8);
        let mut camera = Camera::plain(320, 240, [240.0, 241.0], [160.5, 119.0], [0.1, -0.1, 0.0, 0.0]);
        camera.numbers[10] = 0.001;
        camera.measure();
        let mount = Pose::new(exp(&V3::new(0.1, 0.2, 0.3)), V3::new(0.01, 0.02, 0.03));
        let mut map = Map::new(Rig { camera, mount, delay: 0.002, sweep: 0.03, gravity: 9.8, skew: 0.003 });
        map.offs = (dice.vector(), dice.vector());
        let image = Image { width: 320, height: 240, data: (0..320 * 240).map(|_| (dice.unit() * 255.0) as u8).collect() };
        let pyramid = Pyramid::new(image);
        for id in [3, 9, 27] {
            let faces: Vec<Face> = (0..2)
                .map(|_| {
                    let px = V2::new(60.0 + dice.unit() * 200.0, 60.0 + dice.unit() * 120.0);
                    Face { key: NONE, look: Arc::new(Look::take(&pyramid, px, V2::new(0.5, -3.0)).unwrap()), eye: Some(Pose::new(exp(&dice.vector()), dice.vector())) }
                })
                .collect();
            let (at, eye) = (dice.vector(), dice.vector());
            map.restore(id, Point { host: NONE, px: faces[0].look.px, near: 0.5, blur: 0.01, at, eye, faces: Arc::new(faces), seen: Vec::new(), known: 7, tally: Tally::default(), normal: (id == 9).then_some(V3::z()) });
        }
        map
    }

    #[test]
    fn what_is_written_is_read() {
        let map = map();
        let bytes = write(&map);
        let other = read(&bytes).unwrap();
        assert_eq!(map.rig.camera.numbers, other.rig.camera.numbers);
        assert_eq!(map.rig.camera.project(&V3::new(0.4, 0.3, 1.0)), other.rig.camera.project(&V3::new(0.4, 0.3, 1.0)));
        assert!(map.rig.mount.apart(&other.rig.mount).1 < 1.0e-12 && map.offs == other.offs);
        assert_eq!((map.rig.delay, map.rig.sweep, map.rig.skew), (other.rig.delay, other.rig.sweep, other.rig.skew));
        assert_eq!(map.points.keys().collect::<Vec<_>>(), other.points.keys().collect::<Vec<_>>());
        for (a, b) in map.points.values().zip(other.points.values()) {
            assert!((a.at - b.at).norm() < 1.0e-6 && (a.eye - b.eye).norm() < 1.0e-6 && a.known == b.known && a.normal == b.normal);
            for (a, b) in a.faces.iter().zip(b.faces.iter()) {
                assert!(a.look.bytes().eq(b.look.bytes()) && a.look.square(1).unwrap().1 == b.look.square(1).unwrap().1 && a.look.streak == b.look.streak);
                let (turn, place) = a.eye.unwrap().apart(&b.eye.unwrap());
                assert!(turn < 1.0e-6 && place < 1.0e-6);
            }
        }
        // The next ones do not take the place of these.
        assert!(other.clone().add_point(map.points[&3].clone()) > 27);
        assert_eq!(write(&other).len(), bytes.len());
    }

    #[test]
    fn what_is_broken_is_not_a_map() {
        let bytes = write(&map());
        assert!(read(&[]).is_none() && read(MARK).is_none());
        for cut in [1, 8, bytes.len() / 2, bytes.len() - 9] {
            assert!(read(&bytes[..bytes.len() - cut]).is_none());
        }
        for i in (0..bytes.len()).step_by(997) {
            let mut other = bytes.clone();
            other[i] ^= 4;
            assert!(read(&other).is_none(), "{i}");
        }
    }
}
