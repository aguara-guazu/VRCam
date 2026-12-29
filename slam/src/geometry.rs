//! Turns, poses and the small matrices everything else is made of.

use nalgebra::{Matrix2, Matrix3, SMatrix, SVector, Vector2, Vector3};

pub type V2 = Vector2<f64>;
pub type V3 = Vector3<f64>;
pub type M2 = Matrix2<f64>;
pub type M3 = Matrix3<f64>;
pub type M23 = SMatrix<f64, 2, 3>;
pub type M26 = SMatrix<f64, 2, 6>;
pub type V6 = SVector<f64, 6>;

/// Nanoseconds, in the clock of the motion sensors.
pub type Nanos = i64;

/// The longest side of a symmetric matrix, as the `v` whose `v vᵀ` it would be:
/// nothing when what was taken away from it was more than what there was.
pub fn longest(m: &M2) -> V2 {
    let (half, side) = ((m[(0, 0)] - m[(1, 1)]) * 0.5, m[(0, 1)]);
    let size = (m[(0, 0)] + m[(1, 1)]) * 0.5 + half.hypot(side);
    let (s, c) = (0.5 * side.atan2(half)).sin_cos();
    V2::new(c, s) * size.max(0.0).sqrt()
}

/// Seconds from `from` to `to`.
pub fn seconds(from: Nanos, to: Nanos) -> f64 {
    (to - from) as f64 * 1.0e-9
}

pub fn nanos(seconds: f64) -> Nanos {
    (seconds * 1.0e9).round() as Nanos
}

/// The matrix that does `v ×`.
pub fn hat(v: &V3) -> M3 {
    M3::new(0.0, -v.z, v.y, v.z, 0.0, -v.x, -v.y, v.x, 0.0)
}

/// The turn of `v` radians around its own direction.
pub fn exp(v: &V3) -> M3 {
    let square = v.norm_squared();
    let (a, b) = if square < 1.0e-8 {
        (1.0 - square / 6.0, 0.5 - square / 24.0)
    } else {
        let angle = square.sqrt();
        (angle.sin() / angle, (1.0 - angle.cos()) / square)
    };
    let h = hat(v);
    M3::identity() + h * a + h * h * b
}

/// The inverse of [`exp`].
pub fn log(r: &M3) -> V3 {
    let axis = V3::new(r[(2, 1)] - r[(1, 2)], r[(0, 2)] - r[(2, 0)], r[(1, 0)] - r[(0, 1)]) * 0.5;
    let (sin, cos) = (axis.norm(), (r.trace() - 1.0) * 0.5);
    let angle = sin.atan2(cos);
    if sin > 1.0e-6 {
        return axis * (angle / sin);
    }
    if cos > 0.0 {
        return axis;
    }
    // Half a turn: the axis comes from the symmetric part.
    let s = (r + M3::identity()) * 0.5;
    let i = (0..3).max_by(|a, b| s[(*a, *a)].total_cmp(&s[(*b, *b)])).unwrap_or(0);
    s.column(i).into_owned().normalize() * angle
}

/// How `exp` changes when its argument does, seen from the turned side:
/// `exp(v + d) ≈ exp(v) · exp(right(v) · d)`.
pub fn right(v: &V3) -> M3 {
    let square = v.norm_squared();
    let h = hat(v);
    if square < 1.0e-8 {
        return M3::identity() - h * 0.5 + h * h / 6.0;
    }
    let angle = square.sqrt();
    M3::identity() - h * ((1.0 - angle.cos()) / square) + h * h * ((angle - angle.sin()) / (square * angle))
}

/// The inverse of [`right`].
pub fn right_inverse(v: &V3) -> M3 {
    let square = v.norm_squared();
    let h = hat(v);
    if square < 1.0e-8 {
        return M3::identity() + h * 0.5 + h * h / 12.0;
    }
    let angle = square.sqrt();
    M3::identity() + h * 0.5 + h * h * (1.0 / square - (1.0 + angle.cos()) / (2.0 * angle * angle.sin()))
}

/// The closest turn to a matrix that has gathered rounding errors.
pub fn tidy(r: &M3) -> M3 {
    // One step of Newton: enough for errors that are already small.
    r * (M3::identity() * 1.5 - r.transpose() * r * 0.5)
}

/// The smallest turn that takes the direction `a` to the direction `b`.
pub fn between(a: &V3, b: &V3) -> M3 {
    let (a, b) = (a.normalize(), b.normalize());
    let axis = a.cross(&b);
    let (sin, cos) = (axis.norm(), a.dot(&b));
    if sin < 1.0e-9 {
        if cos > 0.0 {
            return M3::identity();
        }
        let any = if a.x.abs() < 0.7 { V3::x() } else { V3::y() };
        return exp(&(a.cross(&any).normalize() * std::f64::consts::PI));
    }
    exp(&(axis * (sin.atan2(cos) / sin)))
}

/// A turn around the vertical, which is Z.
pub fn yaw(angle: f64) -> M3 {
    let (s, c) = angle.sin_cos();
    M3::new(c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0)
}

/// Where something is and how it is turned: takes points from it to the outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub turn: M3,
    pub at: V3,
}

impl Default for Pose {
    fn default() -> Pose {
        Pose { turn: M3::identity(), at: V3::zeros() }
    }
}

