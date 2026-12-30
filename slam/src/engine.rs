//! Everything together: images and readings of the sensors go in, and where the
//! phone is comes out.

use crate::bundle::{Node, RIG, Rig};
use crate::desk::{Broken, Desk, Job, Known, News};
use crate::filter::{Filter, State};
use crate::geometry::{M3, Nanos, Pose, V3, between, exp, log, nanos, seconds, tidy};
use crate::image::Pyramid;
use crate::map::{KeyId, Map, NONE, View};
use crate::mapper::{Mapper, Shift};
use crate::motion::{Noise, Reading, Readings, Sweep};
use crate::track::{Frame, ODD, Tracker, change, drift};
use std::sync::Arc;

/// How well the phone is being followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// It begins once it is still for a moment. If nobody holds it still, it begins
    /// all the same, but it takes longer.
    Waiting,
    /// Still, and ready to move.
    Resting,
    /// Moving, but it is not known yet how large things are.
    Starting,
    Moving,
    /// There is a map, but not where in it the phone is.
    Lost,
}

/// What came out of an image.
#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub stage: Stage,
    pub state: State,
    /// Points looked for, and found where they should be.
    pub tried: usize,
    pub good: usize,
    pub new_key: bool,
    /// The typical error of the size of everything, in parts of it.
    pub doubt: f64,
    /// The typical error of the place next to what is around, in meters: it grows
    /// while nothing known is seen.
    pub vague: f64,
}

/// Which way is down, as the sensors say it alone.
#[derive(Clone, Copy, Debug, Default)]
struct Lean {
    t: Nanos,
    turn: Option<M3>,
}

impl Lean {
    fn follow(&mut self, readings: &Readings, t: Nanos, gyro_off: &V3, accel_off: &V3, gravity: f64) -> Option<M3> {
        let Some(mut turn) = self.turn else {
            let some: Vec<V3> = readings.iter().rev().skip_while(|r| r.t > t).take_while(|r| r.t > t - nanos(0.3)).map(|r| r.accel).collect();
            if some.len() < 10 {
                return None;
            }
            self.t = t;
            self.turn = Some(between(&(some.iter().sum::<V3>() - accel_off * some.len() as f64), &V3::z()));
            return self.turn;
        };
        for step in readings.steps(self.t, t) {
            turn *= exp(&((step.gyro - gyro_off) * step.dt));
            // What pushes is mostly gravity when it is as strong as gravity.
            let push = turn * (step.accel - accel_off);
            let odd = (push.norm() - gravity) / 0.4;
            turn = tidy(&(exp(&(log(&between(&push, &V3::z())) * (step.dt / (1.0 + odd * odd)))) * turn));
        }
        (self.t, self.turn) = (t, Some(turn));
        self.turn
    }
}

/// The last image that went to the map.
#[derive(Clone, Copy, Debug)]
struct Last {
    node: Node,
    t: Nanos,
    /// The points that were seen then.
    good: usize,
    /// Whether the next one can hang from it.
    chained: bool,
}

pub struct Engine {
    noise: Noise,
    readings: Readings,
    desk: Desk,
    /// The map, as last told.
    view: Arc<View>,
    epoch: u32,
    doubt: f64,
    finished: bool,
    tracker: Option<Tracker>,
    /// The tracker from just before a loss. For a few seconds its inertial
    /// prediction is a much quicker and more discriminating way back than a
    /// search through the whole map.
    recovery: Option<(Nanos, Tracker)>,
    stage: Stage,
    /// Since when it waits for the phone to be still.
    waiting: Nanos,
    /// When the map was begun, and the key it was begun with.
    began: Nanos,
    first: KeyId,
    last: Option<Last>,
    /// Keys that were given and are not in the map yet.
    pending: usize,
    /// The map is being finished: it takes nothing else meanwhile.
    closing: bool,
    kept: Option<Vec<u8>>,
    lean: Lean,
    /// What the gyroscope and the accelerometer add on their own.
    offs: (V3, V3),
    /// When it was last known where the phone is, and when it was last looked for.
    seen: Nanos,
    sought: Nanos,
    /// Since when it is lost.
    astray: Nanos,
    /// The state of an image that is being looked for in the map, and the images
    /// from that one on.
    search: Option<(State, Vec<(Nanos, Arc<Pyramid>)>)>,
    /// Answers that nobody waits for any more.
    unasked: usize,
    /// How many places it has begun to know: the phone is somewhere in the last one.
    pub places: u32,
    /// How many times the map was told anew.
    pub told: u32,
    /// The thread of the map failed.
    pub broken: bool,
}

