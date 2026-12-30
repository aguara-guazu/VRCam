//! Follows the phone from image to image, with the points of the map.

use crate::bundle::{Glimpse, Node, Rig};
use crate::filter::{Filter, JUMP, Seen, less};
use crate::geometry::{M2, Nanos, Pose, V2, V3, log, nanos};
use crate::image::{Cells, Pyramid};
use crate::map::{ById, KeyId, Landmark, PointId, Sketch, Spot, Tally, View, warp};
use crate::motion::{Readings, Sweep};
use crate::patch::{Found, find};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Squares, in pixels of an image 640 wide, with one point each.
const CELL: usize = 32;
/// Points looked for in each image, at most.
const MOST: usize = 280;
/// Rows of the image from which the camera is taken to choose them.
const ROWS: usize = 64;
/// What the map itself is wrong by, in pixels.
const MAP: f64 = 0.2;
/// Beyond this (it is squared) what was found is something else.
pub const ODD: f64 = 12.0;
/// Points known for long that are enough to look at the others with distrust, and
/// what one of those counts for then.
pub const SENIORS: usize = 30;
const JUNIOR: f64 = 0.1;
/// Fewer than these have to be most of what was found to be believed; and of what
/// is known for long, when it should be in sight, these are the least.
const FEW: usize = 12;
const RIGHT: f64 = 8.0;
/// When where the phone may be moves the points by more pixels than this, some of them
/// may agree by chance.
const LOOSE: f64 = 4.0;
/// And by this many, or more, there have to be as many right as wrong, and these more.
/// With less doubt, in proportion.
const FREE: f64 = 8.0;
const MORE: f64 = 12.0;
/// And this many when a search in the whole map says the same.
const TOLD: usize = 25;
/// The part of what is known for long that agrees in a good image. With less, the
/// image counts less.
const MOSTLY: f64 = 0.7;
/// With streaks longer than this, in pixels, an image is not sharp. Measured against
/// the truth: up to here hardly any brings the phone further from where it is, and
/// beyond some take it centimeters away.
const BLURRED: f64 = 15.0;
/// Seconds for which the light comes in, if it is not said.
const USUAL: f64 = 0.02;

/// One of the points found in an image.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub id: PointId,
    pub spot: Spot,
    /// How many times what is expected its error is, squared.
    pub odd: f64,
    /// Its distance, as known after this image.
    pub near: f64,
    pub blur: f64,
}

/// An image, and what was found out with it.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Of the image, in its own clock, and of the pose.
    pub image: Nanos,
    pub t: Nanos,
    pub node: Node,
    pub pyramid: Arc<Pyramid>,
    pub hits: Vec<Hit>,
    pub tried: usize,
    /// Those found where they should be, and how many of them the map knows well.
    pub good: usize,
    pub known: usize,
    /// What was seen does not say where the phone is.
    pub blind: bool,
}

impl Frame {
    /// In how many of the twelve parts of the image something was found.
    pub fn parts(&self) -> u32 {
        let image = &self.pyramid.levels[0];
        let part = |px: &V2| ((px.y / image.height as f64 * 3.0) as u32).min(2) * 4 + ((px.x / image.width as f64 * 4.0) as u32).min(3);
        self.hits.iter().filter(|h| h.odd < ODD).fold(0u32, |all, h| all | 1 << part(&h.spot.px)).count_ones()
    }
}

#[derive(Clone, Debug)]
pub struct Tracker {
    pub filter: Filter,
    pub view: Arc<View>,
    /// The place it starts from was found apart from it, looking at the next image.
    /// Until it is sure of it, to believe an image it is enough that `TOLD` of what is
    /// known for long agree: in a room that changed, hardly half of it does.
    pub told: bool,
    /// Distances that got better since the map was made.
    better: HashMap<PointId, (f64, f64), ById>,
    last: HashSet<PointId, ById>,
    /// Images in a row with most of what is known somewhere else.
    missed: u32,
    /// How it went with each point, since they were last asked for.
    pub tallies: BTreeMap<PointId, Tally>,
}

struct Target<'a> {
    mark: &'a Landmark,
    at: V3,
    near: f64,
    blur: f64,
    glimpse: Glimpse,
    warp: M2,
    face: usize,
}

