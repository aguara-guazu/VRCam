//! Runs the engine over recordings with a known path, and says how far from it
//! it ends up.
//!
//! `slam-bench FOLDER [NAME…] [--out FOLDER] [--sweep SECONDS] [--until SECONDS]
//! [--noise GYRO,ACCEL,GYRO_DRIFT,ACCEL_DRIFT,SIGHT] [--finish ROUNDS]
//! [--save-rigs FILE] [--rigs FILE] [--again] [--maps DIR] [--with NAME] [--alone N] [--split PART] [--live SPEED] [--wrong SEED] [--thin N] [--focal TIMES] [--from S] [--light MS]
//! [--dice SEED] [--every N] [--jobs N] [--csv FILE]`
//!
//! What comes out of one pass says little by itself: a hair of difference in one
//! reading changes which images become keys, and with it all that follows. `--dice 3`
//! adds to the readings a noise much smaller than what they have, another with each
//! number: two versions are compared with several of them, never with one.
//! `--csv FILE` adds there a line for each recording, to put them together.
//! `--every 2` uses one of each two images. `--jobs 4` goes through that many
//! recordings at a time: 1 for the times to mean something.
//!
//! `--maps DIR` keeps there the maps that `--again` finished. With `--with NAME`,
//! the recordings only go through the map of that one, kept before (`--with own`:
//! each one through its own). Then `--out` also gets where the phone and its
//! camera were in that map (`NAME-path.csv`), and the map as it is after that
//! (`NAME-after.map`): what the app has the next day.
//!
//! And with `--alone 20` it only tells in how many images, of one in twenty and
//! each one without the others, it knows where in that map the phone is.
//!
//! With `--split 0.5`, the maps are made only with the first half of each
//! recording, and with `--with own` it is told apart how far off the second half
//! is, placed as the first one says: as somebody does who scans the room, says
//! where the headset is, and then plays.
//!
//! `--again` goes through each recording a second time with the map that the
//! first one left, as somebody does who already scanned the room.
//!
//! `--live 2` does it as a phone, with a thread for each thing and images that
//! are left out when there is no time for them, but twice as fast as it was
//! recorded: about what a phone half as quick as this computer would do.
//!
//! `--wrong 1` begins with the camera as badly known as that of any phone may
//! be: another number, other errors.
//!
//! `--thin 2` uses one of each two readings of the sensors, of the 400 a second
//! that there are.
//!
//! `--light 10` says that the light of each image came in for ten milliseconds.
//! `--from 10` leaves out the first ten seconds, so that it begins with the phone
//! already moving. `--focal 1.1` begins believing that the focal length is a tenth longer than what
//! the phone says.
//!
//! With `--rigs`, each recording starts with the camera as the others found it
//! (never with what itself did): as a phone that was used before.
//!
//! Each recording is a folder like those of the benchmark of ZJU and SenseTime
//! (http://www.zjucvg.net/eval-vislam/): `camera`, `imu` and `groundtruth`. The
//! errors are measured in two ways. `APE` and the next ones, as its tool does.
//! `own`, after finding out how the clock and the body of the known path are set
//! against those of the phone: in those recordings the first one is off by up to
//! 0.12 s, always the same in each, and the second one by half a degree.
//!
//! Or it is a tape that a phone recorded, `NAME.tape`. If its path is known, it is
//! in `NAME.csv`, as those of the benchmark; if not, what the phone said is taken
//! for it: that tells whether this computer and the phone say the same.

use nalgebra::{Quaternion, UnitQuaternion};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vrcam_slam::bundle::{KNOWN, RIG, Rig, UNKNOWN};
use vrcam_slam::camera::Camera;
use vrcam_slam::engine::{Engine, Stage};
use vrcam_slam::filter::State;
use vrcam_slam::geometry::{Dice, M3, Pose, V3, exp, fit_points, log, nanos, yaw};
use vrcam_slam::image::{Image, Pyramid};
use vrcam_slam::live::{Live, paired};
use vrcam_slam::motion::{Noise, Reading, Readings, Sweep};
use vrcam_slam::place::Places;
use vrcam_slam::store;
use vrcam_slam::tape::{self, Item};

/// Seconds the light came in for, when somebody says so.
static LIGHT: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
/// The noise that is added, and one of how many images is used.
static DICE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
static EVERY: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

struct Recording {
    images: Vec<f64>,
    /// Seconds that the light of each one came in for, or 0.
    light: Vec<f64>,
    pixels: Vec<u8>,
    size: (usize, usize),
    readings: Vec<Reading>,
    truth: Vec<(f64, Pose)>,
    rig: Rig,
    /// The times count from here.
    start: f64,
}

fn table(path: &Path) -> Vec<Vec<f64>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(',').filter_map(|x| x.trim().parse().ok()).collect()).collect()
}

/// The numbers of a line of a yaml file: `name: [1, 2, 3]`.
fn numbers(text: &str, name: &str) -> Vec<f64> {
    let line = text.lines().find(|l| l.trim_start().starts_with(name)).unwrap_or_else(|| panic!("no {name}"));
    let inside = line.split('[').nth(1).and_then(|l| l.split(']').next()).unwrap_or_else(|| panic!("{line}"));
    inside.split(',').map(|x| x.trim().parse().unwrap()).collect()
}

fn turn(x: f64, y: f64, z: f64, w: f64) -> M3 {
    UnitQuaternion::from_quaternion(Quaternion::new(w, x, y, z)).to_rotation_matrix().into_inner()
}

fn decode(path: &Path) -> (usize, usize, Vec<u8>) {
    let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Grayscale, png::BitDepth::Eight), "{}", path.display());
    data.truncate(info.buffer_size());
    (info.width as usize, info.height as usize, data)
}

impl Recording {
    fn open(folder: &Path, sweep: f64) -> Recording {
        let mut r = Recording::whole(folder, sweep);
        if let Some(seed) = DICE.get() {
            let mut dice = Dice::new(seed * 7919 + 13);
            for reading in &mut r.readings {
                reading.gyro += dice.vector() * 2.0e-4;
                reading.accel += dice.vector() * 2.0e-3;
            }
        }
        r
    }

