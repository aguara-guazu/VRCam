//! Calibration: how the space of the phone sits in the room of SteamVR (see
//! "Calibration" in `docs/phone-link.md`).
//!
//! - [`fit`]: the phone and a controller, held together, are moved for some
//!   seconds. Both paths are the same movement, and only one way of joining the
//!   two spaces makes them match.
//! - [`solve_code`]: the code on the monitor, seen from several places, gives
//!   where the monitor is. It stays there, so the next day it is enough to look
//!   at it.

use super::align::{Track, best_of};
use super::math::{self, Normal, Placement, Pose, Quat, V3, add, dot, length, scale, sub};
use super::wire::CodeSeen;

/// Time between the samples that are compared.
const STEP: f64 = 0.03;
/// Between the two ends of each turn that is compared.
const STRIDE: usize = 12;
/// How far apart the two clocks may be, in seconds: what a wireless headset says of its
/// controllers may come late.
const CLOCKS: f64 = 0.35;
/// How much larger or smaller than it is the phone may take the room to be.
const SIZES: (f64, f64) = (0.85, 1.18);
/// Part of the movement that has to match.
const LEAST_KEPT: f64 = 0.65;
/// A device that goes this far, in meters, from where it was going was not being
/// seen: the headset had been guessing for a while, and it is still settling after.
const JUMP: f64 = 0.007;
const GUESSING: (f64, f64) = (0.3, 0.12);
/// How well the phone knows the size of things.
const SIZE_SURE: f64 = 0.03;
/// Samples in a row with the same error count as one.
const ALIKE: f64 = 10.0;

/// Turns the movement has to cover around at least two axes, in radians
/// (typical deviation): with less, the joint of the two is not decided.
pub const ENOUGH_TURN: f64 = 0.24;
pub const ENOUGH_TIME: f64 = 5.0;
/// Angle the code has to be seen from, in radians.
pub const ENOUGH_SPREAD: f64 = 0.35;
/// Errors beyond which a calibration is not accepted.
pub const WORST_PLACE: f64 = 0.015;
pub const WORST_TURN: f64 = 0.026;
/// The same once it was moved for long and it does not get better: a hand that
/// gives a little is enough to use it, and better than nothing.
pub const USABLE_PLACE: f64 = 0.03;
pub const USABLE_TURN: f64 = 0.08;

#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// The space of the phone in the room.
    pub room: Placement,
    /// How the phone sits on the controller.
    pub grip: Pose,
    /// Time to add to the clock of the phone, in seconds.
    pub clock: f64,
    /// Typical errors, in meters and radians.
    pub place_error: f64,
    pub turn_error: f64,
}

impl Fit {
    pub fn acceptable(&self) -> bool {
        self.place_error < WORST_PLACE && self.turn_error < WORST_TURN
    }

    /// Not as good as it could be, but it is the same movement.
    pub fn usable(&self) -> bool {
        self.place_error < USABLE_PLACE && self.turn_error < USABLE_TURN
    }

    /// One number to compare devices with: millimeters and tenths of a degree weigh alike.
    pub fn error(&self) -> f64 {
        self.place_error / 0.001 + self.turn_error.to_degrees() / 0.1
    }
}

/// How much a path turned around each axis of the thing itself: the typical
/// deviation in radians. For the phone: tilting, turning and rolling.
pub fn covered(track: &Track, from: f64, to: f64) -> [f64; 3] {
    let turns = turns_from_the_middle(track, from, to);
    let count = turns.len().max(1) as f64;
    std::array::from_fn(|i| (turns.iter().map(|v| v[i] * v[i]).sum::<f64>() / count).sqrt())
}

/// The second largest deviation: what decides whether two axes were covered.
pub fn second_axis(track: &Track, from: f64, to: f64) -> f64 {
    let turns = turns_from_the_middle(track, from, to);
    let mut spread = [[0.0; 3]; 3];
    for v in &turns {
        for i in 0..3 {
            for j in 0..3 {
                spread[i][j] += v[i] * v[j] / turns.len() as f64;
            }
        }
    }
    math::eigen(spread).0[1].max(0.0).sqrt()
}

fn turns_from_the_middle(track: &Track, from: f64, to: f64) -> Vec<V3> {
    let turns: Vec<Quat> = moments(from, to, 0.05).filter_map(|t| track.at(t)).map(|p| p.turn).collect();
    let Some(middle) = math::average(turns.iter().copied()) else { return Vec::new() };
    turns.iter().map(|q| (middle.inverse() * *q).vector()).collect()
}