/// A point that may be looked for, and from which of its faces.
#[derive(Clone, Copy)]
struct Chosen {
    index: u32,
    face: u32,
    worth: f32,
}

const NOBODY: Chosen = Chosen { index: u32::MAX, face: 0, worth: f32::NEG_INFINITY };

impl Tracker {
    pub fn new(filter: Filter, view: Arc<View>) -> Tracker {
        Tracker { filter, view, told: false, better: HashMap::default(), last: HashSet::default(), missed: 0, tallies: BTreeMap::new() }
    }

    /// Uses a newer map.
    pub fn renew(&mut self, view: Arc<View>) {
        self.view = view;
        self.better.clear();
    }

    /// Follows the phone up to an image.
    pub fn follow(&mut self, image: Nanos, pyramid: Arc<Pyramid>, readings: &Readings, resting: bool) -> Frame {
        let view = self.view.clone();
        let rig = &view.rig;
        let t = image + nanos(rig.delay);
        self.filter.advance(&readings.steps(self.filter.now.t, t), t);
        if resting {
            self.filter.rest(0.02);
        }
        let reading = readings.at(t).or(readings.iter().next_back().copied()).unwrap_or(crate::motion::Reading { t, gyro: V3::zeros(), accel: V3::zeros() });
        let sweep = Sweep::new(readings, t, &self.filter.now.gyro_off);
        let mut node = self.filter.now.node(&reading, sweep, -rig.delay, pyramid.open);

        // Where the phone could be moves the points by this many pixels.
        let doubt = |filter: &Filter| {
            let (turn, place) = filter.unsure();
            (turn + place / 1.5) * rig.camera.focal()
        };
        let mut targets = self.targets(&view, &node);
        let mut top = 1;
        if doubt(&self.filter) > 2.5 {
            // Some of them first, looked for further away.
            let some: Vec<&Target> = targets.iter().step_by((targets.len() / 60).max(1)).collect();
            let wide = if doubt(&self.filter) > 8.0 { 4 } else { 3 };
            let (seen, _) = self.look(&pyramid, some.into_iter(), wide);
            if seen.len() >= 8 {
                let mut first = self.filter;
                let odd = first.correct(rig, &node, &seen);
                if odd.iter().filter(|o| **o < ODD).count() * 2 > seen.len() {
                    node.pose = first.now.pose;
                    node.speed = first.now.speed;
                    targets = self.targets(&view, &node);
                }
            }
            top = 2;
        }
        let (mut seen, mut which) = self.look(&pyramid, targets.iter(), top);
        if seen.len() * 3 < targets.len() && top == 1 {
            (seen, which) = self.look(&pyramid, targets.iter(), 3);
        }
        // The streak that the middle one of the points should have left.
        let blurred = {
            let lit = Node { open: if pyramid.open > 0.0 { pyramid.open } else { USUAL }, ..node };
            let mut streaks: Vec<f64> = targets.iter().step_by(4).filter_map(|t| Some(lit.glimpse(rig, &t.at)?.streak.norm())).collect();
            let middle = streaks.len() / 2;
            !streaks.is_empty() && *streaks.select_nth_unstable_by(middle, f64::total_cmp).1 > BLURRED
        };
        let before = self.filter;
        // In a blurred image something always looks like something, and some of it
        // agrees by chance; and so it does in any other when the phone could be
        // anywhere, because it can be put where they do. In a sharp one, with a good
        // idea of where it is, the little that is found is true, even if most of what
        // should be there is not.
        let strict = blurred || doubt(&before) > LOOSE;
        let mut odd = if seen.len() >= 2 { self.filter.correct(rig, &node, &seen) } else { vec![f64::INFINITY; seen.len()] };
        let old: Vec<bool> = which.iter().map(|(_, i)| targets[*i].mark.senior).collect();
        let olds = old.iter().filter(|old| **old).count();
        let count = |odd: &[f64]| old.iter().zip(odd).filter(|(old, odd)| **old && **odd < ODD).count();
        // When only a part of it agrees, what that part says is not so sure.
        let part = count(&odd) as f64 / olds.max(1) as f64;
        if strict && part < MOSTLY && olds >= SENIORS / 2 {
            let less = (part / MOSTLY).powi(2).max(1.0e-4);
            let weak: Vec<Seen> = seen.iter().map(|s| Seen { weight: s.weight * less, ..*s }).collect();
            self.filter = before;
            odd = self.filter.correct(rig, &node, &weak);
        }
        let good = odd.iter().filter(|o| **o < ODD).count();
        // What is new only says that the phone is where it was thought to be when it was
        // new: what is known for long has to say it too.
        let right = count(&odd);
        let known = targets.iter().filter(|t| t.mark.senior).count() >= SENIORS;
        let mut blind = if known { !enough(right, strict.then(|| (olds - right, doubt(&before)))) } else { good < FEW && good * 2 < seen.len() };
        // Nor is one enough to say that the phone was not where it was thought to be.
        let ((turn, place), (turns, places)) = (before.now.pose.apart(&self.filter.now.pose), before.unsure());
        blind |= blurred && (turn > JUMP * turns || place > JUMP * places);
        if self.told {
            blind &= right < TOLD;
            self.told = doubt(&before) > FREE;
        }
        if blind {
            self.filter = before;
            odd.fill(f64::INFINITY);
        }
        if let Some(filter) = if blurred { None } else { self.regain(&view, &pyramid, &node, &targets, before, good) } {
            // From there, as with any other image.
            self.filter = filter;
            node.pose = self.filter.now.pose;
            node.speed = self.filter.now.speed;
            targets = self.targets(&view, &node);
            (seen, which) = self.look(&pyramid, targets.iter(), 1);
            odd = self.filter.correct(rig, &node, &seen);
            blind = false;
        }
        node.pose = self.filter.now.pose;
        node.speed = self.filter.now.speed;
        node.gyro_off = self.filter.now.gyro_off;
        node.accel_off = self.filter.now.accel_off;
        node.push = reading.accel - node.accel_off;

        let mut frame = Frame { image, t, node, pyramid, hits: Vec::with_capacity(seen.len()), tried: targets.len(), good: 0, known: 0, blind };
        self.last.clear();
        for ((found, i), odd) in which.iter().zip(&odd) {
            let target = &targets[*i];
            let id = target.mark.id;
            let good = *odd < ODD;
            let (mut near, mut blur) = (target.near, target.blur);
            if good {
                frame.good += 1;
                frame.known += target.mark.settled as usize;
                self.last.insert(id);
                if !target.mark.settled {
                    (near, blur) = sharper(rig, &node, target, found);
                    self.better.insert(id, (near, blur));
                }
            }
            frame.hits.push(Hit { id, spot: Spot { px: found.px, trust: found.trust }, odd: *odd, near, blur });
        }
        // When something is in the way, the points behind it have no fault.
        if frame.good * 2 >= frame.tried {
            for target in &targets {
                let tally = self.tallies.entry(target.mark.id).or_default();
                tally.tried += 1;
                tally.found += self.last.contains(&target.mark.id) as u32;
            }
        }
        // And when most are somewhere else, it is the phone that is.
        let (mut seniors, mut right) = (0, 0);
        for ((_, i), odd) in which.iter().zip(&odd) {
            let senior = targets[*i].mark.senior;
            seniors += senior as usize;
            right += (senior && *odd < ODD) as usize;
        }
        if resting || (frame.good >= 12 && frame.good * 2 >= which.len()) || (right >= 12 && right * 3 >= seniors * 2) {
            for ((found, i), odd) in which.iter().zip(&odd) {
                if *odd > 2.0 * ODD && found.alike > 0.8 {
                    self.tallies.entry(targets[*i].mark.id).or_default().strayed += 1;
                }
            }
        }
        frame
    }

