//! How the lens draws the world on the sensor. The camera looks along Z, with X
//! to the right and Y down; pixel centers are whole numbers.

use crate::geometry::{M2, M23, V2, V3};
use nalgebra::SMatrix;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lens {
    /// Straight lines stay straight, or almost (`k1, k2, p1, p2` of Brown).
    Plain,
    /// Very wide lenses (`k1..k4` of Kannala and Brandt).
    Wide,
}

/// Where the numbers of the curve start, after focal lengths, center and lens.
pub const CURVE: usize = 8;
/// How many they are.
const KNOTS: usize = 9;
/// How many come out of [`Camera::sketch`].
pub const SKETCH: usize = 26;
/// How many numbers describe a camera.
pub const NUMBERS: usize = CURVE + KNOTS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub width: u32,
    pub height: u32,
    /// `fx, fy, cx, cy` in pixels, the four of the lens, and those of the curve:
    /// how much further from the center than the formula says things are seen.
    /// The lenses of phones, and what the phone itself does to their images,
    /// have waves that no formula has.
    pub numbers: [f64; NUMBERS],
    pub lens: Lens,
    /// How far from the center the curve goes.
    span: f64,
    /// The square of the furthest from the center (of `x, y` with `z = 1`) that
    /// is believed. The formula of the lens only holds inside the image: far
    /// from it, it can fold back into view what is out of it.
    reach: f64,
}

/// The nearest a point can be to the camera, in meters.
const NEAR: f64 = 0.02;

impl Camera {
    pub fn plain(width: u32, height: u32, focal: [f64; 2], center: [f64; 2], lens: [f64; 4]) -> Camera {
        let [a, b, c, d] = lens;
        Camera::new(width, height, [focal[0], focal[1], center[0], center[1], a, b, c, d], Lens::Plain)
    }

    /// With no curve.
    pub fn new(width: u32, height: u32, shape: [f64; CURVE], lens: Lens) -> Camera {
        let mut numbers = [0.0; NUMBERS];
        numbers[..CURVE].copy_from_slice(&shape);
        let side = |size: u32, center: f64, focal: f64| (center + 0.5).max(size as f64 - 0.5 - center) / focal;
        let span = side(width, shape[2], shape[0]).hypot(side(height, shape[3], shape[1])) * 1.03;
        let mut camera = Camera { width, height, numbers, lens, span, reach: 0.0 };
        camera.measure();
        camera
    }

    /// One that was kept, from all that it is.
    pub fn kept(width: u32, height: u32, numbers: [f64; NUMBERS], span: f64, lens: Lens) -> Camera {
        let mut camera = Camera { width, height, numbers, lens, span, reach: 0.0 };
        camera.measure();
        camera
    }

    /// How far from the center the curve goes: it does not change with the numbers.
    pub fn span(&self) -> f64 {
        self.span
    }