/// Seconds the phone has to be still to begin, and seconds after which it begins
/// even if it is not.
const STILL: f64 = 0.5;
const PATIENCE: f64 = 1.5;
/// How sure the size of everything has to be to say where the phone is.
const SURE: f64 = 0.02;
/// Seconds without knowing the points after which it can be lost: it is when the
/// sensors alone do not say well enough where it is, in meters, and always after
/// some more.
const BLIND: f64 = 0.6;
const VAGUE: f64 = 0.05;
const BLINDEST: f64 = 3.0;
/// Seconds between one search and the next, when it is lost; and when it only
/// begins to be, seconds without knowing the points before the first one and
/// between the others.
const SEARCH: f64 = 0.15;
const EARLY: f64 = 0.35;
/// The part of what is seen that has to be in its place for an image to add
/// something to a finished map.
const CLEAR: f64 = 0.7;
/// Meters per second that nobody moves a phone at, and that it may be going at
/// when it begins without being still.
const FASTEST: f64 = 6.0;
const SPEED: f64 = 0.5;
/// And that what was thought of its speed can be wrong by, when it is found again.
const FREE: f64 = 0.6;
/// Images that can come meanwhile the answer to a search does.
const LATE: usize = 60;
/// Seconds for which the last locally predicted path is useful after declaring
/// a loss. It often recovers the first sharp image after an occlusion or shake.
const LOCAL: f64 = 4.0;
/// Points of a finished map that are enough not to need new ones.
const PLENTY: usize = 90;
/// Seconds after which what the sensors say between two keys is worth nothing.
const LONG: f64 = 4.0;
/// Seconds without readings after which how the phone moved is not known.
const GAP: f64 = 0.25;
/// Seconds of looking for a place that was not finished, before beginning another.
const ENOUGH: f64 = 10.0;

impl Engine {
    /// For a new place. `spread` is how far from `rig` this phone is expected to
    /// be: `UNKNOWN` or `KNOWN`.
    pub fn new(rig: Rig, spread: [f64; RIG], noise: Noise) -> Engine {
        Engine::with(Mapper::new(rig, rig, spread, noise), Desk::here)
    }

    /// For a place that is known.
    pub fn known(map: Map, noise: Noise) -> Engine {
        Engine::with(Mapper::known(map, noise), Desk::here)
    }

    /// From what there is, working on the map wherever `desk` does.
    pub fn with(mapper: Mapper, desk: impl FnOnce(Mapper) -> Desk) -> Engine {
        let view = Arc::new(mapper.map.view());
        Engine {
            noise: mapper.noise,
            readings: Readings::new(view.rig.skew),
            epoch: 0,
            doubt: mapper.doubt,
            finished: mapper.finished,
            tracker: None,
            recovery: None,
            stage: if mapper.finished { Stage::Lost } else { Stage::Waiting },
            waiting: Nanos::MAX,
            began: 0,
            first: NONE,
            last: None,
            pending: 0,
            closing: false,
            kept: None,
            lean: Lean::default(),
            offs: (mapper.gyro_off, mapper.accel_off),
            seen: 0,
            sought: Nanos::MIN / 2,
            astray: Nanos::MAX,
            search: None,
            unasked: 0,
            places: 0,
            told: 0,
            broken: false,
            view,
            desk: desk(mapper),
        }
    }

    pub fn reading(&mut self, reading: Reading) {
        if self.readings.last().is_some_and(|last| seconds(last, reading.t) > GAP) {
            self.interrupt();
        }
        self.readings.add(reading);
    }

    /// The phone slept, or its sensors did.
    fn interrupt(&mut self) {
        self.readings = Readings::new(self.view.rig.skew);
        self.lean = Lean::default();
        self.unasked += self.search.take().is_some() as usize;
        self.last = None;
        self.tracker = None;
        self.recovery = None;
        self.sought = Nanos::MIN / 2;
        self.waiting = Nanos::MAX;
        self.stage = if matches!(self.stage, Stage::Moving | Stage::Lost) { Stage::Lost } else { Stage::Waiting };
    }

    /// The map itself, when it is worked on in place.
    pub fn mapper(&self) -> Option<&Mapper> {
        self.desk.mapper()
    }

    pub fn mapper_mut(&mut self) -> Option<&mut Mapper> {
        self.desk.mapper_mut()
    }

    pub fn rig(&self) -> &Rig {
        &self.view.rig
    }

    /// The map, as it was last told.
    pub fn view(&self) -> Arc<View> {
        self.view.clone()
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Whether the map is finished.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// The map is as large as it has to be: makes it as good as it can be, and
    /// leaves it so. Says how it goes in [`Engine::progress`].
    pub fn finish(&mut self, rounds: usize) {
        if !self.closing && !self.finished {
            self.closing = true;
            self.desk.give(Job::Finish { rounds });
            self.listen();
        }
    }

    /// How much of it is done, from 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.finished { 1.0 } else { self.desk.progress().min(0.999) }
    }

