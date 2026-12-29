//! Finds out where the phone is in a room it knows, from one image and which way
//! is down. For when it begins, and for when it gets lost.
//!
//! Each point has some tags: 256 comparisons of the light around it, turned the
//! way the light itself says, that change little from one image to another. Two
//! points with alike tags are likely the same, and two pairs of them are enough
//! to know the place. Many are tried, and the one that explains the most is kept.

use crate::bundle::{Node, Rig};
use crate::filter::{Filter, Seen, State};
use crate::geometry::{Dice, M2, M3, Nanos, Pose, V2, V3, yaw};
use crate::hands::shared;
use crate::image::{Cells, Pyramid, corners};
use crate::map::{Map, PointId};
use crate::motion::Noise;
use crate::patch::Look;
use std::sync::{Arc, OnceLock};

type Tag = [u64; 4];

/// Side of the square that a tag looks at, and its middle.
const SIDE: usize = Look::SIDE;
const MIDDLE: f32 = (SIDE / 2) as f32;
/// Bits that two tags of the same point can differ in, at most.
const APART: u32 = 70;
/// The next best has to be this much worse, unless it is a point next to it, in
/// meters: a map has some of the same corner twice, and either of them will do.
const CLEAR: f32 = 0.95;
const BESIDE: f64 = 0.06;
/// Squares of the image with one corner each, in pixels, at two sizes of it.
const CELLS: [usize; 2] = [14, 12];
/// Radians that a point can be off in the first tries, because what is known of
/// which way is down is not exact; and when that does not do, because the phone
/// was moving and it was hard to tell.
const LOOSE: [f64; 2] = [0.025, 0.07];
/// Points that have to agree. A few could do it by chance: who asks still has to
/// look for the rest of what should be seen from there. With the second number,
/// nothing else has to be tried.
const ENOUGH: usize = 9;
const PLENTY: usize = 30;
/// Two of them say little when they are next to each other: the cosine of 5 degrees.
const NEXT: f64 = 0.996;
/// The times that it is found out better.
const ROUNDS: usize = 4;

/// The places that are compared: 256 pairs, inside a circle.
fn pairs() -> &'static [[f32; 4]; 256] {
    static PAIRS: OnceLock<[[f32; 4]; 256]> = OnceLock::new();
    PAIRS.get_or_init(|| {
        let mut dice = Dice::new(256);
        std::array::from_fn(|_| {
            let mut place = || loop {
                let (x, y) = (dice.normal() * 4.5, dice.normal() * 4.5);
                if x.hypot(y) < MIDDLE as f64 - 2.0 {
                    return (x as f32, y as f32);
                }
            };
            let (a, b) = (place(), place());
            [a.0, a.1, b.0, b.1]
        })
    })
}

/// The tag of a square, seen `zoom` times larger than it is.
fn tag(pixels: &[u8], off: [f32; 2], zoom: f32) -> Option<Tag> {
    // Smoothed: a single pixel says little.
    let mut soft = [0.0f32; SIDE * SIDE];
    let mut rows = [0.0f32; SIDE * SIDE];
    let at = |i: isize| i.clamp(0, SIDE as isize - 1) as usize;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let p = |d: isize| pixels[y * SIDE + at(x as isize + d)] as f32;
            rows[y * SIDE + x] = p(-2) + p(2) + 4.0 * (p(-1) + p(1)) + 6.0 * p(0);
        }
    }
    for y in 0..SIDE {
        for x in 0..SIDE {
            let p = |d: isize| rows[at(y as isize + d) * SIDE + x];
            soft[y * SIDE + x] = p(-2) + p(2) + 4.0 * (p(-1) + p(1)) + 6.0 * p(0);
        }
    }
    let (cx, cy) = (MIDDLE + off[0], MIDDLE + off[1]);
    // Towards where there is more light.
    let reach = (MIDDLE - 1.0) * zoom;
    let (mut mx, mut my) = (0.0f32, 0.0f32);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            if dx * dx + dy * dy <= reach * reach {
                mx += dx * soft[y * SIDE + x];
                my += dy * soft[y * SIDE + x];
            }
        }
    }
    let size = mx.hypot(my);
    if size < 1.0 {
        return None;
    }
    let (c, s) = (mx / size * zoom, my / size * zoom);
    let value = |x: f32, y: f32| {
        let (u, v) = (cx + c * x - s * y, cy + s * x + c * y);
        soft[(v + 0.5) as usize * SIDE + (u + 0.5) as usize]
    };
    let mut tag = [0u64; 4];
    for (i, [ax, ay, bx, by]) in pairs().iter().enumerate() {
        if value(*ax, *ay) < value(*bx, *by) {
            tag[i / 64] |= 1 << (i % 64);
        }
    }
    Some(tag)
}

