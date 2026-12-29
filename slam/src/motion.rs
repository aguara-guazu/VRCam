//! What the motion sensors say: how the phone turned and sped up between two
//! moments, and how sure that is.

use crate::geometry::{M3, Nanos, V3, exp, hat, log, right, right_inverse, seconds};
use nalgebra::SMatrix;
use std::collections::VecDeque;

pub type M9 = SMatrix<f64, 9, 9>;

/// One reading: radians per second and meters per second squared. At rest, the
/// second one points up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub t: Nanos,
    pub gyro: V3,
    pub accel: V3,
}

/// How noisy the sensors are. The values are larger than those of a data
/// sheet, because they also have to cover what is not modeled.
#[derive(Clone, Copy, Debug)]
pub struct Noise {
    /// Radians per second, and meters per second squared, for one hertz.
    pub gyro: f64,
    pub accel: f64,
    /// How fast what they add on their own changes.
    pub gyro_drift: f64,
    pub accel_drift: f64,
    /// Pixels that a point can be off for reasons that its look does not tell:
    /// reflections, surfaces that are not flat, a lens that is not quite as modeled.
    pub sight: f64,
    /// How much of what they say can be wrong when the phone is moved hard, in
    /// parts of it: no sensor is quite as sensitive as it says, and between two
    /// readings a shake goes unseen.
    pub gyro_rough: f64,
    pub accel_rough: f64,
}

impl Default for Noise {
    fn default() -> Noise {
        Noise { gyro: 2.5e-4, accel: 3.5e-3, gyro_drift: 3.0e-5, accel_drift: 5.0e-4, sight: 1.0, gyro_rough: 0.001, accel_rough: 0.01 }
    }
}

/// Seconds in which the errors of a hard movement are alike.
const ALIKE: f64 = 0.1;

impl Noise {
    /// The first two for a second of a movement, squared: `spin` is how fast it
    /// turns, and `push` how hard it is pushed besides gravity.
    pub fn moving(&self, spin: f64, push: f64) -> (f64, f64) {
        let rough = |part: f64, much: f64| (part * much).powi(2) * ALIKE;
        (self.gyro.powi(2) + rough(self.gyro_rough, spin), self.accel.powi(2) + rough(self.accel_rough, push))
    }
}

/// A stretch of time in which the sensors are taken to say the same.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub dt: f64,
    pub gyro: V3,
    pub accel: V3,
    /// How fast the second one was changing, per second.
    pub jerk: V3,
}

/// The readings of the last seconds.
#[derive(Clone, Debug, Default)]
pub struct Readings {
    kept: VecDeque<Reading>,
    /// Seconds that the gyroscope is behind the accelerometer: inside, each one
    /// is smoothed in its own way, and that takes its time.
    pub skew: f64,
}

impl Readings {
    pub fn new(skew: f64) -> Readings {
        Readings { skew, ..Readings::default() }
    }

    pub fn add(&mut self, reading: Reading) {
        if self.kept.back().is_none_or(|last| reading.t > last.t) {
            self.kept.push_back(reading);
        }
    }

    pub fn first(&self) -> Option<Nanos> {
        self.kept.front().map(|r| r.t)
    }