    /// The images are kept decoded in one file next to the folder, because
    /// decoding them takes longer than everything else.
    fn whole(folder: &Path, sweep: f64) -> Recording {
        if folder.extension().is_some_and(|e| e == "tape") {
            return Recording::tape(folder);
        }
        let names: Vec<(f64, String)> = std::fs::read_to_string(folder.join("camera/data.csv"))
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(',').map(|(t, n)| (t.parse().unwrap(), n.trim().to_string())))
            .collect();
        let path = |i: usize| folder.join("camera/images").join(&names[i].1);
        let (w, h, _) = decode(&path(0));
        let cache = folder.with_extension("raw");
        let pixels = match std::fs::read(&cache) {
            Ok(data) if data.len() == w * h * names.len() => data,
            _ => {
                let mut data = vec![0; w * h * names.len()];
                let threads = 4;
                let each = names.len().div_ceil(threads);
                std::thread::scope(|s| {
                    for (k, part) in data.chunks_mut(w * h * each).enumerate() {
                        s.spawn(move || {
                            for (i, out) in part.chunks_mut(w * h).enumerate() {
                                out.copy_from_slice(&decode(&path(k * each + i)).2);
                            }
                        });
                    }
                });
                std::fs::write(&cache, &data).unwrap();
                data
            }
        };
        let camera = std::fs::read_to_string(folder.join("camera/sensor.yaml")).unwrap();
        let (c, d) = (numbers(&camera, "camera:"), numbers(&camera, "distortion:"));
        let (q, p) = (numbers(&camera, "q:"), numbers(&camera, "p:"));
        let start = names[0].0;
        Recording {
            images: names.iter().map(|n| n.0).collect(),
            light: vec![LIGHT.get().copied().unwrap_or(0.0); names.len()],
            pixels,
            size: (w, h),
            readings: table(&folder.join("imu/data.csv"))
                .iter()
                .filter(|r| r.len() == 7)
                .map(|r| Reading { t: nanos(r[0] - start), gyro: V3::new(r[1], r[2], r[3]), accel: V3::new(r[4], r[5], r[6]) })
                .collect(),
            truth: table(&folder.join("groundtruth/data.csv"))
                .iter()
                .filter(|r| r.len() == 8)
                .map(|r| (r[0] - start, Pose::new(turn(r[1], r[2], r[3], r[4]), V3::new(r[5], r[6], r[7]))))
                .collect(),
            rig: Rig {
                camera: Camera::plain(w as u32, h as u32, [c[0], c[1]], [c[2], c[3]], [d[0], d[1], d[2], d[3]]),
                mount: Pose::new(turn(q[0], q[1], q[2], q[3]), V3::new(p[0], p[1], p[2])),
                delay: 0.0,
                sweep,
                gravity: 9.81,
                skew: 0.0,
            },
            start,
        }
    }

    fn tape(path: &Path) -> Recording {
        let items = tape::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut rig = None;
        let (mut gyros, mut accels, mut images, mut pixels, mut said) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut size = (0, 0);
        let (mut open, mut light) = (0.0, Vec::new());
        let start = items.iter().find_map(|i| if let Item::Image(t, _) = i { Some(*t) } else { None }).expect("images");
        for item in items {
            match item {
                // The first one: the others are of what the phone learned since.
                Item::Rig(r) => rig = rig.or(Some(r)),
                Item::Gyro(t, v) => gyros.push((t - start, v)),
                Item::Accel(t, v) => accels.push((t - start, v)),
                Item::Light(t) => open = t,
                Item::Image(t, image) => {
                    size = (image.width, image.height);
                    light.push(LIGHT.get().copied().unwrap_or(open));
                    images.push((t - start) as f64 * 1.0e-9);
                    pixels.extend(image.data);
                }
                Item::Place(t, pose) => said.push(((t - start) as f64 * 1.0e-9, pose)),
                Item::Note(_) => {}
            }
        }
        let known = path.with_extension("csv");
        let truth = if known.exists() {
            let rows = table(&known);
            rows.iter().filter(|r| r.len() == 8).map(|r| (r[0] - start as f64 * 1.0e-9, Pose::new(turn(r[1], r[2], r[3], r[4]), V3::new(r[5], r[6], r[7])))).collect()
        } else {
            said
        };
        Recording { images, light, pixels, size, readings: paired(gyros, accels), truth, rig: rig.expect("a rig"), start: 0.0 }
    }

    fn image(&self, i: usize) -> Arc<Pyramid> {
        let (width, height) = self.size;
        let data = self.pixels[i * width * height..(i + 1) * width * height].to_vec();
        Arc::new(Pyramid::new(Image { width, height, data }).lit(self.light[i]))
    }

    /// Those that are used, and when each was taken.
    fn times(&self) -> impl Iterator<Item = (usize, f64)> {
        self.images.iter().map(|t| t - self.start).enumerate().step_by(EVERY.get().copied().unwrap_or(1))
    }

    /// Seconds from the first image to the last one.
    fn length(&self) -> f64 {
        self.images.last().map_or(0.0, |t| t - self.start)
    }

    fn truth_at(&self, t: f64) -> Option<Pose> {
        let i = self.truth.partition_point(|p| p.0 < t);
        let (next, last) = (self.truth.get(i)?, self.truth.get(i.checked_sub(1)?)?);
        (next.0 - last.0 < 0.05).then(|| last.1.towards(&next.1, (t - last.0) / (next.0 - last.0)))
    }
}

/// The errors of a path: millimeters and degrees.
#[derive(Clone, Copy, Debug, Default)]
struct Errors {
    ape: f64,
    rpe: f64,
    are: f64,
    rre: f64,
    whole: f64,
    size: f64,
    /// The same with the clock and the body set right.
    own: f64,
    own_turn: f64,
    own_median: f64,
    own_worst: f64,
    own_most: f64,
    /// Of all the images since the first one it was known in, in how many it is not
    /// known, and in how many it is and by less than one and two and a half
    /// centimeters: the errors alone are better the more hard images are given up.
    lost: f64,
    near: [f64; 2],
    /// And with the size as well.
    own_sized: f64,
    lag: f64,
    grip: (f64, f64),
}

fn rms(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut count) = (0.0, 0.0);
    values.for_each(|v| {
        sum += v * v;
        count += 1.0;
    });
    (sum / f64::max(count, 1.0)).sqrt()
}

/// How a path is set against the known one: around, on the side of the phone, in
/// time and in size.
#[derive(Clone, Copy)]
struct Setting {
    around: Pose,
    grip: Pose,
    lag: f64,
    size: f64,
}

impl Setting {
    fn place(&self, p: &Pose) -> Pose {
        self.around * Pose::new(p.turn, p.at * self.size) * self.grip
    }

    fn moved(&self, d: &[f64]) -> Setting {
        let v = |i: usize| V3::new(d[i], d[i + 1], d[i + 2]);
        Setting {
            around: Pose::new(exp(&v(0)) * self.around.turn, self.around.at + v(3)),
            grip: Pose::new(self.grip.turn * exp(&v(6)), self.grip.at + v(9)),
            lag: self.lag + d[12],
            size: self.size + d.get(13).unwrap_or(&0.0),
        }
    }