    /// Asks for the map as bytes: [`Engine::kept`] has it once it is ready, if
    /// there is something in it that the last one did not have.
    pub fn keep(&mut self) {
        self.desk.give(Job::Keep);
        self.listen();
    }

    pub fn kept(&mut self) -> Option<Vec<u8>> {
        self.kept.take()
    }

    /// Whether the phone was still for some time before `t`: with the means of
    /// the readings.
    fn still(&self, t: Nanos, time: f64) -> Option<(V3, V3)> {
        if self.readings.first()? > t - nanos(time) {
            return None;
        }
        let some: Vec<&Reading> = self.readings.iter().rev().skip_while(|r| r.t > t).take_while(|r| r.t > t - nanos(time)).collect();
        let n = some.len() as f64;
        if n < 10.0 {
            return None;
        }
        let gyro = some.iter().map(|r| r.gyro).sum::<V3>() / n;
        let accel = some.iter().map(|r| r.accel).sum::<V3>() / n;
        let shake = (some.iter().map(|r| (r.gyro - gyro).norm_squared()).sum::<f64>() / n).sqrt();
        let push = (some.iter().map(|r| (r.accel - accel).norm_squared()).sum::<f64>() / n).sqrt();
        (gyro.norm() < 0.12 && shake < 0.07 && push < 0.3 && (accel.norm() - self.view.rig.gravity).abs() < 0.5).then_some((gyro, accel))
    }

    /// Whether nothing says that the phone has started to go somewhere.
    fn calm(&self, t: Nanos) -> bool {
        let some = self.readings.iter().rev().skip_while(|r| r.t > t).take_while(|r| r.t > t - nanos(0.1));
        let (sum, count) = some.fold((V3::zeros(), 0.0), |(s, n), r| (s + r.gyro, n + 1.0));
        sum.norm() < 0.25 * f64::max(count, 1.0)
    }

    /// Takes in what was done with the map since the last time.
    fn listen(&mut self) {
        loop {
            match self.desk.news() {
                Ok(Some(news)) => self.heed(news),
                Ok(None) => return,
                Err(Broken) => {
                    self.broken = true;
                    return;
                }
            }
        }
    }

    fn heed(&mut self, news: News) {
        self.epoch = news.epoch;
        self.doubt = news.doubt;
        self.pending = self.pending.saturating_sub(news.keys);
        if news.finished && !self.finished {
            (self.finished, self.closing) = (true, false);
            if let Some(last) = &mut self.last {
                last.chained = false;
            }
        }
        if let Some(view) = news.view {
            self.readings.skew = view.rig.skew;
            for tracker in self.tracker.iter_mut().chain(self.recovery.iter_mut().map(|r| &mut r.1)) {
                if let Some(shift) = &news.shift {
                    apply(&mut tracker.filter, shift);
                }
                tracker.filter.gravity = view.rig.gravity;
                tracker.renew(view.clone());
            }
            if let (Some(last), Some(shift)) = (&mut self.last, &news.shift) {
                last.node = shift.apply(&last.node);
            }
            self.view = view;
            self.told += 1;
        }
        if news.kept.is_some() {
            self.kept = news.kept;
        }
        if let Some(found) = news.found {
            self.found(found);
        }
    }

    /// Starts a map in an image, with the phone still or not; `again` when there was
    /// one there already.
    fn begin(&mut self, image: Nanos, pyramid: Arc<Pyramid>, filter: Filter, still: bool, again: bool) -> Option<Outcome> {
        let t = filter.now.t;
        let frame = Frame { image, t, node: self.node(&filter.now, pyramid.open), pyramid, hits: Vec::new(), tried: 0, good: 0, known: 0, blind: false };
        let gyro = filter.blur[(9, 9)].max(1.0e-7).sqrt();
        let mut node = frame.node;
        node.accel_off = V3::zeros();
        // The answer comes at once: there is nothing else to do.
        self.listen();
        let known = Known { still, spread: [if still { 0.03 } else { SPEED }, gyro, 0.15] };
        self.desk.give(Job::Begin { frame: Frame { node, ..frame }, known, again });
        self.tracker = None;
        self.recovery = None;
        let news = loop {
            match self.desk.wait() {
                Ok(news) if news.keys == 1 && news.shift.is_none() => break news,
                Ok(_) => {}
                Err(Broken) => {
                    self.broken = true;
                    return None;
                }
            }
        };
        self.pending = 0;
        self.first = news.last;
        let view = news.view.clone()?;
        let good = view.marks.len();
        self.heed(news);
        self.tracker = Some(Tracker::new(filter, view));
        self.began = t;
        self.last = Some(Last { node, t, good, chained: true });
        self.stage = if still { Stage::Resting } else { Stage::Starting };
        self.waiting = Nanos::MAX;
        self.seen = t;
        Some(Outcome { stage: self.stage, state: filter.now, tried: 0, good: 0, new_key: true, doubt: self.doubt, vague: 0.0 })
    }

