//! The engine for a phone: the sensors, the camera and whoever wants to know
//! where the phone is now can use it at the same time, each from its thread.

use crate::bundle::{RIG, Rig};
use crate::desk::Desk;
use crate::engine::{Engine, Outcome, Stage};
use crate::filter::State;
use crate::geometry::{Nanos, Pose, V3, exp, log, nanos, seconds, tidy};
use crate::image::Pyramid;
use crate::map::Map;
use crate::mapper::Mapper;
use crate::motion::{Noise, Reading, Readings};
use crate::tape::{Item, Tape};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Seconds the readings of an image are waited for, at most.
const WAIT: f64 = 0.04;
/// Seconds after an image whose readings it needs: its last rows.
const AFTER: f64 = 0.02;
/// Seconds that the last reading is believed to go on.
const AHEAD: f64 = 0.03;
/// What was corrected is let out in about this many seconds, so that who looks
/// does not see it jump.
const LET_OUT: f64 = 0.06;
/// Unless it is more than this: meters and radians.
const JUMP: (f64, f64) = (0.12, 0.15);

/// Where the phone is and how it moves, at a moment.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub t: Nanos,
    /// Of the motion sensors, and of the camera that is looking.
    pub pose: Pose,
    pub eye: Pose,
    /// Of the camera, in meters per second.
    pub speed: V3,
    /// Radians per second, around the axes of the phone.
    pub turning: V3,
}

/// Puts the two motion sensors together, that in a phone speak each at its own
/// time: what the accelerometer would have said when the gyroscope did.
#[derive(Default)]
struct Pair {
    gyros: VecDeque<(Nanos, V3)>,
    accels: VecDeque<(Nanos, V3)>,
}

impl Pair {
    fn ready(&mut self) -> Option<Reading> {
        let (t, gyro) = *self.gyros.front()?;
        // The last one before it, and the first one after.
        while self.accels.get(1).is_some_and(|a| a.0 <= t) {
            self.accels.pop_front();
        }
        let (from, a) = *self.accels.front()?;
        if from > t {
            // The accelerometer began later.
            self.gyros.pop_front();
            return self.ready();
        }
        let accel = if from == t {
            a
        } else {
            let (to, b) = *self.accels.get(1)?;
            a + (b - a) * (seconds(from, t) / seconds(from, to))
        };
        self.gyros.pop_front();
        Some(Reading { t, gyro, accel })
    }
}

/// Readings of both sensors, from what each one said.
pub fn paired(gyros: Vec<(Nanos, V3)>, accels: Vec<(Nanos, V3)>) -> Vec<Reading> {
    let mut pair = Pair { gyros: gyros.into(), accels: accels.into() };
    std::iter::from_fn(|| pair.ready()).collect()
}

/// The readings that no image has asked for yet.
#[derive(Default)]
struct Inbox {
    pair: Pair,
    readings: Vec<Reading>,
    last: Nanos,
}

/// What the last image left known, and what the sensors said since.
struct Ahead {
    state: Option<State>,
    readings: Readings,
    gravity: f64,
    /// Of the camera in the phone.
    mount: Pose,
    /// What is left to let out of the corrections, and since when.
    rest: (V3, V3),
    from: Nanos,
}

impl Ahead {
    fn at(&self, t: Nanos) -> Option<Motion> {
        let state = self.state?;
        let last = *self.readings.iter().next_back()?;
        let steps = self.readings.steps(state.t, t.min(last.t));
        let mut now = state.after(&steps, self.gravity);
        let turning = last.gyro - now.gyro_off;
        let more = seconds(last.t, t).clamp(0.0, AHEAD);
        now.pose.at += now.speed * more;
        now.pose.turn = tidy(&(now.pose.turn * exp(&(turning * more))));
        let left = (-seconds(self.from, t).max(0.0) / LET_OUT).exp();
        now.pose.at += self.rest.1 * left;
        now.pose.turn = tidy(&(exp(&(self.rest.0 * left)) * now.pose.turn));
        let speed = now.speed + now.pose.turn * turning.cross(&self.mount.at);
        Some(Motion { t, pose: now.pose, eye: now.pose * self.mount, speed, turning })
    }

