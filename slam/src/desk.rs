//! Where the map is worked on: in place, which always gives the same result, or
//! in a thread of its own, so that who follows the phone does not have to wait.

use crate::bundle::{Node, Prior};
use crate::geometry::{Pose, V3};
use crate::image::Pyramid;
use crate::map::{KeyId, NONE, PointId, Tally, View};
use crate::mapper::{Mapper, Shift};
use crate::motion::Step;
use crate::place::Places;
use crate::track::Frame;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// What is known of the movement of an image, apart from what the sensors say
/// between it and the one before.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    /// It is still.
    pub still: bool,
    /// The typical errors of its speed and of what each sensor adds.
    pub spread: [f64; 3],
}

#[allow(clippy::large_enum_variant)]
pub enum Job {
    /// The first image of a new map. `again` when it begins where the one before
    /// did, and leaning the same.
    Begin { frame: Frame, known: Known, again: bool },
    /// Another one. `chained` when `steps` goes from the last one to it.
    Key { frame: Frame, steps: Vec<Step>, chained: bool, known: Option<Known>, tallies: BTreeMap<PointId, Tally>, epoch: u32 },
    /// Where in the map an image was taken. How `node` leans has to be right.
    Find { node: Node, pyramid: Arc<Pyramid> },
    /// The map is as large as it has to be.
    Finish { rounds: usize },
    /// A copy of the map, to be kept, if there is something new in it.
    Keep,
}

/// What came out of it.
#[derive(Clone, Debug, Default)]
pub struct News {
    /// The times that the map moved until now.
    pub epoch: u32,
    pub shift: Option<Shift>,
    pub view: Option<Arc<View>>,
    /// Keys that were given and are in the map now.
    pub keys: usize,
    pub last: KeyId,
    /// The typical error of the size of everything, in parts of it.
    pub doubt: f64,
    pub finished: bool,
    /// The answer to a search.
    pub found: Option<Option<Pose>>,
    /// The map as bytes.
    pub kept: Option<Vec<u8>>,
}

/// Who works on the map.
pub struct Back {
    pub mapper: Mapper,
    /// Made when they are needed.
    places: Option<Places>,
    epoch: u32,
    /// The last times that the map moved, for the images that were taken before.
    shifts: VecDeque<(u32, Shift)>,
    /// Thousandths of the last long job that are done.
    progress: Arc<AtomicU32>,
    /// The last key of the map that was kept.
    kept: Option<KeyId>,
}

impl Back {
    pub fn new(mapper: Mapper) -> Back {
        let kept = mapper.finished.then_some(mapper.last);
        Back { mapper, places: None, epoch: 0, shifts: VecDeque::new(), progress: Arc::default(), kept }
    }

    fn news(&self) -> News {
        News { epoch: self.epoch, last: self.mapper.last, doubt: self.mapper.doubt, finished: self.mapper.finished, ..News::default() }
    }

    /// Notes that the map moved.
    fn moved(&mut self, shift: Shift) -> News {
        self.epoch += 1;
        self.shifts.push_back((self.epoch, shift));
        if self.shifts.len() > 64 {
            self.shifts.pop_front();
        }
        self.places = None;
        News { shift: Some(shift), view: Some(Arc::new(self.mapper.map.view())), ..self.news() }
    }

    pub fn work(&mut self, job: Job) -> News {
        let prior = |node: &Node, known: Known| Prior { node: 0, speed: if known.still { V3::zeros() } else { node.speed }, gyro_off: node.gyro_off, accel_off: node.accel_off, spread: known.spread };
        match job {
            Job::Begin { frame, known, again } => {
                let m = &self.mapper;
                let restless = if again { m.restless_from(&frame.node.pose.at) } else { Vec::new() };
                self.mapper = Mapper::new(m.map.rig, m.guess, m.spread, m.noise);
                self.mapper.restless = restless;
                self.mapper.begin(&frame, prior(&frame.node, known));
                self.places = None;
                self.kept = None;
                self.epoch += 1;
                self.shifts.clear();
                News { view: Some(Arc::new(self.mapper.map.view())), keys: 1, ..self.news() }
            }
            Job::Key { mut frame, steps, chained, known, tallies, epoch } => {
                // The map moved after the image was looked at.
                for (_, shift) in self.shifts.iter().filter(|s| s.0 > epoch) {
                    frame.node = shift.apply(&frame.node);
                }
                if !chained {
                    self.mapper.last = NONE;
                }
                let shift = self.mapper.add(&frame, steps, known.map(|k| prior(&frame.node, k)), tallies, epoch == self.epoch);
                News { keys: 1, ..self.moved(shift) }
            }
            Job::Find { mut node, pyramid } => {
                node.pose.at = V3::zeros();
                let map = &self.mapper.map;
                let places = self.places.get_or_insert_with(|| Places::of(map));
                let found = places.find(&map.rig, &node, &pyramid).map(|f| f.pose);
                News { found: Some(found), ..self.news() }
            }
            Job::Finish { rounds } => {
                self.progress.store(0, Ordering::Relaxed);
                let last = |m: &Mapper| m.map.keys.values().next_back().map(|k| k.node);
                let before = last(&self.mapper);
                let progress = self.progress.clone();
                self.mapper.finish(rounds, |part| progress.store((part * 999.0) as u32, Ordering::Relaxed));
                let after = last(&self.mapper);
                self.mapper.close();
                self.kept = None;
                self.progress.store(1000, Ordering::Relaxed);
                match (before, after) {
                    (Some(before), Some(after)) => self.moved(Shift { before, after }),
                    _ => self.news(),
                }
            }
            Job::Keep => {
                if self.kept.replace(self.mapper.last) == Some(self.mapper.last) {
                    return self.news();
                }
                // Only what is well known goes with it.
                let mut mapper = self.mapper.clone();
                mapper.close();
                News { kept: Some(crate::store::write(&mapper.map)), ..self.news() }
            }
        }
    }

