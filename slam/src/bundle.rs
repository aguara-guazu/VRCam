//! Everything that was measured, made to agree: where the images were taken
//! from, where the points are, what the sensors add on their own and, if asked,
//! how the camera itself is made.
//!
//! The points are taken out of the equations first, then the speeds and
//! offsets of the sensors, and what is left is a system of poses.

use crate::camera::{CURVE, Camera, NUMBERS};
use crate::dense::Square;
use crate::geometry::{M2, M3, M23, M26, Pose, V2, V3, exp, hat, log, tidy};
use crate::hands::{HANDS, shared};
use crate::motion::{Noise, Stretch, Sweep};
use nalgebra::{SMatrix, SVector};

/// The camera on the phone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rig {
    pub camera: Camera,
    /// Of the camera in the body.
    pub mount: Pose,
    /// Seconds to add to the time of an image to have it in the clock of the sensors.
    pub delay: f64,
    /// Seconds from the first row to the last.
    pub sweep: f64,
    /// What pulls everything down, as the sensors measure it.
    pub gravity: f64,
    /// Seconds that the gyroscope is behind the accelerometer.
    pub skew: f64,
}

impl Rig {
    /// Which part of the image a pixel is in, from 0 at the top to 1 at the bottom.
    pub fn part(&self, px: &V2) -> f64 {
        (px.y + 0.5) / self.camera.height as f64
    }

    /// How far its numbers are from those of another.
    pub fn from(&self, other: &Rig) -> [f64; RIG] {
        let mut d = [0.0; RIG];
        let (turn, at) = (log(&other.mount.turn.tr_mul(&self.mount.turn)), self.mount.at - other.mount.at);
        d[..3].copy_from_slice(turn.as_slice());
        d[3..6].copy_from_slice(at.as_slice());
        d[DELAY] = self.delay - other.delay;
        d[DELAY + 1] = self.sweep - other.sweep;
        for i in 0..NUMBERS {
            d[CAMERA + i] = self.camera.numbers[i] - other.camera.numbers[i];
        }
        d[PULL] = self.gravity - other.gravity;
        d[SKEW] = self.skew - other.skew;
        d
    }

    /// The inverse of [`Rig::from`].
    pub fn moved(&self, d: &[f64; RIG]) -> Rig {
        let mut rig = *self;
        rig.mount.turn = tidy(&(rig.mount.turn * exp(&V3::new(d[0], d[1], d[2]))));
        rig.mount.at += V3::new(d[3], d[4], d[5]);
        rig.delay += d[DELAY];
        rig.sweep = (rig.sweep + d[DELAY + 1]).clamp(0.0, 0.05);
        rig.camera.numbers.iter_mut().zip(&d[CAMERA..]).for_each(|(n, d)| *n += d);
        rig.gravity += d[PULL];
        rig.skew += d[SKEW];
        rig.camera.measure();
        rig
    }
}

/// Its numbers: mount (turn and place), delay, sweep, the camera, gravity and
/// what separates the two sensors.
pub const RIG: usize = 6 + 2 + NUMBERS + 2;
const DELAY: usize = 6;
const CAMERA: usize = 8;
const PULL: usize = CAMERA + NUMBERS;
const SKEW: usize = PULL + 1;

/// Which of them may change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Freedom {
    pub mount: bool,
    pub times: bool,
    pub focal: bool,
    pub center: bool,
    pub lens: bool,
    /// What the formula of the lens does not say.
    pub curve: bool,
    pub gravity: bool,
}

impl Freedom {
    pub const ALL: Freedom = Freedom { mount: true, times: true, focal: true, center: true, lens: true, curve: true, gravity: true };
    /// Once the map is finished: what a calm walk through the room does not tell,
    /// and what changes from one day to another.
    pub const LATER: Freedom = Freedom { mount: true, times: true, focal: true, center: true, lens: false, curve: false, gravity: false };

    fn columns(&self) -> Vec<usize> {
        let mut free = Vec::new();
        for (on, range) in [
            (self.mount, 0..6),
            (self.times, DELAY..DELAY + 2),
            (self.focal, CAMERA..CAMERA + 2),
            (self.center, CAMERA + 2..CAMERA + 4),
            (self.lens, CAMERA + 4..CAMERA + 6),
            (self.curve, CAMERA + CURVE..CAMERA + NUMBERS),
            (self.gravity, PULL..PULL + 1),
            (self.times, SKEW..SKEW + 1),
        ] {
            if on {
                free.extend(range);
            }
        }
        free
    }
}

/// How far each number of the rig is expected to be from where it started, for a
/// phone that was never used.
pub const UNKNOWN: [f64; RIG] = [
    0.02, 0.02, 0.02, 0.03, 0.03, 0.01, // mount
    0.01, 0.01, // times
    25.0, 25.0, 15.0, 15.0, 0.1, 0.1, 0.01, 0.01, // camera
    0.004, 0.004, 0.004, 0.004, 0.004, 0.004, 0.004, 0.004, 0.004, // its curve
    0.02, // gravity
    0.005, // between the sensors
];

/// The same for one that was: what changes from one day to another, with the
/// focus and with the heat, and what was not well known.
pub const KNOWN: [f64; RIG] = [
    0.002, 0.002, 0.002, 0.003, 0.003, 0.003, // mount
    0.0005, 0.0003, // times
    3.0, 3.0, 1.5, 1.5, 0.02, 0.02, 0.002, 0.002, // camera
    0.0008, 0.0008, 0.0008, 0.0008, 0.0008, 0.0008, 0.0008, 0.0008, 0.0008, // its curve
    0.01, // gravity
    0.0005, // between the sensors
];

/// How far each number may be another day from what was found, with that doubt.
pub fn later(doubts: &[f64; RIG]) -> [f64; RIG] {
    // The doubt only counts what is known to be wrong: some more is left.
    std::array::from_fn(|i| KNOWN[i].hypot(1.5 * doubts[i]).min(UNKNOWN[i].max(KNOWN[i])))
}

/// An image and what the phone was doing.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub pose: Pose,
    pub speed: V3,
    pub gyro_off: V3,
    pub accel_off: V3,
    pub sweep: Sweep,
    /// What pushed the phone, on its own side.
    pub push: V3,
    /// Seconds from the moment of the pose to the time of the image, without the delay.
    pub late: f64,
    /// Seconds that its light came in for, or 0 if it is not known.
    pub open: f64,
    pub fixed: bool,
}

/// A node while one of its rows was read.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    /// Of the row, from the moment of the pose.
    pub swept: M3,
    pub turn: M3,
    pub at: V3,
    pub spin: V3,
    /// Seconds from the moment of the pose.
    pub when: f64,
}

/// A point of the world, as a node sees it.
#[derive(Clone, Copy, Debug)]
pub struct Glimpse {
    pub px: V2,
    /// How the pixel moves when the point does.
    pub by_world: M23,
    /// The camera, when that row was read.
    pub eye: Pose,
    /// From the plane of the camera.
    pub depth: f64,
    /// How far it went in the image while the light came in.
    pub streak: V2,
}

impl Node {
    pub fn shot(&self, rig: &Rig, part: f64) -> Shot {
        let when = self.late + rig.delay + (part - 0.5) * rig.sweep;
        let swept = self.sweep.turn(when);
        let push = self.pose.turn * self.push - V3::z() * rig.gravity;
        Shot { swept, turn: self.pose.turn * swept, at: self.pose.at + self.speed * when + push * (0.5 * when * when), spin: self.sweep.spin(when), when }
    }

    /// The camera in the world, while that part of the image was read.
    pub fn eye(&self, rig: &Rig, part: f64) -> Pose {
        let shot = self.shot(rig, part);
        Pose { turn: shot.turn * rig.mount.turn, at: shot.turn * rig.mount.at + shot.at }
    }