    /// To be called when the numbers change.
    pub fn measure(&mut self) {
        let (w, h) = (self.width as f64, self.height as f64);
        let furthest = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(x, y)| self.ray(&V2::new(x, y)).xy().norm_squared());
        self.reach = furthest.into_iter().fold(0.0, f64::max) * 1.2;
    }

    /// Pixels per radian, more or less.
    pub fn focal(&self) -> f64 {
        (self.numbers[0] + self.numbers[1]) * 0.5
    }

    /// The same camera with the image at another size.
    pub fn resized(&self, width: u32, height: u32) -> Camera {
        let (x, y) = (width as f64 / self.width as f64, height as f64 / self.height as f64);
        let mut other = Camera { width, height, ..*self };
        other.numbers[0] *= x;
        other.numbers[1] *= y;
        other.numbers[2] = (self.numbers[2] + 0.5) * x - 0.5;
        other.numbers[3] = (self.numbers[3] + 0.5) * y - 0.5;
        other.measure();
        other
    }

    /// Whether a pixel is in the image, `margin` pixels away from its edges.
    pub fn sees(&self, px: &V2, margin: f64) -> bool {
        px.x >= margin && px.y >= margin && px.x <= self.width as f64 - 1.0 - margin && px.y <= self.height as f64 - 1.0 - margin
    }

    /// Where a point in front of the camera is seen.
    pub fn project(&self, p: &V3) -> Option<V2> {
        if p.z < NEAR {
            return None;
        }
        let n = &self.numbers;
        let (x, y) = (p.x / p.z, p.y / p.z);
        if x * x + y * y > self.reach {
            return None;
        }
        let (u, v) = match self.lens {
            Lens::Plain => {
                let r = x * x + y * y;
                let s = 1.0 + r * (n[4] + r * n[5]);
                (x * s + 2.0 * n[6] * x * y + n[7] * (r + 2.0 * x * x), y * s + n[6] * (r + 2.0 * y * y) + 2.0 * n[7] * x * y)
            }
            Lens::Wide => {
                let s = wide(x.hypot(y), n).0;
                (x * s, y * s)
            }
        };
        let more = 1.0 + self.curve(u.hypot(v)).0;
        Some(V2::new(n[0] * u * more + n[2], n[1] * v * more + n[3]))
    }

    /// Which knots of the curve count at a distance from the center, how much,
    /// and how that changes. The first one is the one before the center.
    fn knots(&self, r: f64) -> (usize, [f64; 4], [f64; 4]) {
        let gap = self.span / (KNOTS - 1) as f64;
        let i = ((r / gap) as usize).min(KNOTS - 2);
        let t = (r / gap - i as f64).min(1.0);
        let (s, tt) = (1.0 - t, t * t);
        // Cubic splines.
        let value = [s * s * s / 6.0, (3.0 * tt * t - 6.0 * tt + 4.0) / 6.0, (-3.0 * tt * t + 3.0 * tt + 3.0 * t + 1.0) / 6.0, tt * t / 6.0];
        let slope = if r > self.span { [0.0; 4] } else { [-s * s / 2.0, (3.0 * tt - 4.0 * t) / 2.0, (-3.0 * tt + 2.0 * t + 1.0) / 2.0, tt / 2.0].map(|x| x / gap) };
        (i, value, slope)
    }

    /// The number of a knot. Through the center the curve goes on with the other
    /// sign, so that nothing breaks there.
    fn knot(&self, i: usize) -> (usize, f64) {
        match i {
            0 => (CURVE, -1.0),
            1 => (CURVE, 0.0),
            _ => (CURVE + i - 2, 1.0),
        }
    }

    /// How much further things are at a distance from the center, as a part of
    /// it; and how that changes, over the distance too.
    fn curve(&self, r: f64) -> (f64, f64) {
        let (i, value, slope) = self.knots(r);
        let (mut more, mut by) = (0.0, 0.0);
        for k in 0..4 {
            let (n, sign) = self.knot(i + k);
            more += value[k] * sign * self.numbers[n];
            by += slope[k] * sign * self.numbers[n];
        }
        if r < 1.0e-6 {
            return (by, 0.0);
        }
        (more / r, (by - more / r) / (r * r))
    }

    /// What it takes to draw something over the image, whatever its size is: the
    /// focal lengths and the center, as parts of it; the four of the lens; how
    /// far the curve goes, and what it adds at that many steps on the way there.
    /// It is only for the lenses that are `Plain`, as those of phones.
    pub fn sketch(&self) -> [f32; SKETCH] {
        let n = &self.numbers;
        let (w, h) = (self.width as f64, self.height as f64);
        let mut out = [0.0; SKETCH];
        let start = [n[0] / w, n[1] / h, (n[2] + 0.5) / w, (n[3] + 0.5) / h, n[4], n[5], n[6], n[7], self.span];
        let steps = SKETCH - start.len();
        let curve = (0..steps).map(|i| self.curve(self.span * i as f64 / (steps - 1) as f64).0);
        for (to, from) in out.iter_mut().zip(start.into_iter().chain(curve)) {
            *to = from as f32;
        }
        out
    }

    /// [`Camera::project`], and how it changes with the point.
    pub fn project_with(&self, p: &V3) -> Option<(V2, M23)> {
        if p.z < NEAR {
            return None;
        }
        let n = &self.numbers;
        let (x, y) = (p.x / p.z, p.y / p.z);
        if x * x + y * y > self.reach {
            return None;
        }
        let (u, v, d) = self.bend(x, y);
        let z = 1.0 / p.z;
        // From the point to x, y.
        let plane = M23::new(z, 0.0, -x * z, 0.0, z, -y * z);
        let scale = M2::new(n[0], 0.0, 0.0, n[1]);
        Some((V2::new(n[0] * u + n[2], n[1] * v + n[3]), scale * d * plane))
    }

    /// The lens on its own, and how it changes.
    fn bend(&self, x: f64, y: f64) -> (f64, f64, M2) {
        let (u, v, d) = self.formula(x, y);
        let (more, by) = self.curve(u.hypot(v));
        (u * (1.0 + more), v * (1.0 + more), Self::bent(u, v, more, by) * d)
    }

    /// How what comes out of the curve changes with what goes in.
    fn bent(u: f64, v: f64, more: f64, by: f64) -> M2 {
        M2::new(1.0 + more + u * u * by, u * v * by, u * v * by, 1.0 + more + v * v * by)
    }

    fn formula(&self, x: f64, y: f64) -> (f64, f64, M2) {
        let n = &self.numbers;
        match self.lens {
            Lens::Plain => {
                let r = x * x + y * y;
                let s = 1.0 + r * (n[4] + r * n[5]);
                let ds = n[4] + 2.0 * r * n[5];
                let u = x * s + 2.0 * n[6] * x * y + n[7] * (r + 2.0 * x * x);
                let v = y * s + n[6] * (r + 2.0 * y * y) + 2.0 * n[7] * x * y;
                let d = M2::new(
                    s + 2.0 * x * x * ds + 2.0 * n[6] * y + 6.0 * n[7] * x,
                    2.0 * x * y * ds + 2.0 * n[6] * x + 2.0 * n[7] * y,
                    2.0 * x * y * ds + 2.0 * n[6] * x + 2.0 * n[7] * y,
                    s + 2.0 * y * y * ds + 6.0 * n[6] * y + 2.0 * n[7] * x,
                );
                (u, v, d)
            }
            Lens::Wide => {
                let r = x.hypot(y);
                let (s, ds) = wide(r, n);
                let k = if r < 1.0e-6 { 0.0 } else { ds / r };
                (x * s, y * s, M2::new(s + x * x * k, x * y * k, x * y * k, s + y * y * k))
            }
        }
    }

    /// The direction a pixel looks at, with `z = 1`.
    pub fn ray(&self, px: &V2) -> V3 {
        let n = &self.numbers;
        let target = V2::new((px.x - n[2]) / n[0], (px.y - n[3]) / n[1]);
        let mut at = target;
        if self.lens == Lens::Wide {
            // Nearer to the answer than the target itself, for the edges.
            let r = target.norm();
            if r > 1.0e-6 {
                at *= r.min(1.4).tan() / r;
            }
        }
        for _ in 0..12 {
            let (u, v, d) = self.bend(at.x, at.y);
            let miss = target - V2::new(u, v);
            let Some(inverse) = d.try_inverse() else { break };
            at += inverse * miss;
            if miss.norm_squared() < 1.0e-20 {
                break;
            }
        }
        V3::new(at.x, at.y, 1.0)
    }

    /// How the image of `p` changes with each number of the camera.
    pub fn numbers_with(&self, p: &V3) -> SMatrix<f64, 2, NUMBERS> {
        let n = &self.numbers;
        let (x, y) = (p.x / p.z, p.y / p.z);
        let (u, v, _) = self.formula(x, y);
        let far = u.hypot(v);
        let (more, by) = self.curve(far);
        let bent = Self::bent(u, v, more, by);
        let mut j = SMatrix::<f64, 2, NUMBERS>::zeros();
        j[(0, 0)] = u * (1.0 + more);
        j[(1, 1)] = v * (1.0 + more);
        j[(0, 2)] = 1.0;
        j[(1, 3)] = 1.0;
        if far > 1.0e-6 {
            let (i, value, _) = self.knots(far);
            for k in 0..4 {
                let (number, sign) = self.knot(i + k);
                j[(0, number)] += n[0] * u / far * value[k] * sign;
                j[(1, number)] += n[1] * v / far * value[k] * sign;
            }
        }
        let mut lens = |i: usize, a: f64, b: f64| {
            let moved = bent * V2::new(a, b);
            j[(0, 4 + i)] = n[0] * moved.x;
            j[(1, 4 + i)] = n[1] * moved.y;
        };
        let r = x * x + y * y;
        match self.lens {
            Lens::Plain => {
                let all = [[x * r, y * r], [x * r * r, y * r * r], [2.0 * x * y, r + 2.0 * y * y], [r + 2.0 * x * x, 2.0 * x * y]];
                all.into_iter().enumerate().for_each(|(i, [a, b])| lens(i, a, b));
            }
            Lens::Wide => {
                let r = r.sqrt();
                let angle = r.atan();
                let k = if r < 1.0e-9 { 1.0 } else { angle / r };
                let mut power = angle * angle;
                for i in 0..4 {
                    lens(i, x * k * power, y * k * power);
                    power *= angle * angle;
                }
            }
        }
        j
    }

    /// How the ray of a pixel (its x and y) changes with each number of the
    /// camera, given that ray.
    pub fn ray_with(&self, ray: &V3) -> SMatrix<f64, 2, NUMBERS> {
        let (_, _, d) = self.bend(ray.x, ray.y);
        let shape = M2::new(self.numbers[0], 0.0, 0.0, self.numbers[1]) * d;
        shape.try_inverse().map_or_else(SMatrix::zeros, |inverse| -inverse * self.numbers_with(ray))
    }
}