    /// A state, as the camera sees from it.
    fn node(&self, state: &State, open: f64) -> Node {
        let reading = self.readings.at(state.t).unwrap_or(Reading { t: state.t, gyro: V3::zeros(), accel: V3::zeros() });
        state.node(&reading, Sweep::new(&self.readings, state.t, &state.gyro_off), -self.view.rig.delay, open)
    }

    /// An image, once the readings of its time are in.
    pub fn image(&mut self, image: Nanos, pyramid: Arc<Pyramid>) -> Option<Outcome> {
        self.listen();
        let t = image + nanos(self.view.rig.delay);
        if self.stage == Stage::Lost {
            return self.search(image, t, pyramid);
        }
        // To stay still less is asked: what is seen says it better.
        let still = self.still(t, STILL);
        let calm = self.calm(t);
        let Some(tracker) = &mut self.tracker else {
            self.astray = Nanos::MAX;
            self.waiting = self.waiting.min(t);
            let (gyro_off, accel_off) = self.offs;
            let gravity = self.view.rig.gravity;
            let lean = self.lean.follow(&self.readings, t, &gyro_off, &accel_off, gravity);
            let state = |turn: M3, gyro_off: V3| State { t, pose: Pose::new(turn, V3::zeros()), speed: V3::zeros(), gyro_off, accel_off: V3::zeros() };
            return if let Some((gyro, accel)) = still {
                let filter = Filter::new(state(between(&accel, &V3::z()), gyro), [0.02, 1.0e-4, 0.02, 0.004, 0.15], self.noise, gravity);
                self.begin(image, pyramid, filter, true, false)
            } else if seconds(self.waiting, t) > PATIENCE {
                // How it leans is not well known either: to the sensors it is as if
                // the accelerometer added more.
                let filter = Filter::new(state(lean?, gyro_off), [0.03, 1.0e-4, SPEED, 0.01, 0.4], self.noise, gravity);
                self.begin(image, pyramid, filter, false, false)
            } else {
                None
            };
        };
        let resting = self.stage == Stage::Resting && calm;
        let frame = tracker.follow(image, pyramid.clone(), &self.readings, resting);
        // The hand always shakes a little, but it goes nowhere.
        let resting = resting && drift(&tracker.view, self.first, &frame) < 0.014;
        if !resting && self.stage != Stage::Moving {
            self.stage = if self.doubt < SURE { Stage::Moving } else { Stage::Starting };
            self.places += (self.stage == Stage::Moving) as u32;
        }
        if resting && seconds(self.began, t) > 3.0 {
            // Nothing is lost by beginning again, and what was learned of the
            // sensors is kept.
            let mut filter = tracker.filter;
            filter.now.pose.at = V3::zeros();
            return self.begin(image, pyramid, filter, true, true);
        }
        let (state, vague) = (tracker.filter.now, tracker.filter.unsure().1);
        if state.speed.norm() > FASTEST {
            return self.lose(t);
        }
        let knows = frame.good >= 12 && frame.good * 6 >= frame.tried;
        if knows {
            self.seen = t;
            self.unasked += self.search.take().is_some() as usize;
            self.lean = Lean { t, turn: Some(state.pose.turn) };
            self.offs = (state.gyro_off, state.accel_off);
        } else {
            let time = seconds(self.seen, t);
            if time > BLIND && (vague > VAGUE || self.stage != Stage::Moving || time > BLINDEST) {
                return self.lose(t);
            }
        }
        let mut outcome = Outcome { stage: self.stage, state, tried: frame.tried, good: frame.good, new_key: false, doubt: self.doubt, vague };
        if self.wants_key(&frame, resting) {
            self.add_key(&frame, resting);
            outcome.new_key = true;
            // The state may be better now, but the image was already answered: the
            // next one will have it.
        }
        if let Some(last) = &mut self.last {
            last.chained &= seconds(last.t, t) < LONG;
        }
        let since = self.last.filter(|l| l.chained).map_or(t, |l| l.t.min(t));
        let since = self.search.as_ref().map_or(since, |s| s.0.t.min(since));
        self.readings.forget_before(since - nanos(1.0));
        if !knows && self.stage == Stage::Moving && seconds(self.seen, t) > EARLY {
            // It may be somewhere else already: what is looked for meanwhile is not
            // looked for later.
            self.seek(image, state, pyramid, EARLY);
        }
        Some(outcome)
    }