    /// Where a point is seen, and by which row.
    pub fn glimpse(&self, rig: &Rig, at: &V3) -> Option<Glimpse> {
        let mut part = 0.5;
        for round in 0..4 {
            let eye = self.eye(rig, part);
            let seen = eye.local(at);
            let px = rig.camera.project(&seen)?;
            let next = rig.part(&px).clamp(-0.2, 1.2);
            // In the time of a thousandth of the image nothing moves.
            if (next - part).abs() < 1.0e-3 || round == 3 {
                let (px, by_seen) = rig.camera.project_with(&seen)?;
                return Some(Glimpse { px, by_world: by_seen * eye.turn.transpose(), eye, depth: seen.z, streak: self.streak(rig, part, &seen, &by_seen) });
            }
            part = next;
        }
        None
    }

    /// How far something went in the image while the light of a row came in; it is
    /// at `seen` for the camera, and `by_seen` is how its pixel changes with that.
    fn streak(&self, rig: &Rig, part: f64, seen: &V3, by_seen: &M23) -> V2 {
        if self.open <= 0.0 {
            return V2::zeros();
        }
        let shot = self.shot(rig, part);
        let speed = self.speed + (self.pose.turn * self.push - V3::z() * rig.gravity) * shot.when;
        let gone = -shot.spin.cross(&rig.mount.out(seen)) - shot.turn.tr_mul(&speed);
        by_seen * rig.mount.turn.tr_mul(&gone) * self.open
    }

    /// The same for what is in a pixel, `near` being one over its distance.
    pub fn streak_at(&self, rig: &Rig, px: &V2, near: f64) -> V2 {
        let seen = rig.camera.ray(px) / near;
        rig.camera.project_with(&seen).map_or(V2::zeros(), |(_, by_seen)| self.streak(rig, rig.part(px), &seen, &by_seen))
    }
}

/// What the sensors say from one node to another.
#[derive(Clone, Debug)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub stretch: Stretch,
    /// What the two sensors were taken to be apart in its steps.
    pub skew: f64,
}

/// Where a point was seen.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub node: usize,
    pub px: V2,
    pub trust: M2,
}

/// Instead of a node, for the marks that do not depend on any.
pub const WORLD: usize = usize::MAX;

/// It is over once a round improves less than this part of what is left.
const SLIGHT: f64 = 3.0e-5;
/// Sights that are worth sharing among several threads.
const MANY: usize = 6000;

/// A point of the world, along the ray of a pixel of one of the nodes.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// Or `WORLD`: then it is `at`, and does not move.
    pub host: usize,
    pub at: V3,
    pub px: V2,
    /// One over the distance from the plane of the camera.
    pub near: f64,
    /// Its typical error, if the images are where they are. Comes out of the solution.
    pub blur: f64,
    /// What is known of it apart from the sights: its value, and how much that weighs.
    pub known: Option<(f64, f64)>,
    pub fixed: bool,
    /// Its sights, in the list of all of them.
    pub first: usize,
    pub count: usize,
}

/// What is known beforehand of how a node moves.
#[derive(Clone, Copy, Debug)]
pub struct Prior {
    pub node: usize,
    pub speed: V3,
    pub gyro_off: V3,
    pub accel_off: V3,
    /// The typical errors of the three.
    pub spread: [f64; 3],
}

/// What the solution left.
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub before: f64,
    pub after: f64,
    pub rounds: usize,
    /// It stopped because there was nothing more to gain.
    pub settled: bool,
    /// Of the sights, the links and the rest, and how many there are of the first two.
    pub costs: [f64; 3],
    pub counts: [usize; 2],
}

#[derive(Clone, Debug)]
pub struct Bundle {
    pub rig: Rig,
    /// What the rig was thought to be before looking at anything, and how far from
    /// that each of its numbers is expected to be.
    pub guess: Rig,
    pub spread: [f64; RIG],
    pub free: Freedom,
    pub noise: Noise,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub marks: Vec<Mark>,
    pub sights: Vec<Sight>,
    pub priors: Vec<Prior>,
    /// Beyond this many times what is expected, an error weighs less and less.
    pub tolerance: f64,
    /// How known the offsets of the sensors are at the start of each chain of links.
    pub gyro_spread: f64,
    pub accel_spread: f64,
}

type V9 = SVector<f64, 9>;
type M9 = SMatrix<f64, 9, 9>;
type M6 = SMatrix<f64, 6, 6>;
type M96 = SMatrix<f64, 9, 6>;
type Rigged = SMatrix<f64, 2, RIG>;

/// A mark in the world, and how it changes.
struct Placed {
    at: V3,
    by_near: V3,
    /// With the turn of its host; with its place, it is the identity.
    by_turn: M3,
    by_rig: SMatrix<f64, 3, RIG>,
}

/// What a mark leaves behind to find how much it moves.
struct Out {
    /// One over what multiplies its change.
    scale: f64,
    pull: f64,
    /// By pose (its column) and by the rig.
    poses: Vec<(usize, SVector<f64, 6>)>,
    rig: Vec<f64>,
}

/// The equations of a step, ready to be solved.
struct Reduced {
    system: Square,
    pull: Vec<f64>,
    chain: Chain,
    outs: Vec<Option<Out>>,
    /// The column of the pose of each node, and the one of the rig.
    poses: Vec<usize>,
    rig: usize,
    numbers: Vec<usize>,
}

impl Bundle {
    pub fn new(rig: Rig, noise: Noise) -> Bundle {
        Bundle {
            rig,
            guess: rig,
            spread: UNKNOWN,
            free: Freedom::default(),
            noise,
            nodes: Vec::new(),
            links: Vec::new(),
            marks: Vec::new(),
            sights: Vec::new(),
            priors: Vec::new(),
            tolerance: 2.0,
            gyro_spread: 0.02,
            accel_spread: 0.2,
        }
    }

    fn shot(&self, node: usize, part: f64) -> Shot {
        self.nodes[node].shot(&self.rig, part)
    }

    /// Where a mark is.
    pub fn place(&self, mark: &Mark) -> V3 {
        if mark.host == WORLD {
            return mark.at;
        }
        let shot = self.shot(mark.host, self.rig.part(&mark.px));
        shot.turn * self.rig.mount.out(&(self.rig.camera.ray(&mark.px) / mark.near)) + shot.at
    }

    fn placed(&self, mark: &Mark, rigged: bool) -> Placed {
        if mark.host == WORLD {
            return Placed { at: mark.at, by_near: V3::zeros(), by_turn: M3::zeros(), by_rig: SMatrix::zeros() };
        }
        let part = self.rig.part(&mark.px);
        let shot = self.shot(mark.host, part);
        let ray = self.rig.camera.ray(&mark.px);
        let seen = ray / mark.near;
        let body = self.rig.mount.out(&seen);
        let turn = self.nodes[mark.host].pose.turn;
        let mut by_rig = SMatrix::<f64, 3, RIG>::zeros();
        if rigged {
            let through = shot.turn * self.rig.mount.turn;
            by_rig.fixed_view_mut::<3, 3>(0, 0).copy_from(&(-through * hat(&seen)));
            by_rig.fixed_view_mut::<3, 3>(0, 3).copy_from(&shot.turn);
            let moving = shot.turn * shot.spin.cross(&body) + self.nodes[mark.host].speed;
            by_rig.set_column(DELAY, &moving);
            by_rig.set_column(DELAY + 1, &(moving * (part - 0.5)));
            let bent = self.rig.camera.ray_with(&ray) / mark.near;
            by_rig.fixed_view_mut::<3, NUMBERS>(0, CAMERA).copy_from(&(through.fixed_columns::<2>(0) * bent));
        }
        Placed {
            at: shot.turn * body + shot.at,
            by_near: -(shot.turn * (self.rig.mount.turn * seen)) / mark.near,
            by_turn: -turn * hat(&(shot.swept * body)),
            by_rig,
        }
    }