/// The lens of Kannala and Brandt: by how much `x, y` is multiplied at a
/// distance `r` from the center, and how that changes with `r`.
fn wide(r: f64, n: &[f64; NUMBERS]) -> (f64, f64) {
    if r < 1.0e-6 {
        return (1.0, 0.0);
    }
    let angle = r.atan();
    let t = angle * angle;
    let bent = angle * (1.0 + t * (n[4] + t * (n[5] + t * (n[6] + t * n[7]))));
    let slope = 1.0 + t * (3.0 * n[4] + t * (5.0 * n[5] + t * (7.0 * n[6] + t * 9.0 * n[7])));
    (bent / r, (slope / (1.0 + r * r) - bent / r) / r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Dice;

    fn cameras() -> [Camera; 2] {
        let plain = Camera::plain(640, 480, [493.0, 491.6], [318.0, 242.4], [0.11, -0.23, 0.0007, -0.0004]);
        let wide = Camera::new(640, 480, [330.0, 331.0, 320.5, 239.0, 0.03, -0.01, 0.004, -0.001], Lens::Wide);
        [plain, wide].map(|mut c| {
            for i in 0..KNOTS {
                c.numbers[CURVE + i] = 0.003 * (i as f64 * 1.3 + 0.4).sin();
            }
            c.measure();
            c
        })
    }

    /// As the app does it when it draws over the image: see `Stars.kt`.
    #[test]
    fn a_sketch_is_enough_to_draw_over_the_image() {
        let camera = cameras()[0];
        let s = camera.sketch().map(|v| v as f64);
        for i in 0..400 {
            let px = V2::new((i % 20) as f64 * 33.5 + 1.0, (i / 20) as f64 * 25.0 + 1.0);
            let ray = camera.ray(&px);
            let (x, y) = (ray.x / ray.z, ray.y / ray.z);
            let r = x * x + y * y;
            let bend = 1.0 + r * (s[4] + r * s[5]);
            let (u, v) = (x * bend + 2.0 * s[6] * x * y + s[7] * (r + 2.0 * x * x), y * bend + s[6] * (r + 2.0 * y * y) + 2.0 * s[7] * x * y);
            let at = (u.hypot(v) / s[8]).min(1.0) * 16.0;
            let k = at.min(15.0) as usize;
            let more = 1.0 + s[9 + k] + (s[10 + k] - s[9 + k]) * (at - k as f64);
            let seen = V2::new((u * more * s[0] + s[2]) * 640.0 - 0.5, (v * more * s[1] + s[3]) * 480.0 - 0.5);
            assert!((seen - px).norm() < 0.1, "{px} {seen}");
        }
    }

    #[test]
    fn pixels_go_out_and_back() {
        for camera in cameras() {
            for (x, y) in [(3.0, 5.0), (320.0, 240.0), (318.0, 242.4), (600.0, 20.0), (10.0, 470.0), (636.0, 476.0)] {
                let px = V2::new(x, y);
                let back = camera.project(&(camera.ray(&px) * 2.5)).unwrap();
                assert!((back - px).norm() < 1.0e-6, "{px} {back}");
            }
        }
    }

    #[test]
    fn slopes_are_right() {
        let mut dice = Dice::new(7);
        for camera in cameras() {
            for _ in 0..30 {
                let p = V3::new(dice.normal() * 0.4, dice.normal() * 0.3, 1.0 + dice.unit());
                let Some((px, j)) = camera.project_with(&p) else { continue };
                assert!((px - camera.project(&p).unwrap()).norm() < 1.0e-9);
                let d = dice.vector() * 1.0e-6;
                let moved = camera.project(&(p + d)).unwrap() - camera.project(&(p - d)).unwrap();
                assert!((moved * 0.5 - j * d).norm() < 1.0e-7 * j.norm().max(1.0) * 1.0e-2, "{moved} {}", j * d);

                let (on, ray) = (camera.numbers_with(&p), camera.ray(&px));
                let through = camera.ray_with(&ray);
                for i in 0..NUMBERS {
                    let step = if i < 4 { 1.0e-3 } else { 1.0e-6 };
                    let (mut more, mut less) = (camera, camera);
                    more.numbers[i] += step;
                    less.numbers[i] -= step;
                    let moved = (more.project(&p).unwrap() - less.project(&p).unwrap()) / (2.0 * step);
                    assert!((moved - on.column(i)).norm() < 1.0e-4 * (1.0 + moved.norm()), "{i} {moved} {}", on.column(i));
                    let turned = (more.ray(&px) - less.ray(&px)) / (2.0 * step);
                    assert!((turned.xy() - through.column(i)).norm() < 1.0e-4 * (1.0 + turned.norm()), "{i}");
                }
            }
        }
    }

    #[test]
    fn what_is_out_of_view_does_not_come_back() {
        let camera = Camera::plain(640, 480, [493.0, 491.6], [318.0, 242.4], [0.02, -0.03, 0.0, 0.0]);
        for angle in [55.0f64, 65.0, 75.0, 85.0] {
            assert!(camera.project(&V3::new(angle.to_radians().tan(), 0.0, 1.0)).is_none(), "{angle}");
        }
    }

    #[test]
    fn a_resized_camera_sees_the_same() {
        let camera = cameras()[0];
        let small = camera.resized(320, 240);
        let p = V3::new(0.3, -0.2, 1.4);
        let (a, b) = (camera.project(&p).unwrap(), small.project(&p).unwrap());
        assert!(((a + V2::repeat(0.5)) * 0.5 - V2::repeat(0.5) - b).norm() < 1.0e-9);
    }
}
