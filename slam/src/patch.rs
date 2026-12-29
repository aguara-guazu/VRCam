//! What a point looks like, and where that is in another image, to a fraction
//! of a pixel.

use crate::geometry::{M2, V2, longest};
use crate::image::{LEVELS, Pyramid, down, up};
use nalgebra::{Matrix4, Vector4};

/// Side of the square that is compared.
const SIDE: usize = 11;
const HALF: usize = SIDE / 2;
/// The same with a border, for the slopes.
const EDGE: usize = SIDE + 2;
/// Side of what is kept: enough to turn and stretch the square inside.
const KEPT: usize = 25;
const MIDDLE: usize = KEPT / 2;

/// How likely two pixels of the same thing are to differ, in gray levels: the
/// noise of the sensor and what the comparison does not model.
const NOISE: f32 = 5.0;
/// No place is known better than this, in pixels of the image it was found in.
const FINEST: f64 = 0.07;
/// What leaves a longer streak than this in an image, in pixels, is looked for in
/// a smaller one first; and beyond the second, only there.
const STREAK: f64 = 5.0;
const LONGEST: f64 = 9.0;

/// A point as it was seen in an image: the pixels around it, at every size.
#[derive(Clone, Debug)]
pub struct Look {
    pub px: V2,
    /// How far it went in that image while its light came in.
    pub streak: V2,
    /// Sizes whose pixels were all inside the image.
    pub sizes: usize,
    /// From the center of the kept square to the point itself.
    off: [[f32; 2]; LEVELS],
    pixels: Box<[[u8; KEPT * KEPT]; LEVELS]>,
}

impl Look {
    /// `None` when it is too close to the edge.
    pub fn take(pyramid: &Pyramid, px: V2, streak: V2) -> Option<Look> {
        let mut look = Look { px, streak, sizes: 0, off: [[0.0; 2]; LEVELS], pixels: Box::new([[0; KEPT * KEPT]; LEVELS]) };
        for (level, image) in pyramid.levels.iter().enumerate().take(LEVELS) {
            let at = down(&px, level);
            let (x, y) = (at.x.round() as isize - MIDDLE as isize, at.y.round() as isize - MIDDLE as isize);
            if level == 0 && !image.holds(at.x as f32, at.y as f32, (HALF + 2) as f32) {
                return None;
            }
            // Outside, the edge is repeated; the bigger sizes stand it.
            for j in 0..KEPT {
                let row = image.row((y + j as isize).clamp(0, image.height as isize - 1) as usize);
                for i in 0..KEPT {
                    look.pixels[level][j * KEPT + i] = row[(x + i as isize).clamp(0, image.width as isize - 1) as usize];
                }
            }
            look.off[level] = [(at.x - at.x.round()) as f32, (at.y - at.y.round()) as f32];
            look.sizes = level + 1;
        }
        Some(look)
    }

    /// The kept bytes, to be written somewhere.
    pub fn bytes(&self) -> impl Iterator<Item = &[u8]> {
        self.pixels[..self.sizes].iter().map(|p| p.as_slice())
    }

    pub const BYTES: usize = KEPT * KEPT;
    /// Side of each of the kept squares.
    pub const SIDE: usize = KEPT;

    /// The kept square of a size, and how far from its middle the point is.
    pub fn square(&self, level: usize) -> Option<(&[u8], [f32; 2])> {
        (level < self.sizes).then(|| (self.pixels[level].as_slice(), self.off[level]))
    }

    /// From what [`Look::bytes`] gave.
    pub fn from_bytes(px: V2, streak: V2, sizes: &[&[u8]]) -> Option<Look> {
        if sizes.is_empty() || sizes.len() > LEVELS {
            return None;
        }
        let mut look = Look { px, streak, sizes: sizes.len(), off: [[0.0; 2]; LEVELS], pixels: Box::new([[0; KEPT * KEPT]; LEVELS]) };
        for (level, bytes) in sizes.iter().enumerate() {
            look.pixels[level].copy_from_slice(bytes.get(..Self::BYTES)?);
            let at = down(&px, level);
            look.off[level] = [(at.x - at.x.round()) as f32, (at.y - at.y.round()) as f32];
        }
        Some(look)
    }