    /// How far a sight is from where the mark should be seen, in pixels.
    pub fn miss(&self, at: &V3, sight: &Sight) -> Option<V2> {
        let shot = self.shot(sight.node, self.rig.part(&sight.px));
        let seen = self.rig.mount.local(&shot.turn.tr_mul(&(at - shot.at)));
        Some(sight.px - self.rig.camera.project(&seen)?)
    }

    /// The same, in times what is expected, squared.
    pub fn oddness(&self, at: &V3, sight: &Sight) -> f64 {
        self.miss(at, sight).map_or(1.0e6, |m| (m.transpose() * sight.trust * m)[(0, 0)])
    }

    fn cost(&self) -> f64 {
        self.costs().iter().sum()
    }

    /// What the disagreements cost: of the sights, of the links, and of what was
    /// known beforehand.
    pub fn costs(&self) -> [f64; 3] {
        let limit = self.tolerance * self.tolerance;
        let mut sum = 0.0;
        for mark in &self.marks {
            let at = self.place(mark);
            for sight in &self.sights[mark.first..mark.first + mark.count] {
                sum += limit * (self.oddness(&at, sight) / limit).ln_1p();
            }
            if let Some((near, weight)) = mark.known {
                sum += weight * (mark.near - near).powi(2);
            }
        }
        let sights = sum;
        for link in &self.links {
            let (miss, _) = self.link_miss(link);
            sum += (miss.transpose() * trust(&link.stretch) * miss)[(0, 0)];
            let (a, b) = (&self.nodes[link.from], &self.nodes[link.to]);
            let (g, a_) = self.drift(link);
            sum += g * (b.gyro_off - a.gyro_off).norm_squared() + a_ * (b.accel_off - a.accel_off).norm_squared();
        }
        let links = sum - sights;
        for i in self.chain_starts() {
            let n = &self.nodes[i];
            sum += n.gyro_off.norm_squared() / self.gyro_spread.powi(2) + n.accel_off.norm_squared() / self.accel_spread.powi(2);
        }
        for p in &self.priors {
            let n = &self.nodes[p.node];
            for (miss, spread) in [(n.speed - p.speed, p.spread[0]), (n.gyro_off - p.gyro_off, p.spread[1]), (n.accel_off - p.accel_off, p.spread[2])] {
                sum += miss.norm_squared() / (spread * spread);
            }
        }
        let far = self.rig.from(&self.guess);
        sum += self.free.columns().iter().map(|i| (far[*i] / self.spread[*i]).powi(2)).sum::<f64>();
        [sights, links, sum - links - sights]
    }

    /// How much the changes of the offsets weigh: of the gyroscope and of the other.
    fn drift(&self, link: &Link) -> (f64, f64) {
        let dt = link.stretch.dt.max(1.0e-3);
        (1.0 / (self.noise.gyro_drift.powi(2) * dt), 1.0 / (self.noise.accel_drift.powi(2) * dt))
    }

    /// Nodes with a link after them and none before, that may change.
    fn chain_starts(&self) -> Vec<usize> {
        let mut first = vec![false; self.nodes.len()];
        self.links.iter().for_each(|l| first[l.from] = true);
        self.links.iter().for_each(|l| first[l.to] = false);
        (0..self.nodes.len()).filter(|i| first[*i] && !self.nodes[*i].fixed).collect()
    }

    /// What a link and its two nodes disagree in: turn, speed and place.
    fn link_miss(&self, link: &Link) -> (V9, (M3, M3, M3)) {
        let (a, b) = (&self.nodes[link.from], &self.nodes[link.to]);
        let (s, dt) = (&link.stretch, link.stretch.dt);
        let (turned, by_from, by_to, by_off) = s.turn_error(&a.pose.turn, &b.pose.turn, &a.gyro_off);
        let (_, speed, place) = s.with(&a.gyro_off, &a.accel_off, self.rig.skew - link.skew);
        let down = -V3::z() * self.rig.gravity;
        let mut miss = V9::zeros();
        miss.fixed_rows_mut::<3>(0).copy_from(&turned);
        miss.fixed_rows_mut::<3>(3).copy_from(&(a.pose.turn.tr_mul(&(b.speed - a.speed - down * dt)) - speed));
        miss.fixed_rows_mut::<3>(6).copy_from(&(a.pose.turn.tr_mul(&(b.pose.at - a.pose.at - a.speed * dt - down * (0.5 * dt * dt))) - place));
        (miss, (by_from, by_to, by_off))
    }

    /// Moves everything that is free until it agrees as well as it can. `go` is
    /// asked before each round.
    pub fn solve(&mut self, rounds: usize, mut go: impl FnMut() -> bool) -> Report {
        let mut report = Report { before: self.cost(), ..Report::default() };
        report.after = report.before;
        // The size of everything is held by very little compared to the rest: with
        // more than this it would hardly move.
        let mut damp = 1.0e-9;
        while report.rounds < rounds && go() {
            report.rounds += 1;
            let kept = (self.nodes.clone(), self.marks.iter().map(|m| m.near).collect::<Vec<_>>(), self.rig);
            let moved = self.round(damp);
            let cost = if moved { self.cost() } else { f64::INFINITY };
            if cost < report.after {
                let gain = report.after - cost;
                report.after = cost;
                damp = (damp * 0.1).max(1.0e-9);
                if gain < f64::max(0.05, SLIGHT * cost) {
                    report.settled = true;
                    break;
                }
            } else {
                self.nodes = kept.0;
                self.marks.iter_mut().zip(kept.1).for_each(|(m, near)| m.near = near);
                self.rig = kept.2;
                if damp > 1.0e3 || (cost.is_finite() && (cost - report.after).abs() < 1.0e-9 * report.after) {
                    report.settled = true;
                    break;
                }
                damp *= if damp < 1.0e-7 { 100.0 } else { 10.0 };
            }
        }
        report.costs = self.costs();
        report.counts = [self.sights.len(), self.links.len()];
        report
    }

    /// How sure the size of everything is: its typical error, in parts of it.
    pub fn size_doubt(&self) -> f64 {
        let Some(r) = self.reduce(1.0e-9) else { return f64::INFINITY };
        let free: Vec<(usize, V3)> = r.poses.iter().zip(&self.nodes).filter(|(p, _)| **p != usize::MAX).map(|(p, n)| (*p, n.pose.at)).collect();
        let middle = free.iter().map(|f| f.1).sum::<V3>() / free.len().max(1) as f64;
        let spread = free.iter().map(|f| (f.1 - middle).norm_squared()).sum::<f64>();
        if spread < 1.0e-9 {
            return f64::INFINITY;
        }
        // How the size changes with each place, and how sure that sum is.
        let mut by = vec![0.0; r.system.size];
        free.iter().for_each(|(p, at)| add(&mut by, p + 3, &((at - middle) / spread)));
        let mut solved = by.clone();
        r.system.solve(&mut solved);
        crate::dense::dot(&by, &solved).max(0.0).sqrt()
    }

    /// How sure each number of the rig is: its typical error, or what was expected
    /// of the ones that may not change.
    pub fn rig_doubt(&self) -> [f64; RIG] {
        let mut doubts = self.spread;
        let Some(r) = self.reduce(1.0e-9) else { return doubts };
        for (i, number) in r.numbers.iter().enumerate() {
            let mut solved = vec![0.0; r.system.size];
            solved[r.rig + i] = 1.0;
            r.system.solve(&mut solved);
            doubts[*number] = solved[r.rig + i].max(0.0).sqrt().min(self.spread[*number]);
        }
        doubts
    }

    /// The equations of a step, with only the poses and the rig left in them.
    fn reduce(&self, damp: f64) -> Option<Reduced> {
        // The columns of each node: its pose, and its speed and offsets.
        let mut poses = vec![usize::MAX; self.nodes.len()];
        let mut count = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            if !node.fixed {
                poses[i] = count;
                count += 6;
            }
        }
        let numbers = self.free.columns();
        let rig = count;
        let size = rig + numbers.len();
        let mut system = Square::new(size);
        let mut pull = vec![0.0; size];

