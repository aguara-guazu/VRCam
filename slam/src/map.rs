//! What is known of the room: some of the images, and the points seen in them.

use crate::bundle::{Node, Prior, RIG, Rig};
use crate::geometry::{M2, M23, Nanos, Pose, V2, V3, seconds};
use crate::image::Pyramid;
use crate::motion::{Step, Stretch};
use crate::patch::Look;
use std::collections::BTreeMap;
use std::sync::Arc;

pub type KeyId = u32;
pub type PointId = u32;
/// Ids are given in order: to tell them apart quickly nothing better is needed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Plain(u64);

impl std::hash::Hasher for Plain {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u32(*b as u32));
    }

    fn write_u32(&mut self, id: u32) {
        self.0 = (self.0.rotate_left(5) ^ id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

pub type ById = std::hash::BuildHasherDefault<Plain>;

/// Instead of a key, for the points that do not depend on any.
pub const NONE: KeyId = 0;

/// Where a point was seen in an image, and how well each direction is known.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub px: V2,
    pub trust: M2,
}

/// What the sensors said since the key before.
#[derive(Clone, Debug)]
pub struct Past {
    pub from: KeyId,
    pub steps: Arc<Vec<Step>>,
    /// What separated the two sensors when the steps were made.
    pub skew: f64,
    pub stretch: Stretch,
}

/// An image that is kept.
#[derive(Clone, Debug)]
pub struct Key {
    /// Of its pose.
    pub t: Nanos,
    pub node: Node,
    pub pyramid: Arc<Pyramid>,
    /// Points seen in it, apart from those it is the host of.
    pub seen: BTreeMap<PointId, Spot>,
    pub past: Option<Past>,
    /// What was known of its movement when it was taken.
    pub prior: Option<Prior>,
}

/// How a point looks from one of the keys.
#[derive(Clone, Debug)]
pub struct Face {
    pub key: KeyId,
    pub look: Arc<Look>,
    /// The camera it was seen with, if the key is not kept any more.
    pub eye: Option<Pose>,
}

impl Face {
    pub fn eye<'a>(&self, rig: &Rig, node_of: impl Fn(KeyId) -> Option<&'a Node>) -> Option<Pose> {
        self.eye.or_else(|| Some(node_of(self.key)?.eye(rig, rig.part(&self.look.px))))
    }
}

/// How it went with a point in the last images it was looked for in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    /// Times it was looked for, and found where it should be.
    pub tried: u32,
    pub found: u32,
    /// Times it was there, but somewhere else.
    pub strayed: u32,
}

impl Tally {
    /// Images after which the ones before start to be forgotten.
    const MEMORY: u32 = 240;

    pub fn add(&mut self, other: Tally) {
        self.tried += other.tried;
        self.found += other.found;
        self.strayed += other.strayed;
        while self.tried > Self::MEMORY {
            (self.tried, self.found, self.strayed) = (self.tried / 2, self.found / 2, self.strayed / 2);
        }
    }

    /// It moves on its own, as what a screen shows and people do, or there are
    /// others like it next to it.
    pub fn restless(&self) -> bool {
        self.strayed >= 3 && self.strayed * 3 > self.found
    }
}

/// A point of the room, on the ray of a pixel of its host.
#[derive(Clone, Debug)]
pub struct Point {
    /// Or `NONE`: then it is where it is.
    pub host: KeyId,
    pub px: V2,
    /// One over the distance from the plane of the camera, and its typical error.
    pub near: f64,
    pub blur: f64,
    /// In the world. Follows from the others.
    pub at: V3,
    /// The camera it was seen from, when its host is not kept.
    pub eye: V3,
    pub faces: Arc<Vec<Face>>,
    /// The keys it was seen in, apart from the host.
    pub seen: Vec<KeyId>,
    /// How many they were, when they are not kept.
    pub known: u32,
    pub tally: Tally,
    /// The surface it is on, if known: the direction it faces.
    pub normal: Option<V3>,
}

impl Point {
    /// Its distance is known well enough to say where the phone is.
    pub fn settled(&self) -> bool {
        self.blur < SETTLED * self.near
    }
}

/// The error a distance can have, in parts of it, to be taken as known.
pub const SETTLED: f64 = 0.04;