    /// The square as it would be seen through `warp`, which takes steps of the
    /// other image to steps of this one, both at `level` of the look, if it left
    /// `streak` in the other one.
    fn seen_through(&self, warp: &[[f32; 2]; 2], level: usize, streak: [f32; 2]) -> Option<[f32; EDGE * EDGE]> {
        let pixels = &self.pixels[level];
        let center = [MIDDLE as f32 + self.off[level][0], MIDDLE as f32 + self.off[level][1]];
        let gone = [warp[0][0] * streak[0] + warp[0][1] * streak[1], warp[1][0] * streak[0] + warp[1][1] * streak[1]];
        let reach = (EDGE / 2) as f32;
        let most = (KEPT - 1) as f32 - 1.0e-3;
        for (i, middle) in center.iter().enumerate() {
            let far = reach * (warp[i][0].abs() + warp[i][1].abs()) + 0.5 * gone[i].abs();
            if middle - far < 0.0 || middle + far > most {
                return None;
            }
        }
        // It was in all these places for as long.
        let places = (gone[0].hypot(gone[1]) + 0.3).ceil().max(1.0) as usize;
        let mut out = [0.0; EDGE * EDGE];
        for place in 0..places {
            let part = (place as f32 + 0.5) / places as f32 - 0.5;
            let center = [center[0] + gone[0] * part, center[1] + gone[1] * part];
            for (j, line) in out.chunks_exact_mut(EDGE).enumerate() {
                let y = j as f32 - reach;
                for (i, value) in line.iter_mut().enumerate() {
                    let x = i as f32 - reach;
                    let u = center[0] + warp[0][0] * x + warp[0][1] * y;
                    let v = center[1] + warp[1][0] * x + warp[1][1] * y;
                    let (iu, iv) = (u as usize, v as usize);
                    let (fu, fv) = (u - iu as f32, v - iv as f32);
                    let k = iv * KEPT + iu;
                    let (a, b) = (&pixels[k..k + 2], &pixels[k + KEPT..k + KEPT + 2]);
                    let top = a[0] as f32 + (a[1] as f32 - a[0] as f32) * fu;
                    let bottom = b[0] as f32 + (b[1] as f32 - b[0] as f32) * fu;
                    *value += top + (bottom - top) * fv;
                }
            }
        }
        if places > 1 {
            out.iter_mut().for_each(|v| *v /= places as f32);
        }
        Some(out)
    }
}

/// Where a point was found.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub px: V2,
    /// How well each direction is known: the inverse of the covariance, in pixels.
    pub trust: M2,
    /// How much the two looks are alike, up to 1.
    pub alike: f32,
}

/// What does not change while the square is moved over the other image.
struct Template {
    /// Without its mean.
    values: [f32; SIDE * SIDE],
    dx: [f32; SIDE * SIDE],
    dy: [f32; SIDE * SIDE],
    inverse: Matrix4<f32>,
    /// What the slopes say about the place, once brightness and contrast are taken out.
    place: nalgebra::Matrix2<f32>,
}

impl Template {
    fn new(edge: &[f32; EDGE * EDGE]) -> Option<Template> {
        let mut t = Template {
            values: [0.0; SIDE * SIDE],
            dx: [0.0; SIDE * SIDE],
            dy: [0.0; SIDE * SIDE],
            inverse: Matrix4::zeros(),
            place: nalgebra::Matrix2::zeros(),
        };
        let mut mean = 0.0;
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (k, e) = (j * SIDE + i, (j + 1) * EDGE + i + 1);
                t.values[k] = edge[e];
                t.dx[k] = (edge[e + 1] - edge[e - 1]) * 0.5;
                t.dy[k] = (edge[e + EDGE] - edge[e - EDGE]) * 0.5;
                mean += edge[e];
            }
        }
        mean /= (SIDE * SIDE) as f32;
        t.values.iter_mut().for_each(|v| *v -= mean);
        let ones = [1.0f32; SIDE * SIDE];
        let columns = [&t.dx, &t.dy, &t.values, &ones];
        let mut h = Matrix4::<f32>::zeros();
        for i in 0..4 {
            for j in i..4 {
                h[(i, j)] = dot(columns[i], columns[j]);
                h[(j, i)] = h[(i, j)];
            }
        }
        // Something flat looks the same everywhere.
        if h[(2, 2)] < 2.0 * (SIDE * SIDE) as f32 {
            return None;
        }
        t.inverse = h.try_inverse()?;
        t.place = t.inverse.fixed_view::<2, 2>(0, 0).into_owned().try_inverse()?;
        Some(t)
    }
}

