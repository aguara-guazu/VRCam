//! Where the phone is now: the sensors carry it from one image to the next, and
//! the points of the map seen in each image correct it.

use crate::bundle::{Node, Rig};
use crate::geometry::{M2, M3, M23, Nanos, Pose, V2, V3, exp, hat, log, right, seconds, tidy};
use crate::motion::{Noise, Reading, Step, Sweep};
use nalgebra::{SMatrix, SVector};

/// Turn, place, speed and the offsets of the gyroscope and the accelerometer.
pub type M15 = SMatrix<f64, 15, 15>;
pub type V15 = SVector<f64, 15>;

#[derive(Clone, Copy, Debug)]
pub struct State {
    pub t: Nanos,
    pub pose: Pose,
    pub speed: V3,
    pub gyro_off: V3,
    pub accel_off: V3,
}

impl State {
    /// `other` minus this one.
    fn to(&self, other: &State) -> V15 {
        let mut d = V15::zeros();
        d.fixed_rows_mut::<3>(0).copy_from(&log(&self.pose.turn.tr_mul(&other.pose.turn)));
        d.fixed_rows_mut::<3>(3).copy_from(&(other.pose.at - self.pose.at));
        d.fixed_rows_mut::<3>(6).copy_from(&(other.speed - self.speed));
        d.fixed_rows_mut::<3>(9).copy_from(&(other.gyro_off - self.gyro_off));
        d.fixed_rows_mut::<3>(12).copy_from(&(other.accel_off - self.accel_off));
        d
    }

    fn moved(&self, d: &V15) -> State {
        State {
            t: self.t,
            pose: self.pose.moved(&d.fixed_rows::<3>(0).into_owned(), &d.fixed_rows::<3>(3).into_owned()),
            speed: self.speed + d.fixed_rows::<3>(6),
            gyro_off: self.gyro_off + d.fixed_rows::<3>(9),
            accel_off: self.accel_off + d.fixed_rows::<3>(12),
        }
    }

    /// As a node of the bundle, for an image taken `late` seconds after it, whose
    /// light came in for `open` seconds.
    pub fn node(&self, reading: &Reading, sweep: Sweep, late: f64, open: f64) -> Node {
        Node {
            pose: self.pose,
            speed: self.speed,
            gyro_off: self.gyro_off,
            accel_off: self.accel_off,
            sweep,
            push: reading.accel - self.accel_off,
            late,
            open,
            fixed: false,
        }
    }

    /// What the sensors make of it.
    pub fn after(&self, steps: &[Step], gravity: f64) -> State {
        let mut s = *self;
        for step in steps {
            let gyro = step.gyro - s.gyro_off;
            let push = s.pose.turn * (exp(&(gyro * (step.dt * 0.5))) * (step.accel - s.accel_off)) - V3::z() * gravity;
            s.pose.at += s.speed * step.dt + push * (0.5 * step.dt * step.dt);
            s.speed += push * step.dt;
            s.pose.turn = tidy(&(s.pose.turn * exp(&(gyro * step.dt))));
            s.t += crate::geometry::nanos(step.dt);
        }
        s
    }
}

/// A point of the map, as seen in an image.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// In the world.
    pub at: V3,
    /// Where it could be as well: its distance is not exactly known.
    pub vague: V3,
    pub px: V2,
    pub trust: M2,
    /// From 0 to 1: how much it counts next to the others.
    pub weight: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Filter {
    pub now: State,
    /// How unsure it is.
    pub blur: M15,
    pub noise: Noise,
    pub gravity: f64,
}

/// Beyond this many times what is expected, a point weighs less and less.
const TOLERANCE: f64 = 2.0;
/// When most of them are beyond it, it starts this many times wider than that, or
/// as many as it takes, and gets this many times tighter with each round.
const TIGHTER: f64 = 4.0;
/// An image that moves it this many times farther than expected says that the phone
/// was not there at all.
pub const JUMP: f64 = 6.0;

impl Filter {
    /// `sure` has the typical errors of turn, place, speed and both offsets.
    pub fn new(now: State, sure: [f64; 5], noise: Noise, gravity: f64) -> Filter {
        let mut blur = M15::zeros();
        for i in 0..15 {
            blur[(i, i)] = sure[i / 3] * sure[i / 3];
        }
        Filter { now, blur, noise, gravity }
    }

