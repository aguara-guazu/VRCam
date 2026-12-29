//! A phone that moves as told: its exact path, what its sensors would say and
//! what its camera would see. For tests and measurements.

use crate::camera::Camera;
use crate::geometry::{Dice, M3, Pose, V2, V3, exp, nanos};
use crate::image::Image;
use crate::motion::{Noise, Reading, Readings};

/// What pulls everything down, in meters per second squared.
pub const GRAVITY: V3 = V3::new(0.0, 0.0, -9.81);

/// A path made of waves, as those of a hand.
#[derive(Clone, Debug)]
pub struct Path {
    place: Vec<(V3, f64, V3)>,
    turn: Vec<(V3, f64, V3)>,
    base: Pose,
    /// It stays still until this moment, in seconds.
    pub still: f64,
}

/// Where the phone is at a moment, and what it is doing.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub pose: Pose,
    pub speed: V3,
    pub gyro: V3,
    pub accel: V3,
}

impl Path {
    /// Different for each `seed`; with `strength` 1, calm movements of some 20 cm.
    pub fn new(seed: u64, strength: f64) -> Path {
        let mut dice = Dice::new(seed + 100);
        let mut waves = |size: f64, count: usize, slow: f64, fast: f64| -> Vec<(V3, f64, V3)> {
            (0..count)
                .map(|i| {
                    let rate = std::f64::consts::TAU * (slow + (fast - slow) * i as f64 / count as f64);
                    let phase = V3::new(dice.unit(), dice.unit(), dice.unit()) * std::f64::consts::TAU;
                    (dice.vector() * (size * strength / (1 + i) as f64), rate, phase)
                })
                .collect()
        };
        let place = waves(0.10, 4, 0.25, 1.6);
        let turn = waves(0.12, 4, 0.3, 2.0);
        // The camera (which looks along -Z of the body) looks along X of the
        // world, with the phone standing up.
        let base = Pose::new(M3::new(0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0), V3::new(0.0, 0.0, 1.4));
        Path { place, turn, base, still: 0.0 }
    }

    fn pose(&self, t: f64) -> Pose {
        // The start is slow.
        let t = t - self.still;
        let part = if t <= 0.0 { 0.0 } else { (t / 0.8).min(1.0) };
        let ease = part * part * part * (part * (6.0 * part - 15.0) + 10.0);
        let sum = |waves: &[(V3, f64, V3)]| {
            waves.iter().map(|(size, rate, phase)| size.component_mul(&phase.map(|p| (rate * t + p).sin() - p.sin()))).sum::<V3>() * ease
        };
        Pose::new(self.base.turn * exp(&sum(&self.turn)), self.base.at + sum(&self.place))
    }

    pub fn at(&self, t: f64) -> Moment {
        const H: f64 = 1.0e-4;
        let (before, now, after) = (self.pose(t - H), self.pose(t), self.pose(t + H));
        let speed = (after.at - before.at) / (2.0 * H);
        let push = (after.at - now.at * 2.0 + before.at) / (H * H);
        Moment {
            pose: now,
            speed,
            gyro: crate::geometry::log(&(before.turn.transpose() * after.turn)) / (2.0 * H),
            accel: now.turn.transpose() * (push - GRAVITY),
        }
    }

    /// What the sensors say from `from` to `to`, `rate` times per second.
    pub fn readings(&self, from: f64, to: f64, rate: f64, noise: Option<(&Noise, &mut Dice)>) -> Readings {
        let mut readings = Readings::default();
        let count = ((to - from) * rate).round() as usize;
        let mut noise = noise;
        for i in 0..=count {
            let t = from + i as f64 / rate;
            let m = self.at(t);
            let (mut gyro, mut accel) = (m.gyro, m.accel);
            if let Some((n, dice)) = &mut noise {
                gyro += dice.vector() * (n.gyro * rate.sqrt());
                accel += dice.vector() * (n.accel * rate.sqrt());
            }
            readings.add(Reading { t: nanos(t), gyro, accel });
        }
        readings
    }
}

