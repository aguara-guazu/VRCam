//! Follows the phone from image to image, with the points of the map.

use crate::bundle::{Glimpse, Node, Rig};
use crate::filter::{Filter, Seen, less};
use crate::geometry::{M2, Nanos, V2, V3, log, nanos};
use crate::image::{Cells, Pyramid};
use crate::map::{KeyId, Landmark, PointId, Spot, Tally, View, best_face, warp};
use crate::motion::{Readings, Sweep};
use crate::patch::{Found, find};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Squares, in pixels of an image 640 wide, with one point each.
const CELL: usize = 32;
/// Points looked for in each image, at most.
const MOST: usize = 280;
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
const RIGHT: usize = 8;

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
    /// Distances that got better since the map was made.
    better: HashMap<PointId, (f64, f64)>,
    last: HashSet<PointId>,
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
    worth: f64,
}

impl Tracker {
    pub fn new(filter: Filter, view: Arc<View>) -> Tracker {
        Tracker { filter, view, better: HashMap::new(), last: HashSet::new(), missed: 0, tallies: BTreeMap::new() }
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
            let (seen, _) = self.look(&view, &pyramid, some.into_iter(), wide);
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
        let (mut seen, mut which) = self.look(&view, &pyramid, targets.iter(), top);
        if seen.len() * 3 < targets.len() && top == 1 {
            (seen, which) = self.look(&view, &pyramid, targets.iter(), 3);
        }
        let before = self.filter;
        let mut odd = if seen.len() >= 2 { self.filter.correct(rig, &node, &seen) } else { vec![f64::INFINITY; seen.len()] };
        let good = odd.iter().filter(|o| **o < ODD).count();
        let right = which.iter().zip(&odd).filter(|((_, i), odd)| targets[*i].mark.senior && **odd < ODD).count();
        // In a blurred image something always looks like something, and some of it
        // agrees. And what is new only says that the phone is where it was thought
        // to be when it was new: what is known for long has to say it too.
        let known = targets.iter().filter(|t| t.mark.senior).count() >= SENIORS;
        let mut blind = if known { right < RIGHT } else { good < FEW && good * 2 < seen.len() };
        if blind {
            self.filter = before;
            odd.fill(f64::INFINITY);
        }
        if let Some(filter) = self.regain(&view, &pyramid, &node, &targets, before, good) {
            // From there, as with any other image.
            self.filter = filter;
            node.pose = self.filter.now.pose;
            node.speed = self.filter.now.speed;
            targets = self.targets(&view, &node);
            (seen, which) = self.look(&view, &pyramid, targets.iter(), 1);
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
        let (seen, _) = self.look(view, pyramid, old.into_iter(), 4);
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
        let middle = node.eye(rig, 0.5);
        // What is certainly out of view.
        let wide = (camera.width as f64).hypot(camera.height as f64) / 2.0 / camera.numbers[0].min(camera.numbers[1]) * 1.25;
        let cells = Cells::new(camera.width as usize, camera.height as usize, (CELL * camera.width as usize / 640).max(8));
        let mut best: Vec<Vec<Target>> = (0..cells.count()).map(|_| Vec::new()).collect();
        for mark in &view.marks {
            if self.tallies.get(&mark.id).is_some_and(Tally::restless) {
                continue;
            }
            let (near, blur) = self.better.get(&mark.id).copied().unwrap_or((mark.near, mark.blur));
            let at = if near == mark.near { mark.at } else { mark.with(near) };
            let seen = middle.local(&at);
            if seen.z < 0.08 || seen.xy().norm_squared() > (wide * seen.z).powi(2) {
                continue;
            }
            let Some(glimpse) = node.glimpse(rig, &at).filter(|g| camera.sees(&g.px, 9.0)) else { continue };
            let Some((face, apart)) = best_face(rig, |k| view.nodes.get(&k), &mark.faces, &at, &glimpse) else { continue };
            if apart > 1.4 {
                continue;
            }
            let sure = if mark.settled { 0.5 } else { 0.0 };
            let again = if self.last.contains(&mark.id) { 0.4 } else { 0.0 };
            let worth = mark.worth as f64 + sure + again - 0.5 * apart;
            let cell = &mut best[cells.of(&glimpse.px)];
            // The two best: the second one is for when there are few.
            if cell.len() < 2 || worth > cell[1].worth {
                let eye = mark.faces[face].eye(rig, |k| view.nodes.get(&k));
                let Some(warp) = eye.and_then(|eye| warp(rig, &eye, &at, mark.normal.as_ref(), &glimpse.by_world)) else { continue };
                let place = cell.partition_point(|t| t.worth >= worth);
                cell.insert(place, Target { mark, at, near, blur, glimpse, warp, face, worth });
                cell.truncate(2);
            }
        }
        let mut firsts = Vec::new();
        let mut seconds = Vec::new();
        for cell in best {
            let mut cell = cell.into_iter();
            firsts.extend(cell.next());
            seconds.extend(cell.next());
        }
        seconds.sort_by(|a, b| b.worth.total_cmp(&a.worth));
        seconds.truncate(MOST.saturating_sub(firsts.len()));
        firsts.extend(seconds);
        firsts
    }

    /// Looks for some points, from the size `top` down. Says what was seen, and
    /// of which of the targets.
    fn look<'a>(&self, view: &View, pyramid: &Pyramid, targets: impl Iterator<Item = &'a Target<'a>>, top: usize) -> (Vec<Seen>, Vec<(Found, usize)>) {
        let _ = view;
        let (mut seen, mut which): (Vec<Seen>, Vec<(Found, usize)>) = (Vec::new(), Vec::new());
        let mut juniors = Vec::new();
        for (i, target) in targets.enumerate() {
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
        // What is new may be moving on its own.
        if seen.len() - juniors.len() >= SENIORS {
            juniors.into_iter().for_each(|i| seen[i].weight = JUNIOR);
        }
        (seen, which)
    }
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