        let mut chain = Chain::new(self, &poses, rig, &numbers);
        self.add_links(&mut system, &mut pull, &mut chain, &poses, rig, &numbers);
        let outs = self.add_sights(&mut system, &mut pull, &poses, rig, &numbers, damp);
        let far = self.rig.from(&self.guess);
        for (i, number) in numbers.iter().enumerate() {
            let weight = 1.0 / self.spread[*number].powi(2);
            system.add(rig + i, rig + i, weight);
            pull[rig + i] -= weight * far[*number];
        }
        if !self.nodes.iter().any(|n| n.fixed) && !self.marks.iter().any(|m| m.host == WORLD) {
            self.hold(&mut system, &poses);
        }
        for i in 0..size {
            let on = system.at(i, i);
            system.add(i, i, damp * on.max(1.0e-6) + 1.0e-9);
        }
        if !chain.eliminate(&mut system, &mut pull, damp) || !system.factor() {
            return None;
        }
        Some(Reduced { system, pull, chain, outs, poses, rig, numbers })
    }

    /// One step. `false` if the equations have no solution.
    fn round(&mut self, damp: f64) -> bool {
        let Some(Reduced { system, pull, chain, outs, poses, rig, numbers }) = self.reduce(damp) else { return false };
        let mut moves = pull;
        system.solve(&mut moves);
        if moves.iter().any(|m| !m.is_finite()) {
            return false;
        }

        let motions = chain.finish(&moves);
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if poses[i] != usize::MAX {
                let m = &moves[poses[i]..poses[i] + 6];
                node.pose = node.pose.moved(&V3::new(m[0], m[1], m[2]), &V3::new(m[3], m[4], m[5]));
            }
            if let Some(m) = motions[i] {
                node.speed += m.fixed_rows::<3>(0);
                node.gyro_off += m.fixed_rows::<3>(3);
                node.accel_off += m.fixed_rows::<3>(6);
            }
        }
        if !numbers.is_empty() {
            let mut step = [0.0; RIG];
            numbers.iter().enumerate().for_each(|(i, number)| step[*number] = moves[rig + i]);
            self.rig = self.rig.moved(&step);
        }
        for (mark, out) in self.marks.iter_mut().zip(&outs) {
            let Some(out) = out else { continue };
            let mut left = out.pull;
            for (column, by) in &out.poses {
                left -= (0..6).map(|i| by[i] * moves[column + i]).sum::<f64>();
            }
            left -= out.rig.iter().zip(&moves[rig..]).map(|(a, b)| a * b).sum::<f64>();
            // It cannot go behind the camera, nor halve its distance at once.
            mark.blur = out.scale.sqrt();
            mark.near = (mark.near + left * out.scale).clamp(mark.near * 0.4, mark.near * 2.5).clamp(1.0e-3, 50.0);
        }
        true
    }

    /// With nothing fixed, the first node keeps its place and where it faces.
    fn hold(&self, system: &mut Square, poses: &[usize]) {
        let Some(first) = poses.iter().position(|p| *p != usize::MAX) else { return };
        let up = self.nodes[first].pose.turn.tr_mul(&V3::z());
        let mut block = M6::zeros();
        block.fixed_view_mut::<3, 3>(0, 0).copy_from(&(up * up.transpose() * 1.0e10));
        block.fixed_view_mut::<3, 3>(3, 3).copy_from(&(M3::identity() * 1.0e10));
        system.add_block(poses[first], poses[first], &block);
    }

    /// What every mark says, once it is taken out: several at the same time if
    /// there are many.
    fn add_sights(&self, system: &mut Square, pull: &mut [f64], poses: &[usize], rig: usize, numbers: &[usize], damp: f64) -> Vec<Option<Out>> {
        if self.sights.len() < MANY {
            return self.add_some(&self.marks, system, pull, poses, rig, numbers, damp);
        }
        // Each one costs as much as the pairs of nodes that see it.
        let cost = |m: &Mark| m.count * (m.count + 40);
        let each = self.marks.iter().map(cost).sum::<usize>() / HANDS + 1;
        let mut parts: Vec<&[Mark]> = Vec::new();
        let (mut start, mut sum) = (0, 0);
        for (i, mark) in self.marks.iter().enumerate() {
            sum += cost(mark);
            if sum >= each || i + 1 == self.marks.len() {
                parts.push(&self.marks[start..=i]);
                (start, sum) = (i + 1, 0);
            }
        }
        let size = system.size;
        let done = shared(&parts, 1, |marks| {
            let (mut system, mut pull) = (Square::new(size), vec![0.0; size]);
            let outs = self.add_some(marks, &mut system, &mut pull, poses, rig, numbers, damp);
            (system, pull, outs)
        });
        let mut outs = Vec::with_capacity(self.marks.len());
        for (part, theirs, some) in done {
            system.join(&part);
            pull.iter_mut().zip(theirs).for_each(|(a, b)| *a += b);
            outs.extend(some);
        }
        outs
    }

    #[allow(clippy::too_many_arguments)]
    fn add_some(&self, marks: &[Mark], system: &mut Square, pull: &mut [f64], poses: &[usize], rig: usize, numbers: &[usize], damp: f64) -> Vec<Option<Out>> {
        let limit = self.tolerance * self.tolerance;
        let camera = &self.rig.camera;
        let rigged = !numbers.is_empty();
        let count = numbers.len();
        let mut rig_block = vec![0.0; count * count];
        let outs = marks
            .iter()
            .map(|mark| {
                let sights = &self.sights[mark.first..mark.first + mark.count];
                let placed = self.placed(mark, rigged);
                let host = if mark.host == WORLD { usize::MAX } else { poses[mark.host] };
                let mut out = Out { scale: 0.0, pull: 0.0, poses: Vec::with_capacity(sights.len() + 1), rig: vec![0.0; count] };
                let mut weight = 0.0;
                let mut host_all = (M6::zeros(), SVector::<f64, 6>::zeros(), SVector::<f64, 6>::zeros());
                for sight in sights {
                    if sight.node == mark.host {
                        continue;
                    }
                    let part = self.rig.part(&sight.px);
                    let shot = self.shot(sight.node, part);
                    let body = shot.turn.tr_mul(&(placed.at - shot.at));
                    let seen = self.rig.mount.local(&body);
                    let Some((px, by_seen)) = camera.project_with(&seen) else { continue };
                    let miss = sight.px - px;
                    let odd = (miss.transpose() * sight.trust * miss)[(0, 0)];
                    let w = sight.trust / (1.0 + odd / limit);
                    let by_body = by_seen * self.rig.mount.turn.transpose();
                    let by_world = by_body * shot.turn.transpose();

                    let by_near = by_world * placed.by_near;
                    let w_near = w * by_near;
                    weight += by_near.dot(&w_near);
                    out.pull += w_near.dot(&miss);

                    let target = poses[sight.node];
                    let mut by_target = M26::zeros();
                    if target != usize::MAX {
                        by_target.fixed_view_mut::<2, 3>(0, 0).copy_from(&(by_body * shot.swept.transpose() * hat(&(shot.swept * body))));
                        by_target.fixed_view_mut::<2, 3>(0, 3).copy_from(&-by_world);
                        let wj = w * by_target;
                        system.add_block(target, target, &(by_target.transpose() * wj));
                        add(pull, target, &(wj.transpose() * miss));
                        out.poses.push((target, wj.transpose() * by_near));
                    }
                    let mut by_host = M26::zeros();
                    if host != usize::MAX {
                        by_host.fixed_view_mut::<2, 3>(0, 0).copy_from(&(by_world * placed.by_turn));
                        by_host.fixed_view_mut::<2, 3>(0, 3).copy_from(&by_world);
                        let wj = w * by_host;
                        host_all.0 += by_host.transpose() * wj;
                        host_all.1 += wj.transpose() * miss;
                        host_all.2 += wj.transpose() * by_near;
                        if target != usize::MAX {
                            system.add_block(host, target, &(wj.transpose() * by_target));
                        }
                    }
                    if rigged {
                        let mut by_rig: Rigged = by_world * placed.by_rig;
                        let own = camera.numbers_with(&seen);
                        let turned = by_seen * hat(&seen);
                        let shifted = by_seen * self.rig.mount.turn.transpose();
                        let moving = by_body * (-shot.spin.cross(&body) - shot.turn.tr_mul(&self.nodes[sight.node].speed));
                        for r in 0..2 {
                            for c in 0..3 {
                                by_rig[(r, c)] += turned[(r, c)];
                                by_rig[(r, 3 + c)] -= shifted[(r, c)];
                            }
                            by_rig[(r, DELAY)] += moving[r];
                            by_rig[(r, DELAY + 1)] += moving[r] * (part - 0.5);
                            for c in 0..NUMBERS {
                                by_rig[(r, CAMERA + c)] += own[(r, c)];
                            }
                        }
                        let wr = w * by_rig;
                        for (i, a) in numbers.iter().enumerate() {
                            let column = wr.column(*a);
                            // Most of the curve has nothing to do with this one.
                            if column[0] == 0.0 && column[1] == 0.0 {
                                continue;
                            }
                            for (j, b) in numbers[..=i].iter().enumerate() {
                                rig_block[i * count + j] += column.dot(&by_rig.column(*b));
                            }
                            pull[rig + i] += column.dot(&miss);
                            out.rig[i] += column.dot(&by_near);
                            let row = &mut system.row_mut(rig + i)[..rig];
                            if target != usize::MAX {
                                for c in 0..6 {
                                    row[target + c] += column.dot(&by_target.column(c));
                                }
                            }
                            if host != usize::MAX {
                                for c in 0..6 {
                                    row[host + c] += column.dot(&by_host.column(c));
                                }
                            }
                        }
                    }
                }
                if host != usize::MAX {
                    system.add_block(host, host, &host_all.0);
                    add(pull, host, &host_all.1);
                    out.poses.push((host, host_all.2));
                }
                if let Some((near, known)) = mark.known {
                    weight += known;
                    out.pull += known * (near - mark.near);
                }
                if mark.fixed || weight <= 0.0 {
                    return None;
                }
                // Once the mark is taken out, everything it touched is tied together.
                out.scale = 1.0 / (weight * (1.0 + damp) + 1.0e-9);
                for (i, (a, by_a)) in out.poses.iter().enumerate() {
                    let scaled = by_a * out.scale;
                    for (b, by_b) in &out.poses[..=i] {
                        system.add_block(*a, *b, &(-scaled * by_b.transpose()));
                    }
                    add(pull, *a, &(-scaled * out.pull));
                    for (k, r) in out.rig.iter().enumerate() {
                        let row = &mut system.row_mut(rig + k)[*a..a + 6];
                        row.iter_mut().zip(scaled.iter()).for_each(|(x, s)| *x -= s * r);
                    }
                }
                for i in 0..count {
                    for j in 0..=i {
                        rig_block[i * count + j] -= out.rig[i] * out.rig[j] * out.scale;
                    }
                    pull[rig + i] -= out.rig[i] * out.pull * out.scale;
                }
                Some(out)
            })
            .collect();
        for i in 0..count {
            for j in 0..=i {
                system.add(rig + i, rig + j, rig_block[i * count + j]);
            }
        }
        outs
    }

    fn add_links(&self, system: &mut Square, pull: &mut [f64], chain: &mut Chain, poses: &[usize], rig: usize, numbers: &[usize]) {
        let column = |number: usize| numbers.iter().position(|n| *n == number).map(|i| rig + i);
        let (gravity, skew) = (column(PULL), column(SKEW));
        for link in &self.links {
            let (a, b) = (link.from, link.to);
            let (first, second) = (&self.nodes[a], &self.nodes[b]);
            let (s, dt) = (&link.stretch, link.stretch.dt);
            let (miss, (turn_from, turn_to, turn_off)) = self.link_miss(link);
            let w = trust(s);
            let back = first.pose.turn.transpose();
            let down = -V3::z() * self.rig.gravity;
            let speed = back * (second.speed - first.speed - down * dt);
            let place = back * (second.pose.at - first.pose.at - first.speed * dt - down * (0.5 * dt * dt));

            // By pose: turn and place. By motion: speed and the two offsets.
            let (mut pose_a, mut pose_b) = (M96::zeros(), M96::zeros());
            pose_a.fixed_view_mut::<3, 3>(0, 0).copy_from(&turn_from);
            pose_a.fixed_view_mut::<3, 3>(3, 0).copy_from(&hat(&speed));
            pose_a.fixed_view_mut::<3, 3>(6, 0).copy_from(&hat(&place));
            pose_a.fixed_view_mut::<3, 3>(6, 3).copy_from(&-back);
            pose_b.fixed_view_mut::<3, 3>(0, 0).copy_from(&turn_to);
            pose_b.fixed_view_mut::<3, 3>(6, 3).copy_from(&back);
            let (mut motion_a, mut motion_b) = (M9::zeros(), M9::zeros());
            motion_a.fixed_view_mut::<3, 3>(3, 0).copy_from(&-back);
            motion_a.fixed_view_mut::<3, 3>(6, 0).copy_from(&(-back * dt));
            motion_a.fixed_view_mut::<3, 3>(0, 3).copy_from(&turn_off);
            motion_a.fixed_view_mut::<3, 3>(3, 3).copy_from(&-s.speed_gyro);
            motion_a.fixed_view_mut::<3, 3>(6, 3).copy_from(&-s.place_gyro);
            motion_a.fixed_view_mut::<3, 3>(3, 6).copy_from(&-s.speed_accel);
            motion_a.fixed_view_mut::<3, 3>(6, 6).copy_from(&-s.place_accel);
            motion_b.fixed_view_mut::<3, 3>(3, 0).copy_from(&back);
            let mut by_pull = V9::zeros();
            by_pull.fixed_rows_mut::<3>(3).copy_from(&(back * V3::z() * dt));
            by_pull.fixed_rows_mut::<3>(6).copy_from(&(back * V3::z() * (0.5 * dt * dt)));

            // The equations are J · step = -miss.
            let (wa, wb) = (w * pose_a, w * pose_b);
            let (ma, mb) = (w * motion_a, w * motion_b);
            let (pa, pb) = (poses[a], poses[b]);
            if pa != usize::MAX {
                system.add_block(pa, pa, &(pose_a.transpose() * wa));
                add(pull, pa, &-(wa.transpose() * miss));
            }
            if pb != usize::MAX {
                system.add_block(pb, pb, &(pose_b.transpose() * wb));
                add(pull, pb, &-(wb.transpose() * miss));
                if pa != usize::MAX {
                    system.add_block(pb, pa, &(pose_b.transpose() * wa));
                }
            }
            let mut by_skew = V9::zeros();
            by_skew.fixed_rows_mut::<3>(3).copy_from(&-s.speed_skew);
            by_skew.fixed_rows_mut::<3>(6).copy_from(&-s.place_skew);
            let own = [(gravity, by_pull, w * by_pull), (skew, by_skew, w * by_skew)];
            for (g, by, w_by) in &own {
                let Some(g) = *g else { continue };
                system.add(g, g, by.dot(w_by));
                pull[g] -= w_by.dot(&miss);
                for (p, j) in [(pa, &pose_a), (pb, &pose_b)] {
                    if p != usize::MAX {
                        let v = j.transpose() * w_by;
                        (0..6).for_each(|c| system.add(g, p + c, v[c]));
                    }
                }
            }
            if let (Some(g), Some(k)) = (gravity, skew) {
                system.add(g, k, by_pull.dot(&own[1].2));
            }
            let (gyro, accel) = self.drift(link);
            let mut hold = M9::zeros();
            for i in 0..3 {
                hold[(3 + i, 3 + i)] = gyro;
                hold[(6 + i, 6 + i)] = accel;
            }
            let mut apart = V9::zeros();
            apart.fixed_rows_mut::<3>(3).copy_from(&(second.gyro_off - first.gyro_off));
            apart.fixed_rows_mut::<3>(6).copy_from(&(second.accel_off - first.accel_off));
            let held = hold * apart;
            for (node, j, wj, sign) in [(a, &motion_a, &ma, 1.0), (b, &motion_b, &mb, -1.0)] {
                let Some(row) = chain.row(node) else { continue };
                row.own += j.transpose() * wj + hold;
                row.pull += -(wj.transpose() * miss) + held * sign;
                for (p, wp) in [(pa, &wa), (pb, &wb)] {
                    if p != usize::MAX {
                        row.tie(p, &(j.transpose() * wp));
                    }
                }
                for (g, _, w_by) in &own {
                    if let Some(g) = *g {
                        row.tie(g, &(j.transpose() * w_by));
                    }
                }
            }
            if chain.row(a).is_some() && let Some(next) = chain.row(b) {
                next.before += motion_b.transpose() * ma - hold;
            }
        }
        for i in self.chain_starts() {
            let (n, g, a) = (&self.nodes[i], self.gyro_spread.powi(-2), self.accel_spread.powi(-2));
            let Some(row) = chain.row(i) else { continue };
            for k in 0..3 {
                row.own[(3 + k, 3 + k)] += g;
                row.own[(6 + k, 6 + k)] += a;
                row.pull[3 + k] -= g * n.gyro_off[k];
                row.pull[6 + k] -= a * n.accel_off[k];
            }
        }
        for p in &self.priors {
            let n = &self.nodes[p.node];
            let Some(row) = chain.row(p.node) else { continue };
            for (i, (miss, spread)) in [(n.speed - p.speed, p.spread[0]), (n.gyro_off - p.gyro_off, p.spread[1]), (n.accel_off - p.accel_off, p.spread[2])].into_iter().enumerate() {
                let weight = 1.0 / (spread * spread);
                for k in 0..3 {
                    row.own[(3 * i + k, 3 * i + k)] += weight;
                    row.pull[3 * i + k] -= weight * miss[k];
                }
            }
        }
    }
}