/// A camera on the phone: where it sits, and how long its rows take.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub camera: Camera,
    /// Of the camera in the body.
    pub mount: Pose,
    pub sweep: f64,
}

impl Eye {
    /// Like the one of a phone: X of the camera is -Y of the body.
    pub fn new() -> Eye {
        Eye {
            camera: Camera::plain(640, 480, [493.0, 491.6], [318.0, 242.4], [0.02, -0.03, 0.0, 0.0]),
            mount: Pose::new(M3::new(0.0, -1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0), V3::new(-0.01, 0.06, -0.003)),
            sweep: 0.02,
        }
    }

    /// Where a point of the world is seen at `t`, row by row.
    pub fn sees(&self, path: &Path, t: f64, p: &V3) -> Option<V2> {
        let mut part = 0.5;
        let mut px = None;
        for _ in 0..6 {
            let camera = path.pose(t + (part - 0.5) * self.sweep) * self.mount;
            let seen = self.camera.project(&camera.local(p))?;
            part = (seen.y + 0.5) / self.camera.height as f64;
            px = Some(seen);
        }
        px.filter(|px| self.camera.sees(px, 14.0))
    }
}

impl Eye {
    /// The same with a quarter of the pixels: enough to test, and quicker.
    pub fn small() -> Eye {
        let eye = Eye::new();
        Eye { camera: eye.camera.resized(320, 240), ..eye }
    }
}

impl Default for Eye {
    fn default() -> Eye {
        Eye::new()
    }
}

/// Points on the walls, the floor and the furniture of a room of 5 × 4 m.
pub fn room(count: usize, dice: &mut Dice) -> Vec<V3> {
    (0..count)
        .map(|_| {
            let (a, b) = (dice.unit(), dice.unit());
            match dice.below(6) {
                0 => V3::new(3.0, a * 4.0 - 2.0, b * 2.5),
                1 => V3::new(a * 5.0 - 2.0, 2.0, b * 2.5),
                2 => V3::new(a * 5.0 - 2.0, -2.0, b * 2.5),
                3 => V3::new(a * 5.0 - 2.0, b * 4.0 - 2.0, 0.0),
                4 => V3::new(1.6 + 0.4 * a, b * 1.6 - 0.8, 0.8),
                _ => V3::new(2.0, a * 1.6 - 0.8, 0.8 + 0.6 * b),
            }
        })
        .collect()
}

/// A flat piece of the room: a corner, and its two sides.
struct Panel {
    corner: V3,
    sides: [V3; 2],
    normal: V3,
    /// Where what is drawn on it begins.
    drawn: [f64; 2],
    light: f32,
}

/// A room with things drawn on its walls, its floor and its furniture, to be
/// looked at with a camera.
pub struct Scenery {
    panels: Vec<Panel>,
    /// Of `DRAWN` by `DRAWN`, that repeats itself.
    drawing: Vec<f32>,
}

const DRAWN: usize = 1024;
/// Meters of each pixel of the drawing.
const FINE: f64 = 0.004;