    /// It is not known any more where the phone is.
    fn lose(&mut self, t: Nanos) -> Option<Outcome> {
        self.last = None;
        // Which way is down was known in the last image that was understood; if the
        // readings since then are not kept, the sensors have been followed up to now.
        if let Some(tracker) = self.tracker.as_ref().filter(|_| self.readings.first().is_none_or(|first| first > self.lean.t)) {
            self.lean = Lean { t, turn: Some(tracker.filter.now.pose.turn) };
        }
        if self.stage != Stage::Moving {
            // There is hardly a map to look at: from the beginning.
            self.tracker = None;
            self.recovery = None;
            self.stage = Stage::Waiting;
            return None;
        }
        self.stage = Stage::Lost;
        self.sought = Nanos::MIN / 2;
        let tracker = self.tracker.take()?;
        let state = State { t, ..tracker.filter.now };
        self.recovery = Some((t, tracker));
        Some(self.astray(state))
    }

    fn astray(&self, state: State) -> Outcome {
        Outcome { stage: Stage::Lost, state, tried: 0, good: 0, new_key: false, doubt: self.doubt, vague: f64::INFINITY }
    }

    /// Tries the path predicted from the last good image before resorting to a
    /// descriptor search over the room. Geometry over a broad part of the image
    /// must agree, so a repeated texture cannot bring tracking back by itself.
    fn recover(&mut self, image: Nanos, pyramid: Arc<Pyramid>) -> Option<Outcome> {
        let tracker = &mut self.recovery.as_mut()?.1;
        let frame = tracker.follow(image, pyramid, &self.readings, false);
        let enough = !frame.blind && frame.good >= 20 && frame.good * 6 >= frame.tried && frame.parts() >= 6;
        if !enough {
            return None;
        }
        let (_, tracker) = self.recovery.take().unwrap();
        let state = tracker.filter.now;
        let vague = tracker.filter.unsure().1;
        self.unasked += self.search.take().is_some() as usize;
        self.stage = Stage::Moving;
        self.astray = Nanos::MAX;
        self.seen = state.t;
        self.lean = Lean { t: state.t, turn: Some(state.pose.turn) };
        self.offs = (state.gyro_off, state.accel_off);
        self.last = None;
        self.tracker = Some(tracker);
        Some(Outcome { stage: Stage::Moving, state, tried: frame.tried, good: frame.good, new_key: false, doubt: self.doubt, vague })
    }

    /// Looks for the phone in the whole map.
    fn search(&mut self, image: Nanos, t: Nanos, pyramid: Arc<Pyramid>) -> Option<Outcome> {
        if self.recovery.as_ref().is_some_and(|(lost, _)| seconds(*lost, t) > LOCAL) {
            self.recovery = None;
        } else if let Some(outcome) = self.recover(image, pyramid.clone()) {
            return Some(outcome);
        }
        let (gyro_off, accel_off) = self.offs;
        let turn = self.lean.follow(&self.readings, t, &gyro_off, &accel_off, self.view.rig.gravity)?;
        let state = State { t, pose: Pose::new(turn, V3::zeros()), speed: V3::zeros(), gyro_off, accel_off };
        self.seek(image, state, pyramid, SEARCH);
        if self.stage == Stage::Moving
            && let Some(tracker) = &self.tracker
        {
            return Some(Outcome { stage: self.stage, state: tracker.filter.now, tried: self.view.marks.len(), good: 0, new_key: false, doubt: self.doubt, vague: tracker.filter.unsure().1 });
        }
        let since = self.search.as_ref().map_or(t, |s| s.0.t);
        self.readings.forget_before(since - nanos(1.0));
        // It may be another room, or there was hardly anything to know it by.
        self.astray = self.astray.min(t);
        if !self.finished && !self.closing && seconds(self.astray, t) > ENOUGH {
            self.unasked += self.search.take().is_some() as usize;
            self.stage = Stage::Waiting;
        }
        Some(self.astray(state))
    }

    /// Asks for the place of an image in the whole map, `every` so many seconds, or
    /// keeps it for when the answer to the last one comes.
    fn seek(&mut self, image: Nanos, state: State, pyramid: Arc<Pyramid>, every: f64) {
        match &mut self.search {
            Some((_, images)) if images.len() < LATE => images.push((image, pyramid)),
            Some(_) => {}
            None if seconds(self.sought, state.t) >= every && !self.closing => {
                self.sought = state.t;
                self.search = Some((state, vec![(image, pyramid.clone())]));
                self.desk.give(Job::Find { node: self.node(&state, pyramid.open), pyramid });
                self.listen();
            }
            None => {}
        }
    }