    /// When most of what is known for long is not where it should be, there is
    /// something in front of it, or the phone is not where it seems, after being
    /// shaken or without anything to see: looks for all of it further away, with
    /// less faith in what was known. If one place explains it better, says so.
    fn regain(&mut self, view: &View, pyramid: &Pyramid, node: &Node, targets: &[Target], mut filter: Filter, good: usize) -> Option<Filter> {
        let old: Vec<&Target> = targets.iter().filter(|t| t.mark.senior).collect();
        if old.len() < SENIORS || good * 3 > old.len() {
            self.missed = 0;
            return None;
        }
        // It takes time, and meanwhile there is something in front it is of no use.
        self.missed += 1;
        if !self.missed.is_multiple_of(3) {
            return None;
        }
        filter.loosen([0.02, 0.08, 0.3, 0.0, 0.0]);
        let (seen, _) = self.look(pyramid, old.into_iter(), 4);
        if seen.len() < 20 {
            return None;
        }
        let odd = filter.correct(&view.rig, node, &seen);
        let now = odd.iter().filter(|o| **o < ODD).count();
        (now >= 20 && now * 2 > seen.len() && now > 2 * good).then_some(filter)
    }

    /// The points to look for: the best of each part of the image.
    fn targets<'a>(&self, view: &'a View, node: &Node) -> Vec<Target<'a>> {
        let rig = &view.rig;
        let camera = &rig.camera;
        // Where exactly each point is seen, and by which row, takes a while to find
        // out, and a map has thousands of them. To choose, it is enough to take the
        // camera from some rows: that is off by a small part of a pixel.
        let eyes: [Pose; ROWS + 1] = std::array::from_fn(|i| node.eye(rig, i as f64 / ROWS as f64));
        let small = |v: &V3| [v.x as f32, v.y as f32, v.z as f32];
        let places: [[f32; 3]; ROWS + 1] = std::array::from_fn(|i| small(&eyes[i].at));
        let middle = &eyes[ROWS / 2];
        // Radians that something can be from where the middle row would see it, and
        // what of that depends on its distance.
        let turned = [0, ROWS].map(|i| log(&middle.turn.tr_mul(&eyes[i].turn)).norm()).into_iter().fold(0.0, f64::max) as f32 * 1.7 + 0.02;
        let gone = [0, ROWS].map(|i| (eyes[i].at - middle.at).norm()).into_iter().fold(0.0, f64::max) as f32;
        // What is certainly out of view: to the left of the image, over it, and so on.
        let (w, h) = (camera.width as f64 - 1.0, camera.height as f64 - 1.0);
        let sides = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (1.0, 0.5), (1.0, 1.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.5)].map(|(x, y)| camera.ray(&V2::new(x * w, y * h)));
        let reach = |of: fn(&V3) -> f64, way: f64| sides.iter().map(|s| way * of(s)).fold(f64::NEG_INFINITY, f64::max) as f32;
        let reach = [reach(|s| s.x, -1.0), reach(|s| s.x, 1.0), reach(|s| s.y, -1.0), reach(|s| s.y, 1.0)];
        let axes: [[f32; 3]; 3] = std::array::from_fn(|i| small(&middle.turn.column(i).into_owned()));
        let from = places[ROWS / 2];
        // By how much the row changes with the height, more or less.
        let (tall, low) = ((camera.numbers[1] / camera.height as f64) as f32, ((camera.numbers[3] + 0.5) / camera.height as f64) as f32);
        let cells = Cells::new(camera.width as usize, camera.height as usize, (CELL * camera.width as usize / 640).max(8));
        // The two best of each cell: the second one is for when there are few.
        let mut best = vec![[NOBODY; 2]; cells.count()];
        let mut weigh = |sketch: &Sketch, again: f32| {
            let mark = || &view.marks[sketch.index as usize];
            // Those that are well known do not get any better meanwhile.
            let place = if sketch.settled { sketch.at } else { small(&self.at(mark()).0) };
            let d = [place[0] - from[0], place[1] - from[1], place[2] - from[2]];
            let [x, y, z] = axes.map(|a| a[0] * d[0] + a[1] * d[1] + a[2] * d[2]);
            let more = turned * z + gone;
            if z < 0.08 || -x > reach[0] * z + more || x > reach[1] * z + more || -y > reach[2] * z + more || y > reach[3] * z + more {
                return;
            }
            let row = ((y / z * tall + low).clamp(0.0, 1.0) * ROWS as f32 + 0.5) as usize;
            let at = V3::new(place[0] as f64, place[1] as f64, place[2] as f64);
            let Some(px) = camera.project(&eyes[row].local(&at)).filter(|px| camera.sees(px, 9.0)) else { return };
            let cell = &mut best[cells.of(&px)];
            let most = sketch.promise + again;
            if most <= cell[1].worth {
                return;
            }
            let Some((face, apart)) = view.best_face(sketch, &place, &places[row], (2.0 * (most - cell[1].worth)).min(1.4)) else { return };
            let worth = most - 0.5 * apart;
            if worth <= cell[1].worth || self.tallies.get(&mark().id).is_some_and(Tally::restless) {
                return;
            }
            cell[1] = Chosen { index: sketch.index, face, worth };
            if worth > cell[0].worth {
                cell.swap(0, 1);
            }
        };
        // First those that were seen last time, that will most likely be seen again:
        // most of the others cannot be better than them, and that is seen at once.
        let mut last = vec![false; view.marks.len()];
        for id in &self.last {
            if let Ok(i) = view.marks.binary_search_by_key(id, |m| m.id) {
                last[i] = true;
            }
        }
        let last = |sketch: &&Sketch| last[sketch.index as usize];
        view.sketches.iter().filter(last).for_each(|s| weigh(s, 0.4));
        view.sketches.iter().filter(|s| !last(s)).for_each(|s| weigh(s, 0.0));
        let target = |chosen: &Chosen| {
            let mark = view.marks.get(chosen.index as usize)?;
            let (at, near, blur) = self.at(mark);
            let glimpse = node.glimpse(rig, &at).filter(|g| camera.sees(&g.px, 9.0))?;
            let eye = mark.faces[chosen.face as usize].eye(rig, |k| view.nodes.get(&k))?;
            let warp = warp(rig, &eye, &at, mark.normal.as_ref(), &glimpse.by_world)?;
            Some(Target { mark, at, near, blur, glimpse, warp, face: chosen.face as usize })
        };
        let mut firsts: Vec<Target> = best.iter().filter_map(|c| target(&c[0])).collect();
        let mut seconds: Vec<Chosen> = best.iter().map(|c| c[1]).filter(|c| c.index != NOBODY.index).collect();
        seconds.sort_by(|a, b| b.worth.total_cmp(&a.worth));
        seconds.truncate(MOST.saturating_sub(firsts.len()));
        firsts.extend(seconds.iter().filter_map(target));
        firsts
    }

    /// Where a point is, one over its distance and the error of that, as they are known now.
    fn at(&self, mark: &Landmark) -> (V3, f64, f64) {
        // Those that are well known do not get any better meanwhile.
        match if mark.settled { None } else { self.better.get(&mark.id) } {
            Some((near, blur)) => (mark.with(*near), *near, *blur),
            None => (mark.at, mark.near, mark.blur),
        }
    }

    /// Looks for some points, from the size `top` down. Says what was seen, and
    /// of which of the targets.
    fn look<'a>(&self, pyramid: &Pyramid, targets: impl Iterator<Item = &'a Target<'a>>, top: usize) -> (Vec<Seen>, Vec<(Found, usize)>) {
        let (mut seen, mut which): (Vec<Seen>, Vec<(Found, usize)>) = (Vec::new(), Vec::new());
        let mut juniors = Vec::new();
        let mut seniors = 0;
        for (i, target) in targets.enumerate() {
            seniors += target.mark.senior as usize;
            let Some(found) = find(&target.mark.faces[target.face].look, &target.warp, pyramid, target.glimpse.px, top, &target.glimpse.streak) else { continue };
            // The map is not exact either.
            let trust = less(&less(&found.trust, &V2::new(MAP, 0.0)), &V2::new(0.0, MAP));
            let vague = (target.at - target.mark.eye) * (target.blur / target.near).min(1.0);
            if !target.mark.senior {
                juniors.push(seen.len());
            }
            seen.push(Seen { at: target.at, vague, px: found.px, trust, weight: 1.0 });
            which.push((found, i));
        }
        // What is new may be moving on its own, or be where a mistake put it. It does
        // not count more because what is known for long is not seen well.
        if seniors >= SENIORS {
            juniors.into_iter().for_each(|i| seen[i].weight = JUNIOR);
        }
        (seen, which)
    }
}