/// When the device was suddenly elsewhere: what is covered by the phone does that.
pub fn jumps(track: &Track, from: f64, to: f64) -> Vec<f64> {
    let samples: Vec<(f64, V3)> = track.since(from).take_while(|(t, _)| *t <= to).map(|(t, p)| (t, p.at)).collect();
    let mut found: Vec<f64> = Vec::new();
    let mut before = 0;
    for i in 2..samples.len() {
        while samples[i - 1].0 - samples[before].0 > 0.03 {
            before += 1;
        }
        let ((t0, a), (t1, b), (t2, c)) = (samples[before], samples[i - 1], samples[i]);
        if t1 <= t0 || t2 - t1 > 0.05 {
            continue;
        }
        let going = scale(sub(b, a), (t2 - t1) / (t1 - t0));
        // The step after a jump looks like another one.
        if length(sub(sub(c, b), going)) > JUMP && found.last().is_none_or(|last| t2 - last > 0.04) {
            found.push(t2);
        }
    }
    found
}

/// Seconds in which the device was being seen.
pub fn seen_for(track: &Track, from: f64, to: f64) -> f64 {
    let jumps = jumps(track, from, to);
    moments(from, to, STEP).filter(|t| !guessed(&jumps, *t)).count() as f64 * STEP
}

fn guessed(jumps: &[f64], t: f64) -> bool {
    jumps.iter().any(|j| t > j - GUESSING.0 && t < j + GUESSING.1)
}

fn moments(from: f64, to: f64, step: f64) -> impl Iterator<Item = f64> {
    (0..((to - from) / step).max(0.0) as usize).map(move |i| from + step * i as f64)
}

/// The time between the two clocks: two things held together turn equally fast
/// at every moment, however they are held. `None` if they do not.
fn clock_between(phone: &Track, device: &Track, from: f64, to: f64) -> Option<f64> {
    const SPAN: f64 = 0.06;
    let speed = |track: &Track, t: f64| Some(length((track.at(t - SPAN / 2.0)?.turn.inverse() * track.at(t + SPAN / 2.0)?.turn).vector()) / SPAN);
    let speeds: Vec<(f64, f64)> = moments(from, to, STEP).filter_map(|t| Some((t, speed(device, t)?))).collect();
    if speeds.len() < 40 {
        return None;
    }
    let mean = speeds.iter().map(|(_, s)| s).sum::<f64>() / speeds.len() as f64;
    let spread = speeds.iter().map(|(_, s)| (s - mean).powi(2)).sum::<f64>() / speeds.len() as f64;
    let (clock, least) = best_of(-CLOCKS, CLOCKS, 0.005, |clock| {
        let (mut sum, mut count) = (0.0, 0);
        for (t, s) in &speeds {
            // An error of a sample does not weigh more than a clear difference.
            let Some(theirs) = speed(phone, t - clock) else { continue };
            sum += (s - theirs).powi(2).min(4.0 * spread.max(0.01));
            count += 1;
        }
        (count * 10 > speeds.len() * 7).then(|| sum / count as f64)
    })?;
    (least < spread * 0.5).then_some(clock)
}

/// Joins the path of the phone with the one of a device held together with it.
pub fn fit(phone: &Track, device: &Track, from: f64, to: f64) -> Option<Fit> {
    let clock = clock_between(phone, device, from, to)?;
    // The speeds leave the clock some milliseconds off; the paths themselves,
    // much less.
    let cost = |clock: f64| join(phone, device, from, to, clock).map(|f| (f.place_error / 0.001).powi(2) + (f.turn_error / 0.002).powi(2));
    let clock = best_of(clock - 0.016, clock + 0.016, 0.004, cost).map_or(clock, |(better, _)| better);
    join(phone, device, from, to, clock)
}