    /// Carries it to `to` with what the sensors said until then.
    pub fn advance(&mut self, steps: &[Step], to: Nanos) {
        for step in steps {
            let dt = step.dt;
            let s = &mut self.now;
            let gyro = step.gyro - s.gyro_off;
            let half = exp(&(gyro * (dt * 0.5)));
            let accel = half * (step.accel - s.accel_off);
            let push = s.pose.turn * accel - V3::z() * self.gravity;
            let by_turn = -(s.pose.turn * hat(&accel)) * dt;
            let by_accel = -(s.pose.turn * half) * dt;
            let turn = exp(&(gyro * dt));

            let mut carry = M15::identity();
            carry.fixed_view_mut::<3, 3>(0, 0).copy_from(&turn.transpose());
            carry.fixed_view_mut::<3, 3>(0, 9).copy_from(&(-right(&(gyro * dt)) * dt));
            carry.fixed_view_mut::<3, 3>(3, 0).copy_from(&(by_turn * (dt * 0.5)));
            carry.fixed_view_mut::<3, 3>(3, 6).copy_from(&(M3::identity() * dt));
            carry.fixed_view_mut::<3, 3>(3, 12).copy_from(&(by_accel * (dt * 0.5)));
            carry.fixed_view_mut::<3, 3>(6, 0).copy_from(&by_turn);
            carry.fixed_view_mut::<3, 3>(6, 12).copy_from(&by_accel);
            self.blur = carry * self.blur * carry.transpose();
            let n = &self.noise;
            let (by_gyro, by_accel) = n.moving(gyro.norm(), push.norm());
            for i in 0..3 {
                self.blur[(i, i)] += by_gyro * dt;
                self.blur[(6 + i, 6 + i)] += by_accel * dt;
                self.blur[(9 + i, 9 + i)] += n.gyro_drift * n.gyro_drift * dt;
                self.blur[(12 + i, 12 + i)] += n.accel_drift * n.accel_drift * dt;
            }

            s.pose.at += s.speed * dt + push * (0.5 * dt * dt);
            s.speed += push * dt;
            s.pose.turn = tidy(&(s.pose.turn * turn));
        }
        self.now.t = to;
    }

    /// It is still, or almost: `spread` meters per second.
    pub fn rest(&mut self, spread: f64) {
        let all = self.blur.fixed_view::<3, 3>(6, 6).into_owned() + M3::identity() * (spread * spread);
        let Some(inverse) = all.try_inverse() else { return };
        let gain = self.blur.fixed_view::<15, 3>(0, 6) * inverse;
        self.now = self.now.moved(&(-gain * self.now.speed));
        self.blur -= gain * self.blur.fixed_view::<3, 15>(6, 0);
        self.blur = (self.blur + self.blur.transpose()) * 0.5;
    }

    /// Corrects it with what was seen in the image of `frame`, whose pose is that
    /// of this filter. For each point, says how odd it ended up: how many times
    /// what is expected its error is, squared.
    pub fn correct(&mut self, rig: &Rig, frame: &Node, seen: &[Seen]) -> Vec<f64> {
        let before = *self;
        let odd = self.fit(rig, frame, seen);
        let ((turn, place), (turns, places)) = (before.now.pose.apart(&self.now.pose), before.unsure());
        if turn <= JUMP * turns && place <= JUMP * places {
            return odd;
        }
        // And that says nothing of how fast it goes.
        *self = before;
        self.loosen([turn, place, 0.0, 0.0, 0.0]);
        self.fit(rig, frame, seen)
    }