/// Whether so many points known for long that are where they should be say where the
/// phone is. If they could be so by chance, it depends on how many are not, and on how
/// many pixels away the doubt of where it is may put them.
fn enough(right: usize, chance: Option<(usize, f64)>) -> bool {
    right as f64 >= RIGHT + chance.map_or(0.0, |(wrong, doubt)| (doubt / FREE).min(1.0) * (wrong as f64 + MORE))
}

/// The distance of a point, once seen again.
fn sharper(rig: &Rig, node: &Node, target: &Target, found: &Found) -> (f64, f64) {
    let Some(glimpse) = node.glimpse(rig, &target.at) else { return (target.near, target.blur) };
    // How the pixel moves with the distance.
    let by = glimpse.by_world * (target.mark.eye - target.at) / target.near;
    // The pose is not exact, and is wrong in the same way for many images.
    let trust = less(&less(&found.trust, &V2::new(0.6, 0.0)), &V2::new(0.0, 0.6));
    let miss = found.px - glimpse.px;
    let weight = by.dot(&(trust * by)) + target.blur.powi(-2);
    let near = target.near + by.dot(&(trust * miss)) / weight;
    (near.clamp(target.near * 0.5, target.near * 2.0).clamp(0.02, 20.0), weight.powf(-0.5))
}