#[derive(Clone, Debug)]
pub struct Map {
    pub rig: Rig,
    pub keys: BTreeMap<KeyId, Key>,
    pub points: BTreeMap<PointId, Point>,
    /// What the gyroscope and the accelerometer were adding on their own.
    pub offs: (V3, V3),
    /// How sure each number of the rig was when it was finished: its typical error.
    pub doubts: [f64; RIG],
    next_key: KeyId,
    next_point: PointId,
}

impl Map {
    pub fn new(rig: Rig) -> Map {
        Map { rig, keys: BTreeMap::new(), points: BTreeMap::new(), offs: Default::default(), doubts: [0.0; RIG], next_key: 0, next_point: 0 }
    }

    pub fn add_key(&mut self, key: Key) -> KeyId {
        self.next_key += 1;
        self.keys.insert(self.next_key, key);
        self.next_key
    }

    pub fn add_point(&mut self, mut point: Point) -> PointId {
        self.next_point += 1;
        point.at = self.place(&point);
        self.points.insert(self.next_point, point);
        self.next_point
    }

    /// Puts back a point that was kept somewhere, with the id it had.
    pub fn restore(&mut self, id: PointId, point: Point) {
        self.next_point = self.next_point.max(id);
        self.points.insert(id, point);
    }

    /// Where a point is, from its host.
    pub fn place(&self, point: &Point) -> V3 {
        let Some(key) = self.keys.get(&point.host) else { return point.at };
        let eye = key.node.eye(&self.rig, self.rig.part(&point.px));
        eye.out(&(self.rig.camera.ray(&point.px) / point.near))
    }

    /// It was seen for long enough to know that it stays where it is.
    pub fn senior(&self, point: &Point) -> bool {
        if point.host == NONE {
            return true;
        }
        let ends = |all: (KeyId, KeyId), k: &KeyId| (all.0.min(*k), all.1.max(*k));
        let (first, last) = point.seen.iter().fold((point.host, point.host), ends);
        let time = |k: &KeyId| self.keys.get(k).map(|k| k.t);
        point.settled() && point.seen.len() >= 3 && time(&first).zip(time(&last)).is_some_and(|(a, b)| seconds(a, b) > 1.0)
    }

    /// To be called when the keys or the distances changed.
    pub fn refresh(&mut self) {
        let places: Vec<V3> = self.points.values().map(|p| self.place(p)).collect();
        self.points.values_mut().zip(places).for_each(|(p, at)| p.at = at);
    }

    /// Notes that a point was seen in a key.
    pub fn see(&mut self, key: KeyId, point: PointId, spot: Spot) {
        let (Some(k), Some(p)) = (self.keys.get_mut(&key), self.points.get_mut(&point)) else { return };
        if p.host != key && k.seen.insert(point, spot).is_none() {
            p.seen.push(key);
        }
    }

    pub fn unsee(&mut self, key: KeyId, point: PointId) {
        if let Some(k) = self.keys.get_mut(&key) {
            k.seen.remove(&point);
        }
        if let Some(p) = self.points.get_mut(&point) {
            p.seen.retain(|k| *k != key);
        }
    }

    /// Takes a key out. The points it was the host of go to another one that saw
    /// them, and stay where they are.
    pub fn forget_key(&mut self, id: KeyId) {
        let Some(key) = self.keys.remove(&id) else { return };
        for point in key.seen.keys() {
            if let Some(p) = self.points.get_mut(point) {
                p.seen.retain(|k| *k != id);
            }
        }
        let hosted: Vec<PointId> = self.points.iter().filter(|(_, p)| p.host == id).map(|(i, _)| *i).collect();
        for point in hosted {
            let p = &self.points[&point];
            // The closest one: its rays cross the most pixels per meter.
            let next = p.seen.iter().filter_map(|k| Some((*k, self.keys[k].node.glimpse(&self.rig, &p.at)?))).min_by(|a, b| a.1.depth.total_cmp(&b.1.depth));
            let Some((host, glimpse)) = next.filter(|n| self.rig.camera.sees(&n.1.px, 0.0)) else {
                self.forget_point(point);
                continue;
            };
            let p = self.points.get_mut(&point).unwrap();
            let near = 1.0 / glimpse.depth;
            (p.host, p.px, p.blur, p.near) = (host, glimpse.px, p.blur * near / p.near, near);
            p.seen.retain(|k| *k != host);
            self.keys.get_mut(&host).unwrap().seen.remove(&point);
        }
        for p in self.points.values_mut() {
            if p.faces.iter().any(|f| f.key == id && f.eye.is_none()) {
                for face in Arc::make_mut(&mut p.faces).iter_mut().filter(|f| f.key == id && f.eye.is_none()) {
                    face.eye = Some(key.node.eye(&self.rig, self.rig.part(&face.look.px)));
                }
            }
        }
    }