    /// The best one for some poses.
    fn find(poses: &[(f64, Pose)], truth: &impl Fn(f64) -> Option<Pose>, start: Setting, sized: bool) -> Setting {
        let count = if sized { 14 } else { 13 };
        // A radian counts as much as a meter, and what is far off, little.
        let misses = |s: &Setting| -> Vec<Option<[f64; 6]>> {
            poses
                .iter()
                .map(|(t, p)| {
                    let (p, q) = (s.place(p), truth(t - s.lag)?);
                    let (a, b) = (q.at - p.at, log(&p.turn.tr_mul(&q.turn)) * 0.3);
                    Some([a.x, a.y, a.z, b.x, b.y, b.z])
                })
                .collect()
        };
        let mut s = start;
        for _ in 0..12 {
            let base = misses(&s);
            let sides: Vec<Vec<Option<[f64; 6]>>> = (0..count)
                .map(|i| {
                    let mut d = vec![0.0; count];
                    d[i] = 1.0e-5;
                    misses(&s.moved(&d))
                })
                .collect();
            let mut h = nalgebra::DMatrix::<f64>::identity(count, count) * 1.0e-9;
            let mut g = nalgebra::DVector::<f64>::zeros(count);
            // Whoever measured the path did it with some care: a grip of more
            // than a degree or a centimeter has to be very clear.
            let off = [log(&s.grip.turn) * 0.6, s.grip.at];
            for k in 0..6 {
                let weight = poses.len() as f64 * 0.02;
                let part = if k < 3 { 0.36 } else { 1.0 };
                h[(6 + k, 6 + k)] += weight * part;
                g[6 + k] -= weight * off[k / 3][k % 3] * if k < 3 { 0.6 } else { 1.0 };
            }
            for (n, miss) in base.iter().enumerate() {
                let Some(miss) = miss else { continue };
                let far = miss.iter().map(|m| m * m).sum::<f64>();
                let w = 1.0 / (1.0 + far / 0.03f64.powi(2));
                for k in 0..6 {
                    let j: Option<Vec<f64>> = sides.iter().map(|side| Some((side[n]?[k] - miss[k]) / 1.0e-5)).collect();
                    let Some(j) = j else { continue };
                    for a in 0..count {
                        g[a] -= w * j[a] * miss[k];
                        for b in 0..count {
                            h[(a, b)] += w * j[a] * j[b];
                        }
                    }
                }
            }
            let Some(step) = h.cholesky().map(|c| c.solve(&g)) else { break };
            s = s.moved(step.as_slice());
            if step.norm() < 1.0e-7 {
                break;
            }
        }
        s
    }
}

/// `found` has one entry per image since the first one with a pose.
/// Also how the path has to be placed to be on the known one: without changing
/// its size, and changing it.
fn measure(found: &[(f64, Option<Pose>)], truth: impl Fn(f64) -> Option<Pose>) -> (Errors, [Setting; 2]) {
    let pairs: Vec<Option<(Pose, Pose)>> = found.iter().map(|(t, p)| Some(((*p)?, truth(*t)?))).collect();
    let (from, to): (Vec<V3>, Vec<V3>) = pairs.iter().flatten().map(|(p, q)| (p.at, q.at)).unzip();
    let none = Setting { around: Pose::default(), grip: Pose::default(), lag: 0.0, size: 1.0 };
    let Some((_, fit)) = fit_points(&from, &to, false) else { return (Errors::default(), [none; 2]) };
    let placed: Vec<Option<(Pose, Pose)>> = pairs.iter().map(|p| p.map(|(p, q)| (fit * p, q))).collect();
    let miss: Vec<f64> = placed.iter().flatten().map(|(p, q)| (p.at - q.at).norm() * 1000.0).collect();
    let steps = || placed.windows(2).filter_map(|w| Some((w[0]?, w[1]?)));
    let mut e = Errors {
        ape: rms(miss.iter().copied()),
        are: rms(placed.iter().flatten().map(|(p, q)| log(&p.turn.tr_mul(&q.turn)).norm().to_degrees())),
        rpe: rms(steps().map(|(a, b)| ((b.0.at - a.0.at) - (b.1.at - a.1.at)).norm() * 1000.0)),
        rre: rms(steps().map(|(a, b)| (log(&a.0.turn.tr_mul(&b.0.turn)) - log(&a.1.turn.tr_mul(&b.1.turn))).norm().to_degrees())),
        whole: miss.iter().filter(|m| **m <= 100.0).count() as f64 / found.len() as f64 * 100.0,
        ..Errors::default()
    };
    // From several lags, because the search only sees what is near.
    let poses: Vec<(f64, Pose)> = found.iter().filter_map(|(t, p)| Some((*t, (*p)?))).collect();
    let some: Vec<(f64, Pose)> = poses.iter().step_by((poses.len() / 400).max(1)).copied().collect();
    let best = (-3..=3)
        .map(|k| Setting::find(&some, &truth, Setting { around: fit, lag: k as f64 * 0.04, ..none }, false))
        .min_by(|a, b| score(&some, &truth, a).total_cmp(&score(&some, &truth, b)))
        .unwrap();
    let own = Setting::find(&poses, &truth, best, false);
    let sized = Setting::find(&poses, &truth, own, true);
    let far = |s: &Setting| -> Vec<(f64, f64)> { poses.iter().filter_map(|(t, p)| Some(s.place(p).apart(&truth(t - s.lag)?))).collect() };
    let misses = far(&own);
    e.own = rms(misses.iter().map(|m| m.1 * 1000.0));
    e.own_turn = rms(misses.iter().map(|m| m.0.to_degrees()));
    let mut places: Vec<f64> = misses.iter().map(|m| m.1 * 1000.0).collect();
    places.sort_by(f64::total_cmp);
    e.own_median = places.get(places.len() / 2).copied().unwrap_or(0.0);
    e.own_worst = places.last().copied().unwrap_or(0.0);
    e.own_most = places.get(places.len() * 95 / 100).copied().unwrap_or(0.0);
    let part = |count: usize| count as f64 / found.len().max(1) as f64 * 100.0;
    e.lost = part(found.iter().filter(|f| f.1.is_none()).count());
    e.near = [10.0, 25.0].map(|most| part(places.iter().filter(|p| **p < most).count()));
    e.own_sized = rms(far(&sized).iter().map(|m| m.1 * 1000.0));
    e.size = sized.size;
    e.lag = own.lag * 1000.0;
    e.grip = own.grip.apart(&Pose::default());
    (e, [own, sized])
}