/// How far the points went in the image since a key for no turn of the phone:
/// the median, in radians. It says that the phone moved even when nothing is
/// known of the distances.
pub fn drift(view: &View, key: KeyId, frame: &Frame) -> f64 {
    let Some(then) = view.nodes.get(&key) else { return 0.0 };
    let rig = &view.rig;
    let mut far: Vec<f64> = frame
        .hits
        .iter()
        .filter_map(|h| {
            let mark = &view.marks[view.marks.binary_search_by_key(&h.id, |m| m.id).ok()?];
            let face = mark.faces.first().filter(|f| f.key == key)?;
            let ray = |node: &Node, px: &V2| (node.eye(rig, rig.part(px)).turn * rig.camera.ray(px)).normalize();
            Some((ray(then, &face.look.px) - ray(&frame.node, &h.spot.px)).norm())
        })
        .collect();
    if far.is_empty() {
        return 0.0;
    }
    let middle = far.len() / 2;
    *far.select_nth_unstable_by(middle, f64::total_cmp).1
}

/// How different two views are: meters and radians between them, and how much
/// the median point moved in the image because the phone changed its place.
pub fn change(view: &View, then: &Node, frame: &Frame) -> (f64, f64, f64) {
    let place = (frame.node.pose.at - then.pose.at).norm();
    let turn = log(&then.pose.turn.tr_mul(&frame.node.pose.turn)).norm();
    let here = frame.node.pose.out(&view.rig.mount.at);
    let mut far: Vec<f64> = frame.hits.iter().filter(|h| h.odd < ODD).filter_map(|h| view.marks.binary_search_by_key(&h.id, |m| m.id).ok()).map(|i| (view.marks[i].at - here).norm()).collect();
    if far.is_empty() {
        return (place, turn, 0.0);
    }
    let middle = far.len() / 2;
    let far = *far.select_nth_unstable_by(middle, f64::total_cmp).1;
    (place, turn, place / far.max(0.1))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_more_it_doubts_the_more_it_asks_for() {
        let enough = |right, wrong, doubt| super::enough(right, Some((wrong, doubt)));
        // Something is in the way, but it is known where the phone is.
        assert!(enough(12, 60, 0.1));
        assert!(!enough(7, 0, 0.0));
        // It could be anywhere: some always agree on something.
        assert!(!enough(12, 60, 20.0) && !enough(40, 60, 20.0) && !enough(13, 3, 20.0));
        assert!(enough(80, 60, 20.0));
        // And what is enough with some doubt is enough with less.
        for (right, wrong) in [(10, 2), (30, 20), (60, 100)] {
            let first = (0..100).map(|i| 5.0 - i as f64 * 0.05).position(|doubt| enough(right, wrong, doubt)).unwrap();
            assert!((first..100).all(|i| enough(right, wrong, 5.0 - i as f64 * 0.05)));
        }
        // If it is not by chance, how many are not there says nothing.
        assert!(super::enough(8, None) && !super::enough(7, None));
    }
}