/// The two paths, given the time between their clocks. What does not match the
/// rest is left out: a controller covered by the phone jumps for a moment.
fn join(phone: &Track, device: &Track, from: f64, to: f64, clock: f64) -> Option<Fit> {
    let jumps = jumps(device, from, to);
    let (pairs, seen): (Vec<(Pose, Pose)>, Vec<bool>) = moments(from, to, STEP).filter_map(|t| Some(((device.at(t)?, phone.at(t - clock)?), !guessed(&jumps, t)))).unzip();
    let whole = seen.iter().filter(|s| **s).count();
    if whole < 60 {
        return None;
    }
    let mut kept = seen.clone();
    let mut error = 0.0;
    let mut found = None;
    for _ in 0..6 {
        let (room, grip) = join_kept(&pairs, &kept, error)?;
        let off: Vec<(f64, f64)> = pairs
            .iter()
            .map(|(d, p)| {
                let (ours, theirs) = (*d * grip, room.place(*p));
                (length(sub(ours.at, theirs.at)), ours.turn.angle_to(theirs.turn))
            })
            .collect();
        let usual = |part: fn(&(f64, f64)) -> f64| {
            let mut all: Vec<f64> = off.iter().zip(&seen).filter(|(_, s)| **s).map(|(o, _)| part(o)).collect();
            all.sort_by(f64::total_cmp);
            all[all.len() / 2]
        };
        let limits = ((3.0 * usual(|o| o.0)).max(0.006), (3.0 * usual(|o| o.1)).max(0.02));
        let next: Vec<bool> = off.iter().zip(&seen).map(|(o, s)| *s && o.0 <= limits.0 && o.1 <= limits.1).collect();
        let count = next.iter().filter(|k| **k).count();
        // With less than that it is not the same movement.
        if (count as f64) < whole as f64 * LEAST_KEPT {
            return None;
        }
        let typical = |part: fn(&(f64, f64)) -> f64| (off.iter().zip(&next).filter(|(_, k)| **k).map(|(o, _)| part(o).powi(2)).sum::<f64>() / count as f64).sqrt();
        let same = next == kept && (typical(|o| o.0) - error).abs() < 1.0e-4;
        error = typical(|o| o.0);
        found = Some(Fit { room, grip, clock, place_error: error, turn_error: typical(|o| o.1) });
        if same {
            break;
        }
        kept = next;
    }
    found
}

/// The space of the phone in the room and how the phone sits on the device,
/// from the pairs that are kept. `error` is what they were off by before.
fn join_kept(pairs: &[(Pose, Pose)], kept: &[bool], error: f64) -> Option<(Placement, Pose)> {
    let good = || pairs.iter().zip(kept).filter(|(_, k)| **k).map(|(p, _)| p);
    // The same turn, seen from each of the two, gives how one sits on the other.
    let steps = (STRIDE..pairs.len()).filter(|&i| kept[i] && kept[i - STRIDE]).filter_map(|i| {
        let (a, b) = (&pairs[i - STRIDE], &pairs[i]);
        let ours = (a.0.turn.inverse() * b.0.turn).vector();
        let theirs = (a.1.turn.inverse() * b.1.turn).vector();
        // Turns of almost half a turn could go either way.
        (length(ours) > 0.05 && length(ours) < 2.5 && length(theirs) < 2.5).then_some((theirs, ours, 1.0))
    });
    let mut grip = math::align(steps)?;
    // The rest is a turn around the vertical: both know which way is down.
    let mut heading = 0.0;
    for _ in 0..4 {
        let turn = math::average(good().map(|(d, p)| d.turn * grip * p.turn.inverse()))?;
        let (yaw, tilt) = turn.heading();
        if tilt > 0.12 {
            return None;
        }
        heading = yaw;
        grip = math::average(good().map(|(d, p)| d.turn.inverse() * Quat::yaw(heading) * p.turn))?;
    }
    let turn = Quat::yaw(heading);

    // device · grip = room · phone, with the places unknown: a linear system of
    // where the phone is on the device, where the space of the phone starts and
    // its size, which should be 1.
    let solve = |size: Option<f64>| {
        let mut system = Normal::<7>::default();
        for (d, p) in good() {
            let seen = turn.rotate(p.at);
            for axis in 0..3 {
                let mut row = [0.0; 7];
                for (column, unit) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().enumerate() {
                    row[column] = d.turn.rotate(unit)[axis];
                }
                row[3 + axis] = -1.0;
                row[6] = -seen[axis];
                system.add(row, -d.at[axis], 1.0);
            }
        }
        // It is some 1, or exactly what is said. A short movement measured badly
        // says nothing of the size, and the phone does know it.
        let sure = (ALIKE * (error / SIZE_SURE).powi(2)).max(0.1);
        system.add([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], size.unwrap_or(1.0), if size.is_some() { 1.0e9 } else { sure });
        // A phone held together with a controller is near it: it settles what the
        // movement does not decide, and nothing else.
        for axis in 0..3 {
            let mut row = [0.0; 7];
            row[axis] = 1.0;
            system.add(row, 0.0, 1.0e-3);
        }
        system.solve()
    };
    let mut x = solve(None)?;
    // Cut to its limits it changes where everything else is.
    let size = x[6].clamp(SIZES.0, SIZES.1);
    if size != x[6] {
        x = solve(Some(size))?;
    }
    Some((Placement::new(size, [x[3], x[4], x[5]], turn), Pose::new([x[0], x[1], x[2]], grip)))
}

/// The code on the monitor: how it is made and what its size should be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeShape {
    /// Between the centers of the finder patterns, in meters, as the monitor declares it.
    pub size: f64,
    /// Where the alignment pattern is, as a part of that distance.
    pub alignment: f64,
}