impl Scenery {
    pub fn new(seed: u64) -> Scenery {
        let mut dice = Dice::new(seed + 9000);
        // Rectangles of any size and gray, one over another.
        let mut drawing = vec![120.0f32; DRAWN * DRAWN];
        for i in 0..5000 {
            let largest = if i < 300 { 160.0 } else { 28.0 };
            let side = |dice: &mut Dice| 4 + (dice.unit() * largest) as usize;
            let (w, h, x, y) = (side(&mut dice), side(&mut dice), dice.below(DRAWN), dice.below(DRAWN));
            let gray = 25.0 + dice.unit() as f32 * 205.0;
            for j in 0..h {
                for i in 0..w {
                    drawing[(y + j) % DRAWN * DRAWN + (x + i) % DRAWN] = gray;
                }
            }
        }
        // As a lens would leave them.
        for step in [1, DRAWN] {
            let hard = drawing.clone();
            let n = DRAWN * DRAWN;
            for (i, value) in drawing.iter_mut().enumerate() {
                *value = 0.25 * hard[(i + n - step) % n] + 0.5 * hard[i] + 0.25 * hard[(i + step) % n];
            }
        }
        let mut panels = Vec::new();
        let mut panel = |corner: [f64; 3], a: [f64; 3], b: [f64; 3], light: f32| {
            let sides = [V3::from(a), V3::from(b)];
            panels.push(Panel { corner: V3::from(corner), sides, normal: sides[0].cross(&sides[1]).normalize(), drawn: [dice.unit() * 4.0, dice.unit() * 4.0], light });
        };
        panel([-2.0, -2.0, 0.0], [5.0, 0.0, 0.0], [0.0, 4.0, 0.0], 0.8);
        panel([-2.0, -2.0, 2.5], [5.0, 0.0, 0.0], [0.0, 4.0, 0.0], 0.9);
        panel([3.0, -2.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 2.5], 1.0);
        panel([-2.0, -2.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 2.5], 0.9);
        panel([-2.0, 2.0, 0.0], [5.0, 0.0, 0.0], [0.0, 0.0, 2.5], 0.85);
        panel([-2.0, -2.0, 0.0], [5.0, 0.0, 0.0], [0.0, 0.0, 2.5], 0.95);
        // A piece of furniture.
        panel([1.6, -0.7, 0.0], [0.0, 0.9, 0.0], [0.0, 0.0, 1.1], 0.75);
        panel([1.6, -0.7, 1.1], [0.6, 0.0, 0.0], [0.0, 0.9, 0.0], 1.0);
        panel([1.6, 0.2, 0.0], [0.6, 0.0, 0.0], [0.0, 0.0, 1.1], 0.65);
        panel([1.6, -0.7, 0.0], [0.6, 0.0, 0.0], [0.0, 0.0, 1.1], 0.7);
        Scenery { panels, drawing }
    }

    /// The light that comes to `from` along `ray`.
    pub fn light(&self, from: &V3, ray: &V3) -> f32 {
        let mut nearest = (f64::INFINITY, 0.0);
        for panel in &self.panels {
            let along = panel.normal.dot(&(panel.corner - from)) / panel.normal.dot(ray);
            if !(along > 0.02 && along < nearest.0) {
                continue;
            }
            let on = from + ray * along - panel.corner;
            let [a, b] = panel.sides.map(|s| on.dot(&s) / s.norm_squared());
            if !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b) {
                continue;
            }
            let u = (a * panel.sides[0].norm() + panel.drawn[0]) / FINE;
            let v = (b * panel.sides[1].norm() + panel.drawn[1]) / FINE;
            let (x, y) = (u as usize, v as usize);
            let (fx, fy) = ((u - x as f64) as f32, (v - y as f64) as f32);
            let at = |x: usize, y: usize| self.drawing[y % DRAWN * DRAWN + x % DRAWN];
            let top = at(x, y) * (1.0 - fx) + at(x + 1, y) * fx;
            let bottom = at(x, y + 1) * (1.0 - fx) + at(x + 1, y + 1) * fx;
            nearest = (along, (top * (1.0 - fy) + bottom * fy) * panel.light);
        }
        nearest.1
    }

    /// What the camera takes at `t`, row by row.
    pub fn image(&self, path: &Path, eye: &Eye, t: f64) -> Image {
        let camera = &eye.camera;
        let (width, height) = (camera.width as usize, camera.height as usize);
        let mut dice = Dice::new((t * 1.0e4) as u64 + 1);
        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            let part = (y as f64 + 0.5) / height as f64;
            let pose = path.pose(t + (part - 0.5) * eye.sweep) * eye.mount;
            for x in 0..width {
                let ray = pose.turn * camera.ray(&V2::new(x as f64, y as f64));
                let noise = (dice.next() & 0xff) as f32 / 64.0 - 2.0;
                data.push((self.light(&pose.at, &ray) + noise).clamp(0.0, 255.0) as u8);
            }
        }
        Image { width, height, data }
    }
}
