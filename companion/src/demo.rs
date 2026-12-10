//! Synthetic scene to test the whole path without VRChat: used by the
//! self-test and to generate a sample DNG to open in Camera Raw.

use crate::protocol::{Header, RawImage, field, flag, phase};

/// The same distance the prop's shader uses (`VRCAM_DEPTH_NEAR`).
pub const DEPTH_NEAR_M: f32 = 0.25;

pub fn header() -> Header {
    let mut h = Header { capture_id: 1, phase: phase::LATCHED, exposure_mode: 1, ..Header::default() };
    h.flags = flag::AF_LOCKED;
    h.floats[field::EXPOSURE_TIME] = 1.0 / 250.0;
    h.floats[field::F_NUMBER] = 2.8;
    h.floats[field::ISO] = 400.0;
    h.floats[field::FOCAL_LENGTH_MM] = 50.0;
    h.floats[field::FOCUS_DISTANCE_M] = 2.5;
    h.floats[field::SCENE_EV] = 12.0;
    h.floats[field::GAIN] = 1.0;
    // Noise at ISO 400 according to the prop's model: S = 3e-6 g, O = 4e-9 g², with g = ISO / 100.
    h.floats[field::NOISE_S] = 1.2e-5;
    h.floats[field::NOISE_O] = 6.4e-8;
    h.floats[field::DEPTH_NEAR_M] = DEPTH_NEAR_M;
    h.floats[field::DEPTH_FAR_M] = 0.0;
    h.floats[field::FWD_Z] = 1.0;
    h.floats[field::UP_Y] = 1.0;
    h.floats[field::SENSOR_WIDTH_MM] = 36.0;
    h.floats[field::EXPOSURE_ACTUAL_S] = 1.0 / 250.0;
    h.floats[field::FRAMES] = 1.0;
    h
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    /// Approximation to a normal distribution (sum of four uniforms).
    fn gauss(&mut self) -> f32 {
        (self.next() + self.next() + self.next() + self.next() - 2.0) * 1.732
    }
}

/// Distance in meters to its 16-bit value (inverse encoding, far = 65535).
pub fn encode_depth(distance_m: f32) -> u16 {
    ((1.0 - DEPTH_NEAR_M / distance_m.max(DEPTH_NEAR_M)) * 65535.0 + 0.5) as u16
}

/// Three spheres on a floor, with sky, sensor noise and depth.
/// `variant` changes the colors to tell one image from another.
pub fn image(width: usize, height: usize, variant: u32) -> RawImage {
    let mut img = RawImage::new(width, height);
    let mut rng = Rng(0x9E37_79B9 ^ variant.wrapping_mul(0x85EB_CA6B) | 1);
    let aspect = width as f32 / height as f32;
    // (center x, center y, distance, radius, linear color)
    let spheres: [(f32, f32, f32, f32, [f32; 3]); 3] = [
        (-0.55, 0.05, 1.2, 0.30, [0.60, 0.08, 0.06]),
        (0.05, -0.02, 2.5, 0.24, [0.10, 0.42, 0.12]),
        (0.60, -0.08, 6.0, 0.16, [0.08, 0.14, 0.62]),
    ];
    for y in 0..height {
        for x in 0..width {
            let u = ((x as f32 + 0.5) / width as f32 * 2.0 - 1.0) * aspect;
            let v = 1.0 - (y as f32 + 0.5) / height as f32 * 2.0;
            let (mut color, mut dist, mut sky) = if v > -0.25 {
                let t = (v + 0.25) / 1.25;
                ([0.25 + 0.30 * t, 0.38 + 0.30 * t, 0.62 + 0.30 * t], f32::INFINITY, true)
            } else {
                // Floor in perspective: the distance grows towards the horizon.
                let d = 0.9 / (-0.25 - v).max(0.01);
                let check = (((u * d * 1.5).floor() + (d * 1.5).floor()) as i32 & 1) as f32;
                let g = 0.10 + 0.12 * check;
                ([g, g * 0.95, g * 0.88], d.min(80.0), false)
            };
            for (cx, cy, sd, radius, base) in spheres {
                let (dx, dy) = (u - cx * aspect / 1.5, v - cy);
                let r2 = dx * dx + dy * dy;
                if r2 < radius * radius && sd < dist {
                    let nz = (1.0 - r2 / (radius * radius)).sqrt();
                    let light = (0.25 + 0.75 * (0.5 * nz + 0.4 * (dy / radius) - 0.3 * (dx / radius)).clamp(0.0, 1.0)).min(1.0);
                    let spec = (nz * 0.9 + dy / radius * 0.35 - dx / radius * 0.25).clamp(0.0, 1.0).powi(40) * 2.5;
                    let c = if variant % 2 == 0 { base } else { [base[2], base[0], base[1]] };
                    color = [c[0] * light + spec, c[1] * light + spec, c[2] * light + spec];
                    dist = sd - nz * radius * 0.5;
                    sky = false;
                }
            }
            let i = y * width + x;
            for c in 0..3 {
                let signal = color[c].max(0.0);
                let sigma = (8.0e-5 * signal + 3.6e-6f32).sqrt();
                let value = (signal + sigma * rng.gauss()).clamp(0.0, 1.0);
                img.rgb[i * 3 + c] = (value * 65535.0 + 0.5) as u16;
            }
            img.depth[i] = if sky { 65535 } else { encode_depth(dist) };
            img.sky[i] = if sky { 255 } else { 0 };
        }
    }
    img
}