fn trust(s: &Stretch) -> M9 {
    // The place and the speed of very short stretches are almost the same thing.
    let mut blur = s.blur;
    for i in 0..9 {
        blur[(i, i)] += [1.0e-10, 1.0e-10, 1.0e-12][i / 3];
    }
    blur.cholesky().map_or_else(M9::zeros, |c| c.inverse())
}

fn add<const N: usize>(pull: &mut [f64], at: usize, v: &SVector<f64, N>) {
    pull[at..at + N].iter_mut().zip(v.iter()).for_each(|(p, x)| *p += x);
}

/// The speeds and offsets of the nodes, each tied only to the one before and to
/// some poses.
struct Chain {
    rows: Vec<Row>,
    /// Which row is of each node.
    of: Vec<Option<usize>>,
}

struct Row {
    own: M9,
    /// With the row before it.
    before: M9,
    pull: V9,
    /// With the poses and the rig: nine lines as long as the system.
    ties: Vec<f64>,
    size: usize,
    /// The poses it is tied to; the rig, always.
    from: usize,
    to: usize,
    rig: usize,
    // Once eliminated.
    triangle: M9,
}

impl Row {
    fn tie<const C: usize>(&mut self, column: usize, block: &SMatrix<f64, 9, C>) {
        for r in 0..9 {
            for c in 0..C {
                self.ties[r * self.size + column + c] += block[(r, c)];
            }
        }
        if column < self.rig {
            self.from = self.from.min(column);
            self.to = self.to.max(column + C);
        }
    }
}