impl CodeShape {
    /// From the modules per side of the code.
    pub fn new(size: f64, modules: usize) -> CodeShape {
        let between = modules as f64 - 7.0;
        CodeShape { size, alignment: (between - 3.0) / between }
    }

    /// The four points, seen by whoever looks at the code: X right, Y up and Z
    /// into the monitor. The first one is the origin.
    fn points(&self, size: f64) -> [V3; 4] {
        let a = self.alignment * size;
        [[0.0; 3], [size, 0.0, 0.0], [0.0, -size, 0.0], [a, -a, 0.0]]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CodeFit {
    /// The code in the space of the phone.
    pub pose: Pose,
    pub size: f64,
    /// Typical error, in pixels.
    pub error: f64,
    /// Greatest angle between two directions it was seen from, in radians:
    /// with little, how it is turned is uncertain.
    pub spread: f64,
}

impl CodeFit {
    pub fn acceptable(&self) -> bool {
        self.error < 3.0 && self.spread > ENOUGH_SPREAD
    }

    /// The middle of the code.
    pub fn middle(&self) -> V3 {
        self.pose.apply([self.size / 2.0, -self.size / 2.0, 0.0])
    }
}

/// Where the camera sees a point of its own space, in pixels.
fn project(view: &CodeSeen, point: V3) -> Option<[f64; 2]> {
    (point[2] > 0.02).then(|| [view.center[0] + view.focal[0] * point[0] / point[2], view.center[1] - view.focal[1] * point[1] / point[2]])
}

/// The code as a single view suggests: at the distance its size says and facing the camera.
fn first_guess(view: &CodeSeen, shape: &CodeShape) -> Option<Pose> {
    let [Some(origin), Some(right), Some(below), _] = view.corners else { return None };
    let ray = |p: [f64; 2]| [(p[0] - view.center[0]) / view.focal[0], (view.center[1] - p[1]) / view.focal[1], 1.0];
    let (o, r, b) = (ray(origin), ray(right), ray(below));
    // A tilted code shows one of its sides shorter: the longest one is closer to the truth.
    let apparent = length(sub(r, o)).max(length(sub(b, o)));
    if apparent < 1.0e-4 {
        return None;
    }
    let turn = Quat::from_right_up(sub(r, o), sub(o, b))?;
    Some(view.camera * Pose::new(scale(o, shape.size / apparent), turn))
}

/// Finds the code from what was seen of it: the place, the turn and the size
/// that leave every corner closest to where each view saw it.
pub fn solve_code(views: &[CodeSeen], shape: &CodeShape) -> Option<CodeFit> {
    if views.len() < 3 {
        return None;
    }
    // Several starts: a flat code seen from far away has two poses that look alike.
    let starts = [0, views.len() / 2, views.len() - 1];
    let mut best: Option<CodeFit> = None;
    for start in starts {
        let Some(mut guess) = first_guess(&views[start], shape) else { continue };
        for tilt in [ZERO_TILT, [0.5, 0.0, 0.0], [-0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, -0.5, 0.0]] {
            guess.turn = guess.turn * Quat::from_vector(tilt);
            if let Some(found) = refine(views, shape, guess) {
                if best.is_none_or(|b| found.error < b.error) {
                    best = Some(found);
                }
            }
        }
    }
    best
}

const ZERO_TILT: V3 = [0.0; 3];

fn refine(views: &[CodeSeen], shape: &CodeShape, start: Pose) -> Option<CodeFit> {
    // Unknowns: a small turn, a displacement and the logarithm of the size.
    let (mut pose, mut size) = (start, shape.size);
    let moved = |pose: Pose, size: f64, d: &[f64; 7]| {
        let turn = (pose.turn * Quat::from_vector([d[0], d[1], d[2]])).normalized();
        (Pose::new(add(pose.at, [d[3], d[4], d[5]]), turn), size * d[6].exp())
    };
    let cameras: Vec<Pose> = views.iter().map(|v| v.camera.inverse()).collect();
    let predict = |pose: Pose, size: f64, view: usize, corner: usize| project(&views[view], cameras[view].apply(pose.apply(shape.points(size)[corner])));
    let total = |pose: Pose, size: f64| -> Option<(f64, f64, usize)> {
        let (mut robust, mut plain, mut count) = (0.0, 0.0, 0);
        for (v, view) in views.iter().enumerate() {
            for (c, corner) in view.corners.iter().enumerate() {
                let Some(seen) = corner else { continue };
                let p = predict(pose, size, v, c)?;
                let off = ((p[0] - seen[0]).powi(2) + (p[1] - seen[1]).powi(2)).sqrt();
                robust += if off < FAR { off * off } else { FAR * (2.0 * off - FAR) };
                plain += off * off;
                count += 1;
            }
        }
        let odd = (size / shape.size).ln() / SIZE_DOUBT;
        Some((robust + odd * odd, plain, count))
    };
    let (mut cost, _, _) = total(pose, size)?;
    let mut damping = 1.0e-3;
    for _ in 0..60 {
        let mut system = Normal::<7>::default();
        for (v, view) in views.iter().enumerate() {
            for (c, corner) in view.corners.iter().enumerate() {
                let Some(seen) = corner else { continue };
                let base = predict(pose, size, v, c)?;
                let off = ((base[0] - seen[0]).powi(2) + (base[1] - seen[1]).powi(2)).sqrt();
                let weight = if off < FAR { 1.0 } else { FAR / off };
                let mut rows = [[0.0; 7]; 2];
                for k in 0..7 {
                    let mut d = [0.0; 7];
                    d[k] = 1.0e-5;
                    let (p, s) = moved(pose, size, &d);
                    let there = predict(p, s, v, c)?;
                    for axis in 0..2 {
                        rows[axis][k] = (there[axis] - base[axis]) / 1.0e-5;
                    }
                }
                for axis in 0..2 {
                    system.add(rows[axis], seen[axis] - base[axis], weight);
                }
            }
        }
        system.add([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], (shape.size / size).ln(), 1.0 / (SIZE_DOUBT * SIZE_DOUBT));
        let mut improved = false;
        while damping < 1.0e6 {
            let mut damped = system.clone();
            for k in 0..7 {
                damped.a[k][k] *= 1.0 + damping;
            }
            let step = damped.solve();
            if let Some(d) = step {
                let (p, s) = moved(pose, size, &d);
                if let Some((lower, _, _)) = total(p, s).filter(|(t, _, _)| *t < cost) {
                    let small = cost - lower < cost * 1.0e-9;
                    (pose, size, cost) = (p, s, lower);
                    damping = (damping * 0.2).max(1.0e-9);
                    improved = !small;
                    break;
                }
            }
            damping *= 6.0;
        }
        if !improved {
            break;
        }
    }
    let (_, plain, count) = total(pose, size)?;
    let middle = pose.apply([size / 2.0, -size / 2.0, 0.0]);
    // Seen from behind it makes no sense.
    let faces = views.iter().all(|v| dot(pose.turn.rotate(math::FORWARD), sub(middle, v.camera.at)) > 0.0);
    faces.then(|| CodeFit { pose, size, error: (plain / count.max(1) as f64).sqrt(), spread: spread_of(views, middle) })
}

/// The greatest angle between two of the directions a point was seen from.
pub fn spread_of(views: &[CodeSeen], point: V3) -> f64 {
    let sides: Vec<V3> = views.iter().map(|v| math::unit(sub(v.camera.at, point))).collect();
    let mut least = 1.0f64;
    for (i, a) in sides.iter().enumerate() {
        for b in &sides[..i] {
            least = least.min(dot(*a, *b));
        }
    }
    least.clamp(-1.0, 1.0).acos()
}

/// Pixels from which a corner counts less: it was read wrong.
const FAR: f64 = 2.5;
/// How much the size the monitor declares may be off (typical deviation, in
/// logarithms), against an error of a pixel in one corner.
const SIZE_DOUBT: f64 = 0.03;

/// The space of the phone in the room, given where the code is in each of the
/// two: a turn around the vertical and a displacement that leaves the middle of
/// the code in its place.
pub fn room_from_code(in_room: &CodeFit, seen: &CodeFit) -> Option<Placement> {
    let (heading, tilt) = (in_room.pose.turn * seen.pose.turn.inverse()).heading();
    // Both know which way is down: if the code is tilted, it is not the same one.
    if tilt > 0.15 {
        return None;
    }
    let turn = Quat::yaw(heading);
    Some(Placement::new(1.0, sub(in_room.middle(), turn.rotate(seen.middle())), turn))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Numbers that look random and are always the same.
    pub struct Dice(pub u64);

    impl Dice {
        pub fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        }

        pub fn vector(&mut self, size: f64) -> V3 {
            // Something like a bell: the sum of three.
            std::array::from_fn(|_| (self.next() + self.next() + self.next()) * size)
        }
    }

    /// The movement of someone who follows the instructions: turns it around every axis.
    pub fn wave(t: f64) -> Pose {
        Pose::new(
            [0.2 * (t * 1.9).sin(), 1.2 + 0.12 * (t * 2.3).cos(), 0.4 + 0.15 * (t * 1.4).sin()],
            Quat::from_unity_angles(40.0 * (t * 1.6).sin(), 30.0 * (t * 2.2).cos(), 35.0 * (t * 1.3).sin()),
        )
    }

    struct Case {
        phone: Track,
        device: Track,
        room: Placement,
        grip: Pose,
    }

    fn case(clock: f64, movement: impl Fn(f64) -> Pose, noise: f64) -> Case {
        let room = Placement::new(1.01, [1.5, 0.3, -0.8], Quat::yaw(2.1));
        let grip = Pose::new([0.03, 0.05, -0.08], Quat::from_unity_angles(20.0, -70.0, 100.0));
        let mut dice = Dice(0x1234_5678_9ABC_DEF1);
        let (mut phone, mut device) = (Track::new(60.0), Track::new(60.0));
        for i in 0..2400 {
            let t = i as f64 * 0.004;
            let held = movement(t);
            let shaken = Pose::new(add(held.at, dice.vector(noise)), held.turn * Quat::from_vector(dice.vector(noise * 1.5)));
            device.push(t, shaken);
            if i % 2 == 0 {
                let seen = room.locate(held * grip);
                phone.push(t - clock, Pose::new(add(seen.at, dice.vector(noise)), seen.turn * Quat::from_vector(dice.vector(noise))));
            }
        }
        Case { phone, device, room, grip }
    }

    #[test]
    fn phone_and_controller_moved_together_give_the_room() {
        for clock in [0.0, 0.043, -0.09] {
            let c = case(clock, wave, 0.0008);
            let found = fit(&c.phone, &c.device, 0.5, 8.5).unwrap();
            assert!((found.clock - clock).abs() < 0.003, "clock {} {clock}", found.clock);
            assert!(found.acceptable(), "{found:?}");
            // What matters: where a phone a meter and a half away would be put.
            for at in [[0.0, 0.0, 0.0], [1.0, 0.5, 1.0], [-1.0, -0.5, 0.5]] {
                let off = length(sub(found.room.apply(at), c.room.apply(at)));
                assert!(off < 0.008, "{off} m at {at:?}");
            }
            assert!(length(sub(found.grip.at, c.grip.at)) < 0.006 && found.grip.turn.angle_to(c.grip.turn) < 0.006, "{:?}", found.grip);
        }
        assert!(second_axis(&case(0.0, wave, 0.0).phone, 0.5, 8.5) > ENOUGH_TURN);
    }

    #[test]
    fn controller_that_moves_on_its_own_is_not_taken() {
        let c = case(0.0, wave, 0.0005);
        let mut other = Track::new(60.0);
        for i in 0..2400 {
            let t = i as f64 * 0.004;
            // Another hand: it moves as much, another way.
            other.push(t, wave(t * 0.83 + 7.0));
        }
        let wrong = fit(&c.phone, &other, 0.5, 8.5);
        assert!(wrong.is_none_or(|f| !f.acceptable()), "{wrong:?}");
        // One lying on the table does not move at all.
        let mut still = Track::new(60.0);
        for i in 0..2400 {
            still.push(i as f64 * 0.004, Pose::IDENTITY);
        }
        assert!(fit(&c.phone, &still, 0.5, 8.5).is_none());
    }

    #[test]
    fn turning_around_a_single_axis_is_not_enough() {
        let flat = |t: f64| Pose::new([0.2 * (t * 1.9).sin(), 1.2, 0.4], Quat::yaw(0.7 * (t * 1.6).sin()));
        let c = case(0.0, flat, 0.0005);
        assert!(second_axis(&c.phone, 0.5, 8.5) < ENOUGH_TURN * 0.3);
        let turned = covered(&c.phone, 0.5, 8.5);
        assert!(turned.iter().fold(0.0f64, |m, v| m.max(*v)) > 0.3);
    }

    /// Views of a code from an arc in front of it, with errors of reading.
    pub fn look_at(code: Pose, shape: &CodeShape, true_size: f64, count: usize, reach: f64, noise: f64) -> Vec<CodeSeen> {
        let mut dice = Dice(0xFEED_F00D_1357_2468);
        let middle = code.apply([true_size / 2.0, -true_size / 2.0, 0.0]);
        (0..count)
            .map(|i| {
                let part = i as f64 / (count - 1) as f64 * 2.0 - 1.0;
                let side = Quat::yaw(part * reach) * Quat::from_vector([0.35 * (part * 4.0).sin() * reach, 0.0, 0.0]);
                let at = add(middle, (code.turn * side).rotate([0.0, 0.0, -0.45 - 0.05 * part]));
                let ahead = math::unit(sub(middle, at));
                let right = math::unit(math::cross(math::UP, ahead));
                let turn = Quat::from_axes(right, math::cross(ahead, right), ahead) * Quat::from_vector([0.05 * part, 0.04, 0.3 * part]);
                let mut view = CodeSeen { time_ns: i as u64, camera: Pose::new(at, turn), focal: [505.0, 503.0], center: [322.0, 238.0], corners: [None; 4] };
                let points = shape.points(true_size);
                for (c, point) in points.into_iter().enumerate() {
                    let seen = project(&view, view.camera.inverse().apply(code.apply(point))).unwrap();
                    view.corners[c] = Some([seen[0] + dice.next() * noise, seen[1] + dice.next() * noise]);
                }
                if i % 3 == 0 {
                    view.corners[3] = None;
                }
                view
            })
            .collect()
    }

    #[test]
    fn code_is_found_from_several_places() {
        let code = Pose::new([0.4, 0.2, 1.1], Quat::from_unity_angles(25.0, -8.0, 0.5));
        let shape = CodeShape::new(0.12, 41);
        // The monitor says 12 cm and it is 12.4: the views decide.
        let views = look_at(code, &shape, 0.124, 30, 0.5, 0.7);
        let found = solve_code(&views, &shape).unwrap();
        assert!(found.acceptable(), "{found:?}");
        assert!(length(sub(found.pose.at, code.at)) < 0.004, "{:?}", found.pose.at);
        assert!(found.pose.turn.angle_to(code.turn) < 0.012, "{}", found.pose.turn.angle_to(code.turn).to_degrees());
        assert!((found.size - 0.124).abs() < 0.0012, "{}", found.size);
        // From a single place there is nothing to compare: it is not accepted.
        assert!(!solve_code(&look_at(code, &shape, 0.12, 20, 0.02, 0.5), &shape).unwrap().acceptable());
        assert!(solve_code(&views[..2], &shape).is_none());
    }

    #[test]
    fn code_seen_another_day_gives_the_room_again() {
        // The first day: the room of the phone starts anywhere, and the code is learned.
        let shape = CodeShape::new(0.12, 41);
        let in_world = Pose::new([0.6, 1.1, 0.9], Quat::from_unity_angles(-15.0, 6.0, 0.0));
        let day = |room: &Placement, seed: f64| solve_code(&look_at(room.locate(in_world), &shape, 0.12, 40, 0.45, seed), &shape).unwrap();
        let first = Placement::new(1.0, [0.3, 1.2, -0.4], Quat::yaw(0.9));
        let seen = day(&first, 0.6);
        let learned = CodeFit { pose: first.place(seen.pose), ..seen };
        // Another day, another start.
        let second = Placement::new(1.0, [-1.1, 1.0, 0.7], Quat::yaw(-2.4));
        let found = room_from_code(&learned, &day(&second, 0.5)).unwrap();
        for at in [[0.0, 0.0, 0.0], [0.5, 0.3, 0.5], [-0.5, 0.2, 1.0]] {
            let off = length(sub(found.apply(at), second.apply(at)));
            assert!(off < 0.02, "{off} m at {at:?}");
        }
        // The code now lies on the table: it is not where it was learned.
        let moved = CodeFit { pose: Pose::new(seen.pose.at, seen.pose.turn * Quat::from_vector([1.2, 0.0, 0.0])), ..seen };
        assert!(room_from_code(&learned, &moved).is_none());
    }

    /// What a real hand and a real headset do: each of these was turned down once.
    #[test]
    fn what_is_not_perfect_is_enough() {
        let room = |size: f64| Placement::new(size, [1.5, 0.3, -0.8], Quat::yaw(2.1));
        let check = |name: &str, clock: f64, size: f64, loose: f64, jumps: bool, most: f64| {
            let (room, grip) = (room(size), Pose::new([0.03, 0.05, -0.08], Quat::from_unity_angles(20.0, -70.0, 100.0)));
            let (mut phone, mut device, mut dice) = (Track::new(60.0), Track::new(60.0), Dice(0x1234_5678_9ABC_DEF1));
            for i in 0..3500 {
                let t = i as f64 * 0.004;
                let held = wave(t * 0.6);
                // Covered by the phone, the controller is lost and comes back elsewhere.
                if !(jumps && t % 2.0 > 1.7) {
                    let off = if jumps && t % 3.0 > 2.7 { [0.08, 0.03, 0.0] } else { [0.0; 3] };
                    device.push(t, Pose::new(add(add(held.at, off), dice.vector(0.0008)), held.turn));
                }
                if i % 2 == 0 {
                    let w = [loose * (t * 2.7).sin(), loose * (t * 1.9).cos(), loose * (t * 3.3).sin()];
                    let seen = room.locate(held * Pose::new(add(grip.at, scale(w, 0.08)), grip.turn * Quat::from_vector(w)));
                    phone.push(t - clock, Pose::new(add(seen.at, dice.vector(0.0008)), seen.turn));
                }
            }
            let found = fit(&phone, &device, 1.0, 13.0).unwrap_or_else(|| panic!("{name}"));
            assert!(found.usable(), "{name}: {found:?}");
            let off = length(sub(found.room.apply([0.3, 0.2, 0.3]), room.apply([0.3, 0.2, 0.3])));
            assert!(off < most, "{name}: {off} m");
        };
        check("a late headset", 0.25, 1.0, 0.0, false, 0.004);
        check("a room taken for smaller", 0.0, 1.1, 0.0, false, 0.006);
        check("a room taken for larger", 0.0, 0.9, 0.0, false, 0.006);
        check("a hand that gives", 0.0, 1.0, 0.05, false, 0.015);
        check("a controller that jumps", 0.0, 1.0, 0.0, true, 0.004);
        check("all of it", 0.12, 1.05, 0.03, true, 0.025);
    }

    /// As a real one did: covered by the phone, where it is said to be drifts
    /// away for a while, and then it comes back at once.
    #[test]
    fn what_was_guessed_does_not_change_the_size() {
        let (room, grip) = (Placement::new(1.0, [1.5, 0.3, -0.8], Quat::yaw(2.1)), Pose::new([0.1, 0.0, -0.03], Quat::from_unity_angles(20.0, -70.0, 100.0)));
        let (mut phone, mut device, mut dice) = (Track::new(60.0), Track::new(60.0), Dice(0x1234_5678_9ABC_DEF1));
        for i in 0..2600 {
            let t = i as f64 * 0.004;
            let held = wave(t * 0.6);
            let lost = ((t % 2.0) - 1.75).max(0.0) / 0.25;
            device.push(t, Pose::new(add(add(held.at, scale([0.03, -0.01, 0.02], lost)), dice.vector(0.0005)), held.turn));
            let seen = room.locate(held * grip);
            phone.push(t, Pose::new(add(seen.at, dice.vector(0.0005)), seen.turn));
        }
        assert_eq!(jumps(&device, 0.0, 10.2).len(), 5);
        let seen = seen_for(&device, 0.0, 10.2);
        assert!((7.5..8.7).contains(&seen), "{seen}");
        let found = fit(&phone, &device, 0.0, 10.2).unwrap();
        assert!(found.acceptable() && (found.room.scale - 1.0).abs() < 0.01, "{found:?}");
        // Nothing jumps in a clean one.
        assert!(jumps(&phone, 0.0, 10.2).is_empty());
    }

    /// An attempt that was kept (`vrcam-calibration-1.txt`), again:
    /// `VRCAM_ATTEMPT=file cargo test an_attempt -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a file"]
    fn an_attempt_that_was_kept() {
        let text = std::fs::read_to_string(std::env::var("VRCAM_ATTEMPT").unwrap()).unwrap();
        let mut tracks: std::collections::BTreeMap<String, Track> = Default::default();
        for line in text.lines().skip_while(|l| !l.starts_with('#')).skip(1) {
            let (who, rest) = line.split_once(' ').unwrap();
            let v: Vec<f64> = rest.split(' ').map(|v| v.parse().unwrap()).collect();
            tracks.entry(who.into()).or_insert_with(|| Track::new(60.0)).push(v[0], Pose::new([v[1], v[2], v[3]], Quat { x: v[4], y: v[5], z: v[6], w: v[7] }));
        }
        let phone = tracks.remove("phone").unwrap();
        let end = phone.last().unwrap().0 - 0.3;
        for (who, device) in &tracks {
            println!("device {who}: {} jumps, seen {:.1} s of {end:.1}", jumps(device, 0.0, end).len(), seen_for(device, 0.0, end));
            for (from, to) in [(0.0, end), (0.0, end / 2.0), (end / 2.0, end), (0.0, 5.0f64.min(end)), (0.0, 7.0f64.min(end))] {
                match fit(&phone, device, from, to) {
                    Some(f) => println!("  {from:4.1} to {to:4.1}: {:5.1} mm {:5.2} deg, clock {:.3}, size {:.3}, grip {:?}, phone at {:?}", f.place_error * 1e3, f.turn_error.to_degrees(), f.clock, f.room.scale, f.grip.at.map(|v| (v * 1e3).round()), f.room.apply(phone.at(2.0).unwrap().at).map(|v| (v * 1e3).round())),
                    None => println!("  {from:4.1} to {to:4.1}: it does not match"),
                }
            }
        }
    }
}