fn apart(a: &Tag, b: &Tag) -> u32 {
    (a[0] ^ b[0]).count_ones() + (a[1] ^ b[1]).count_ones() + (a[2] ^ b[2]).count_ones() + (a[3] ^ b[3]).count_ones()
}

/// The tags that are compared at a time: many alike steps in a row go faster.
const ROW: usize = 32;

/// The tags of the points of a map.
#[derive(Clone, Debug, Default)]
pub struct Places {
    tags: Vec<Tag>,
    /// The point of each tag.
    of: Vec<u32>,
    points: Vec<(PointId, V3)>,
}

/// A place that was found.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub pose: Pose,
    /// Points that were taken for others, or not, and those that agree with it.
    pub tried: usize,
    pub good: usize,
}

impl Places {
    /// Of the points of a map that are well known, as they looked in up to three
    /// images.
    pub fn of(map: &Map) -> Places {
        let mut places = Places::default();
        let mut all: Vec<(u32, &Arc<Look>)> = Vec::new();
        for (id, point) in map.points.iter().filter(|(_, p)| p.settled()) {
            all.extend(point.faces.iter().take(3).map(|face| (places.points.len() as u32, &face.look)));
            places.points.push((*id, point.at));
        }
        // From as near as it was seen to four times as far.
        let tags = shared(&all, 200, |(_, look)| {
            [(0, 1.0), (1, 0.7), (1, 1.0), (2, 0.7), (2, 1.0)].map(|(level, zoom)| look.square(level).and_then(|(pixels, off)| tag(pixels, off, zoom)))
        });
        for ((index, _), tags) in all.iter().zip(tags) {
            for tag in tags.into_iter().flatten() {
                places.tags.push(tag);
                places.of.push(*index);
            }
        }
        places
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Pixels of an image, and the points that they look like.
    fn matches(&self, pyramid: &Pyramid) -> Vec<(V2, usize)> {
        let image = &pyramid.levels[0];
        let mut places: Vec<V2> = Vec::new();
        for (level, size) in CELLS.into_iter().enumerate() {
            let Some(image) = pyramid.levels.get(level) else { continue };
            let cells = Cells::new(image.width, image.height, size);
            places.extend(corners(image, &cells, &vec![false; cells.count()], 4.0).iter().map(|c| crate::image::up(&c.px, level)));
        }
        let found = shared(&places, 50, |px| {
            if !image.holds(px.x as f32, px.y as f32, 9.0) {
                return None;
            }
            let look = Look::take(pyramid, *px, V2::zeros())?;
            // All that is about as alike as the best one, at any of its sizes.
            let limit = |least: u32| (least as f32 / CLEAR) as u32;
            let mut least = APART;
            let mut close: Vec<(u32, u32)> = Vec::new();
            for level in 0..3 {
                let Some(mine) = look.square(level).and_then(|(pixels, off)| tag(pixels, off, 1.0)) else { continue };
                for (tags, of) in self.tags.chunks(ROW).zip(self.of.chunks(ROW)) {
                    let mut far = [u32::MAX; ROW];
                    for (far, tag) in far.iter_mut().zip(tags) {
                        *far = apart(&mine, tag);
                    }
                    let most = limit(least);
                    if far.iter().fold(u32::MAX, |a, b| a.min(*b)) > most {
                        continue;
                    }
                    for (far, of) in far.into_iter().zip(of).filter(|(far, _)| *far <= most) {
                        close.push((far, *of));
                        least = least.min(far);
                    }
                }
            }
            let (least, of) = *close.iter().min()?;
            let at = |of: u32| self.points[of as usize].1;
            let sure = close.iter().all(|(far, other)| *far > limit(least) || (at(*other) - at(of)).norm() < BESIDE);
            (least <= APART && sure).then_some((*px, of as usize))
        });
        found.into_iter().flatten().collect()
    }

    /// Where the phone is. What `node` says of how it is leaning has to be about
    /// right; where it is and where it faces, not.
    pub fn find(&self, rig: &Rig, node: &Node, pyramid: &Pyramid) -> Option<Found> {
        let matches = self.matches(pyramid);
        if matches.len() < ENOUGH {
            return None;
        }
        // Without moving, but turning: the rays of the camera for each pixel.
        let node = Node { pose: Pose::new(node.pose.turn, V3::zeros()), speed: V3::zeros(), push: V3::zeros(), ..*node };
        let rays: Vec<(V3, V3)> = matches.iter().map(|(px, i)| ((node.eye(rig, rig.part(px)).turn * rig.camera.ray(px)).normalize(), self.points[*i].1)).collect();
        let mut best: Option<Found> = None;
        for loose in LOOSE {
            if let Some(found) = suppose(&rays, loose).and_then(|(angle, eye)| settle(rig, &node, &matches, &rays, angle, eye, loose)) {
                if best.is_none_or(|b| found.good > b.good) {
                    best = Some(found);
                }
                if found.good >= PLENTY || found.good * 2 > matches.len() {
                    break;
                }
            }
        }
        best
    }
}

/// The turn around the vertical and the place of the camera that explain the most
/// points, of many that two of them say.
fn suppose(rays: &[(V3, V3)], loose: f64) -> Option<(f64, V3)> {
    let mut dice = Dice::new(77);
    let mut best = (0, 0.0, V3::zeros());
    let (mut tries, mut done) = (3000, 0);
    while done < tries {
        done += 1;
        let (a, b) = (&rays[dice.below(rays.len())], &rays[dice.below(rays.len())]);
        if a.1 == b.1 || a.0.dot(&b.0) > NEXT {
            continue;
        }
        for (angle, eye) in from_two(a, b).into_iter().flatten() {
            let turn = yaw(angle);
            let count = rays.iter().filter(|(ray, at)| agrees(&turn, &eye, ray, at, loose)).count();
            if count > best.0 {
                best = (count, angle, eye);
                // As many tries as it takes to be almost sure that two good
                // ones were taken together.
                let part = (count as f64 / rays.len() as f64).powi(2);
                tries = tries.min((-6.0 / (1.0 - part).max(1.0e-9).ln()).ceil().max(50.0) as usize);
            }
        }
    }
    (best.0 >= ENOUGH).then_some((best.1, best.2))
}

/// From about there, the place that all of it says, and also how it is leaning. The
/// better it is known, the more points agree, and they say it better.
fn settle(rig: &Rig, node: &Node, matches: &[(V2, usize)], rays: &[(V3, V3)], angle: f64, eye: V3, loose: f64) -> Option<Found> {
    let turn = yaw(angle);
    let full = turn * node.pose.turn;
    let start = State { t: 0 as Nanos, pose: Pose::new(full, eye - full * rig.mount.at), speed: V3::zeros(), gyro_off: V3::zeros(), accel_off: V3::zeros() };
    let mut good: Vec<usize> = (0..rays.len()).filter(|i| agrees(&turn, &eye, &rays[*i].0, &rays[*i].1, loose)).collect();
    let (mut now, mut agree) = (start, 0);
    for _ in 0..ROUNDS {
        if good.len() < ENOUGH {
            return None;
        }
        let seen: Vec<Seen> = good.iter().map(|i| Seen { at: rays[*i].1, vague: V3::zeros(), px: matches[*i].0, trust: M2::identity() / 4.0, weight: 1.0 }).collect();
        // What it knew of itself does not count twice.
        let mut filter = Filter::new(start, [2.0 * loose, 0.5, 0.05, 1.0e-6, 1.0e-6], Noise::default(), rig.gravity);
        filter.now = now;
        let odd = filter.correct(rig, &Node { pose: now.pose, ..*node }, &seen);
        now = filter.now;
        agree = odd.iter().filter(|o| **o < 9.0).count();
        let there = Node { pose: now.pose, ..*node };
        let far = LOOSE[0] * rig.camera.focal();
        good = (0..rays.len()).filter(|i| there.glimpse(rig, &rays[*i].1).is_some_and(|g| (g.px - matches[*i].0).norm() < far)).collect();
    }
    (agree >= ENOUGH).then_some(Found { pose: now.pose, tried: matches.len(), good: agree })
}

fn agrees(turn: &M3, eye: &V3, ray: &V3, at: &V3, loose: f64) -> bool {
    let to = at - eye;
    let ray = turn * ray;
    let along = ray.dot(&to);
    along > 0.05 && ray.cross(&to).norm_squared() < (loose * along).powi(2)
}

/// Where a camera is, and how much it is turned around the vertical, to see two
/// points along two rays: there may be two answers.
fn from_two(a: &(V3, V3), b: &(V3, V3)) -> [Option<(f64, V3)>; 2] {
    let ((r, p), (s, q)) = (a, b);
    let gap = p - q;
    // The distances along the rays, x and y, have to leave between the ends what
    // there is between the points: first in height, which gives a line of them.
    let size = r.z * r.z + s.z * s.z;
    if size < 1.0e-5 {
        return [None; 2];
    }
    let (x0, y0) = (gap.z * r.z / size, -gap.z * s.z / size);
    let (dx, dy) = (s.z / size.sqrt(), r.z / size.sqrt());
    let (from, by) = (r * x0 - s * y0, r * dx - s * dy);
    // And then in length.
    let (aa, bb, cc) = (by.norm_squared(), from.dot(&by), from.norm_squared() - gap.norm_squared());
    let inside = bb * bb - aa * cc;
    if aa < 1.0e-9 || inside < 0.0 {
        return [None; 2];
    }
    [-1.0, 1.0].map(|sign| {
        let along = (-bb + sign * inside.sqrt()) / aa;
        let (x, y) = (x0 + dx * along, y0 + dy * along);
        if !(0.05..25.0).contains(&x) || !(0.05..25.0).contains(&y) {
            return None;
        }
        let seen = from + by * along;
        if seen.xy().norm() < 1.0e-3 {
            return None;
        }
        let angle = gap.y.atan2(gap.x) - seen.y.atan2(seen.x);
        Some((angle, p - yaw(angle) * r * x))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::exp;

    #[test]
    fn two_points_are_enough() {
        let mut dice = Dice::new(3);
        let mut found = 0;
        for _ in 0..200 {
            let (angle, eye) = (dice.unit() * 6.0 - 3.0, dice.vector());
            let points = [dice.vector() * 2.0, dice.vector() * 2.0];
            let seen = points.map(|p| ((yaw(angle).transpose() * (p - eye)).normalize(), p));
            let best = from_two(&seen[0], &seen[1]).into_iter().flatten().map(|(a, e)| (exp(&(V3::z() * (a - angle))) - M3::identity()).norm() + (e - eye).norm()).fold(f64::MAX, f64::min);
            found += (best < 1.0e-6) as usize;
        }
        assert!(found > 190, "{found}");
    }

    #[test]
    fn tags_stand_a_turn_and_another_light() {
        // Blots of light, that say which way they are turned.
        let mut dice = Dice::new(5);
        let blots: Vec<(f64, f64, f64, f64)> = (0..900).map(|_| (dice.unit() * 200.0, dice.unit() * 200.0, dice.normal() * 40.0, 1.5 + dice.unit() * 3.0)).collect();
        let light = |x: f64, y: f64| 128.0 + blots.iter().map(|(a, b, h, r)| h * (-((x - a).powi(2) + (y - b).powi(2)) / (2.0 * r * r)).exp()).sum::<f64>();
        let square = |x: f64, y: f64, angle: f64, gain: f64, dice: &mut Dice| -> Vec<u8> {
            let (s, c) = angle.sin_cos();
            (0..SIDE * SIDE)
                .map(|i| {
                    let (u, v) = ((i % SIDE) as f64 - MIDDLE as f64, (i / SIDE) as f64 - MIDDLE as f64);
                    ((light(x + c * u - s * v, y + s * u + c * v) - 128.0) * gain + 110.0 + dice.normal() * 2.0).clamp(0.0, 255.0) as u8
                })
                .collect()
        };
        let places: Vec<(f64, f64)> = (0..40).map(|_| (30.0 + dice.unit() * 140.0, 30.0 + dice.unit() * 140.0)).collect();
        let tags = |angle: f64, gain: f64, dice: &mut Dice| -> Vec<Tag> { places.iter().map(|(x, y)| tag(&square(*x, *y, angle, gain, dice), [0.0; 2], 1.0).unwrap()).collect() };
        let (a, b) = (tags(0.0, 1.0, &mut dice), tags(1.1, 0.7, &mut dice));
        let right = a.iter().enumerate().filter(|(i, t)| (0..b.len()).min_by_key(|j| apart(t, &b[*j])) == Some(*i)).count();
        assert!(right >= 34, "{right} of {}", a.len());
    }
}