impl Chain {
    fn new(bundle: &Bundle, poses: &[usize], rig: usize, numbers: &[usize]) -> Chain {
        let mut chain = Chain { rows: Vec::new(), of: vec![None; poses.len()] };
        let mut linked = vec![false; poses.len()];
        for link in &bundle.links {
            linked[link.from] = true;
            linked[link.to] = true;
        }
        let size = rig + numbers.len();
        for i in 0..poses.len() {
            if linked[i] && poses[i] != usize::MAX {
                chain.of[i] = Some(chain.rows.len());
                chain.rows.push(Row {
                    own: M9::zeros(),
                    before: M9::zeros(),
                    pull: V9::zeros(),
                    ties: vec![0.0; 9 * size],
                    size,
                    from: rig,
                    to: 0,
                    rig,
                    triangle: M9::zeros(),
                });
            }
        }
        chain
    }

    fn row(&mut self, node: usize) -> Option<&mut Row> {
        self.of[node].map(|i| &mut self.rows[i])
    }

    /// Takes the rows out of the equations, the first one first.
    fn eliminate(&mut self, system: &mut Square, pull: &mut [f64], damp: f64) -> bool {
        for i in 0..self.rows.len() {
            let (done, rest) = self.rows.split_at_mut(i);
            let row = &mut rest[0];
            for k in 0..9 {
                row.own[(k, k)] += damp * row.own[(k, k)] + 1.0e-9;
            }
            if let Some(last) = done.last()
                && row.before != M9::zeros()
            {
                // The row before, already divided by its triangle.
                let tie = last.triangle.solve_lower_triangular_unchecked(&row.before.transpose());
                row.own -= tie.transpose() * tie;
                row.pull -= tie.transpose() * last.pull;
                let size = row.size;
                for r in 0..9 {
                    for k in 0..9 {
                        let by = tie[(k, r)];
                        for range in [last.from..last.to, last.rig..size] {
                            let theirs = &last.ties[k * size..(k + 1) * size][range.clone()];
                            row.ties[r * size..(r + 1) * size][range].iter_mut().zip(theirs).for_each(|(x, y)| *x -= by * y);
                        }
                    }
                }
                row.from = row.from.min(last.from);
                row.to = row.to.max(last.to);
                row.before = tie.transpose();
            }
            let Some(triangle) = row.own.cholesky() else { return false };
            row.triangle = triangle.l();
            let size = row.size;
            row.pull = row.triangle.solve_lower_triangular_unchecked(&row.pull);
            for r in 0..9 {
                let (above, here) = row.ties.split_at_mut(r * size);
                let here = &mut here[..size];
                for range in [row.from..row.to, row.rig..size] {
                    let mine = &mut here[range.clone()];
                    for k in 0..r {
                        let by = row.triangle[(r, k)];
                        mine.iter_mut().zip(&above[k * size..(k + 1) * size][range.clone()]).for_each(|(x, y)| *x -= by * y);
                    }
                    let one = 1.0 / row.triangle[(r, r)];
                    mine.iter_mut().for_each(|x| *x *= one);
                }
            }
        }
        // What they leave between the poses they were tied to.
        for row in &self.rows {
            for r in 0..9 {
                let line = &row.ties[r * row.size..(r + 1) * row.size];
                pull.iter_mut().zip(line).for_each(|(p, by)| *p -= by * row.pull[r]);
            }
        }
        let rows = &self.rows;
        system.each_row(0, |p, target| {
            for row in rows {
                let on_rig = p >= row.rig;
                if !on_rig && !(row.from..row.to).contains(&p) {
                    continue;
                }
                let ranges = [row.from..row.to.min(p + 1), if on_rig { row.rig..p + 1 } else { 0..0 }];
                for three in row.ties.chunks_exact(3 * row.size) {
                    let (a, rest) = three.split_at(row.size);
                    let (b, c) = rest.split_at(row.size);
                    let by = [a[p], b[p], c[p]];
                    for range in ranges.iter().filter(|r| r.start < r.end) {
                        let (a, b, c) = (&a[range.clone()], &b[range.clone()], &c[range.clone()]);
                        for (((x, a), b), c) in target[range.clone()].iter_mut().zip(a).zip(b).zip(c) {
                            *x -= by[0] * a + by[1] * b + by[2] * c;
                        }
                    }
                }
            }
        });
        true
    }