    fn fit(&mut self, rig: &Rig, frame: &Node, seen: &[Seen]) -> Vec<f64> {
        let before = self.now;
        let Some(known) = self.blur.cholesky().map(|c| c.inverse()) else { return vec![f64::INFINITY; seen.len()] };
        let mut odd = vec![0.0; seen.len()];
        // When the phone is not where it was thought to be, hardly anything is in its
        // place, and those that are by chance would decide. So at first everything
        // counts about the same, and little by little only what agrees does.
        let mut loose = 1.0;
        let node = Node { pose: self.now.pose, speed: self.now.speed, ..*frame };
        let mut far: Vec<f64> = seen.iter().filter_map(|p| look(rig, &node, p).map(|(miss, _, _, _, vague)| miss.dot(&(less(&p.trust, &vague) * miss)))).collect();
        if far.len() >= 8 {
            let middle = far.len() / 2;
            let typical = *far.select_nth_unstable_by(middle, f64::total_cmp).1 / (TOLERANCE * TOLERANCE);
            if typical > TIGHTER {
                loose = typical;
            }
        }
        let rounds = 6 + if loose > 1.0 { (loose.ln() / TIGHTER.ln()).ceil() as usize } else { 0 };
        for round in 0..rounds {
            let mut all = known;
            let mut pull = -known * before.to(&self.now);
            for (point, odd) in seen.iter().zip(&mut odd) {
                let node = Node { pose: self.now.pose, speed: self.now.speed, ..*frame };
                let Some((miss, by_turn, by_place, when, by_vague)) = look(rig, &node, point) else {
                    *odd = f64::INFINITY;
                    continue;
                };
                // A distance that is not known takes away trust along its line only.
                let trust = less(&point.trust, &by_vague);
                *odd = miss.dot(&(trust * miss));
                let w = trust * (point.weight / (1.0 + *odd / (TOLERANCE * TOLERANCE * loose)));
                let by_speed = by_place * when;
                let columns = [&by_turn, &by_place, &by_speed];
                for (i, a) in columns.iter().enumerate() {
                    let wa = a.transpose() * w;
                    let mut part = pull.fixed_rows_mut::<3>(3 * i);
                    part += wa * miss;
                    for (j, b) in columns.iter().enumerate().take(i + 1) {
                        let block = wa * *b;
                        let mut place = all.fixed_view_mut::<3, 3>(3 * i, 3 * j);
                        place += block;
                        if i != j {
                            let mut mirror = all.fixed_view_mut::<3, 3>(3 * j, 3 * i);
                            mirror += block.transpose();
                        }
                    }
                }
            }
            let Some(solved) = all.cholesky() else { break };
            let step = solved.solve(&pull);
            self.now = self.now.moved(&step);
            let small = step.fixed_rows::<3>(0).norm() < 1.0e-6 && step.fixed_rows::<3>(3).norm() < 1.0e-6;
            let last = loose == 1.0;
            loose = f64::max(loose / TIGHTER, 1.0);
            if (small && last) || round + 1 == rounds {
                self.blur = solved.inverse();
                break;
            }
        }
        self.blur = (self.blur + self.blur.transpose()) * 0.5;
        odd
    }

    /// The world was corrected: everything moves with it.
    pub fn shift(&mut self, by: &Pose) {
        self.now.pose = *by * self.now.pose;
        self.now.speed = by.turn * self.now.speed;
        let mut carry = M15::identity();
        carry.fixed_view_mut::<3, 3>(3, 3).copy_from(&by.turn);
        carry.fixed_view_mut::<3, 3>(6, 6).copy_from(&by.turn);
        self.blur = carry * self.blur * carry.transpose();
    }

    /// What was thought of the speed is of no use: it is about `speed`, and nothing
    /// else that is known depends on it.
    pub fn forget_speed(&mut self, speed: V3, unsure: f64) {
        self.now.speed = speed;
        self.blur.fixed_view_mut::<3, 15>(6, 0).fill(0.0);
        self.blur.fixed_view_mut::<15, 3>(0, 6).fill(0.0);
        for i in 6..9 {
            self.blur[(i, i)] = unsure * unsure;
        }
    }

    /// Makes it less sure, by these typical errors of turn, place, speed and offsets.
    pub fn loosen(&mut self, by: [f64; 5]) {
        for i in 0..15 {
            self.blur[(i, i)] += by[i / 3] * by[i / 3];
        }
    }

    /// The typical errors of the turn and the place.
    pub fn unsure(&self) -> (f64, f64) {
        let part = |i: usize| (self.blur[(i, i)] + self.blur[(i + 1, i + 1)] + self.blur[(i + 2, i + 2)]).max(0.0).sqrt();
        (part(0), part(3))
    }

    /// The typical errors of everything, as [`Filter::new`] takes them.
    pub fn doubts(&self) -> [f64; 5] {
        std::array::from_fn(|k| ((0..3).map(|i| self.blur[(3 * k + i, 3 * k + i)]).sum::<f64>() / 3.0).max(0.0).sqrt())
    }

    /// Seconds since a moment.
    pub fn since(&self, t: Nanos) -> f64 {
        seconds(t, self.now.t)
    }
}

/// The error of a point in pixels; how the image of it changes with the turn and
/// the place of the phone; the seconds from the moment of the state to the row;
/// and how the image moves for a typical error of its distance.
fn look(rig: &Rig, node: &Node, point: &Seen) -> Option<(V2, M23, M23, f64, V2)> {
    let shot = node.shot(rig, rig.part(&point.px));
    let body = shot.turn.tr_mul(&(point.at - shot.at));
    let (px, by_seen) = rig.camera.project_with(&rig.mount.local(&body))?;
    let by_body = by_seen * rig.mount.turn.transpose();
    let by_world = by_body * shot.turn.transpose();
    let by_turn = by_body * shot.swept.transpose() * hat(&(shot.swept * body));
    Some((point.px - px, by_turn, -by_world, shot.when, by_world * point.vague))
}

