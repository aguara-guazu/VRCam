//! Builds the map: decides what to keep of each key, finds new points, and
//! makes everything agree.

use crate::bundle::{Bundle, Freedom, Link, Mark, Node, Prior, RIG, Report, Rig, Sight, UNKNOWN, WORLD, later};
use crate::filter::{Filter, Seen, State, less};
use crate::geometry::{Nanos, Pose, V2, V3, log, seconds, tidy, yaw};
use crate::hands::{HANDS, shared};
use crate::image::{Cells, corners, up};
use crate::map::{Face, Key, KeyId, Map, NONE, Past, Point, PointId, Spot, Tally, best_face, warp};
use crate::motion::{Noise, Step, Stretch};
use crate::patch::{Look, find};
use crate::track::{Frame, ODD, SENIORS};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Squares, in pixels of an image 640 wide, with one new point each.
const CELL: usize = 32;
/// The least detail of a new point in each size of the image, in gray levels per
/// pixel. The small ones are only for where the large ones have nothing: a plain
/// wall, or an image that is not sharp. They have less noise, too.
const DETAIL: [f32; 3] = [3.0, 2.0, 1.6];
/// The last keys, that go on changing with each new one.
const RECENT: usize = 16;
/// Keys after which the camera of a phone never used before is known well enough.
const LEARNED: usize = 40;
/// Pixels that what was seen long before has to be off for everything to be made
/// to agree at once.
const BACK: f64 = 1.5;
/// Keys that see a point beyond which one more says little.
const ENOUGH: usize = 5;
/// Keys that are kept next to a finished map, at most.
const BESIDE: usize = 90;
/// How far the camera may go from how it was when the map was finished, in times what
/// was expected.
const STRANGE: f64 = 2.0;
/// Seconds that a place where something moved is left alone, twice as many each
/// time that something moves there again; how far around it, in pixels of an image
/// 640 wide; and seconds after which it is as any other.
const ALONE: f64 = 20.0;
const AROUND: f64 = 42.0;
const FORGOTTEN: f64 = 900.0;

/// A place where a point moved on its own.
#[derive(Clone, Copy, Debug)]
pub struct Restless {
    pub at: V3,
    t: Nanos,
    /// Seconds from then on that it is left alone.
    alone: f64,
}

/// The last key, before and after making everything agree.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub before: Node,
    pub after: Node,
}

impl Shift {
    /// How everything around moved.
    pub fn by(&self) -> Pose {
        self.after.pose * self.before.pose.inverse()
    }