    /// How much each node changes, given the poses.
    fn finish(&self, moves: &[f64]) -> Vec<Option<V9>> {
        let mut out = vec![V9::zeros(); self.rows.len()];
        for i in (0..self.rows.len()).rev() {
            let row = &self.rows[i];
            let mut left = row.pull;
            for r in 0..9 {
                let line = &row.ties[r * row.size..(r + 1) * row.size];
                left[r] -= crate::dense::dot(&line[row.from.min(row.to)..row.to], &moves[row.from.min(row.to)..row.to])
                    + crate::dense::dot(&line[row.rig..], &moves[row.rig..]);
            }
            if let Some(next) = self.rows.get(i + 1)
                && next.before != M9::zeros()
            {
                left -= next.before.transpose() * out[i + 1];
            }
            out[i] = row.triangle.tr_solve_lower_triangular_unchecked(&left);
        }
        self.of.iter().map(|row| row.map(|i| out[i])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Dice, nanos};
    use crate::motion::Readings;
    use crate::sim::{Eye, Path, room};

    pub struct Scene {
        pub readings: Readings,
        pub times: Vec<f64>,
        pub truth: Bundle,
    }

    /// A phone that looks at a room, with every number exact.
    pub fn scene(seed: u64, count: usize, gap: f64, noise: Option<(f64, &Noise)>) -> Scene {
        let mut dice = Dice::new(seed);
        let (path, eye) = (Path::new(seed, 1.0), Eye::new());
        let end = 0.5 + gap * count as f64 + 0.5;
        let readings = match noise {
            Some((_, n)) => path.readings(0.0, end, 400.0, Some((n, &mut dice))),
            None => path.readings(0.0, end, 800.0, None),
        };
        let model = noise.map_or(Noise::default(), |n| *n.1);
        let rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.0, sweep: eye.sweep, gravity: 9.81, skew: 0.0 };
        let mut b = Bundle::new(rig, model);
        let times: Vec<f64> = (0..count).map(|i| 0.5 + gap * i as f64).collect();
        for t in &times {
            let m = path.at(*t);
            b.nodes.push(Node {
                pose: m.pose,
                speed: m.speed,
                gyro_off: V3::zeros(),
                accel_off: V3::zeros(),
                sweep: Sweep::new(&readings, nanos(*t), &V3::zeros()),
                push: m.accel,
                late: 0.0,
                open: 0.0,
                fixed: false,
            });
        }
        for i in 1..count {
            let steps = readings.steps(nanos(times[i - 1]), nanos(times[i]));
            b.links.push(Link { from: i - 1, to: i, stretch: Stretch::new(&steps, V3::zeros(), V3::zeros(), &model), skew: 0.0 });
        }
        let blur = noise.map_or(0.0, |n| n.0);
        for p in room(400, &mut dice) {
            let seen: Vec<(usize, V2)> = times.iter().enumerate().filter_map(|(i, t)| Some((i, eye.sees(&path, *t, &p)?))).collect();
            if seen.len() < 3 {
                continue;
            }
            let (host, px) = seen[0];
            // Along the ray of the exact pixel, at the row it was read.
            let part = (px.y + 0.5) / 480.0;
            let camera = path.at(times[host] + (part - 0.5) * eye.sweep).pose * eye.mount;
            let near = 1.0 / camera.local(&p).z;
            let first = b.sights.len();
            b.sights.extend(seen[1..].iter().map(|(node, px)| Sight {
                node: *node,
                px: px + V2::new(dice.normal(), dice.normal()) * blur,
                trust: M2::identity() / (blur * blur).max(0.01),
            }));
            b.marks.push(Mark { host, at: V3::zeros(), px, near, blur: 0.0, known: None, fixed: false, first, count: seen.len() - 1 });
        }
        Scene { readings, times, truth: b }
    }

    fn worst(a: &Bundle, b: &Bundle) -> (f64, f64) {
        a.nodes.iter().zip(&b.nodes).map(|(x, y)| x.pose.apart(&y.pose)).fold((0.0, 0.0), |m, d| (m.0.max(d.0), m.1.max(d.1)))
    }

    #[test]
    fn the_exact_scene_costs_nothing() {
        let s = scene(1, 8, 0.25, None);
        assert!(s.truth.marks.len() > 80, "{}", s.truth.marks.len());
        let mut worst: f64 = 0.0;
        for mark in &s.truth.marks {
            let at = s.truth.place(mark);
            for sight in &s.truth.sights[mark.first..mark.first + mark.count] {
                worst = worst.max(s.truth.miss(&at, sight).unwrap().norm());
            }
        }
        assert!(worst < 0.02, "{worst}");
    }

    /// The slope of the cost with every number, against the one the equations use.
    #[test]
    fn slopes_are_right() {
        let mut s = scene(2, 4, 0.3, None).truth;
        let mut dice = Dice::new(9);
        s.free = Freedom::ALL;
        for n in &mut s.nodes {
            n.pose = n.pose.moved(&(dice.vector() * 0.002), &(dice.vector() * 0.002));
            n.speed += dice.vector() * 0.01;
            n.gyro_off += dice.vector() * 0.002;
            n.accel_off += dice.vector() * 0.02;
        }
        s.rig.delay = 0.002;
        s.rig.skew = 0.001;
        s.priors.push(Prior { node: 2, speed: V3::new(0.1, 0.0, 0.0), gyro_off: V3::zeros(), accel_off: V3::x() * 0.1, spread: [0.05, 0.001, 0.05] });
        s.marks[3].known = Some((s.marks[3].near * 1.01, 1.0e4));
        let numbers = s.free.columns();
        let poses: Vec<usize> = (0..4).map(|i| i * 6).collect();
        let rig = 24;
        let mut system = Square::new(rig + numbers.len());
        let mut pull = vec![0.0; rig + numbers.len()];
        let mut chain = Chain::new(&s, &poses, rig, &numbers);
        s.add_links(&mut system, &mut pull, &mut chain, &poses, rig, &numbers);
        let by_motion: Vec<V9> = chain.rows.iter().map(|r| r.pull).collect();
        // The marks held, so that they do not take part of the slope.
        let mut held = s.clone();
        held.marks.iter_mut().for_each(|m| m.fixed = true);
        held.add_sights(&mut system, &mut pull, &poses, rig, &numbers, 0.0);
        let far = s.rig.from(&s.guess);
        numbers.iter().enumerate().for_each(|(i, n)| pull[rig + i] -= far[*n] / s.spread[*n].powi(2));

        let slope = |change: &dyn Fn(&mut Bundle, f64), step: f64| {
            let (mut more, mut less) = (s.clone(), s.clone());
            change(&mut more, step);
            change(&mut less, -step);
            (more.cost() - less.cost()) / (2.0 * step)
        };
        let check = |name: String, found: f64, said: f64, scale: f64| {
            assert!((found + 2.0 * said).abs() < 2.0e-3 * scale.max(found.abs()), "{name}: {found} {}", -2.0 * said);
        };
        for node in 0..4 {
            for k in 0..3 {
                let axis = V3::ith(k, 1.0);
                check(format!("turn {node} {k}"), slope(&|b, d| b.nodes[node].pose = b.nodes[node].pose.moved(&(axis * d), &V3::zeros()), 1.0e-6), pull[node * 6 + k], 1.0e4);
                check(format!("place {node} {k}"), slope(&|b, d| b.nodes[node].pose.at[k] += d, 1.0e-6), pull[node * 6 + 3 + k], 1.0e4);
                check(format!("gyro {node} {k}"), slope(&|b, d| b.nodes[node].gyro_off[k] += d, 1.0e-7), by_motion[node][3 + k], 1.0e4);
                check(format!("accel {node} {k}"), slope(&|b, d| b.nodes[node].accel_off[k] += d, 1.0e-6), by_motion[node][6 + k], 1.0e3);
            }
        }
        // The sights also depend a little on the speed, on purpose left out: only the links are compared.
        let mut alone = s.clone();
        alone.marks.clear();
        for node in 0..4 {
            for k in 0..3 {
                let (mut more, mut less) = (alone.clone(), alone.clone());
                more.nodes[node].speed[k] += 1.0e-6;
                less.nodes[node].speed[k] -= 1.0e-6;
                check(format!("speed {node} {k}"), (more.cost() - less.cost()) / 2.0e-6, by_motion[node][k], 1.0e3);
            }
        }
        for (i, number) in numbers.iter().enumerate() {
            let change = |b: &mut Bundle, d: f64| match *number {
                n if n < 3 => b.rig.mount.turn *= exp(&(V3::ith(n, 1.0) * d)),
                n if n < 6 => b.rig.mount.at[n - 3] += d,
                DELAY => b.rig.delay += d,
                n if n == DELAY + 1 => b.rig.sweep += d,
                PULL => b.rig.gravity += d,
                SKEW => b.rig.skew += d,
                n => b.rig.camera.numbers[n - CAMERA] += d,
            };
            let step = if (CAMERA..CAMERA + 4).contains(number) { 1.0e-3 } else { 1.0e-6 };
            check(format!("rig {number}"), slope(&change, step), pull[rig + i], 1.0e3);
        }
    }