impl Pose {
    pub fn new(turn: M3, at: V3) -> Pose {
        Pose { turn, at }
    }

    /// A point of it, seen from the outside.
    pub fn out(&self, p: &V3) -> V3 {
        self.turn * p + self.at
    }

    /// A point of the outside, seen from it.
    pub fn local(&self, p: &V3) -> V3 {
        self.turn.tr_mul(&(p - self.at))
    }

    pub fn inverse(&self) -> Pose {
        Pose { turn: self.turn.transpose(), at: -self.turn.tr_mul(&self.at) }
    }

    /// The small change `[turn, place]`: the turn on its own side, the place outside.
    pub fn moved(&self, turn: &V3, place: &V3) -> Pose {
        Pose { turn: tidy(&(self.turn * exp(turn))), at: self.at + place }
    }

    /// Between two poses, `part` of the way.
    pub fn towards(&self, other: &Pose, part: f64) -> Pose {
        Pose { turn: self.turn * exp(&(log(&self.turn.tr_mul(&other.turn)) * part)), at: self.at + (other.at - self.at) * part }
    }

    /// Radians and meters that separate them.
    pub fn apart(&self, other: &Pose) -> (f64, f64) {
        (log(&self.turn.tr_mul(&other.turn)).norm(), (self.at - other.at).norm())
    }
}

impl std::ops::Mul for Pose {
    type Output = Pose;

    fn mul(self, inner: Pose) -> Pose {
        Pose { turn: self.turn * inner.turn, at: self.out(&inner.at) }
    }
}

/// The turn, the shift and the size that take the points `from` to the points
/// `to` with the least error (Umeyama). With `sized` off, the size stays at 1.
pub fn fit_points(from: &[V3], to: &[V3], sized: bool) -> Option<(f64, Pose)> {
    let n = from.len().min(to.len()) as f64;
    if n < 3.0 {
        return None;
    }
    let (a, b) = (from.iter().sum::<V3>() / n, to.iter().sum::<V3>() / n);
    let mut both = M3::zeros();
    let mut spread = 0.0;
    for (p, q) in from.iter().zip(to) {
        both += (q - b) * (p - a).transpose() / n;
        spread += (p - a).norm_squared() / n;
    }
    let svd = both.svd(true, true);
    let (u, vt) = (svd.u?, svd.v_t?);
    let mut sign = V3::repeat(1.0);
    if (u * vt).determinant() < 0.0 {
        // The singular values are not sorted: the smallest is the one that flips.
        let least = (0..3).min_by(|i, j| svd.singular_values[*i].total_cmp(&svd.singular_values[*j]))?;
        sign[least] = -1.0;
    }
    let turn = u * M3::from_diagonal(&sign) * vt;
    let size = if sized { svd.singular_values.dot(&sign) / spread.max(1.0e-12) } else { 1.0 };
    Some((size, Pose { turn, at: b - turn * a * size }))
}

/// Random numbers that are the same in every run.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }

    /// A normal distribution of deviation 1.
    pub fn normal(&mut self) -> f64 {
        (-2.0 * self.unit().max(1.0e-300).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }

    pub fn vector(&mut self) -> V3 {
        V3::new(self.normal(), self.normal(), self.normal())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_go_there_and_back() {
        let mut dice = Dice::new(1);
        for size in [1.0e-9, 1.0e-5, 1.0e-3, 0.1, 1.0, 3.0] {
            let v = dice.vector().normalize() * size;
            assert!((log(&exp(&v)) - v).norm() < 1.0e-9, "{size}");
        }
        let half = V3::new(0.6, 0.0, 0.8) * std::f64::consts::PI;
        assert!((exp(&log(&exp(&half))) - exp(&half)).norm() < 1.0e-6);
    }

    #[test]
    fn right_says_how_exp_changes() {
        let mut dice = Dice::new(2);
        for size in [1.0e-5, 0.02, 0.7, 2.5] {
            let (v, d) = (dice.vector().normalize() * size, dice.vector() * 1.0e-6);
            let moved = log(&(exp(&v).transpose() * exp(&(v + d))));
            assert!((moved - right(&v) * d).norm() < 1.0e-10);
            assert!((right(&v) * right_inverse(&v) - M3::identity()).norm() < 1.0e-7, "{size}");
        }
    }

    #[test]
    fn points_are_fitted() {
        let mut dice = Dice::new(3);
        let pose = Pose::new(exp(&V3::new(0.3, -1.2, 2.0)), V3::new(1.0, -2.0, 0.5));
        let from: Vec<V3> = (0..20).map(|_| dice.vector()).collect();
        let to: Vec<V3> = from.iter().map(|p| pose.out(&(p * 1.7))).collect();
        let (size, found) = fit_points(&from, &to, true).unwrap();
        assert!((size - 1.7).abs() < 1.0e-9);
        assert!((found.turn - pose.turn).norm() < 1.0e-9 && (found.at - pose.at).norm() < 1.0e-9);
    }

    #[test]
    fn directions_are_taken_to_others() {
        let mut dice = Dice::new(4);
        for _ in 0..20 {
            let (a, b) = (dice.vector().normalize(), dice.vector().normalize());
            assert!((between(&a, &b) * a - b).norm() < 1.0e-9);
        }
        assert!((between(&V3::z(), &-V3::z()) * V3::z() + V3::z()).norm() < 1.0e-9);
    }
}