    /// The answer to a search came. The images that came meanwhile are followed
    /// from there, to be up to date.
    fn found(&mut self, pose: Option<Pose>) {
        if self.unasked > 0 {
            self.unasked -= 1;
            return;
        }
        let (Some((state, images)), Some(pose)) = (self.search.take(), pose) else { return };
        if images.len() >= LATE {
            return;
        }
        let there = State { pose, ..state };
        let filter = Filter::new(there, [0.01, 0.04, FREE, 0.003, 0.1], self.noise, self.view.rig.gravity);
        let mut tracker = Tracker::new(filter, self.view.clone());
        tracker.told = true;
        for (i, (image, pyramid)) in images.into_iter().enumerate() {
            let frame = tracker.follow(image, pyramid, &self.readings, false);
            if i == 0 {
                // Each row is of another moment, so it seems that one image says how fast
                // it goes too. But any error of what it sees looks like a speed.
                tracker.filter.forget_speed(there.speed, FREE);
            }
            // It has to see what should be seen from there.
            let (few, part) = if i == 0 { (25, 3) } else { (12, 6) };
            if frame.good < few || frame.good * part < frame.tried {
                return;
            }
        }
        let state = tracker.filter.now;
        self.stage = Stage::Moving;
        self.recovery = None;
        self.astray = Nanos::MAX;
        self.seen = state.t;
        self.lean = Lean { t: state.t, turn: Some(state.pose.turn) };
        self.last = None;
        self.tracker = Some(tracker);
    }

    fn wants_key(&self, frame: &Frame, resting: bool) -> bool {
        // The map is behind already, or what is new would be put in the wrong place.
        // What is known well does not need an image in which half of it is not where
        // it should be: whatever that adds to the map would stay there.
        let odd = self.finished && (frame.good as f64) < CLEAR * frame.hits.len() as f64;
        if self.pending >= 2 || self.closing || frame.blind || odd {
            return false;
        }
        let Some(last) = &self.last else { return !self.finished || self.wants_more(frame) };
        let time = seconds(last.t, frame.t);
        if resting {
            return time > 0.7;
        }
        let (_, turn, parallax) = change(&self.view, &last.node, frame);
        if self.finished {
            return time > 0.15 && (parallax > 0.04 || turn > 0.12) && self.wants_more(frame);
        }
        if time < 0.09 {
            return false;
        }
        if self.stage == Stage::Starting && time > 0.18 {
            return true;
        }
        parallax > 0.05 || turn > 0.15 || frame.good * 10 < last.good * 6 || (time > 0.5 && (parallax > 0.015 || turn > 0.05))
    }

    /// In a map that is finished, whether what is seen is not enough of it.
    fn wants_more(&self, frame: &Frame) -> bool {
        // With nothing in sight that is known, what is new can still hang from
        // what the sensors say, meanwhile it is worth something.
        let sure = || self.tracker.as_ref().is_some_and(|t| t.filter.unsure().1 < 0.01);
        (frame.known < PLENTY || frame.parts() < 8) && (frame.good >= 12 || sure())
    }

    fn add_key(&mut self, frame: &Frame, resting: bool) {
        let Some(tracker) = &mut self.tracker else { return };
        let last = self.last.filter(|l| l.chained);
        let steps = last.map(|l| self.readings.steps(l.t, frame.t)).unwrap_or_default();
        let known = if resting {
            Some(Known { still: true, spread: [0.03, 1.0e3, 1.0e3] })
        } else if self.finished || last.is_none() {
            // The images since the last one are not kept, but how the phone moves
            // is known from all of them: much better than from what the sensors
            // say from there to here, when it is far.
            let doubts = tracker.filter.doubts();
            let sure = |i: usize, least: f64| (4.0 * doubts[i]).max(least);
            Some(Known { still: false, spread: [sure(2, 0.03), sure(3, 1.0e-4), sure(4, 0.01)] })
        } else {
            None
        };
        let tallies = std::mem::take(&mut tracker.tallies);
        self.desk.give(Job::Key { frame: frame.clone(), steps, chained: last.is_some(), known, tallies, epoch: self.epoch });
        self.pending += 1;
        self.last = Some(Last { node: frame.node, t: frame.t, good: frame.hits.iter().filter(|h| h.odd < ODD).count(), chained: true });
        self.listen();
    }
}