    /// Takes a key out, and leaves the points it was the host of where they are
    /// for good.
    pub fn settle_key(&mut self, id: KeyId) {
        let Some(key) = self.keys.remove(&id) else { return };
        let rig = self.rig;
        for p in self.points.values_mut() {
            p.seen.retain(|k| *k != id);
            if p.host == id {
                p.eye = key.node.eye(&rig, rig.part(&p.px)).at;
                p.host = NONE;
            }
            if p.faces.iter().any(|f| f.key == id && f.eye.is_none()) {
                for face in Arc::make_mut(&mut p.faces).iter_mut().filter(|f| f.key == id && f.eye.is_none()) {
                    face.eye = Some(key.node.eye(&rig, rig.part(&face.look.px)));
                }
            }
        }
    }

    pub fn forget_point(&mut self, id: PointId) {
        if let Some(p) = self.points.remove(&id) {
            for key in p.seen {
                if let Some(k) = self.keys.get_mut(&key) {
                    k.seen.remove(&id);
                }
            }
        }
    }

    /// What is needed to follow the phone.
    pub fn view(&self) -> View {
        let marks: Vec<Landmark> = self
            .points
            .iter()
            .map(|(id, p)| {
                let eye = self.keys.get(&p.host).map_or(p.eye, |k| k.node.eye(&self.rig, self.rig.part(&p.px)).at);
                let luck = (p.tally.found + 3) as f32 / (p.tally.tried + 3) as f32;
                let known = p.known.max(p.seen.len() as u32) as f32;
                Landmark { id: *id, at: p.at, eye, near: p.near, blur: p.blur, faces: p.faces.clone(), normal: p.normal, worth: luck * (1.0 - (-0.35 * known).exp()), settled: p.settled(), senior: self.senior(p) }
            })
            .collect();
        View::new(self.rig, self.keys.iter().map(|(id, k)| (*id, k.node)).collect(), marks)
    }
}

/// A point, as needed to follow the phone.
#[derive(Clone, Debug)]
pub struct Landmark {
    pub id: PointId,
    pub at: V3,
    /// The camera it was first seen from.
    pub eye: V3,
    pub near: f64,
    pub blur: f64,
    pub faces: Arc<Vec<Face>>,
    pub normal: Option<V3>,
    /// From 0 to 1: how useful it has been.
    pub worth: f32,
    pub settled: bool,
    pub senior: bool,
}

impl Landmark {
    /// Where it is if its distance is another.
    pub fn with(&self, near: f64) -> V3 {
        self.eye + (self.at - self.eye) * (self.near / near)
    }
}

/// The map at a moment, for who follows the phone meanwhile it goes on changing.
#[derive(Clone, Debug)]
pub struct View {
    pub rig: Rig,
    pub nodes: BTreeMap<KeyId, Node>,
    /// In the order of their ids.
    pub marks: Vec<Landmark>,
    /// The same, with only what it takes to choose which ones to look for: those
    /// that promise the most first.
    pub sketches: Vec<Sketch>,
    /// From where each of their faces was seen.
    eyes: Vec<[f32; 3]>,
}

/// A point, in a few bytes that are next to those of the others: a map has thousands
/// of them, and with each image all have to be gone through.
#[derive(Clone, Copy, Debug)]
pub struct Sketch {
    pub at: [f32; 3],
    pub promise: f32,
    /// Its place in the list of marks.
    pub index: u32,
    /// Where its faces begin in the list of eyes, and how many they are.
    first: u32,
    count: u16,
    pub settled: bool,
}