fn dot(a: &[f32; SIDE * SIDE], b: &[f32; SIDE * SIDE]) -> f32 {
    let mut sums = [0.0f32; 8];
    let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = a8.remainder().iter().zip(b8.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in a8.zip(b8) {
        for i in 0..8 {
            sums[i] += x[i] * y[i];
        }
    }
    sums.iter().sum::<f32>() + rest
}

/// Looks for a point near `guess`. `warp` takes steps in this image to steps in
/// the one of the look; `top` is the size to start with: each one more doubles
/// how far the guess may be. `streak` is how far it goes in this image while the
/// light comes in.
pub fn find(look: &Look, warp: &M2, pyramid: &Pyramid, guess: V2, top: usize, streak: &V2) -> Option<Found> {
    let size = warp.determinant().abs().sqrt();
    if !(0.12..8.0).contains(&size) {
        return None;
    }
    // Seen from nearer than the look, the full image has nothing more to say.
    let finest = (-size.log2()).round().max(0.0) as usize;
    // The look may have a streak too: what it lacks. What it has too much of cannot
    // be taken away.
    let theirs = warp.try_inverse()? * look.streak;
    let more = longest(&(streak * streak.transpose() - theirs * theirs.transpose()));
    let top = top.max((more.norm() / STREAK).log2().ceil().max(0.0) as usize);
    let mut at = guess;
    let mut best: Option<Found> = None;
    for level in (finest..=top.max(finest).min(pyramid.levels.len() - 1)).rev() {
        // The size of the look that has the pixels most alike.
        let theirs = (level as f64 + size.log2()).round().max(0.0) as usize;
        if theirs >= look.sizes {
            continue;
        }
        let more = more / (1u32 << level) as f64;
        if more.norm() > LONGEST {
            continue;
        }
        let scale = 2.0f64.powi(level as i32 - theirs as i32);
        let w = [[(warp[(0, 0)] * scale) as f32, (warp[(0, 1)] * scale) as f32], [(warp[(1, 0)] * scale) as f32, (warp[(1, 1)] * scale) as f32]];
        let Some(template) = look.seen_through(&w, theirs, [more.x as f32, more.y as f32]).and_then(|edge| Template::new(&edge)) else { continue };
        let Some((px, trust, alike)) = slide(&template, pyramid, level, at) else {
            // Without the coarse sizes, the fine ones may still do it from the guess.
            if best.is_some() {
                break;
            }
            continue;
        };
        // A fine size that goes elsewhere found something else.
        if best.is_some_and(|b| (px - b.px).norm() > 1.5 * (1u32 << (level + 1)) as f64 || alike < b.alike - 0.25) {
            break;
        }
        let found = Found { px, trust, alike };
        // With the image moved, the fine sizes say less than the coarse ones.
        if best.is_none_or(|b| trust.determinant() > b.trust.determinant()) {
            best = Some(found);
        }
        at = px;
    }
    best
}

/// Moves the square until it matches. In pixels of the full image.
fn slide(t: &Template, pyramid: &Pyramid, level: usize, guess: V2) -> Option<(V2, M2, f32)> {
    let image = &pyramid.levels[level];
    let start = down(&guess, level);
    let (mut x, mut y) = (start.x as f32, start.y as f32);
    let (mut gain, mut offset) = (1.0f32, f32::NAN);
    let mut seen = [0.0f32; SIDE * SIDE];
    let mut miss = [0.0f32; SIDE * SIDE];
    let mut settled = false;
    let mut left = 0.0;
    for _ in 0..12 {
        if !image.holds(x, y, HALF as f32 + 0.01) || (x - start.x as f32).abs().max((y - start.y as f32).abs()) > 6.0 {
            return None;
        }
        // The same fraction of a pixel for the whole square.
        let (left_x, top_y) = (x - HALF as f32, y - HALF as f32);
        let (ix, iy) = (left_x as usize, top_y as usize);
        let (fx, fy) = (left_x - ix as f32, top_y - iy as f32);
        let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        for (j, line) in seen.chunks_exact_mut(SIDE).enumerate() {
            let k = (iy + j) * image.width + ix;
            let (a, b) = (&image.data[k..k + SIDE + 1], &image.data[k + image.width..k + image.width + SIDE + 1]);
            for i in 0..SIDE {
                line[i] = w[0] * a[i] as f32 + w[1] * a[i + 1] as f32 + w[2] * b[i] as f32 + w[3] * b[i + 1] as f32;
            }
        }
        if offset.is_nan() {
            offset = seen.iter().sum::<f32>() / (SIDE * SIDE) as f32;
        }
        let mut sum = 0.0;
        for i in 0..SIDE * SIDE {
            miss[i] = seen[i] - gain * t.values[i] - offset;
            sum += miss[i];
        }
        let step = t.inverse * Vector4::new(dot(&t.dx, &miss), dot(&t.dy, &miss), dot(&t.values, &miss), sum);
        // The slopes of this image are those of the template times the contrast.
        let (dx, dy) = (-step[0] / gain, -step[1] / gain);
        gain = (gain + step[2]).clamp(0.2, 5.0);
        offset += step[3];
        if !dx.is_finite() || !dy.is_finite() {
            return None;
        }
        x += dx.clamp(-1.5, 1.5);
        y += dy.clamp(-1.5, 1.5);
        left = dot(&miss, &miss);
        if dx * dx + dy * dy < 0.0004 {
            settled = true;
            break;
        }
    }
    if !settled {
        return None;
    }
    let count = (SIDE * SIDE) as f32;
    let mean = seen.iter().sum::<f32>() / count;
    let spread = dot(&seen, &seen) - count * mean * mean;
    let alike = (1.0 - left / spread.max(1.0)).max(0.0).sqrt();
    if gain <= 0.21 || alike < 0.6 {
        return None;
    }
    // What the slopes allow to know, given how much the pixels differ.
    let noise = (left / (count - 4.0)).max(NOISE * NOISE);
    let scale = (1u32 << level) as f64;
    let trust = t.place.cast::<f64>() * (gain * gain / noise) as f64 / (scale * scale);
    let blur = trust.try_inverse()? + M2::identity() * (FINEST * scale).powi(2);
    Some((up(&V2::new(x as f64, y as f64), level), blur.try_inverse()?, alike))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Dice, V3};
    use crate::image::{Cells, Image, corners};
    use crate::sim::Scenery;

    /// A texture that can be asked for anywhere.
    pub fn texture(x: f64, y: f64) -> f64 {
        let waves = [(0.31, 0.12, 40.0), (-0.17, 0.42, 30.0), (0.07, -0.23, 35.0), (0.55, 0.51, 12.0), (0.9, -0.4, 6.0)];
        128.0 + waves.iter().enumerate().map(|(i, (a, b, h))| h * (a * x + b * y + i as f64).sin()).sum::<f64>()
    }

    fn drawn(f: impl Fn(f64, f64) -> (f64, f64), gain: f64, noise: f64, dice: &mut Dice) -> Pyramid {
        let mut image = Image::new(240, 200);
        for y in 0..200 {
            for x in 0..240 {
                let (u, v) = f(x as f64, y as f64);
                image.data[y * 240 + x] = ((texture(u, v) - 128.0) * gain + 120.0 + dice.normal() * noise).round().clamp(0.0, 255.0) as u8;
            }
        }
        Pyramid::new(image)
    }

    #[test]
    fn points_are_found_to_a_fraction_of_a_pixel() {
        let mut dice = Dice::new(5);
        let base = drawn(|x, y| (x, y), 1.0, 1.5, &mut dice);
        // Turned, stretched, moved, with another light.
        let (angle, size) = (0.35f64, 1.12);
        let (s, c) = angle.sin_cos();
        let warp = M2::new(c, -s, s, c) * size;
        let shift = V2::new(20.0, -12.0);
        let other = drawn(
            |x, y| {
                let p = warp * V2::new(x, y) + shift;
                (p.x, p.y)
            },
            0.8,
            1.5,
            &mut dice,
        );
        let back = warp.try_inverse().unwrap();
        let (mut errors, mut expected) = (Vec::new(), Vec::new());
        for i in 0..60 {
            let px = V2::new(60.0 + (i % 10) as f64 * 11.0, 60.0 + (i / 10) as f64 * 13.0);
            let truth = back * (px - shift);
            if !(30.0..210.0).contains(&truth.x) || !(30.0..170.0).contains(&truth.y) {
                continue;
            }
            let look = Look::take(&base, px, V2::zeros()).unwrap();
            let guess = truth + V2::new(dice.normal(), dice.normal()) * 2.0;
            if let Some(found) = find(&look, &warp, &other, guess, 3, &V2::zeros()) {
                let miss = found.px - truth;
                errors.push(miss.norm());
                expected.push((miss.transpose() * found.trust * miss)[(0, 0)]);
            }
        }
        assert!(errors.len() > 25, "{}", errors.len());
        errors.sort_by(f64::total_cmp);
        println!("median {:.3} px, 90 % {:.3}, chi² {:.2}", errors[errors.len() / 2], errors[errors.len() * 9 / 10], expected.iter().sum::<f64>() / expected.len() as f64);
        assert!(errors[errors.len() / 2] < 0.1);
        assert!(errors[errors.len() * 9 / 10] < 0.25);
    }

    /// Looks for points of a room, from some pixels away, in an image taken while
    /// the phone turned: `told` is the streak that is said to have been left. Says
    /// which part of them was found, and the median and the worst of their errors.
    fn in_a_room(streak: V2, told: V2, off: f64) -> (f64, f64, f64) {
        let (width, height) = (320, 240);
        let scenery = Scenery::new(3);
        let light = |x: f64, y: f64| scenery.light(&V3::new(0.0, 0.0, 1.4), &V3::new(1.0, (160.0 - x) / 320.0, (120.0 - y) / 320.0)) as f64;
        let mut dice = Dice::new(9);
        let mut taken = |streak: V2| {
            let mut image = Image::new(width, height);
            let places = streak.norm().ceil().max(1.0) as usize;
            for (i, value) in image.data.iter_mut().enumerate() {
                let (x, y) = ((i % width) as f64, (i / width) as f64);
                let sum: f64 = (0..places).map(|k| streak * ((k as f64 + 0.5) / places as f64 - 0.5)).map(|by| light(x - by.x, y - by.y)).sum();
                *value = (sum / places as f64 + dice.normal() * 2.0).round().clamp(0.0, 255.0) as u8;
            }
            Pyramid::new(image)
        };
        let (still, moved) = (taken(V2::zeros()), taken(streak));
        let cells = Cells::new(width, height, 24);
        let places: Vec<V2> = corners(&still.levels[0], &cells, &vec![false; cells.count()], 3.0).iter().map(|c| c.px).filter(|p| still.levels[0].holds(p.x as f32, p.y as f32, 40.0)).collect();
        let mut dice = Dice::new(10);
        let mut errors: Vec<f64> = places
            .iter()
            .filter_map(|px| {
                let look = Look::take(&still, *px, V2::zeros())?;
                let guess = px + V2::new(dice.normal(), dice.normal()) * off;
                find(&look, &M2::identity(), &moved, guess, 1, &told).map(|f| (f.px - px).norm())
            })
            .collect();
        errors.sort_by(f64::total_cmp);
        assert!(places.len() > 40);
        (errors.len() as f64 / places.len() as f64, errors.get(errors.len() / 2).copied().unwrap_or(9.0), errors.last().copied().unwrap_or(9.0))
    }

    #[test]
    fn hardly_any_point_is_missed() {
        for off in [0.0, 0.5, 1.5] {
            let (part, median, worst) = in_a_room(V2::zeros(), V2::zeros(), off);
            println!("{off} px away: {:.0} %, median {median:.3} px, worst {worst:.2}", part * 100.0);
            assert!(part > 0.97 && median < 0.05 && worst < 0.5);
        }
    }

    #[test]
    fn a_streak_does_not_hide_a_point() {
        let along = V2::new(0.6, 0.8);
        for size in [4.0, 12.0, 24.0] {
            let streak = along * size;
            let (without, with) = (in_a_room(streak, V2::zeros(), 1.0), in_a_room(streak, streak, 1.0));
            println!("{size} px: {:.0} %, median {:.2} px; told, {:.0} %, median {:.2}, worst {:.2}", without.0 * 100.0, without.1, with.0 * 100.0, with.1, with.2);
            assert!(with.0 > 0.9 && with.1 < 0.12 && with.2 < 1.5);
        }
        // Nobody told it that the phone was turning.
        assert!(in_a_room(along * 24.0, V2::zeros(), 1.0).0 < 0.3);
    }

    #[test]
    fn what_is_not_there_is_not_found() {
        let mut dice = Dice::new(6);
        let base = drawn(|x, y| (x, y), 1.0, 1.0, &mut dice);
        let other = drawn(|x, y| (y * 1.7 + 900.0, x * 0.6 - 400.0), 1.0, 1.0, &mut dice);
        let wrong = (0..50)
            .filter(|i| {
                let px = V2::new(50.0 + (i % 10) as f64 * 14.0, 50.0 + (i / 10) as f64 * 20.0);
                let look = Look::take(&base, px, V2::zeros()).unwrap();
                find(&look, &M2::identity(), &other, px, 2, &V2::zeros()).is_some_and(|f| f.alike > 0.9)
            })
            .count();
        assert!(wrong <= 3, "{wrong}");
    }
}