/// The median distance to the known path.
fn score(poses: &[(f64, Pose)], truth: &impl Fn(f64) -> Option<Pose>, s: &Setting) -> f64 {
    let mut far: Vec<f64> = poses.iter().filter_map(|(t, p)| Some((s.place(p).at - truth(t - s.lag)?.at).norm())).collect();
    far.sort_by(f64::total_cmp);
    far.get(far.len() / 2).copied().unwrap_or(f64::INFINITY)
}

struct Result {
    name: String,
    errors: Errors,
    /// Of going through it again with the map finished.
    again: Option<Errors>,
    log: String,
    /// How far the rig ended up from the one of the recording.
    rig: [f64; RIG],
}

/// How far what a phone says of its camera can be from the truth.
fn wrong(seed: u64, name: &str) -> [f64; RIG] {
    let mut dice = Dice::new(seed * 1000 + name.bytes().map(u64::from).sum::<u64>());
    let mut off = [0.0; RIG];
    let sizes = [0.015, 0.015, 0.015, 0.03, 0.03, 0.005, 0.005, 0.005, 15.0, 0.0, 8.0, 8.0];
    off.iter_mut().zip(sizes).for_each(|(o, size)| *o = dice.normal().clamp(-2.0, 2.0) * size);
    // The two sides of a pixel are alike.
    off[9] = off[8];
    off
}

/// What the other recordings found.
fn others(file: &Path, name: &str) -> [f64; RIG] {
    let text = std::fs::read_to_string(file).unwrap();
    let rows: Vec<Vec<f64>> = text.lines().filter(|l| l.split(',').next() != Some(name)).map(|l| l.split(',').skip(1).map(|x| x.parse().unwrap()).collect()).collect();
    std::array::from_fn(|i| {
        let mut all: Vec<f64> = rows.iter().map(|r| r[i]).collect();
        all.sort_by(f64::total_cmp);
        // The middle ones: a short recording may have learned little.
        let part = &all[all.len() / 4..all.len() - all.len() / 4];
        part.iter().sum::<f64>() / part.len() as f64
    })
}

/// Goes through a recording with a map that is finished.
fn follow(engine: &mut Engine, r: &Recording, until: f64) -> (Vec<(f64, Option<Pose>)>, Vec<(f64, Pose, Pose)>, String) {
    let mut next = 0;
    let mut found: Vec<(f64, Option<Pose>)> = Vec::new();
    // The camera too: where it is in the phone is learned meanwhile.
    let mut path = Vec::new();
    let (mut keys, mut lost, mut first, mut took, mut slowest) = (0, 0, None, 0.0, 0.0f64);
    let (mut good, mut followed) = (Vec::new(), Vec::new());
    for (i, t) in r.times() {
        if t > until {
            break;
        }
        while next < r.readings.len() && r.readings[next].t <= nanos(t + 0.03) {
            engine.reading(r.readings[next]);
            next += 1;
        }
        let moving = engine.stage() == Stage::Moving;
        let begin = std::time::Instant::now();
        let outcome = engine.image(nanos(t), r.image(i));
        let time = begin.elapsed().as_secs_f64() * 1000.0;
        took += time;
        slowest = slowest.max(time);
        // A phone looks for the place in another thread.
        if moving {
            followed.push(time);
        }
        let Some(o) = outcome else { continue };
        keys += o.new_key as usize;
        if o.stage == Stage::Moving {
            first = first.or(Some(t));
            good.push(o.good);
            found.push((t, Some(o.state.pose)));
            path.push((t, o.state.pose, o.state.pose * engine.rig().mount));
        } else if first.is_some() {
            lost += 1;
            found.push((t, None));
        }
    }
    good.sort();
    followed.sort_by(f64::total_cmp);
    let of = |part: f64| followed.get((followed.len() as f64 * part) as usize).copied().unwrap_or(f64::NAN);
    let text = format!(
        "from {:.2} s, {lost} images lost, {keys} new keys, {} points seen; image {:.1} ms, the slowest {:.0} ms; to follow it {:.1} ms, 95 % under {:.1}",
        first.unwrap_or(f64::NAN), good.get(good.len() / 2).unwrap_or(&0), took / r.images.len() as f64, slowest, of(0.5), of(0.95)
    );
    // The app says where the camera is, and not the sensors: how far one is from
    // the other gets better known meanwhile.
    let eyes: Vec<(f64, Option<Pose>)> = path.iter().map(|(t, body, eye)| (*t, Some(Pose::new(body.turn, eye.at)))).collect();
    let (e, _) = measure(&eyes, |t| r.truth_at(t));
    let text = format!("{text}; its camera {:.2} mm, median {:.2}, worst {:.1}", e.own, e.own_median, e.own_worst);
    (found, path, text)
}

fn write_errors(path: &Path, found: &[(f64, Option<Pose>)], set: &Setting, r: &Recording) {
    let mut text = String::from("t,x,y,z,tx,ty,tz,error_mm,error_deg\n");
    for (t, p) in found {
        let (Some(p), Some(q)) = (p, r.truth_at(*t - set.lag)) else { continue };
        let p = set.place(p);
        let (turn, place) = p.apart(&q);
        let _ = writeln!(text, "{t:.4},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{:.3},{:.4}", p.at.x, p.at.y, p.at.z, q.at.x, q.at.y, q.at.z, place * 1000.0, turn.to_degrees());
    }
    std::fs::write(path, text).unwrap();
}