    pub fn last(&self) -> Option<Nanos> {
        self.kept.back().map(|r| r.t)
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// Forgets what is older than `t`, except the reading just before it.
    pub fn forget_before(&mut self, t: Nanos) {
        while self.kept.len() > 1 && self.kept[1].t < t {
            self.kept.pop_front();
        }
    }

    /// What the sensors would have said at `t`.
    pub fn at(&self, t: Nanos) -> Option<Reading> {
        let reading = self.stamped(t)?;
        Some(Reading { accel: self.accel(t).unwrap_or(reading.accel), ..reading })
    }

    fn accel(&self, t: Nanos) -> Option<V3> {
        self.stamped(t - crate::geometry::nanos(self.skew)).map(|r| r.accel)
    }

    /// The readings with that time on them.
    fn stamped(&self, t: Nanos) -> Option<Reading> {
        let i = self.kept.partition_point(|r| r.t < t);
        let next = self.kept.get(i)?;
        if next.t == t || i == 0 {
            // A little before the first one is as good as the first one.
            return (next.t - t < 20_000_000).then_some(Reading { t, ..*next });
        }
        let last = &self.kept[i - 1];
        let part = seconds(last.t, t) / seconds(last.t, next.t);
        Some(Reading { t, gyro: last.gyro.lerp(&next.gyro, part), accel: last.accel.lerp(&next.accel, part) })
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Reading> {
        self.kept.iter()
    }

    /// The steps from `from` to `to`, which may be before it. After the last
    /// reading, that one is repeated.
    pub fn steps(&self, from: Nanos, to: Nanos) -> Vec<Step> {
        if from > to {
            let mut steps = self.steps(to, from);
            steps.reverse();
            steps.iter_mut().for_each(|s| s.dt = -s.dt);
            return steps;
        }
        let Some(mut last) = self.at(from).or(self.kept.back().copied()) else { return Vec::new() };
        last.t = from;
        let start = self.kept.partition_point(|r| r.t <= from);
        let mut steps = Vec::new();
        for i in start..=self.kept.len() {
            let next = match self.kept.get(i) {
                Some(r) if r.t < to => Reading { accel: self.accel(r.t).unwrap_or(r.accel), ..*r },
                _ => Reading { t: to, ..self.at(to).unwrap_or(last) },
            };
            let dt = seconds(last.t, next.t);
            if dt > 0.0 {
                steps.push(Step { dt, gyro: (last.gyro + next.gyro) * 0.5, accel: (last.accel + next.accel) * 0.5, jerk: (next.accel - last.accel) / dt });
            }
            if next.t >= to {
                break;
            }
            last = next;
        }
        steps
    }
}

/// Everything that happened between two moments, seen from the first: the turn,
/// and the change of speed and place that gravity and the first speed do not explain.
#[derive(Clone, Debug)]
pub struct Stretch {
    pub dt: f64,
    pub turn: M3,
    pub speed: V3,
    pub place: V3,
    /// What the sensors were taken to add on their own.
    pub gyro_off: V3,
    pub accel_off: V3,
    /// How the three change with that.
    pub turn_gyro: M3,
    pub speed_gyro: M3,
    pub speed_accel: M3,
    pub place_gyro: M3,
    pub place_accel: M3,
    /// How much later the accelerometer was taken to be than in the steps, in
    /// seconds, and how the last two change with that.
    pub skew: f64,
    pub speed_skew: V3,
    pub place_skew: V3,
    /// Of turn, speed and place, in that order.
    pub blur: M9,
}

impl Stretch {
    pub fn new(steps: &[Step], gyro_off: V3, accel_off: V3, noise: &Noise) -> Stretch {
        Stretch::skewed(steps, gyro_off, accel_off, 0.0, noise)
    }

    pub fn skewed(steps: &[Step], gyro_off: V3, accel_off: V3, skew: f64, noise: &Noise) -> Stretch {
        let mut s = Stretch {
            dt: 0.0,
            turn: M3::identity(),
            speed: V3::zeros(),
            place: V3::zeros(),
            gyro_off,
            accel_off,
            turn_gyro: M3::zeros(),
            speed_gyro: M3::zeros(),
            speed_accel: M3::zeros(),
            place_gyro: M3::zeros(),
            place_accel: M3::zeros(),
            skew,
            speed_skew: V3::zeros(),
            place_skew: V3::zeros(),
            blur: M9::zeros(),
        };
        for step in steps {
            s.add(step, noise);
        }
        s
    }

    fn add(&mut self, step: &Step, noise: &Noise) {
        let dt = step.dt;
        let gyro = step.gyro - self.gyro_off;
        let accel = step.accel - step.jerk * self.skew - self.accel_off;
        let half = exp(&(gyro * (dt * 0.5)));
        let turn = exp(&(gyro * dt));
        let middle = self.turn * half;
        let push = middle * accel;

        // How an error so far, and one of the reading, end up.
        let by_turn = -self.turn * hat(&(half * accel)) * dt;
        let by_accel = -middle * dt;
        let by_gyro = middle * hat(&accel) * right(&(gyro * (dt * 0.5))) * (0.5 * dt * dt);
        let turned = -right(&(gyro * dt)) * dt;

        let mut carry = M9::identity();
        carry.fixed_view_mut::<3, 3>(0, 0).copy_from(&turn.transpose());
        carry.fixed_view_mut::<3, 3>(3, 0).copy_from(&by_turn);
        carry.fixed_view_mut::<3, 3>(6, 0).copy_from(&(by_turn * (dt * 0.5)));
        carry.fixed_view_mut::<3, 3>(6, 3).copy_from(&(M3::identity() * dt));
        let mut g = SMatrix::<f64, 9, 3>::zeros();
        g.fixed_view_mut::<3, 3>(0, 0).copy_from(&turned);
        g.fixed_view_mut::<3, 3>(3, 0).copy_from(&by_gyro);
        g.fixed_view_mut::<3, 3>(6, 0).copy_from(&(by_gyro * (dt * 0.5)));
        let mut a = SMatrix::<f64, 9, 3>::zeros();
        a.fixed_view_mut::<3, 3>(3, 0).copy_from(&by_accel);
        a.fixed_view_mut::<3, 3>(6, 0).copy_from(&(by_accel * (dt * 0.5)));
        // Which way gravity pulls is not known here: only how much.
        let (by_g, by_a) = noise.moving(gyro.norm(), (accel.norm() - 9.81).abs());
        self.blur = carry * self.blur * carry.transpose() + g * g.transpose() * (by_g / dt) + a * a.transpose() * (by_a / dt);

        self.place_gyro += self.speed_gyro * dt + (by_turn * self.turn_gyro + by_gyro) * (dt * 0.5);
        self.place_accel += self.speed_accel * dt + by_accel * (dt * 0.5);
        self.speed_gyro += by_turn * self.turn_gyro + by_gyro;
        self.speed_accel += by_accel;
        let by_skew = by_accel * step.jerk;
        self.place_skew += self.speed_skew * dt + by_skew * (dt * 0.5);
        self.speed_skew += by_skew;
        self.turn_gyro = turn.transpose() * self.turn_gyro + turned;

        self.place += self.speed * dt + push * (0.5 * dt * dt);
        self.speed += push * dt;
        self.turn *= turn;
        self.dt += dt;
    }

    /// Turn, speed and place if the sensors added something else, or were apart
    /// in time by something else.
    pub fn with(&self, gyro_off: &V3, accel_off: &V3, skew: f64) -> (M3, V3, V3) {
        let (g, a, k) = (gyro_off - self.gyro_off, accel_off - self.accel_off, skew - self.skew);
        (
            self.turn * exp(&(self.turn_gyro * g)),
            self.speed + self.speed_gyro * g + self.speed_accel * a + self.speed_skew * k,
            self.place + self.place_gyro * g + self.place_accel * a + self.place_skew * k,
        )
    }

    /// The error of the turn between two attitudes, and how it changes with the
    /// first, the second and what the gyroscope adds.
    pub fn turn_error(&self, from: &M3, to: &M3, gyro_off: &V3) -> (V3, M3, M3, M3) {
        let expected = self.turn * exp(&(self.turn_gyro * (gyro_off - self.gyro_off)));
        let between = from.transpose() * to;
        let miss = log(&(expected.transpose() * between));
        let inverse = right_inverse(&miss);
        (miss, -inverse * between.transpose(), inverse, -inverse * exp(&miss).transpose() * self.turn_gyro)
    }
}

/// How the phone turns around one moment: what it takes to know where each row
/// of an image was read from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sweep {
    /// The turn from that moment to some others, before and after.
    turns: [V3; SWEEP],
}

const SWEEP: usize = 13;
/// Seconds between them.
const GAP: f64 = 0.005;
const CENTER: f64 = (SWEEP / 2) as f64;

impl Sweep {
    /// Seconds it covers, before and after.
    pub const REACH: f64 = CENTER * GAP;