/// What was learned of a past moment, for the one of the filter.
fn apply(filter: &mut Filter, shift: &Shift) {
    let by = shift.by();
    filter.shift(&by);
    filter.now.speed += shift.after.speed - by.turn * shift.before.speed;
    filter.now.gyro_off += shift.after.gyro_off - shift.before.gyro_off;
    filter.now.accel_off += shift.after.accel_off - shift.before.accel_off;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::UNKNOWN;
    use crate::camera::Camera;
    use crate::geometry::{Dice, fit_points};
    use crate::sim::{Eye, Path, Scenery};
    use crate::place::Places;
    use crate::store;

    struct Walk {
        path: Path,
        scenery: Scenery,
        eye: Eye,
        readings: Readings,
    }

    impl Walk {
        fn new(seed: u64, still: f64, end: f64) -> Walk {
            let mut path = Path::new(seed, 1.4);
            path.still = still;
            let mut dice = Dice::new(seed + 1);
            let noise = Noise { gyro: 2.0e-4, accel: 2.0e-3, gyro_drift: 1.0e-5, accel_drift: 1.0e-4, sight: 0.0, ..Noise::default() };
            let readings = path.readings(0.0, end + 0.1, 200.0, Some((&noise, &mut dice)));
            Walk { path, scenery: Scenery::new(4), eye: Eye::small(), readings }
        }

        fn rig(&self) -> Rig {
            Rig { camera: self.eye.camera, mount: self.eye.mount, delay: 0.0, sweep: self.eye.sweep, gravity: 9.81, skew: 0.0 }
        }

        /// Goes from one moment to another, 20 images a second; between the two
        /// moments of `dark`, there is no light. Says what came out of each one,
        /// and where the phone was.
        fn go(&self, engine: &mut Engine, from: f64, to: f64, dark: (f64, f64)) -> Vec<(f64, Option<Outcome>, V3)> {
            let count = ((to - from) * 20.0).round() as usize;
            let mut readings = self.readings.iter().filter(|r| r.t >= nanos(from)).peekable();
            (0..count)
                .map(|i| {
                    let t = from + i as f64 / 20.0;
                    while let Some(r) = readings.next_if(|r| r.t <= nanos(t + 0.03)) {
                        engine.reading(*r);
                    }
                    let mut image = self.scenery.image(&self.path, &self.eye, t);
                    if t >= dark.0 && t < dark.1 {
                        image.data.fill(9);
                    }
                    (t, engine.image(nanos(t), Arc::new(Pyramid::new(image))), self.path.at(t).pose.at)
                })
                .collect()
        }
    }

    /// Those that say where the phone is, and where it is.
    fn known(seen: &[(f64, Option<Outcome>, V3)]) -> (Vec<V3>, Vec<V3>) {
        seen.iter().filter_map(|(_, o, at)| Some((o.filter(|o| o.stage == Stage::Moving)?.state.pose.at, *at))).unzip()
    }

    fn worst(from: &[V3], to: &[V3], fit: &(f64, Pose)) -> f64 {
        from.iter().zip(to).map(|(a, b)| (fit.1.out(&(a * fit.0)) - b).norm()).fold(0.0, f64::max)
    }

    /// The other camera that many phones have: it sees 104 degrees, and nobody says
    /// that its image is a little bent.
    #[test]
    fn a_wide_lens_is_learned_with_its_curve() {
        let mut walk = Walk::new(33, 1.2, 7.0);
        let [focal, center] = [[125.3, 125.2], [159.2, 122.0]];
        walk.eye.camera = Camera::plain(320, 240, focal, center, [-0.02, 0.0, 0.0, 0.0]);
        let said = Camera::plain(320, 240, focal.map(|f| f * 1.01), center, [0.0; 4]);
        let mut engine = Engine::new(Rig { camera: said, ..walk.rig() }, UNKNOWN, Noise::default());
        let seen = walk.go(&mut engine, 0.0, 7.0, (0.0, 0.0));
        let (from, to) = known(&seen);
        assert!(from.len() > 70, "{}", from.len());
        let fit = fit_points(&from, &to, true).unwrap();
        let edge = |camera: &Camera| camera.project(&V3::new(1.1, 0.0, 1.0)).unwrap().x;
        let (was, now) = [&said, &engine.view().rig.camera].map(|c| (edge(c) - edge(&walk.eye.camera)).abs()).into();
        println!("size {:.4}, off by {:.1} mm at most; at its edge by {was:.1} px, and then by {now:.1}", fit.0, worst(&from, &to, &fit) * 1000.0);
        assert!((fit.0 - 1.0).abs() < 0.03 && worst(&from, &to, &fit) < 0.025);
        assert!(was > 3.0 && now < 1.0);
    }

    #[test]
    fn a_room_is_learned_kept_and_used_another_day() {
        let first = Walk::new(31, 1.2, 9.0);
        let mut engine = Engine::new(first.rig(), UNKNOWN, Noise::default());
        let seen = first.go(&mut engine, 0.0, 9.0, (0.0, 0.0));
        let start = seen.iter().find(|s| s.1.is_some_and(|o| o.stage == Stage::Moving)).unwrap().0;
        assert!(start < 3.0, "{start}");
        let (from, to) = known(&seen);
        let fit = fit_points(&from, &to, true).unwrap();
        println!("from {start:.2} s, size {:.4}, off by {:.1} mm at most", fit.0, worst(&from, &to, &fit) * 1000.0);
        assert!((fit.0 - 1.0).abs() < 0.03 && worst(&from, &to, &fit) < 0.015);

        engine.finish(1);
        assert!(engine.finished() && engine.progress() == 1.0);
        engine.keep();
        let map = store::read(&engine.kept().unwrap()).unwrap();
        println!("{} points", map.points.len());

        // Another path in the same room, from the first image and without resting.
        // Everything is where it was: the same fit has to do.
        let second = Walk::new(32, 0.0, 9.0);
        // One image is enough to know where it is, even without knowing well which
        // way is down.
        let places = Places::of(&map);
        for (i, tilt) in [0.0, 0.05, 0.1, 0.15].into_iter().enumerate() {
            let far: Vec<f64> = (0..16)
                .map(|k| {
                    let t = 1.0 + (4 * k + i) as f64 / 8.0;
                    let pose = second.path.at(t).pose;
                    let real = V3::from(fit.1.inverse().out(&pose.at)) / fit.0;
                    let turn = exp(&(V3::new((k as f64).cos(), (k as f64).sin(), 0.0) * tilt)) * pose.turn;
                    let state = State { t: nanos(t), pose: Pose::new(turn, V3::zeros()), speed: V3::zeros(), gyro_off: V3::zeros(), accel_off: V3::zeros() };
                    let node = state.node(&second.readings.at(nanos(t)).unwrap(), Sweep::new(&second.readings, nanos(t), &V3::zeros()), 0.0, 0.0);
                    let image = Pyramid::new(second.scenery.image(&second.path, &second.eye, t));
                    places.find(&map.rig, &node, &image).map_or(9.0, |f| (f.pose.at - real).norm())
                })
                .collect();
            let near = far.iter().filter(|far| **far < 0.03).count();
            println!("leaning {:.0} degrees more: found {near} of 16 times", tilt.to_degrees());
            assert!(near >= if tilt < 0.12 { 15 } else { 12 }, "{far:.3?}");
        }
        let mut half = map.clone();
        let mut engine = Engine::known(map, Noise::default());
        engine.keep();
        assert!(engine.kept().is_none(), "nothing is new yet");
        let seen = second.go(&mut engine, 1.0, 9.0, (3.0, 6.2));
        let (from, to) = known(&seen);
        println!("{} images of {}, off by {:.1} mm at most", from.len(), seen.len(), worst(&from, &to, &fit) * 1000.0);
        let stage = |t: f64| seen.iter().find(|s| s.0 >= t).and_then(|s| s.1).map(|o| o.stage);
        assert_eq!(stage(1.5), Some(Stage::Moving));
        // In the dark the sensors do for a moment. Then it says that it does not
        // know, and with light it finds itself.
        assert_eq!(stage(3.3), Some(Stage::Moving));
        assert_eq!(stage(6.1), Some(Stage::Lost));
        let recovered = seen.iter().find(|s| s.0 >= 6.2 && s.1.is_some_and(|o| o.stage == Stage::Moving)).unwrap().0;
        println!("found again after {:.0} ms", (recovered - 6.2) * 1000.0);
        assert!(recovered <= 6.35, "recovered at {recovered:.2} s");
        assert_eq!(stage(8.9), Some(Stage::Moving));
        let lit: Vec<_> = seen.iter().filter(|s| s.0 < 3.3 || s.0 > 6.2).copied().collect();
        let (from, to) = known(&lit);
        assert!(worst(&from, &to, &fit) < 0.02, "{}", worst(&from, &to, &fit));

        // With half of the room never seen, it is learned as it is used, and it is
        // where it should be the next time.
        let whole = half.points.len();
        let middle = half.points.values().map(|p| p.at).sum::<V3>() / whole as f64;
        let away: Vec<_> = half.points.iter().filter(|(_, p)| p.at.x > middle.x).map(|(id, _)| *id).collect();
        away.into_iter().for_each(|id| half.forget_point(id));
        let few = half.points.len();
        let mut engine = Engine::known(half, Noise::default());
        second.go(&mut engine, 1.0, 6.0, (0.0, 0.0));
        engine.keep();
        let map = store::read(&engine.kept().unwrap()).unwrap();
        let third = Walk::new(33, 0.0, 4.0);
        let seen = third.go(&mut Engine::known(map.clone(), Noise::default()), 0.5, 4.0, (0.0, 0.0));
        let (from, to) = known(&seen);
        println!("{few} points of {whole}, {} after using it; {} images of {}, off by {:.1} mm at most", map.points.len(), from.len(), seen.len(), worst(&from, &to, &fit) * 1000.0);
        assert!(map.points.len() > few + 40 && from.len() * 10 > seen.len() * 9 && worst(&from, &to, &fit) < 0.01);
    }
}