/// Goes through a recording as a phone would, `speed` times faster.
fn live(folder: &Path, until: f64, speed: f64, rigs: Option<&Path>) -> (String, Errors, String) {
    let r = Recording::open(folder, 0.0315);
    let name = folder.file_name().unwrap().to_string_lossy().to_string();
    let live = match rigs {
        Some(file) => Live::new(r.rig.moved(&others(file, &name)), KNOWN),
        None => Live::new(r.rig, UNKNOWN),
    }
    .unwrap();
    let start = std::time::Instant::now();
    let now = || start.elapsed().as_secs_f64() * speed;
    let wait = |t: f64| std::thread::sleep(std::time::Duration::from_secs_f64(((t - now()) / speed).max(0.0)));
    let end = until.min(r.length());
    let (mut found, mut ahead): (Vec<(f64, Option<Pose>)>, Vec<(f64, Option<Pose>)>) = Default::default();
    let (mut skipped, mut took, mut slowest, mut lost, mut keys) = (0, 0.0, 0.0f64, 0, 0);
    let (mut sure, mut surest) = (f64::NAN, f64::INFINITY);
    std::thread::scope(|s| {
        s.spawn(|| {
            for reading in r.readings.iter().take_while(|r| r.t <= nanos(end + 0.1)) {
                wait(reading.t as f64 * 1.0e-9);
                live.accel(reading.t, reading.accel);
                live.gyro(reading.t, reading.gyro);
            }
        });
        // Where it is, asked a hundred times a second.
        s.spawn(|| {
            for i in 0..(end * 100.0) as usize {
                let t = i as f64 / 100.0;
                wait(t);
                if let Some(motion) = live.at(nanos(t)) {
                    ahead.push((t, Some(motion.pose)));
                }
            }
        });
        for (i, t) in r.times().take_while(|(_, t)| *t <= end) {
            // What the camera takes to give it.
            wait(t + 0.03);
            if now() > t + 0.03 + 0.05 {
                skipped += 1;
                continue;
            }
            let begin = std::time::Instant::now();
            let outcome = live.image(nanos(t), r.image(i));
            let time = begin.elapsed().as_secs_f64() * 1000.0;
            took += time;
            slowest = slowest.max(time);
            let Some(o) = outcome else { continue };
            keys += o.new_key as usize;
            surest = surest.min(o.doubt);
            if o.doubt < 0.0045 {
                sure = sure.min(t);
            }
            if o.stage == Stage::Moving {
                found.push((t, Some(o.state.pose)));
            } else if !found.is_empty() {
                lost += 1;
                found.push((t, None));
            }
        }
    });
    let (errors, _) = measure(&found, |t| r.truth_at(t));
    let (other, _) = measure(&ahead, |t| r.truth_at(t));
    let begin = std::time::Instant::now();
    live.engine(|e| e.finish(1));
    while live.engine(|e| {
        e.keep();
        e.kept().is_none() || !e.finished()
    }) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let text = format!(
        "from {:.1} s, {} images, {skipped} left out, {lost} lost, {keys} keys, {:.1} ms each, the slowest {slowest:.0} ms; sure of the size at {sure:.1} s, doubt {surest:.4}; asked at any moment {:.2} mm, median {:.2}, worst {:.1}, {:.3}°; finished in {:.1} s{}",
        found.first().map_or(f64::NAN, |f| f.0), found.len(), took / (r.images.len() as f64), other.own, other.own_median, other.own_worst, other.own_turn, begin.elapsed().as_secs_f64(), if live.engine(|e| e.broken) { ", BROKEN" } else { "" }
    );
    (name, errors, text)
}

/// In how many images, one of each `step` and each one alone, it is known where the
/// phone is: how quickly an app knows a room when it begins. What is right is
/// what following it says.
fn alone(folder: &Path, map: &Path, noise: Noise, step: usize) -> String {
    let r = Recording::open(folder, 0.0315);
    let map = store::read(&std::fs::read(map).unwrap()).unwrap();
    let (_, path, _) = follow(&mut Engine::known(map.clone(), noise), &r, f64::INFINITY);
    let places = Places::of(&map);
    let mut readings = Readings::new(map.rig.skew);
    let mut coming = r.readings.iter().peekable();
    let mut dice = Dice::new(5);
    let (mut right, mut wrong, mut took, mut good) = (0, 0, 0.0, Vec::new());
    for (t, body, _) in path.iter().step_by(step) {
        while let Some(reading) = coming.next_if(|x| x.t <= nanos(t + 0.03)) {
            readings.add(*reading);
        }
        let i = r.images.iter().position(|x| nanos(x - r.start) == nanos(*t)).unwrap();
        let pyramid = r.image(i);
        // Which way is down is known to a quarter of a degree; where it faces, not.
        let turn = yaw(dice.unit() * 6.28) * exp(&(dice.vector() * 0.004)) * body.turn;
        let state = State { t: nanos(*t), pose: Pose::new(turn, V3::zeros()), speed: V3::zeros(), gyro_off: map.offs.0, accel_off: map.offs.1 };
        let reading = readings.at(state.t).unwrap_or(Reading { t: state.t, gyro: V3::zeros(), accel: V3::zeros() });
        let node = state.node(&reading, Sweep::new(&readings, state.t, &state.gyro_off), -map.rig.delay, pyramid.open);
        let begin = std::time::Instant::now();
        let found = places.find(&map.rig, &node, &pyramid);
        took += begin.elapsed().as_secs_f64() * 1000.0;
        let Some(found) = found else { continue };
        let (angle, far) = found.pose.apart(body);
        if angle < 0.05 && far < 0.1 {
            right += 1;
            good.push(found.good);
        } else {
            wrong += 1;
        }
    }
    good.sort();
    let all = path.iter().step_by(step).count();
    let part = |n: usize| 100.0 * n as f64 / all.max(1) as f64;
    format!("{all} images: {:.1} % right, {:.1} % wrong; {} points agree; {:.0} ms each", part(right), part(wrong), good.get(good.len() / 2).unwrap_or(&0), took / all.max(1) as f64)
}