    pub fn new(readings: &Readings, t: Nanos, gyro_off: &V3) -> Sweep {
        let mut sweep = Sweep::default();
        for side in [-1.0, 1.0] {
            let mut turn = M3::identity();
            for i in 1..=SWEEP / 2 {
                let at = |k: usize| t + crate::geometry::nanos(side * GAP * k as f64);
                for s in readings.steps(at(i - 1), at(i)) {
                    turn *= exp(&((s.gyro - gyro_off) * s.dt));
                }
                sweep.turns[(CENTER + side * i as f64) as usize] = log(&turn);
            }
        }
        sweep
    }

    fn slot(when: f64) -> (usize, f64) {
        let at = when / GAP + CENTER;
        let i = at.clamp(0.0, (SWEEP - 2) as f64) as usize;
        (i, at - i as f64)
    }

    /// The turn from that moment to `when` seconds later.
    pub fn turn(&self, when: f64) -> M3 {
        let (i, part) = Self::slot(when);
        exp(&self.turns[i].lerp(&self.turns[i + 1], part))
    }

    /// Radians per second then.
    pub fn spin(&self, when: f64) -> V3 {
        let (i, _) = Self::slot(when);
        (self.turns[i + 1] - self.turns[i]) / GAP
    }

    /// The numbers it is made of, to be written somewhere.
    pub fn numbers(&self) -> impl Iterator<Item = f64> {
        self.turns.iter().flat_map(|v| [v.x, v.y, v.z])
    }