/// The trust that is left when the place can also move by `by`.
pub fn less(trust: &M2, by: &V2) -> M2 {
    // Sherman and Morrison.
    let w = trust * by;
    trust - w * w.transpose() / (1.0 + by.dot(&w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Dice, nanos};
    use crate::sim::{Eye, Path, room};

    #[test]
    fn it_follows_the_phone() {
        let noise = Noise { gyro: 3.0e-4, accel: 3.0e-3, gyro_drift: 2.0e-5, accel_drift: 2.0e-4, sight: 0.0, ..Noise::default() };
        let (path, eye) = (Path::new(11, 1.5), Eye::new());
        let mut dice = Dice::new(12);
        let readings = path.readings(0.0, 13.0, 400.0, Some((&noise, &mut dice)));
        let points = room(900, &mut dice);
        let rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.0, sweep: eye.sweep, gravity: 9.81, skew: 0.0 };
        let start = path.at(1.0);
        let state = State { t: nanos(1.0), pose: start.pose.moved(&(dice.vector() * 0.005), &(dice.vector() * 0.01)), speed: start.speed, gyro_off: V3::zeros(), accel_off: V3::zeros() };
        let mut filter = Filter::new(state, [0.01, 0.02, 0.1, 0.01, 0.1], noise, 9.81);
        let (mut turns, mut places, mut expected) = (Vec::new(), Vec::new(), Vec::new());
        let mut wrong = (0, 0);
        for i in 1..330 {
            let t = 1.0 + i as f64 / 30.0;
            filter.advance(&readings.steps(filter.now.t, nanos(t)), nanos(t));
            let mut seen = Vec::new();
            let mut bad = Vec::new();
            for p in &points {
                let Some(px) = eye.sees(&path, t, p) else { continue };
                if seen.len() >= 120 {
                    break;
                }
                // One of each ten is somewhere else.
                let off = dice.unit() < 0.1;
                let error = V2::new(dice.normal(), dice.normal()) * if off { 12.0 } else { 0.3 };
                bad.push(off && error.norm() > 4.0);
                seen.push(Seen { at: *p, vague: V3::zeros(), px: px + error, trust: M2::identity() / 0.09, weight: 1.0 });
            }
            let sweep = Sweep::new(&readings, nanos(t), &filter.now.gyro_off);
            let frame = filter.now.node(&readings.at(nanos(t)).unwrap(), sweep, 0.0, 0.0);
            let odd = filter.correct(&rig, &frame, &seen);
            wrong.0 += odd.iter().zip(&bad).filter(|(o, b)| **b && **o < 9.0).count();
            wrong.1 += odd.iter().zip(&bad).filter(|(o, b)| !**b && **o > 16.0).count();
            if i > 30 {
                let (turn, place) = filter.now.pose.apart(&path.at(t).pose);
                turns.push(turn.to_degrees());
                places.push(place * 1000.0);
                expected.push(place / filter.unsure().1);
            }
        }
        let rms = |v: &[f64]| (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt();
        println!("{:.4}° {:.3} mm, {:.2} times the expected; wrongly kept {} and left out {}", rms(&turns), rms(&places), rms(&expected), wrong.0, wrong.1);
        assert!(rms(&turns) < 0.03 && rms(&places) < 1.0);
        assert!((0.5..1.8).contains(&rms(&expected)));
        assert_eq!(wrong.0, 0);
    }

    #[test]
    fn resting_teaches_what_the_sensors_add() {
        // Leaning, with an accelerometer that adds something: the tilt is wrong
        // to begin with, but standing still shows that nothing pushes.
        let noise = Noise::default();
        let off = V3::new(0.08, -0.05, 0.02);
        let turn = exp(&V3::new(0.3, 0.2, 0.0));
        let force = turn.tr_mul(&(V3::z() * 9.81)) + off;
        let state = State { t: 0, pose: Pose::new(crate::geometry::between(&force, &V3::z()), V3::zeros()), speed: V3::zeros(), gyro_off: V3::zeros(), accel_off: V3::zeros() };
        let mut filter = Filter::new(state, [0.02, 1.0e-4, 0.02, 0.001, 0.1], noise, 9.81);
        for i in 1..=60 {
            filter.advance(&[Step { dt: 0.033, gyro: V3::zeros(), accel: force, jerk: V3::zeros() }], nanos(0.033 * i as f64));
            filter.rest(0.02);
        }
        assert!(filter.now.speed.norm() < 0.01);
        // How much it doubts of its speed a second later is much less than what an
        // unknown offset and an unknown tilt would make it doubt.
        let doubt = |filter: &mut Filter| {
            filter.advance(&vec![Step { dt: 0.01, gyro: V3::zeros(), accel: force, jerk: V3::zeros() }; 100], nanos(3.0));
            (filter.blur[(6, 6)] + filter.blur[(7, 7)]).sqrt()
        };
        let mut other = Filter::new(state, [0.02, 1.0e-4, 0.02, 0.001, 0.1], noise, 9.81);
        let (rested, not) = (doubt(&mut filter), doubt(&mut other));
        assert!(rested < not / 5.0, "{rested} {not}");
    }

    /// The phone is much farther from where it was thought to be than it seemed, and
    /// a third of what is seen agrees on yet another place.
    #[test]
    fn it_is_found_where_most_points_say() {
        let (path, eye) = (Path::new(11, 1.0), Eye::new());
        let mut dice = Dice::new(21);
        let readings = path.readings(0.0, 6.0, 400.0, None);
        let points = room(900, &mut dice);
        let rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.0, sweep: eye.sweep, gravity: 9.81, skew: 0.0 };
        let mut off = Vec::new();
        for i in 0..20 {
            let t = 1.0 + i as f64 * 0.2;
            let truth = path.at(t);
            let state = State { t: nanos(t), pose: truth.pose.moved(&(dice.vector() * 0.01), &(dice.vector() * 0.03)), speed: truth.speed, gyro_off: V3::zeros(), accel_off: V3::zeros() };
            let mut filter = Filter::new(state, [0.002, 0.004, 0.1, 0.001, 0.01], Noise::default(), 9.81);
            let frame = filter.now.node(&readings.at(nanos(t)).unwrap(), Sweep::new(&readings, nanos(t), &V3::zeros()), 0.0, 0.0);
            let away = V2::new(dice.normal(), dice.normal()).normalize() * 14.0;
            let seen: Vec<Seen> = points
                .iter()
                .filter_map(|p| Some((*p, eye.sees(&path, t, p)?)))
                .take(120)
                .enumerate()
                .map(|(n, (at, px))| {
                    let noise = V2::new(dice.normal(), dice.normal()) * 0.3;
                    Seen { at, vague: V3::zeros(), px: px + noise + if n % 3 == 0 { away } else { V2::zeros() }, trust: M2::identity() / 0.09, weight: 1.0 }
                })
                .collect();
            filter.correct(&rig, &frame, &seen);
            off.push(filter.now.pose.apart(&truth.pose).1 * 1000.0);
        }
        off.sort_by(f64::total_cmp);
        println!("{:.1} mm, {:.1} at worst", off[10], off[19]);
        assert!(off[10] < 4.0 && off[19] < 20.0);
    }

    #[test]
    fn a_speed_that_is_forgotten_does_not_move_the_rest() {
        let state = State { t: 0, pose: Pose::default(), speed: V3::new(1.4, 0.0, 0.0), gyro_off: V3::zeros(), accel_off: V3::zeros() };
        let mut filter = Filter::new(state, [0.01, 0.02, 0.1, 0.001, 0.05], Noise::default(), 9.81);
        filter.advance(&[Step { dt: 0.03, gyro: V3::new(1.0, 2.0, 0.0), accel: V3::new(3.0, 0.0, 9.0), jerk: V3::zeros() }], nanos(0.03));
        let before = filter;
        filter.forget_speed(V3::new(0.2, 0.1, 0.0), 0.6);
        assert_eq!((filter.now.speed, filter.now.pose.at, filter.unsure()), (V3::new(0.2, 0.1, 0.0), before.now.pose.at, before.unsure()));
        assert!(filter.blur.cholesky().is_some());
        // A moment later the place may be as far as that speed can take it.
        filter.advance(&vec![Step { dt: 0.01, gyro: V3::zeros(), accel: V3::z() * 9.81, jerk: V3::zeros() }; 10], nanos(0.13));
        let expected = (0.6 * 0.1 * 3.0_f64.sqrt()).hypot(before.unsure().1);
        assert!((filter.unsure().1 / expected - 1.0).abs() < 0.02, "{} {expected}", filter.unsure().1);
    }

    #[test]
    fn a_vague_distance_only_takes_its_line_away() {
        let trust = M2::new(25.0, 3.0, 3.0, 16.0);
        let by = V2::new(2.0, 1.0) * 1000.0;
        let left = less(&trust, &by);
        assert!((left * by.normalize()).norm() < 1.0e-3);
        let full = (trust.try_inverse().unwrap() + by * by.transpose()).try_inverse().unwrap();
        assert!((full - left).norm() < 1.0e-6);
    }
}