/// Goes through a recording with a map that was kept.
fn through(folder: &Path, map: &Path, out: Option<&Path>, until: f64, noise: Noise, split: Option<f64>) -> (String, Errors, String) {
    let r = Recording::open(folder, 0.0315);
    let name = folder.file_name().unwrap().to_string_lossy().to_string();
    let bytes = std::fs::read(map).unwrap();
    let begin = std::time::Instant::now();
    let map = store::read(&bytes).unwrap();
    let took = begin.elapsed().as_secs_f64() * 1000.0;
    let (points, looks) = (map.points.len(), map.points.values().map(|p| p.faces.len()).sum::<usize>());
    let (rig, doubts) = (map.rig, map.doubts);
    let mut engine = Engine::known(map, noise);
    let (found, path, text) = follow(&mut engine, &r, until);
    let now = *engine.rig();
    let arm = |rig: &Rig| format!("{:.1} {:.1} {:.1}", rig.mount.at.x * 1.0e3, rig.mount.at.y * 1.0e3, rig.mount.at.z * 1.0e3);
    let text = format!(
        "{text}\n     the camera was at {} mm of the sensors, give or take {:.1} {:.1} {:.1}, and is at {}; delay {:.2} ± {:.2}, now {:.2} ms; focal {:.2} ± {:.2}, now {:.2}",
        arm(&rig), doubts[3] * 1.0e3, doubts[4] * 1.0e3, doubts[5] * 1.0e3, arm(&now), rig.delay * 1.0e3, doubts[6] * 1.0e3, now.delay * 1.0e3, rig.camera.numbers[0], doubts[8], now.camera.numbers[0]
    );
    let (errors, set) = measure(&found, |t| r.truth_at(t));
    if let Some(out) = out {
        std::fs::create_dir_all(out).unwrap();
        write_errors(&out.join(format!("{name}-errors.csv")), &found, &set[0], &r);
        // And as they are in the map, to compare one day with another.
        let mut lines = String::from("t,x,y,z,camera_x,camera_y,camera_z\n");
        for (t, p, eye) in &path {
            let _ = writeln!(lines, "{t:.4},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5}", p.at.x, p.at.y, p.at.z, eye.at.x, eye.at.y, eye.at.z);
        }
        std::fs::write(out.join(format!("{name}-path.csv")), lines).unwrap();
        // What the next day begins with.
        engine.keep();
        if let Some(map) = engine.kept() {
            std::fs::write(out.join(format!("{name}-after.map")), map).unwrap();
        }
    }
    let mut text = format!("{points} points, {looks} looks, {:.1} MB, read in {took:.0} ms; {text}", bytes.len() as f64 / 1.0e6);
    if let Some(part) = split {
        let cut = r.length() * part;
        let (before, after): (Vec<_>, Vec<_>) = found.iter().partition(|f| f.0 < cut);
        let set = measure(&before, |t| r.truth_at(t)).1[1];
        let mut far: Vec<(f64, f64)> = after.iter().filter_map(|(t, p)| Some(set.place(&(*p)?).apart(&r.truth_at(t - set.lag)?))).map(|(a, d)| (d * 1000.0, a.to_degrees())).collect();
        far.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |part: f64| far.get((far.len() as f64 * part) as usize).or(far.last()).map_or(f64::NAN, |f| f.0);
        text += &format!(
            "\n     after {cut:.0} s: {:.2} mm, median {:.2}, 95 % under {:.2}, worst {:.1}, {:.3}°; {} images, {} lost",
            rms(far.iter().map(|f| f.0)), at(0.5), at(0.95), at(1.0), rms(far.iter().map(|f| f.1)), after.len(), after.iter().filter(|f| f.1.is_none()).count()
        );
    }
    (name, errors, text)
}