    pub const NUMBERS: usize = 3 * SWEEP;

    pub fn from_numbers(n: &[f64]) -> Option<Sweep> {
        (n.len() == Self::NUMBERS).then(|| Sweep { turns: std::array::from_fn(|i| V3::new(n[3 * i], n[3 * i + 1], n[3 * i + 2])) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Dice, nanos};
    use crate::sim::{GRAVITY, Path};

    #[test]
    fn the_sensors_say_where_the_phone_went() {
        let path = Path::new(3, 1.0);
        let readings = path.readings(0.0, 3.0, 400.0, None);
        let (a, b) = (path.at(0.5), path.at(1.5));
        let steps = readings.steps(nanos(0.5), nanos(1.5));
        let s = Stretch::new(&steps, V3::zeros(), V3::zeros(), &Noise::default());
        assert!((s.dt - 1.0).abs() < 1.0e-9);
        let turn = a.pose.turn * s.turn;
        let speed = a.speed + GRAVITY * s.dt + a.pose.turn * s.speed;
        let place = a.pose.at + a.speed * s.dt + GRAVITY * (0.5 * s.dt * s.dt) + a.pose.turn * s.place;
        assert!(log(&(turn.transpose() * b.pose.turn)).norm() < 1.0e-4);
        assert!((speed - b.speed).norm() < 1.0e-3, "{}", (speed - b.speed).norm());
        assert!((place - b.pose.at).norm() < 1.0e-3, "{}", (place - b.pose.at).norm());
    }

    #[test]
    fn slopes_of_the_offsets_are_right() {
        let path = Path::new(4, 1.0);
        let steps = path.readings(0.0, 2.0, 200.0, None).steps(nanos(0.301), nanos(1.013));
        let base = Stretch::new(&steps, V3::new(0.01, -0.02, 0.005), V3::new(0.1, 0.05, -0.08), &Noise::default());
        let mut dice = Dice::new(1);
        let (g, a) = (base.gyro_off + dice.vector() * 1.0e-5, base.accel_off + dice.vector() * 1.0e-4);
        let real = Stretch::skewed(&steps, g, a, 1.0e-6, &Noise::default());
        let (turn, speed, place) = base.with(&g, &a, 1.0e-6);
        assert!(log(&(turn.transpose() * real.turn)).norm() < 1.0e-8);
        assert!((speed - real.speed).norm() < 1.0e-7, "{}", (speed - real.speed).norm());
        assert!((place - real.place).norm() < 1.0e-7);
    }

    #[test]
    fn sensors_that_are_apart_in_time_are_put_together() {
        let path = Path::new(4, 2.0);
        let exact = path.readings(0.0, 2.0, 400.0, None);
        // The gyroscope says what happened three milliseconds before.
        let mut late = Readings { skew: 0.003, ..Readings::default() };
        for r in path.readings(0.0, 2.0, 400.0, None).iter() {
            late.add(Reading { accel: path.at(r.t as f64 * 1.0e-9 + 0.003).accel, ..*r });
        }
        let (from, to) = (nanos(0.301), nanos(1.013));
        let make = |r: &Readings, skew: f64| Stretch::skewed(&r.steps(from, to), V3::zeros(), V3::zeros(), skew, &Noise::default());
        let (right, found) = (make(&exact, 0.0), make(&late, 0.0));
        assert!((right.speed - found.speed).norm() < 2.0e-4 && (right.place - found.place).norm() < 1.0e-4);
        late.skew = 0.0;
        let wrong = make(&late, 0.0);
        assert!((right.speed - wrong.speed).norm() > 3.0e-3, "{}", (right.speed - wrong.speed).norm());
        // Told afterwards, it is almost as good.
        for told in [make(&late, 0.003).speed, wrong.with(&V3::zeros(), &V3::zeros(), 0.003).1] {
            assert!((right.speed - told).norm() < 1.0e-3, "{}", (right.speed - told).norm());
        }
    }

    #[test]
    fn the_spread_is_the_expected_one() {
        let path = Path::new(5, 1.0);
        let noise = Noise { gyro: 0.002, accel: 0.03, ..Noise::default() };
        let truth = Stretch::new(&path.readings(0.0, 2.0, 200.0, None).steps(nanos(0.2), nanos(0.9)), V3::zeros(), V3::zeros(), &noise);
        let inverse = truth.blur.try_inverse().unwrap();
        let mut dice = Dice::new(2);
        let runs = 300;
        let mut sum = 0.0;
        for _ in 0..runs {
            let s = Stretch::new(&path.readings(0.0, 2.0, 200.0, Some((&noise, &mut dice))).steps(nanos(0.2), nanos(0.9)), V3::zeros(), V3::zeros(), &noise);
            let mut miss = nalgebra::SVector::<f64, 9>::zeros();
            miss.fixed_rows_mut::<3>(0).copy_from(&log(&(truth.turn.transpose() * s.turn)));
            miss.fixed_rows_mut::<3>(3).copy_from(&(s.speed - truth.speed));
            miss.fixed_rows_mut::<3>(6).copy_from(&(s.place - truth.place));
            sum += (miss.transpose() * inverse * miss)[(0, 0)];
        }
        let mean = sum / runs as f64;
        assert!((7.5..10.5).contains(&mean), "{mean}");
    }

    #[test]
    fn the_error_of_a_turn_changes_as_said() {
        let path = Path::new(6, 1.0);
        let s = Stretch::new(&path.readings(0.0, 2.0, 200.0, None).steps(nanos(0.2), nanos(0.8)), V3::zeros(), V3::zeros(), &Noise::default());
        let mut dice = Dice::new(3);
        let (from, off) = (path.at(0.2).pose.turn, V3::new(0.02, -0.01, 0.03));
        let to = path.at(0.8).pose.turn * exp(&(dice.vector() * 0.05));
        let (miss, by_from, by_to, by_off) = s.turn_error(&from, &to, &off);
        let d = dice.vector() * 1.0e-6;
        for (moved, slope) in [
            (s.turn_error(&(from * exp(&d)), &to, &off).0, by_from),
            (s.turn_error(&from, &(to * exp(&d)), &off).0, by_to),
            (s.turn_error(&from, &to, &(off + d)).0, by_off),
        ] {
            assert!((moved - miss - slope * d).norm() < 1.0e-8, "{}", (moved - miss - slope * d).norm());
        }
    }

    #[test]
    fn a_sweep_follows_the_turn() {
        let path = Path::new(8, 2.0);
        let readings = path.readings(0.0, 2.0, 400.0, None);
        let sweep = Sweep::new(&readings, nanos(1.0), &V3::zeros());
        for when in [-0.03, -0.017, -0.001, 0.0, 0.008, 0.03, 0.033] {
            let truth = path.at(1.0).pose.turn.transpose() * path.at(1.0 + when).pose.turn;
            assert!(log(&(truth.transpose() * sweep.turn(when))).norm() < 2.0e-4, "{when}");
            assert!((sweep.spin(when) - path.at(1.0 + when).gyro).norm() < 0.1, "{when}");
        }
        let again = Sweep::from_numbers(&sweep.numbers().collect::<Vec<_>>()).unwrap();
        assert_eq!(again.turn(0.003), sweep.turn(0.003));
    }
}