impl View {
    pub fn new(rig: Rig, nodes: BTreeMap<KeyId, Node>, marks: Vec<Landmark>) -> View {
        let mut eyes = Vec::new();
        let small = |v: V3| [v.x as f32, v.y as f32, v.z as f32];
        let mut sketches: Vec<Sketch> = marks
            .iter()
            .enumerate()
            .map(|(i, mark)| {
                let first = eyes.len() as u32;
                // One that is not known is never the nearest.
                eyes.extend(mark.faces.iter().map(|f| f.eye.map(|e| e.at).or_else(|| Some(nodes.get(&f.key)?.pose.out(&rig.mount.at))).map_or([f32::NAN; 3], small)));
                let promise = mark.worth + if mark.settled { 0.5 } else { 0.0 };
                Sketch { at: small(mark.at), promise, index: i as u32, first, count: mark.faces.len() as u16, settled: mark.settled }
            })
            .collect();
        sketches.sort_by(|a, b| b.promise.total_cmp(&a.promise));
        View { rig, nodes, marks, sketches, eyes }
    }

    /// As [`best_face`], for one of the sketches: `at` is where it is now. Only
    /// if it is less than `most` apart.
    pub fn best_face(&self, sketch: &Sketch, at: &[f32; 3], eye: &[f32; 3], most: f32) -> Option<(u32, f32)> {
        let to = |eye: &[f32; 3]| [eye[0] - at[0], eye[1] - at[1], eye[2] - at[2]];
        let dot = |a: &[f32; 3], b: &[f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let now = to(eye);
        let far = dot(&now, &now);
        let mut best = (u32::MAX, most);
        for (i, face) in self.eyes[sketch.first as usize..][..sketch.count as usize].iter().enumerate() {
            let then = to(face);
            let size = dot(&then, &then);
            let cos = (dot(&now, &then) / (far * size).sqrt()).clamp(-1.0, 1.0);
            // An angle is never less than the straight line between its ends, which
            // takes much less to find out.
            let least = best.1 * 0.7;
            if 2.0 - 2.0 * cos > least * least {
                continue;
            }
            let apart = cos.acos() / 0.7 + (far / size).log2().abs() * 0.3;
            if apart < best.1 {
                best = (i as u32, apart);
            }
        }
        (best.0 != u32::MAX).then_some(best)
    }
}

/// How steps in the image of now become steps in the image of a face, taken by a
/// camera at `eye`, for a small flat surface at `at` that looks to `normal` (by default, to the face).
pub fn warp(rig: &Rig, eye: &Pose, at: &V3, normal: Option<&V3>, now: &M23) -> Option<M2> {
    let (_, by_seen) = rig.camera.project_with(&eye.local(at))?;
    let theirs = by_seen * eye.turn.transpose();
    let normal = normal.copied().unwrap_or((eye.at - at).normalize());
    let side = normal.cross(&if normal.z.abs() < 0.8 { V3::z() } else { V3::x() }).normalize();
    let up = normal.cross(&side);
    let steps = |by: &M23| M2::from_columns(&[by * side, by * up]);
    Some(steps(&theirs) * steps(now).try_inverse()?)
}

/// The face that looks the most like what is seen from `eye`, and how
/// different it is: 1 is about as much as can be compared.
pub fn best_face<'a>(rig: &Rig, node_of: impl Fn(KeyId) -> Option<&'a Node>, faces: &[Face], at: &V3, eye: &V3) -> Option<(usize, f64)> {
    let now = eye - at;
    let far = now.norm();
    let mut best: Option<(usize, f64)> = None;
    for (i, face) in faces.iter().enumerate() {
        let then = match (face.eye, node_of(face.key)) {
            (Some(eye), _) => eye.at,
            (None, Some(node)) => node.pose.out(&rig.mount.at),
            _ => continue,
        } - at;
        let size = then.norm();
        let angle = (now.dot(&then) / (far * size)).clamp(-1.0, 1.0).acos();
        let apart = angle / 0.7 + (far / size).log2().abs() * 0.6;
        if best.is_none_or(|b| apart < b.1) {
            best = Some((i, apart));
        }
    }
    best
}