#[allow(clippy::too_many_arguments)]
fn run(folder: &Path, out: Option<&Path>, sweep: f64, bad: Option<u64>, focal: f64, from: f64, thin: usize, until: f64, noise: Noise, trace: Option<f64>, finish: usize, rigs: Option<&Path>, again: bool, maps: Option<&Path>, split: Option<f64>) -> Result {
    let mut r = Recording::open(folder, sweep);
    let until = split.map_or(until, |part| until.min(r.length() * part));
    let name = folder.file_name().unwrap().to_string_lossy().to_string();
    if thin > 1 {
        r.readings = r.readings.iter().step_by(thin).copied().collect();
    }
    r.readings.retain(|r| r.t >= nanos(from));
    if let Some(seed) = bad {
        r.rig = r.rig.moved(&wrong(seed, &name));
    }
    r.rig.camera.numbers[0] *= focal;
    r.rig.camera.numbers[1] *= focal;
    r.rig.camera.measure();
    let mut engine = match rigs {
        Some(file) => Engine::new(r.rig.moved(&others(file, &name)), KNOWN, noise),
        None => Engine::new(r.rig, UNKNOWN, noise),
    };
    let mut next = 0;
    let mut found: Vec<(f64, Option<Pose>)> = Vec::new();
    let mut lines = String::from("t,x,y,z,tried,good,key,stage,doubt,vague\n");
    let (mut times, mut keys) = (Vec::new(), Vec::new());
    let mut started = None;
    for (i, t) in r.times().filter(|(_, t)| *t >= from) {
        if t > until {
            break;
        }
        while next < r.readings.len() && r.readings[next].t <= nanos(t + 0.03) {
            engine.reading(r.readings[next]);
            next += 1;
        }
        let begin = std::time::Instant::now();
        let outcome = engine.image(nanos(t), r.image(i));
        let took = begin.elapsed().as_secs_f64() * 1000.0;
        let Some(o) = outcome else {
            if !found.is_empty() {
                found.push((t, None));
            }
            continue;
        };
        if o.new_key { &mut keys } else { &mut times }.push(took);
        if let Some(lag) = trace
            && o.new_key
        {
            // The keys against the known path.
            let (from, to): (Vec<V3>, Vec<V3>) = engine.mapper().unwrap().map.keys.values().filter_map(|k| Some((k.node.pose.at, r.truth_at(k.t as f64 * 1.0e-9 - lag)?.at))).unzip();
            let (size, _) = fit_points(&from, &to, true).unwrap_or((0.0, Pose::default()));
            let last = engine.mapper().unwrap().map.keys.values().next_back().unwrap().node;
            let m = engine.mapper().unwrap();
            println!(
                "{name} {t:6.2} {:?} keys {:3} size {size:.3} doubt {:.4} rounds {:2} {} sights {:.2} × {} links {:.1} × {} rest {:.1} | gyro {:.4?} accel {:.3?} speed {:.2}",
                o.stage, m.map.keys.len(), m.doubt, m.report.rounds, if m.report.settled { "ok" } else { "--" }, m.report.costs[0] / m.report.counts[0].max(1) as f64, m.report.counts[0], m.report.costs[1] / m.report.counts[1].max(1) as f64, m.report.counts[1], m.report.costs[2],
                last.gyro_off.as_slice(), last.accel_off.as_slice(), last.speed.norm()
            );
        }
        // Until the size is known there is no pose to speak of.
        if o.stage == Stage::Moving {
            started = started.or(Some(t));
            found.push((t, Some(o.state.pose)));
        } else if started.is_some() {
            found.push((t, None));
        }
        let p = o.state.pose.at;
        let _ = writeln!(lines, "{t:.4},{:.5},{:.5},{:.5},{},{},{},{},{:.4},{:.5}", p.x, p.y, p.z, o.tried, o.good, o.new_key as u8, o.stage as u8, o.doubt, o.vague);
    }
    let (errors, set) = measure(&found, |t| r.truth_at(t));
    let of_keys = |engine: &Engine| {
        let keys: Vec<(f64, Option<Pose>)> = engine.mapper().unwrap().map.keys.values().map(|k| (k.t as f64 * 1.0e-9, Some(k.node.pose))).collect();
        let e = measure(&keys, |t| r.truth_at(t)).0;
        format!("{:.2} mm, median {:.2}, worst {:.1}, {:.3}°, size {:.4} ({:.2} mm)", e.own, e.own_median, e.own_worst, e.own_turn, e.size, e.own_sized)
    };
    let mut finished = format!("keys {}", of_keys(&engine));
    for round in 1..=finish {
        let begin = std::time::Instant::now();
        engine.mapper_mut().unwrap().finish(1, |_| ());
        let m = engine.mapper().unwrap();
        finished += &format!(
            "\n     round {round} in {:.1} s: {}; sights {:.2} × {}, links {:.1} × {}, doubt {:.4}",
            begin.elapsed().as_secs_f64(), of_keys(&engine), m.report.costs[0] / m.report.counts[0].max(1) as f64, m.report.counts[0], m.report.costs[1] / m.report.counts[1].max(1) as f64, m.report.counts[1], m.doubt
        );
    }
    if let Some(out) = out {
        std::fs::create_dir_all(out).unwrap();
        // What each sight is off by, to look for what it depends on.
        let map = &engine.mapper().unwrap().map;
        let mut text = String::from("t,x,y,dx,dy,depth,host_t,host_x,host_y,host_depth,angle,sights,trust\n");
        for (id, p) in &map.points {
            for k in &p.seen {
                let (key, host) = (&map.keys[k], &map.keys[&p.host]);
                let (spot, Some(g), Some(h)) = (key.seen[id], key.node.glimpse(&map.rig, &p.at), host.node.glimpse(&map.rig, &p.at)) else { continue };
                let angle = (g.eye.at - p.at).angle(&(h.eye.at - p.at)).to_degrees();
                let miss = spot.px - g.px;
                let _ = writeln!(
                    text, "{:.4},{:.2},{:.2},{:.4},{:.4},{:.3},{:.4},{:.2},{:.2},{:.3},{:.2},{},{:.2}",
                    key.t as f64 * 1.0e-9, g.px.x, g.px.y, miss.x, miss.y, g.depth, host.t as f64 * 1.0e-9, p.px.x, p.px.y, h.depth, angle, p.seen.len(), spot.trust.trace().sqrt()
                );
            }
        }
        std::fs::write(out.join(format!("{name}-sights.csv")), text).unwrap();
        std::fs::write(out.join(format!("{name}.csv")), &lines).unwrap();
        write_errors(&out.join(format!("{name}-errors.csv")), &found, &set[0], &r);
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let rig = engine.mapper().unwrap().map.rig;
    let log = format!(
        "from {:.1} s; {} keys, {} points; image {:.1} ms, key {:.1} ms; focal {:.2} {:.2} center {:.2} {:.2} lens {:.4} {:.4}; delay {:.2} ms, sweep {:.2} ms, between sensors {:.2} ms, gravity {:.3}, mount {:.3}° {:.1} mm {:?}",
        started.unwrap_or(f64::NAN),
        engine.mapper().unwrap().map.keys.len(),
        engine.mapper().unwrap().map.points.len(),
        mean(&times),
        mean(&keys),
        rig.camera.numbers[0],
        rig.camera.numbers[1],
        rig.camera.numbers[2],
        rig.camera.numbers[3],
        rig.camera.numbers[4],
        rig.camera.numbers[5],
        rig.delay * 1000.0,
        rig.sweep * 1000.0,
        rig.skew * 1000.0,
        rig.gravity,
        rig.mount.apart(&r.rig.mount).0.to_degrees(),
        rig.mount.apart(&r.rig.mount).1 * 1000.0,
        (rig.mount.at * 1000.0).map(|x| (x * 10.0).round() / 10.0).as_slice()
    );
    let spent = engine.mapper().unwrap().spent.map(|(s, n)| format!("{:.1} ms × {n}", s * 1000.0 / n.max(1) as f64));
    let log = format!("{log}\n     new points {}, some keys {}, all keys {}, rest {}; last {:?}, came back {} times\n     {finished}", spent[0], spent[1], spent[2], spent[3], engine.mapper().unwrap().report.counts, engine.mapper().unwrap().loops);
    let mut again_errors = None;
    let mut log = log;
    let rig = engine.mapper().unwrap().map.rig.from(&r.rig);
    if again {
        engine.finish(if finish == 0 { 2 } else { 1 });
        let map = engine.mapper().unwrap().map.clone();
        if let Some(maps) = maps {
            std::fs::create_dir_all(maps).unwrap();
            std::fs::write(maps.join(format!("{name}.map")), store::write(&map)).unwrap();
        }
        let (points, looks) = (map.points.len(), map.points.values().map(|p| p.faces.len()).sum::<usize>());
        let (found, _, text) = follow(&mut Engine::known(map, noise), &r, until);
        let (e, set) = measure(&found, |t| r.truth_at(t));
        again_errors = Some(e);
        log += &format!("\n     again, with {points} points and {looks} looks: {text}");
        if let Some(out) = out {
            write_errors(&out.join(format!("{name}-again-errors.csv")), &found, &set[0], &r);
        }
    }
    Result { name, errors, again: again_errors, log, rig }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut root, mut names, mut out, mut sweep, mut until) = (None, Vec::new(), None, 0.0315, f64::INFINITY);
    let (mut noise, mut trace, mut finish) = (Noise::default(), None, 0);
    let (mut save, mut rigs, mut again) = (None, None, false);
    let mut single = None;
    let (mut jobs, mut csv) = (usize::MAX, None::<PathBuf>);
    let (mut maps, mut with, mut split, mut speed, mut bad, mut thin, mut focal, mut from) = (None::<PathBuf>, None::<String>, None, None, None, 1, 1.0, 0.0);
    while let Some(arg) = args.next() {
        let mut value = || args.next().expect("a value");
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--light" => LIGHT.set(value().parse::<f64>().unwrap() * 1.0e-3).unwrap(),
            "--focal" => focal = value().parse().unwrap(),
            "--from" => from = value().parse().unwrap(),
            "--dice" => DICE.set(value().parse().unwrap()).unwrap(),
            "--every" => EVERY.set(value().parse().unwrap()).unwrap(),
            "--jobs" => jobs = value().parse().unwrap(),
            "--csv" => csv = Some(PathBuf::from(value())),
            "--thin" => thin = value().parse().unwrap(),
            "--wrong" => bad = Some(value().parse().unwrap()),
            "--sweep" => sweep = value().parse().unwrap(),
            "--until" => until = value().parse().unwrap(),
            "--trace" => trace = Some(value().parse().unwrap()),
            "--maps" => maps = Some(PathBuf::from(value())),
            "--live" => speed = Some(value().parse().unwrap()),
            "--split" => split = Some(value().parse().unwrap()),
            "--with" => with = Some(value()),
            "--alone" => single = Some(value().parse().unwrap()),
            "--again" => again = true,
            "--save-rigs" => save = Some(PathBuf::from(value())),
            "--rigs" => rigs = Some(PathBuf::from(value())),
            "--finish" => finish = value().parse().unwrap(),
            "--noise" => {
                let n: Vec<f64> = value().split(',').map(|x| x.parse().unwrap()).collect();
                noise = Noise { gyro: n[0], accel: n[1], gyro_drift: n[2], accel_drift: n[3], sight: n[4], gyro_rough: *n.get(5).unwrap_or(&noise.gyro_rough), accel_rough: *n.get(6).unwrap_or(&noise.accel_rough) };
            }
            _ if root.is_none() => root = Some(PathBuf::from(arg)),
            _ => names.push(arg),
        }
    }
    let root = root.expect("slam-bench FOLDER [NAME…]");
    if names.is_empty() {
        names = std::fs::read_dir(&root).unwrap().flatten().filter(|e| e.path().join("camera").is_dir() || e.path().extension().is_some_and(|e| e == "tape")).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
    }
    if let Some(speed) = speed {
        let results = several(&names, jobs, |n| live(&root.join(n), until, speed, rigs.as_deref()));
        note(csv.as_deref(), "live", results.iter().map(|r| (r.0.as_str(), &r.1)));
        show(results.iter().map(|r| (r.0.as_str(), r.1)));
        results.iter().for_each(|r| println!("{}: {}", r.0, r.2));
        return;
    }
    if let (Some(with), Some(maps)) = (&with, &maps) {
        let map = |name: &str| maps.join(format!("{}.map", if with == "own" { name } else { with }));
        if let Some(step) = single {
            names.iter().for_each(|n| println!("{n}: {}", alone(&root.join(n), &map(n), noise, step)));
            return;
        }
        let results = several(&names, jobs, |n| through(&root.join(n), &map(n), out.as_deref(), until, noise, split));
        note(csv.as_deref(), with, results.iter().map(|r| (r.0.as_str(), &r.1)));
        show(results.iter().map(|r| (r.0.as_str(), r.1)));
        results.iter().for_each(|r| println!("{}: {}", r.0, r.2));
        return;
    }
    let results = several(&names, jobs, |n| run(&root.join(n), out.as_deref(), sweep, bad, focal, from, thin, until, noise, trace, finish, rigs.as_deref(), again, maps.as_deref(), split));
    note(csv.as_deref(), "new", results.iter().map(|r| (r.name.as_str(), &r.errors)));
    note(csv.as_deref(), "again", results.iter().filter_map(|r| Some((r.name.as_str(), r.again.as_ref()?))));
    if let Some(file) = save {
        let line = |r: &Result| std::iter::once(r.name.clone()).chain(r.rig.iter().map(|x| format!("{x:.8}"))).collect::<Vec<_>>().join(",");
        std::fs::write(file, results.iter().map(line).collect::<Vec<_>>().join("\n")).unwrap();
    }
    show(results.iter().map(|r| (r.name.as_str(), r.errors)));
    if again {
        println!("again, with the map finished:");
        show(results.iter().filter_map(|r| Some((r.name.as_str(), r.again?))));
    }
    for r in &results {
        println!("{}: {}", r.name, r.log);
    }
}