    /// Another moment near that one, with what was learned.
    pub fn apply(&self, node: &Node) -> Node {
        let by = self.by();
        Node {
            pose: by * node.pose,
            speed: by.turn * (node.speed - self.before.speed) + self.after.speed,
            gyro_off: node.gyro_off + self.after.gyro_off - self.before.gyro_off,
            accel_off: node.accel_off + self.after.accel_off - self.before.accel_off,
            ..*node
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mapper {
    pub map: Map,
    /// What the rig was thought to be before looking at anything, and how far from
    /// that it is expected to be.
    pub guess: Rig,
    /// The camera when the map was finished, and how far from that it is expected.
    learned: (Rig, [f64; RIG]),
    pub spread: [f64; RIG],
    pub noise: Noise,
    /// The last key, or `NONE` if the next one has nothing before it.
    pub last: KeyId,
    /// The map is finished: what is new is put next to it, but does not move it.
    pub finished: bool,
    /// What the sensors were adding on their own when it was finished.
    pub gyro_off: V3,
    pub accel_off: V3,
    /// Whether everything agrees, or there is still something to do about it.
    agreed: bool,
    pub report: Report,
    /// The typical error of the size of the map, in parts of it.
    pub doubt: f64,
    /// Times that it came back to where it had been.
    pub loops: usize,
    pub restless: Vec<Restless>,
    /// Keys let go since what they said of the camera was last written down.
    gone: usize,
    /// Seconds spent, and times, in: new points, some keys, all of them, the rest.
    pub spent: [(f64, usize); 4],
}

impl Mapper {
    pub fn new(rig: Rig, guess: Rig, spread: [f64; RIG], noise: Noise) -> Mapper {
        Mapper { map: Map::new(rig), guess, learned: (guess, spread), spread, noise, last: NONE, finished: false, gyro_off: V3::zeros(), accel_off: V3::zeros(), agreed: true, report: Report::default(), doubt: f64::INFINITY, loops: 0, restless: Vec::new(), gone: 0, spent: Default::default() }
    }

    /// For a map that is finished.
    pub fn known(map: Map, noise: Noise) -> Mapper {
        let (gyro_off, accel_off) = map.offs;
        let mapper = Mapper::new(map.rig, map.rig, later(&map.doubts), noise);
        Mapper { map, finished: true, gyro_off, accel_off, doubt: 0.0, ..mapper }
    }

    /// The first image.
    pub fn begin(&mut self, frame: &Frame, prior: Prior) {
        self.last = self.map.add_key(Key { t: frame.t, node: frame.node, pyramid: frame.pyramid.clone(), seen: BTreeMap::new(), past: None, prior: Some(prior) });
        self.find_new(self.last);
    }

    /// Another image, with what the sensors said since the last one. `fresh` says
    /// whether what it knows of the distances comes from the map as it is now.
    pub fn add(&mut self, frame: &Frame, steps: Vec<Step>, prior: Option<Prior>, tallies: BTreeMap<PointId, Tally>, fresh: bool) -> Shift {
        self.judge(tallies, frame.t);
        let rig = self.map.rig;
        let stretch = Stretch::new(&steps, frame.node.gyro_off, frame.node.accel_off, &self.noise);
        let past = self.map.keys.contains_key(&self.last).then(|| Past { from: self.last, steps: Arc::new(steps), skew: self.map.rig.skew, stretch });
        let id = self.map.add_key(Key { t: frame.t, node: frame.node, pyramid: frame.pyramid.clone(), seen: BTreeMap::new(), past, prior });
        self.last = id;
        for hit in frame.hits.iter().filter(|h| h.odd < ODD) {
            self.map.see(id, hit.id, hit.spot);
            if let Some(p) = self.map.points.get_mut(&hit.id)
                && fresh
                && !p.settled()
            {
                (p.near, p.blur) = (hit.near, hit.blur);
            }
        }
        let clock = std::time::Instant::now();
        self.find_new(id);
        let mut mark = clock.elapsed().as_secs_f64();
        let mut spend = |spent: &mut [(f64, usize); 4], i: usize, from: f64| {
            mark = clock.elapsed().as_secs_f64();
            spent[i].0 += mark - from;
            spent[i].1 += 1;
            mark
        };
        let found = spend(&mut self.spent, 0, 0.0);
        let before = self.map.keys[&id].node;
        if let Some((pose, from)) = self.recall(id, 3) {
            self.loops += 1;
            self.bend(id, from, &pose);
        }
        self.agreed = false;
        if self.map.keys.len() < 2 * RECENT {
            // Few enough to do it all at once.
            let rounds = match self.map.keys.len() {
                _ if self.finished => 8,
                // The size of everything is far from right to begin with.
                0..10 => 60,
                _ => 20,
            };
            self.settle(|_| true, self.freedom(), rounds, || true);
            self.agreed = true;
            spend(&mut self.spent, 2, found);
        } else {
            let recent: BTreeSet<KeyId> = self.map.keys.keys().rev().take(RECENT).copied().collect();
            self.settle(|k| recent.contains(&k), Freedom::default(), 6, || true);
            spend(&mut self.spent, 1, found);
        }
        let settled = clock.elapsed().as_secs_f64();
        self.add_faces(id);
        self.clean();
        self.thin();
        if self.finished && self.map.keys.len() > BESIDE {
            self.let_go();
        }
        spend(&mut self.spent, 3, settled);
        self.shift(id, before, &rig)
    }

    /// What came of it for the phone, when the last key was at `before` and the camera
    /// was as in `rig`.
    fn shift(&self, id: KeyId, before: Node, rig: &Rig) -> Shift {
        if !self.finished {
            return Shift { before, after: self.map.keys[&id].node };
        }
        // The room does not move any more, and the phone follows it on its own. All that
        // changes is where in the phone the camera is: it goes on seeing from there.
        let pose = before.pose * rig.mount * self.map.rig.mount.inverse();
        let speed = pose.turn * before.pose.turn.tr_mul(&before.speed);
        Shift { before, after: Node { pose, speed, ..before } }
    }

    /// What can change when everything is made to agree.
    fn freedom(&self) -> Freedom {
        match self.map.keys.len() {
            0..=6 => Freedom::default(),
            _ if self.finished => Freedom::LATER,
            _ => Freedom::ALL,
        }
    }

    /// How sure each number of the camera is, with everything that is there.
    fn rig_doubt(&self) -> [f64; RIG] {
        self.gather(&|_| true, self.freedom()).0.rig_doubt()
    }

    /// Goes on making everything agree, a few rounds more, meanwhile `go` says so.
    /// `None` when there is nothing left to do.
    pub fn refine(&mut self, rounds: usize, go: impl FnMut() -> bool) -> Option<Shift> {
        let id = *self.map.keys.keys().next_back()?;
        if self.agreed {
            return None;
        }
        let clock = std::time::Instant::now();
        let (before, rig) = (self.map.keys[&id].node, self.map.rig);
        self.settle(|_| true, self.freedom(), rounds, go);
        self.agreed = self.report.settled;
        self.spent[2].0 += clock.elapsed().as_secs_f64();
        self.spent[2].1 += 1;
        Some(self.shift(id, before, &rig))
    }

    /// Notes how it went with the points, and lets go of those that move on their
    /// own: where they were there will be others that do.
    fn judge(&mut self, tallies: BTreeMap<PointId, Tally>, t: Nanos) {
        self.restless.retain(|r| seconds(r.t, t) < FORGOTTEN);
        for (id, tally) in tallies {
            let Some(p) = self.map.points.get_mut(&id) else { continue };
            p.tally.add(tally);
            if p.tally.restless() {
                let (at, near) = (p.at, 0.08 / p.near);
                let (old, others): (Vec<Restless>, Vec<Restless>) = self.restless.iter().partition(|r| seconds(r.t, t) > r.alone && (r.at - at).norm() < near);
                let before = old.iter().map(|r| r.alone).fold(ALONE / 2.0, f64::max);
                self.restless = others;
                self.restless.push(Restless { at, t, alone: 2.0 * before });
                self.map.forget_point(id);
            }
        }
    }

    /// The same places, for a map that begins again in `at`.
    pub fn restless_from(&self, at: &V3) -> Vec<Restless> {
        let Some(last) = self.map.keys.values().next_back() else { return Vec::new() };
        self.restless.iter().map(|r| Restless { at: r.at + at - last.node.pose.at, ..*r }).collect()
    }

    /// New points where the key has none.
    fn find_new(&mut self, id: KeyId) {
        let rig = self.map.rig;
        let key = &self.map.keys[&id];
        let (w, h) = (rig.camera.width as usize, rig.camera.height as usize);
        let cells = Cells::new(w, h, (CELL * w / 640).max(8));
        let mut taken = vec![false; cells.count()];
        // How far away the things that are seen are.
        let mut known: Vec<(V2, f64)> = Vec::new();
        // Those that stay where they are, and where others did not.
        let mut steady: Vec<V2> = Vec::new();
        let eye = key.node.eye(&rig, 0.5);
        for (point, spot) in &key.seen {
            taken[cells.of(&spot.px)] = true;
            let p = &self.map.points[point];
            let depth = eye.local(&p.at).z;
            if p.blur < 0.2 * p.near && depth > 0.05 {
                known.push((spot.px, 1.0 / depth));
            }
            if self.map.senior(p) {
                steady.push(spot.px);
            }
        }
        // To try one of those again there has to be enough to judge it by.
        let sure = steady.len() >= SENIORS;
        let restless: Vec<V2> = self.restless.iter().filter(|r| !sure || seconds(r.t, key.t) < r.alone).filter_map(|r| Some(key.node.glimpse(&rig, &r.at)?.px)).collect();
        let around_it = |some: &[V2], px: &V2| some.iter().filter(|p| (*p - px).norm() < AROUND * w as f64 / 640.0).count();
        let pyramid = key.pyramid.clone();
        let mut places = Vec::new();
        for (level, least) in DETAIL.into_iter().enumerate() {
            let Some(image) = pyramid.levels.get(level) else { break };
            let cells = Cells::new(image.width, image.height, cells.size >> level);
            for corner in corners(image, &cells, &taken, least) {
                taken[cells.of(&corner.px)] = true;
                places.push(up(&corner.px, level));
            }
        }
        let mut new = Vec::new();
        for px in places {
            let moved = around_it(&restless, &px);
            if moved >= 2 && moved > around_it(&steady, &px) {
                continue;
            }
            let (near, blur) = around(&known, &px, w as f64);
            let Some(look) = Look::take(&pyramid, px, self.map.keys[&id].node.streak_at(&rig, &px, near)) else { continue };
            let point = Point {
                host: id,
                px,
                near,
                blur,
                at: V3::zeros(),
                eye: V3::zeros(),
                faces: Arc::new(vec![Face { key: id, look: Arc::new(look), eye: None }]),
                seen: Vec::new(),
                known: 0,
                tally: Tally::default(),
                normal: None,
            };
            new.push(self.map.add_point(point));
        }
        // The keys before may have seen them as well.
        let others: Vec<KeyId> = self.map.keys.keys().rev().skip(1).take(12).step_by(2).copied().collect();
        for point in new {
            self.look_back(point, &others);
        }
    }

    /// Looks for a new point in other keys, and so finds its distance.
    fn look_back(&mut self, id: PointId, keys: &[KeyId]) {
        for key in keys {
            let point = &self.map.points[&id];
            let top = if point.blur > 0.1 * point.near { 3 } else { 2 };
            let Some((spot, alike)) = self.seek(point, *key, top) else { continue };
            if alike < 0.8 {
                continue;
            }
            let mut spots: Vec<(KeyId, Spot)> = point.seen.iter().map(|k| (*k, self.map.keys[k].seen[&id])).collect();
            spots.push((*key, spot));
            let Some((near, blur, odd)) = self.distance(point, &spots) else { continue };
            if odd > ODD {
                continue;
            }
            self.map.see(*key, id, spot);
            let at = {
                let p = self.map.points.get_mut(&id).unwrap();
                (p.near, p.blur) = (near, blur);
                p.clone()
            };
            let at = self.map.place(&at);
            self.map.points.get_mut(&id).unwrap().at = at;
        }
    }

    /// Looks in a key for what was seen long before, and should be in it. When it
    /// is in it, but not in its place, as when the phone comes back from a long way,
    /// says where the key is then, and which was the last one that saw the same.
    fn recall(&mut self, id: KeyId, top: usize) -> Option<(Pose, KeyId)> {
        let rig = self.map.rig;
        let key = &self.map.keys[&id];
        let node = key.node;
        // Those of a finished map are always old.
        let recent = self.map.keys.keys().rev().nth(RECENT).copied().unwrap_or(NONE + 1);
        let (w, h) = (rig.camera.width as usize, rig.camera.height as usize);
        let cells = Cells::new(w, h, (2 * CELL * w / 640).max(16));
        let mut best: Vec<Vec<(usize, PointId)>> = vec![Vec::new(); cells.count()];
        let eye = node.eye(&rig, 0.5);
        for (point, p) in &self.map.points {
            if !p.settled() || p.host >= recent || key.seen.contains_key(point) || p.seen.iter().any(|k| *k >= recent) {
                continue;
            }
            let at = eye.local(&p.at);
            if at.z < 0.08 || at.xy().norm_squared() > (1.2 * at.z).powi(2) {
                continue;
            }
            let Some(glimpse) = node.glimpse(&rig, &p.at).filter(|g| rig.camera.sees(&g.px, 9.0)) else { continue };
            best[cells.of(&glimpse.px)].push((p.seen.len().max(p.known as usize), *point));
        }
        let (mut seen, mut spots, mut far) = (Vec::new(), Vec::new(), Vec::new());
        for cell in &mut best {
            cell.sort_unstable_by(|a, b| b.cmp(a));
            for (_, point) in cell.iter().take(3) {
                let p = &self.map.points[point];
                let Some((spot, alike)) = self.seek(p, id, top) else { continue };
                if alike < 0.8 {
                    continue;
                }
                let trust = less(&less(&spot.trust, &V2::new(0.7, 0.0)), &V2::new(0.0, 0.7));
                far.push(node.glimpse(&rig, &p.at).map_or(0.0, |g| (g.px - spot.px).norm()));
                seen.push(Seen { at: p.at, vague: V3::zeros(), px: spot.px, trust, weight: 1.0 });
                spots.push((*point, spot));
            }
        }
        if seen.len() < 10 {
            return None;
        }
        // They count if one place of the phone explains most of them.
        let state = State { t: key.t, pose: node.pose, speed: node.speed, gyro_off: node.gyro_off, accel_off: node.accel_off };
        let mut filter = Filter::new(state, [0.03, 0.1, 1.0e-3, 1.0e-5, 1.0e-5], self.noise, rig.gravity);
        let odd = filter.correct(&rig, &node, &seen);
        let good: Vec<usize> = (0..odd.len()).filter(|i| odd[*i] < ODD).collect();
        if good.len() < 10 || good.len() * 2 < seen.len() {
            return None;
        }
        let mut far: Vec<f64> = good.iter().map(|i| far[*i]).collect();
        let points = good.iter().map(|i| &self.map.points[&spots[*i].0]);
        let mut last: Vec<KeyId> = points.map(|p| p.seen.iter().copied().fold(p.host, KeyId::max)).collect();
        good.iter().for_each(|i| self.map.see(id, spots[*i].0, spots[*i].1));
        let middle = far.len() / 2;
        (*far.select_nth_unstable_by(middle, f64::total_cmp).1 > BACK).then(|| (filter.now.pose, *last.select_nth_unstable(middle).1))
    }

    /// Takes a key to where it is, and those between it and `from` with it: what was
    /// wrong was so little by little, so each one goes as far as its time says. From
    /// there on, everything can be made to agree.
    fn bend(&mut self, id: KeyId, from: KeyId, to: &Pose) {
        let (now, end) = (self.map.keys[&id].node.pose, self.map.keys[&id].t);
        let Some(start) = self.map.keys.get(&from).or(self.map.keys.values().next()).map(|k| k.t) else { return };
        let time = seconds(start, end).max(0.1);
        // How it leans is known well: the sensors say it.
        let (angle, far) = (log(&(to.turn * now.turn.transpose())).z, to.at - now.at);
        for key in self.map.keys.range_mut(from + 1..=id).map(|k| k.1) {
            let part = (seconds(start, key.t) / time).clamp(0.0, 1.0);
            let (turn, node) = (yaw(angle * part), &mut key.node);
            node.pose = Pose::new(tidy(&(turn * node.pose.turn)), turn * (node.pose.at - now.at) + now.at + far * part);
            node.speed = turn * node.speed + far / time;
        }
        self.map.refresh();
    }

    /// Makes the map as good as it can be, which takes a while: looks again for
    /// every point in every key that should see it, and makes everything agree,
    /// `rounds` times. `tell` is told how much of it is done, from 0 to 1.
    pub fn finish(&mut self, rounds: usize, mut tell: impl FnMut(f32)) {
        const MOST: usize = 20;
        for round in 0..rounds {
            let keys: Vec<KeyId> = self.map.keys.keys().copied().collect();
            for (i, some) in keys.chunks(4 * HANDS).enumerate() {
                let found = shared(some, 1, |id| self.review(*id, if round == 0 { 2 } else { 1 }));
                for (id, found) in some.iter().zip(found) {
                    for (point, spot) in found {
                        self.map.unsee(*id, point);
                        self.map.see(*id, point, spot);
                    }
                }
                tell((round as f32 + 0.3 * ((i + 1) * 4 * HANDS) as f32 / keys.len() as f32).min(round as f32 + 0.3) / rounds as f32);
            }
            let mut done = 0;
            self.settle(|_| true, self.freedom(), MOST, || {
                done += 1;
                tell((round as f32 + 0.3 + 0.7 * (done as f32 / MOST as f32).min(1.0)) / rounds as f32);
                true
            });
            self.sharpen();
        }
        self.agreed = true;
    }

    /// The map stays as it is from now on: only its points are kept, each one in
    /// its place.
    pub fn close(&mut self) {
        if !self.map.keys.is_empty() {
            self.map.doubts = self.rig_doubt();
        }
        self.finished = true;
        let useless: Vec<PointId> = self.map.points.iter().filter(|(_, p)| p.host != NONE && (!p.settled() || p.seen.len() < 3)).map(|(id, _)| *id).collect();
        useless.into_iter().for_each(|id| self.map.forget_point(id));
        for p in self.map.points.values_mut() {
            p.known = p.known.max(p.seen.len() as u32);
        }
        if let Some(last) = self.map.keys.values().next_back() {
            self.map.offs = (last.node.gyro_off, last.node.accel_off);
            (self.gyro_off, self.accel_off) = self.map.offs;
        }
        let keys: Vec<KeyId> = self.map.keys.keys().copied().collect();
        keys.into_iter().for_each(|id| self.map.settle_key(id));
        self.last = NONE;
        self.doubt = self.doubt.min(0.004);
        (self.guess, self.spread) = (self.map.rig, later(&self.map.doubts));
        self.learned = (self.guess, self.spread);
    }

    /// With the map finished, lets go of the oldest of the keys that came later.
    fn let_go(&mut self) {
        let Some((&id, _)) = self.map.keys.iter().next() else { return };
        let doubtful: Vec<PointId> = self.map.points.iter().filter(|(_, p)| p.host == id && (!p.settled() || p.seen.len() < 3)).map(|(id, _)| *id).collect();
        doubtful.into_iter().for_each(|id| self.map.forget_point(id));
        for p in self.map.points.values_mut().filter(|p| p.host == id) {
            p.known = p.seen.len() as u32;
        }
        self.gone += 1;
        if self.gone >= BESIDE {
            // All of them are others by now: this is what the ones before knew.
            (self.guess, self.spread, self.gone) = (self.map.rig, later(&self.rig_doubt()), 0);
        }
        self.map.settle_key(id);
        // What it knew of the sensors goes on in the next one.
        if let Some(next) = self.map.keys.values_mut().next() {
            alone(next);
        }
    }

    /// Looks again in a key for the points that it should see.
    fn review(&self, id: KeyId, top: usize) -> Vec<(PointId, Spot)> {
        let rig = self.map.rig;
        let key = &self.map.keys[&id];
        let node = key.node;
        let (w, h) = (rig.camera.width as usize, rig.camera.height as usize);
        let cells = Cells::new(w, h, (CELL * w / 640).max(8));
        let mut best: Vec<Vec<(usize, PointId, V2)>> = vec![Vec::new(); cells.count()];
        let eye = node.eye(&rig, 0.5);
        for (point, p) in self.map.points.iter().filter(|(_, p)| p.settled() && p.host != id) {
            let at = eye.local(&p.at);
            if at.z < 0.08 || at.xy().norm_squared() > (1.2 * at.z).powi(2) {
                continue;
            }
            let Some(glimpse) = node.glimpse(&rig, &p.at).filter(|g| rig.camera.sees(&g.px, 9.0)) else { continue };
            best[cells.of(&glimpse.px)].push((p.seen.len(), *point, glimpse.px));
        }
        let mut found = Vec::new();
        for cell in &mut best {
            cell.sort_unstable_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
            for (_, point, px) in cell.iter().take(3) {
                match self.seek(&self.map.points[point], id, top) {
                    Some((spot, alike)) if alike > 0.75 && (spot.px - px).norm() < 4.0 => found.push((*point, spot)),
                    _ => {}
                }
            }
        }
        found
    }

    /// Takes the looks again from where the points are now known to be.
    fn sharpen(&mut self) {
        let rig = self.map.rig;
        let mut new = Vec::new();
        for (id, p) in &self.map.points {
            for (i, face) in p.faces.iter().enumerate().filter(|(_, f)| f.key != p.host) {
                let Some(key) = self.map.keys.get(&face.key) else { continue };
                let Some(glimpse) = key.node.glimpse(&rig, &p.at) else { continue };
                if (glimpse.px - face.look.px).norm() < 1.5
                    && let Some(look) = Look::take(&key.pyramid, glimpse.px, glimpse.streak)
                {
                    new.push((*id, i, Arc::new(look)));
                }
            }
        }
        for (id, i, look) in new {
            Arc::make_mut(&mut self.map.points.get_mut(&id).unwrap().faces)[i].look = look;
        }
    }

    /// Looks for a point in a key.
    fn seek(&self, point: &Point, id: KeyId, top: usize) -> Option<(Spot, f32)> {
        let rig = &self.map.rig;
        let key = &self.map.keys[&id];
        let glimpse = key.node.glimpse(rig, &point.at).filter(|g| rig.camera.sees(&g.px, 9.0))?;
        // A look compared with the image it was taken from says nothing.
        let (face, apart) = best_face(rig, |k| self.map.keys.get(&k).filter(|_| k != id).map(|k| &k.node), &point.faces, &point.at, &glimpse.eye.at)?;
        if apart > 1.4 {
            return None;
        }
        let face = &point.faces[face];
        let eye = face.eye(rig, |k| self.map.keys.get(&k).map(|k| &k.node))?;
        let warp = warp(rig, &eye, &point.at, point.normal.as_ref(), &glimpse.by_world)?;
        let found = find(&face.look, &warp, &key.pyramid, glimpse.px, top, &glimpse.streak)?;
        Some((Spot { px: found.px, trust: found.trust }, found.alike))
    }

    /// The distance of a point from where it was seen, its typical error, and
    /// how odd the worst of the places is.
    fn distance(&self, point: &Point, spots: &[(KeyId, Spot)]) -> Option<(f64, f64, f64)> {
        let rig = &self.map.rig;
        let host = self.map.keys[&point.host].node.eye(rig, rig.part(&point.px));
        let ray = host.turn * rig.camera.ray(&point.px);
        let mut near = point.near;
        // What was thought before still counts, but little.
        let (first, trust_first) = (point.near, (point.blur * 2.0).powi(-2));
        let mut last = (0.0, f64::INFINITY);
        for _ in 0..8 {
            let at = host.at + ray / near;
            let (mut weight, mut pull, mut worst) = (trust_first, trust_first * (first - near), 0.0f64);
            for (key, spot) in spots {
                let g = self.map.keys[key].node.glimpse(rig, &at)?;
                let by = -g.by_world * ray / (near * near);
                let trust = less(&less(&spot.trust, &V2::new(0.5, 0.0)), &V2::new(0.0, 0.5));
                let miss = spot.px - g.px;
                let odd = miss.dot(&(trust * miss));
                worst = worst.max(odd);
                let w = trust / (1.0 + odd / 9.0);
                weight += by.dot(&(w * by));
                pull += by.dot(&(w * miss));
            }
            let step = (pull / weight).clamp(-0.4 * near, 0.6 * near);
            near = (near + step).clamp(0.02, 20.0);
            last = (weight.powf(-0.5), worst);
            if step.abs() < 1.0e-5 {
                break;
            }
        }
        Some((near, last.0, last.1))
    }

    /// The keys that are `free` with all the points they see, and the keys that see
    /// those: with it, where each key and each point is there.
    fn gather(&self, free: &impl Fn(KeyId) -> bool, freedom: Freedom) -> (Bundle, BTreeMap<KeyId, usize>, Vec<PointId>) {
        // Until the lens is known, what is seen is not worth as much.
        let sight = if self.spread[0] == UNKNOWN[0] && self.map.keys.len() < LEARNED { 0.4 } else { 0.0 };
        let sight = self.noise.sight.max(sight);
        let map = &self.map;
        let mut bundle = Bundle::new(map.rig, self.noise);
        bundle.guess = self.guess;
        bundle.spread = self.spread;
        bundle.free = freedom;
        // The points that the free keys see, and all the keys that see those.
        let mut points: BTreeSet<PointId> = BTreeSet::new();
        for key in map.keys.iter().filter(|(k, _)| free(**k)) {
            points.extend(key.1.seen.keys());
        }
        points.extend(map.points.iter().filter(|(_, p)| p.host != NONE && free(p.host) && !p.seen.is_empty()).map(|(id, _)| *id));
        let mut keys: BTreeSet<KeyId> = map.keys.keys().filter(|k| free(**k)).copied().collect();
        for id in &points {
            let p = &map.points[id];
            if p.host != NONE {
                keys.insert(p.host);
            }
            keys.extend(&p.seen);
        }
        // The one before the first free one holds the chain.
        if let Some(from) = keys.iter().find(|k| free(**k)).and_then(|k| map.keys[k].past.as_ref()).map(|p| p.from)
            && map.keys.contains_key(&from)
        {
            keys.insert(from);
        }
        let place: BTreeMap<KeyId, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        for (id, i) in &place {
            let key = &map.keys[id];
            bundle.nodes.push(Node { fixed: !free(*id), ..key.node });
            if let Some(past) = &key.past
                && free(*id)
                && let Some(from) = place.get(&past.from)
            {
                bundle.links.push(Link { from: *from, to: *i, stretch: past.stretch.clone(), skew: past.skew });
            }
            if let Some(prior) = key.prior
                && free(*id)
            {
                bundle.priors.push(Prior { node: *i, ..prior });
            }
        }
        let mut ids = Vec::with_capacity(points.len());
        for id in &points {
            let p = &map.points[id];
            let first = bundle.sights.len();
            bundle.sights.extend(p.seen.iter().map(|k| {
                let spot = map.keys[k].seen[id];
                Sight { node: place[k], px: spot.px, trust: less(&less(&spot.trust, &V2::new(sight, 0.0)), &V2::new(0.0, sight)) }
            }));
            let host = place.get(&p.host).copied().unwrap_or(WORLD);
            bundle.marks.push(Mark { host, at: p.at, px: p.px, near: p.near, blur: p.blur, known: None, fixed: host == WORLD, first, count: p.seen.len() });
            ids.push(*id);
        }
        (bundle, place, ids)
    }

    /// Makes the keys that are `free` agree, with all the points they see.
    pub fn settle(&mut self, free: impl Fn(KeyId) -> bool, freedom: Freedom, rounds: usize, go: impl FnMut() -> bool) {
        let (mut bundle, mut place, mut ids) = self.gather(&free, freedom);
        self.report = bundle.solve(rounds, go);
        if self.finished && freedom != Freedom::default() && self.strange(&bundle.rig) {
            // No camera leaves its phone. What was measured is wrong, as when an image
            // is not from the moment that it says: it is taken as it was.
            (bundle, place, ids) = self.gather(&free, Freedom::default());
            self.report = bundle.solve(rounds, || true);
        }
        let map = &mut self.map;
        if !self.finished && place.keys().all(|k| free(*k)) && self.doubt > 0.004 {
            // Halfway there, it says nothing.
            self.doubt = if self.report.settled { bundle.size_doubt() } else { f64::INFINITY };
        }

        map.rig = bundle.rig;
        for (id, i) in &place {
            let key = map.keys.get_mut(id).unwrap();
            let node = &bundle.nodes[*i];
            if node.fixed {
                continue;
            }
            key.node = *node;
            if let Some(past) = &mut key.past
                && let Some(from) = place.get(&past.from)
            {
                // Too far from where the sensors were added up: again.
                let from = &bundle.nodes[*from];
                let skew = bundle.rig.skew - past.skew;
                if (from.gyro_off - past.stretch.gyro_off).norm() > 0.002 || (from.accel_off - past.stretch.accel_off).norm() > 0.05 || (skew - past.stretch.skew).abs() > 5.0e-4 {
                    past.stretch = Stretch::skewed(&past.steps, from.gyro_off, from.accel_off, skew, &self.noise);
                }
            }
        }
        for (mark, id) in bundle.marks.iter().zip(&ids) {
            let p = map.points.get_mut(id).unwrap();
            (p.near, p.blur) = (mark.near, mark.blur);
            let at = bundle.place(mark);
            p.at = at;
            let odd: Vec<KeyId> = p.seen.iter().zip(&bundle.sights[mark.first..]).filter(|(_, s)| bundle.oddness(&at, s) > ODD).map(|(k, _)| *k).collect();
            odd.into_iter().for_each(|k| map.unsee(k, *id));
        }
        if place.len() < map.keys.len() || freedom != Freedom::default() {
            map.refresh();
        }
    }

    fn strange(&self, rig: &Rig) -> bool {
        rig.from(&self.learned.0).iter().zip(&self.learned.1).any(|(far, expected)| far.abs() > STRANGE * expected)
    }

    /// Keeps how the points look from here, when it is different.
    fn add_faces(&mut self, id: KeyId) {
        let rig = self.map.rig;
        let key = &self.map.keys[&id];
        let mut new = Vec::new();
        for (point, spot) in &key.seen {
            let p = &self.map.points[point];
            if !p.settled() || p.faces.len() >= 8 {
                continue;
            }
            let Some(glimpse) = key.node.glimpse(&rig, &p.at) else { continue };
            let Some((_, apart)) = best_face(&rig, |k| self.map.keys.get(&k).map(|k| &k.node), &p.faces, &p.at, &glimpse.eye.at) else { continue };
            let miss = spot.px - glimpse.px;
            if apart > 0.5
                && miss.dot(&(spot.trust * miss)) < 6.0
                && let Some(look) = Look::take(&key.pyramid, spot.px, glimpse.streak)
            {
                new.push((*point, Arc::new(look)));
            }
        }
        for (point, look) in new {
            Arc::make_mut(&mut self.map.points.get_mut(&point).unwrap().faces).push(Face { key: id, look, eye: None });
        }
    }

    /// Forgets the points that turned out to be of no use.
    fn clean(&mut self) {
        // What is known from before may only have something in front of it.
        let gone = |p: &Point| if p.host == NONE { p.tally.tried > 120 && p.tally.found * 8 < p.tally.tried } else { p.tally.tried > 12 && p.tally.found * 4 < p.tally.tried };
        let recent = self.map.keys.keys().rev().nth(3).copied().unwrap_or(0);
        let useless: Vec<PointId> = self
            .map
            .points
            .iter()
            .filter(|(_, p)| (p.host != NONE && p.host < recent && (p.seen.len() < 2 || !p.settled() && p.seen.len() < 4)) || gone(p))
            .map(|(id, _)| *id)
            .collect();
        useless.into_iter().for_each(|id| self.map.forget_point(id));
    }
}

impl Mapper {
    /// Lets go of a key that says nothing the others do not.
    fn thin(&mut self) {
        let old: Vec<KeyId> = self.map.keys.keys().rev().skip(RECENT).copied().collect();
        // One at a time, from the last to leave the recent ones: the others were
        // looked at already.
        for id in old.into_iter().take(4) {
            let key = &self.map.keys[&id];
            let (mut all, mut known) = (0, 0);
            let points = key.seen.keys().chain(self.map.points.iter().filter(|(_, p)| p.host == id).map(|(i, _)| i));
            for p in points.filter_map(|i| self.map.points.get(i)).filter(|p| p.settled()) {
                all += 1;
                known += (p.host == NONE || p.seen.len() + 1 > ENOUGH) as usize;
            }
            // Without the sensors in between, the size of the map would be lost.
            let next = self.map.keys.iter().find(|(_, k)| k.past.as_ref().is_some_and(|p| p.from == id)).map(|(i, _)| *i);
            let time = |k: KeyId| self.map.keys[&k].past.as_ref().map_or(0.0, |p| p.stretch.dt);
            let long = next.is_some_and(|n| time(id) + time(n) > 1.5);
            if all < 20 || known * 100 < all * 92 || (long && !self.finished) {
                continue;
            }
            let past = self.map.keys[&id].past.clone();
            let prior = self.map.keys[&id].prior;
            if let Some(next) = next {
                let (off, accel) = past.as_ref().and_then(|p| self.map.keys.get(&p.from)).map_or((Default::default(), Default::default()), |k| (k.node.gyro_off, k.node.accel_off));
                let key = self.map.keys.get_mut(&next).unwrap();
                if long {
                    // A finished map has a size already.
                    alone(key);
                    self.map.forget_key(id);
                    return;
                }
                key.past = match (past, key.past.take()) {
                    (Some(a), Some(b)) => {
                        let later = b.steps.iter().map(|s| Step { accel: s.accel - s.jerk * (a.skew - b.skew), ..*s });
                        let steps: Vec<Step> = a.steps.iter().copied().chain(later).collect();
                        let stretch = Stretch::skewed(&steps, off, accel, self.map.rig.skew - a.skew, &self.noise);
                        Some(Past { from: a.from, steps: Arc::new(steps), skew: a.skew, stretch })
                    }
                    _ => None,
                };
                if key.prior.is_none() && key.past.is_none() {
                    key.prior = prior;
                }
            }
            self.map.forget_key(id);
            return;
        }
    }
}

/// Leaves a key with nothing before it, but with what was known of its movement.
fn alone(key: &mut Key) {
    key.past = None;
    key.prior = Some(Prior { node: 0, speed: key.node.speed, gyro_off: key.node.gyro_off, accel_off: key.node.accel_off, spread: [0.02, 2.0e-4, 0.02] });
}

/// How near something is likely to be, from the things seen around it: with its
/// typical error.
fn around(known: &[(V2, f64)], px: &V2, width: f64) -> (f64, f64) {
    if known.is_empty() {
        return (0.5, 0.5);
    }
    let reach = width * 0.09;
    let (mut sum, mut value) = (1.0e-6, 0.0);
    for (at, near) in known {
        let w = (-(at - px).norm_squared() / (2.0 * reach * reach)).exp();
        sum += w;
        value += w * near;
    }
    let all = known.iter().map(|k| k.1).sum::<f64>() / known.len() as f64;
    let near = (value + 0.05 * all) / (sum + 0.05);
    let mut spread = 0.05 * (all - near).powi(2);
    for (at, other) in known {
        spread += (-(at - px).norm_squared() / (2.0 * reach * reach)).exp() * (other - near).powi(2);
    }
    (near, (spread / (sum + 0.05)).sqrt() + 0.15 * near)
}