    /// What can be done meanwhile nothing is asked.
    pub fn refine(&mut self, rounds: usize, go: impl FnMut() -> bool) -> Option<News> {
        let shift = self.mapper.refine(rounds, go)?;
        Some(self.moved(shift))
    }
}

/// Who receives the jobs.
#[allow(clippy::large_enum_variant)]
pub enum Desk {
    Here { back: Back, news: VecDeque<News>, keys: usize },
    Away { jobs: Sender<Job>, news: Receiver<News>, waiting: Arc<AtomicUsize>, progress: Arc<AtomicU32> },
}

impl Desk {
    pub fn here(mapper: Mapper) -> Desk {
        Desk::Here { back: Back::new(mapper), news: VecDeque::new(), keys: 0 }
    }

    /// With a thread that goes on until this is let go.
    pub fn away(mapper: Mapper) -> std::io::Result<Desk> {
        let (jobs, inbox) = channel();
        let (outbox, news) = channel();
        let (waiting, back) = (Arc::new(AtomicUsize::new(0)), Back::new(mapper));
        let (left, progress) = (waiting.clone(), back.progress.clone());
        std::thread::Builder::new().name("slam-map".into()).stack_size(8 << 20).spawn(move || run(back, &inbox, &outbox, &left))?;
        Ok(Desk::Away { jobs, news, waiting, progress })
    }

    /// The map itself, if it is worked on here.
    pub fn mapper(&self) -> Option<&Mapper> {
        match self {
            Desk::Here { back, .. } => Some(&back.mapper),
            Desk::Away { .. } => None,
        }
    }

    pub fn mapper_mut(&mut self) -> Option<&mut Mapper> {
        match self {
            Desk::Here { back, .. } => Some(&mut back.mapper),
            Desk::Away { .. } => None,
        }
    }

    pub fn give(&mut self, job: Job) {
        match self {
            Desk::Here { back, news, keys } => {
                let key = matches!(job, Job::Key { .. });
                let loops = back.mapper.loops;
                news.push_back(back.work(job));
                if key {
                    // About what a phone has time for.
                    *keys += 1;
                    if back.mapper.loops > loops {
                        news.extend(back.refine(8, || true));
                    } else if keys.is_multiple_of(4) {
                        news.extend(back.refine(3, || true));
                    }
                }
            }
            Desk::Away { jobs, waiting, .. } => {
                waiting.fetch_add(1, Ordering::AcqRel);
                // If nobody listens any more there is nothing to do about it here:
                // `news` will say so.
                let _ = jobs.send(job);
            }
        }
    }

    /// The next news, if there are some. `Err` when nobody works any more.
    pub fn news(&mut self) -> Result<Option<News>, Broken> {
        match self {
            Desk::Here { news, .. } => Ok(news.pop_front()),
            Desk::Away { news, .. } => match news.try_recv() {
                Ok(news) => Ok(Some(news)),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(Broken),
            },
        }
    }

    /// The next news, waiting for them.
    pub fn wait(&mut self) -> Result<News, Broken> {
        match self {
            Desk::Here { news, .. } => news.pop_front().ok_or(Broken),
            Desk::Away { news, .. } => news.recv().map_err(|_| Broken),
        }
    }

    /// How much of the last long job is done, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let progress = match self {
            Desk::Here { back, .. } => &back.progress,
            Desk::Away { progress, .. } => progress,
        };
        progress.load(Ordering::Relaxed) as f32 / 1000.0
    }
}

/// The thread of the map ended when it should not.
#[derive(Clone, Copy, Debug)]
pub struct Broken;

fn run(mut back: Back, jobs: &Receiver<Job>, news: &Sender<News>, waiting: &AtomicUsize) {
    let mut idle = true;
    loop {
        // Meanwhile nothing else is asked, there may be something to improve.
        let job = if idle {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        } else {
            match jobs.try_recv() {
                Ok(job) => Some(job),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        let said = match job {
            Some(job) => {
                waiting.fetch_sub(1, Ordering::AcqRel);
                idle = false;
                Some(back.work(job))
            }
            None => {
                let said = back.refine(2, || waiting.load(Ordering::Acquire) == 0);
                idle = said.is_none();
                said
            }
        };
        if let Some(said) = said
            && news.send(said).is_err()
        {
            return;
        }
    }
}