/// Goes through the recordings, some at a time. One that fails does not stop the others.
fn several<T: Send>(names: &[String], jobs: usize, work: impl Fn(&str) -> T + Sync) -> Vec<T> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<std::sync::Mutex<Option<T>>> = names.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..jobs.clamp(1, names.len().max(1)) {
            s.spawn(|| {
                while let Some(i) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|i| *i < names.len()) {
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&names[i]))) {
                        Ok(result) => *done[i].lock().unwrap() = Some(result),
                        Err(_) => eprintln!("{} failed", names[i]),
                    }
                }
            });
        }
    });
    done.into_iter().filter_map(|d| d.into_inner().unwrap()).collect()
}

/// Adds a line for each recording to a table.
fn note<'a>(to: Option<&Path>, how: &str, rows: impl Iterator<Item = (&'a str, &'a Errors)>) {
    let Some(to) = to else { return };
    let mut text = if to.exists() { String::new() } else { String::from("how,name,dice,ape,own,median,p95,worst,turn,lost,near10,near25,size,sized\n") };
    for (name, e) in rows {
        let dice = DICE.get().copied().unwrap_or(0);
        let _ = writeln!(text, "{how},{name},{dice},{:.4},{:.4},{:.4},{:.4},{:.4},{:.5},{:.4},{:.3},{:.3},{:.5},{:.4}", e.ape, e.own, e.own_median, e.own_most, e.own_worst, e.own_turn, e.lost, e.near[0], e.near[1], e.size, e.own_sized);
    }
    use std::io::Write as _;
    std::fs::OpenOptions::new().create(true).append(true).open(to).unwrap().write_all(text.as_bytes()).unwrap();
}

fn show<'a>(rows: impl Iterator<Item = (&'a str, Errors)>) {
    println!("       APE mm  RPE mm  ARE °   RRE °  whole % |  own mm  median   worst  own °  | size   sized mm | lag ms  grip ° mm");
    let rows: Vec<_> = rows.collect();
    for (name, e) in &rows {
        println!(
            "{name:5} {:7.2} {:7.3} {:6.3} {:7.4} {:7.1}  | {:7.2} {:7.2} {:7.1} {:6.3}  | {:6.4} {:7.2}  | {:6.1} {:6.2} {:4.1}",
            e.ape, e.rpe, e.are, e.rre, e.whole, e.own, e.own_median, e.own_worst, e.own_turn, e.size, e.own_sized, e.lag, e.grip.0.to_degrees(), e.grip.1 * 1000.0
        );
    }
    let mean = |f: &dyn Fn(&Errors) -> f64| rows.iter().map(|r| f(&r.1)).sum::<f64>() / rows.len().max(1) as f64;
    println!(
        "mean  {:7.2} {:7.3} {:6.3} {:7.4}          | {:7.2} {:7.2} {:7.1} {:6.3}  |        {:7.2}",
        mean(&|e| e.ape), mean(&|e| e.rpe), mean(&|e| e.are), mean(&|e| e.rre), mean(&|e| e.own), mean(&|e| e.own_median), mean(&|e| e.own_worst), mean(&|e| e.own_turn), mean(&|e| e.own_sized)
    );
}