    #[test]
    fn a_moved_scene_goes_back() {
        let s = scene(3, 10, 0.25, None).truth;
        let mut moved = s.clone();
        let mut dice = Dice::new(4);
        for n in moved.nodes.iter_mut().skip(1) {
            n.pose = n.pose.moved(&(dice.vector() * 0.02), &(dice.vector() * 0.03));
            n.speed += dice.vector() * 0.1;
        }
        moved.marks.iter_mut().for_each(|m| m.near *= 1.0 + 0.2 * dice.normal().clamp(-2.0, 2.0));
        let report = moved.solve(30, || true);
        let (turn, place) = worst(&moved, &s);
        println!("{report:?} {turn:.2e} rad {place:.2e} m");
        assert!(turn < 3.0e-4 && place < 5.0e-4, "{turn} {place}");
    }

    #[test]
    fn it_works_with_noise_and_finds_the_offsets() {
        let noise = Noise { gyro: 2.0e-4, accel: 2.0e-3, gyro_drift: 1.0e-5, accel_drift: 1.0e-4, sight: 0.0, ..Noise::default() };
        let s = scene(5, 40, 0.25, Some((0.3, &noise)));
        let mut b = s.truth.clone();
        // The sensors add something, that nobody told.
        let (gyro, accel) = (V3::new(0.004, -0.006, 0.003), V3::new(0.05, -0.08, 0.06));
        let mut shifted = Readings::default();
        s.readings.iter().for_each(|r| shifted.add(crate::motion::Reading { gyro: r.gyro + gyro, accel: r.accel + accel, ..*r }));
        for link in &mut b.links {
            let steps = shifted.steps(nanos(s.times[link.from]), nanos(s.times[link.to]));
            link.stretch = Stretch::new(&steps, V3::zeros(), V3::zeros(), &noise);
        }
        let mut dice = Dice::new(6);
        for n in b.nodes.iter_mut().skip(1) {
            n.pose = n.pose.moved(&(dice.vector() * 0.01), &(dice.vector() * 0.02));
        }
        b.marks.iter_mut().for_each(|m| m.near *= 1.0 + 0.1 * dice.normal().clamp(-2.0, 2.0));
        let start = std::time::Instant::now();
        let report = b.solve(30, || true);
        let took = start.elapsed();
        let found = b.nodes[20];
        let (turn, place) = worst(&b, &s.truth);
        println!("{report:?} in {took:?}; {:.4}° {:.2} mm; gyro {:.2e} accel {:.2e}", turn.to_degrees(), place * 1000.0, (found.gyro_off - gyro).norm(), (found.accel_off - accel).norm());
        assert!((found.gyro_off - gyro).norm() < 5.0e-4);
        assert!((found.accel_off - accel).norm() < 0.02);
        assert!(place < 0.006 && turn < 0.003, "{turn} {place}");
    }

    #[test]
    fn the_camera_is_found_too() {
        let noise = Noise { gyro: 2.0e-4, accel: 2.0e-3, gyro_drift: 1.0e-5, accel_drift: 1.0e-4, sight: 0.0, ..Noise::default() };
        let s = scene(7, 60, 0.25, Some((0.2, &noise)));
        let mut b = s.truth.clone();
        b.free = Freedom::ALL;
        b.rig.camera.numbers[0] += 9.0;
        b.rig.camera.numbers[1] += 9.0;
        b.rig.camera.numbers[2] -= 5.0;
        b.rig.camera.numbers[3] += 6.0;
        b.rig.camera.numbers[4] = 0.0;
        b.rig.camera.numbers[5] = 0.0;
        b.rig.mount = b.rig.mount.moved(&V3::new(0.01, -0.01, 0.015), &V3::new(0.01, -0.01, 0.005));
        b.rig.delay = 0.004;
        b.rig.sweep = 0.01;
        // The steps were made as if the accelerometer was somewhere else in time.
        for link in &mut b.links {
            let mut late = s.readings.clone();
            late.skew = -0.002;
            let steps = late.steps(nanos(s.times[link.from]), nanos(s.times[link.to]));
            link.stretch = Stretch::new(&steps, V3::zeros(), V3::zeros(), &noise);
        }
        let report = b.solve(60, || true);
        let (true_rig, rig) = (s.truth.rig, b.rig);
        let off: Vec<f64> = rig.camera.numbers.iter().zip(&true_rig.camera.numbers).map(|(a, b)| a - b).collect();
        let (turn, place) = rig.mount.apart(&true_rig.mount);
        println!("{report:?}\n{off:.4?} mount {:.4}° {:.2} mm, delay {:.3} ms, sweep {:.3} ms, gravity {:.4}, between the sensors {:.3} ms", turn.to_degrees(), place * 1000.0, rig.delay * 1000.0, (rig.sweep - true_rig.sweep) * 1000.0, rig.gravity - 9.81, (rig.skew - 0.002) * 1000.0);
        assert!(off[..4].iter().all(|o| o.abs() < 1.0));
        assert!(turn < 0.002 && place < 0.005);
        assert!(rig.delay.abs() < 0.0003 && (rig.sweep - true_rig.sweep).abs() < 0.0005);
        assert!((rig.skew - 0.002).abs() < 0.0003);
    }

    #[test]
    fn a_break_in_the_chain_is_fine() {
        let s = scene(8, 9, 0.25, None).truth;
        let mut b = s.clone();
        b.links.remove(4);
        let mut dice = Dice::new(4);
        for n in b.nodes.iter_mut().skip(1) {
            n.pose = n.pose.moved(&(dice.vector() * 0.01), &(dice.vector() * 0.02));
        }
        b.solve(30, || true);
        // Both halves fit together, as seen from the first of them.
        for (n, right) in b.nodes.iter().zip(&s.nodes) {
            let (turn, place) = (b.nodes[0].pose.inverse() * n.pose).apart(&(s.nodes[0].pose.inverse() * right.pose));
            assert!(turn < 1.0e-4 && place < 1.0e-3, "{turn} {place}");
        }
        // How all of it leans is known worse: in two seconds, a leaning and an
        // accelerometer that adds something look alike.
        let (turn, place) = worst(&b, &s);
        assert!(turn < 2.0e-3 && place < 1.0e-3, "{turn} {place}");
    }
}