    /// Something newer is known.
    fn learn(&mut self, state: Option<State>, rig: &Rig) {
        let t = self.readings.last().unwrap_or(0);
        let before = self.at(t);
        self.state = state;
        self.gravity = rig.gravity;
        self.mount = rig.mount;
        self.readings.skew = rig.skew;
        self.rest = Default::default();
        self.from = t;
        if let (Some(before), Some(after)) = (before, self.at(t)) {
            let turn: V3 = log(&(before.pose.turn * after.pose.turn.transpose()));
            // It is the camera that must not jump, also when it turns out that it
            // is in another place of the phone.
            let place = before.eye.at - after.pose.at - before.pose.turn * self.mount.at;
            if place.norm() < JUMP.0 && turn.norm() < JUMP.1 {
                self.rest = (turn, place);
            }
        }
    }
}

pub struct Live {
    engine: Mutex<Engine>,
    inbox: Mutex<Inbox>,
    came: Condvar,
    ahead: Mutex<Ahead>,
    tape: Mutex<Option<Tape>>,
    /// Whether there is one, to not wait for it when there is not.
    recording: AtomicBool,
}

/// Something that failed in another thread does not make this one fail too: the
/// engine says that it is broken.
fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Live {
    /// For a new place. `spread` is how far from `rig` this phone is expected to
    /// be: `UNKNOWN` or `KNOWN`.
    pub fn new(rig: Rig, spread: [f64; RIG]) -> std::io::Result<Live> {
        Live::with(Mapper::new(rig, rig, spread, Noise::default()))
    }

    /// For a place that is known.
    pub fn known(map: Map) -> std::io::Result<Live> {
        Live::with(Mapper::known(map, Noise::default()))
    }

    fn with(mapper: Mapper) -> std::io::Result<Live> {
        let mut failed = None;
        let engine = Engine::with(mapper, |mapper| {
            // Without a thread it is slower, but it works.
            Desk::away(mapper.clone()).unwrap_or_else(|e| {
                failed = Some(e);
                Desk::here(mapper)
            })
        });
        if let Some(error) = failed {
            return Err(error);
        }
        let rig = *engine.rig();
        let ahead = Ahead { state: None, readings: Readings::new(rig.skew), gravity: rig.gravity, mount: rig.mount, rest: Default::default(), from: 0 };
        Ok(Live { engine: Mutex::new(engine), inbox: Mutex::default(), came: Condvar::new(), ahead: Mutex::new(ahead), tape: Mutex::default(), recording: AtomicBool::new(false) })
    }

    /// From now on, everything it is given and what it says is kept in a file, or
    /// not any more.
    pub fn record(&self, to: Option<&Path>) -> std::io::Result<()> {
        let tape = to.map(Tape::new).transpose()?;
        let rig = self.engine(|e| *e.rig());
        self.recording.store(tape.is_some(), Ordering::Relaxed);
        *lock(&self.tape) = tape;
        self.put(|| Item::Rig(rig));
        Ok(())
    }

    /// Something to be read with what is recorded.
    pub fn note(&self, text: &str) {
        self.put(|| Item::Note(text.into()));
    }

    fn put(&self, what: impl FnOnce() -> Item) {
        if !self.recording.load(Ordering::Relaxed) {
            return;
        }
        let mut tape = lock(&self.tape);
        if tape.as_mut().is_some_and(|t| !t.put(&what())) {
            *tape = None;
            self.recording.store(false, Ordering::Relaxed);
        }
    }

    /// What the gyroscope says, in radians per second.
    pub fn gyro(&self, t: Nanos, gyro: V3) {
        self.put(|| Item::Gyro(t, gyro));
        self.sense(|pair| {
            if pair.gyros.back().is_none_or(|g| g.0 < t) {
                pair.gyros.push_back((t, gyro));
            }
        });
    }

    /// What the accelerometer says, in meters per second squared: gravity is in it.
    pub fn accel(&self, t: Nanos, accel: V3) {
        self.put(|| Item::Accel(t, accel));
        self.sense(|pair| {
            if pair.accels.back().is_none_or(|a| a.0 < t) {
                pair.accels.push_back((t, accel));
            }
        });
    }

    fn sense(&self, put: impl FnOnce(&mut Pair)) {
        let mut inbox = lock(&self.inbox);
        put(&mut inbox.pair);
        let mut ahead = None;
        while let Some(reading) = inbox.pair.ready() {
            inbox.readings.push(reading);
            inbox.last = reading.t;
            let ahead = ahead.get_or_insert_with(|| lock(&self.ahead));
            if ahead.readings.last().is_some_and(|last| seconds(last, reading.t) > 0.25) {
                // The phone slept.
                (ahead.state, ahead.readings) = (None, Readings::new(ahead.readings.skew));
            }
            ahead.readings.add(reading);
            // An image is never this late.
            let oldest = reading.t - nanos(1.0);
            ahead.readings.forget_before(oldest);
            if ahead.state.is_some_and(|s| s.t < oldest) {
                ahead.state = None;
            }
        }
        // One of the sensors may have stopped.
        inbox.pair.gyros.truncate(4000);
        inbox.pair.accels.truncate(4000);
        if inbox.readings.len() > 20_000 {
            inbox.readings.drain(..10_000);
        }
        drop(ahead);
        drop(inbox);
        self.came.notify_all();
    }

    /// An image: `t` is the middle of the light of its middle row. Waits for the
    /// readings of that time if they are not in yet.
    pub fn image(&self, t: Nanos, pyramid: Arc<Pyramid>) -> Option<Outcome> {
        self.put(|| Item::Light(pyramid.open));
        self.put(|| Item::Image(t, pyramid.levels[0].clone()));
        let need = t + nanos(AFTER);
        let inbox = lock(&self.inbox);
        let (mut inbox, _) = self.came.wait_timeout_while(inbox, Duration::from_secs_f64(WAIT), |i| i.last < need).unwrap_or_else(PoisonError::into_inner);
        let readings = std::mem::take(&mut inbox.readings);
        drop(inbox);
        let mut engine = lock(&self.engine);
        readings.into_iter().for_each(|r| engine.reading(r));
        let outcome = engine.image(t, pyramid);
        let rig = *engine.rig();
        drop(engine);
        let known = outcome.filter(|o| o.stage == Stage::Moving).map(|o| o.state);
        if let Some(state) = known {
            self.put(|| Item::Rig(rig));
            self.put(|| Item::Place(t, state.pose));
        }
        lock(&self.ahead).learn(known, &rig);
        outcome
    }

    /// Where the phone is at a moment, that can be a little later than the last
    /// thing the sensors said. `None` when it is not known.
    pub fn at(&self, t: Nanos) -> Option<Motion> {
        lock(&self.ahead).at(t)
    }

    /// Uses the engine itself, when the camera does not.
    pub fn engine<T>(&self, ask: impl FnOnce(&mut Engine) -> T) -> T {
        ask(&mut lock(&self.engine))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::UNKNOWN;
    use crate::geometry::{Dice, fit_points};
    use crate::sim::{Eye, Path, Scenery};

    #[test]
    fn the_sensors_are_put_together() {
        let mut pair = Pair::default();
        // The accelerometer half as often, and it begins later.
        for i in 0..100 {
            pair.gyros.push_back((i * 1000, V3::x() * i as f64));
        }
        for i in 0..40 {
            pair.accels.push_back((4500 + i * 2000, V3::y() * (4500 + i * 2000) as f64));
        }
        let mut seen = 0;
        while let Some(r) = pair.ready() {
            assert_eq!(r.gyro.x, r.t as f64 / 1000.0);
            assert!((r.accel.y - r.t as f64).abs() < 1.0e-6);
            seen += 1;
        }
        // From the fifth to the last one that has what comes after.
        assert_eq!(seen, 78);
        assert!(pair.gyros.len() == 17 && pair.accels.len() <= 2);
    }

    #[test]
    fn the_camera_does_not_jump() {
        let eye = Eye::small();
        let mut rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.0, sweep: eye.sweep, gravity: 9.81, skew: 0.0 };
        let mut ahead = Ahead { state: None, readings: Readings::new(0.0), gravity: 9.81, mount: rig.mount, rest: Default::default(), from: 0 };
        let path = Path::new(3, 1.0);
        path.readings(0.0, 0.3, 200.0, None).iter().for_each(|r| ahead.readings.add(*r));
        let at = |t: f64| State { t: nanos(t), pose: path.at(t).pose, speed: path.at(t).speed, gyro_off: V3::zeros(), accel_off: V3::zeros() };
        ahead.learn(Some(at(0.1)), &rig);
        let last = ahead.readings.last().unwrap();
        let before = ahead.at(last).unwrap().eye;
        // The camera is 5 cm from where it was believed to be in the phone, and
        // so is the phone from the camera. Besides, the last image turned out to
        // be a little to one side.
        let mut state = at(0.2);
        let more = V3::new(0.01, 0.05, -0.02);
        rig.mount.at += more;
        state.pose.at += V3::new(0.0, 0.004, 0.0) - state.pose.turn * more;
        state.pose.turn = exp(&V3::new(0.0, 0.01, 0.0)) * state.pose.turn;
        ahead.learn(Some(state), &rig);
        let after = ahead.at(last).unwrap().eye;
        assert!((before.at - after.at).norm() < 1.0e-9 && (before.turn - after.turn).norm() < 1.0e-9, "{} m", (before.at - after.at).norm());
        // And soon it is where the last image says.
        let later = ahead.at(last + nanos(0.03)).unwrap().eye.at - before.at;
        assert!(later.norm() < 0.1);
    }

    /// Sensors, camera and map, each in its thread, as in a phone: faster than it.
    #[test]
    fn it_keeps_up() {
        const FASTER: f64 = 2.0;
        let (scenery, eye) = (Scenery::new(4), Eye::small());
        let mut path = Path::new(21, 1.3);
        path.still = 1.2;
        let mut dice = Dice::new(5);
        let noise = Noise { gyro: 2.0e-4, accel: 2.0e-3, gyro_drift: 1.0e-5, accel_drift: 1.0e-4, sight: 0.0, ..Noise::default() };
        let readings = path.readings(0.0, 9.1, 200.0, Some((&noise, &mut dice)));
        let images: Vec<(f64, Arc<Pyramid>)> = (0..180).map(|i| i as f64 / 20.0).map(|t| (t, Arc::new(Pyramid::new(scenery.image(&path, &eye, t))))).collect();
        let rig = Rig { camera: eye.camera, mount: eye.mount, delay: 0.0, sweep: eye.sweep, gravity: 9.81, skew: 0.0 };
        let live = Live::new(rig, UNKNOWN).unwrap();
        let start = std::time::Instant::now();
        let until = |t: f64| std::thread::sleep(Duration::from_secs_f64((t / FASTER - start.elapsed().as_secs_f64()).max(0.0)));
        let seen = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            s.spawn(|| {
                for r in readings.iter() {
                    until(seconds(0, r.t));
                    live.accel(r.t, r.accel);
                    live.gyro(r.t, r.gyro);
                }
            });
            s.spawn(|| {
                for (t, image) in &images {
                    until(t + 0.03);
                    live.image(nanos(*t), image.clone());
                }
            });
            // Who wants to know where it is, now.
            s.spawn(|| {
                for i in 0..880 {
                    let t = i as f64 / 100.0;
                    until(t);
                    if let Some(motion) = live.at(nanos(t)) {
                        lock(&seen).push((motion.pose.at, path.at(t).pose.at, (motion.speed.norm() - path.at(t).speed.norm()).abs()));
                    }
                }
            });
        });
        let seen = seen.into_inner().unwrap();
        assert!(seen.len() > 500, "{}", seen.len());
        let (from, to): (Vec<V3>, Vec<V3>) = seen.iter().map(|s| (s.0, s.1)).unzip();
        let (size, fit) = fit_points(&from, &to, true).unwrap();
        let mut far: Vec<f64> = from.iter().zip(&to).map(|(a, b)| (fit.out(&(a * size)) - b).norm()).collect();
        far.sort_by(f64::total_cmp);
        println!("size {size:.4}, off by {:.1} mm, 95 % under {:.1}, worst {:.1}", far[far.len() / 2] * 1000.0, far[far.len() * 95 / 100] * 1000.0, far[far.len() - 1] * 1000.0);
        assert!(far[far.len() / 2] < 0.01 && far[far.len() * 95 / 100] < 0.03);
        assert!((size - 1.0).abs() < 0.05 && !live.engine(|e| e.broken));
    }
}
