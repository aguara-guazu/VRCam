//! Vectors, rotations and poses, in Unity's axes: left-handed, Y up, meters.
//!
//! The formulas are the usual ones: with a left-handed base, a positive angle
//! turns the way Unity turns it, and nothing else changes.

pub type V3 = [f64; 3];

pub const ZERO: V3 = [0.0; 3];
pub const UP: V3 = [0.0, 1.0, 0.0];
pub const FORWARD: V3 = [0.0, 0.0, 1.0];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// The same direction with length 1, or zero if there is no direction.
pub fn unit(a: V3) -> V3 {
    let n = length(a);
    if n > 1.0e-12 { scale(a, 1.0 / n) } else { ZERO }
}

pub fn mix(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

pub fn finite(a: V3) -> bool {
    a.iter().all(|v| v.is_finite())
}

/// An angle brought to -pi..pi.
pub fn wrap(angle: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    let a = angle.rem_euclid(turn);
    if a > turn / 2.0 { a - turn } else { a }
}

/// A rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl std::ops::Mul for Quat {
    type Output = Quat;

    /// First `other`, then `self`, as with matrices.
    fn mul(self, o: Quat) -> Quat {
        Quat {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y + self.y * o.w + self.z * o.x - self.x * o.z,
            z: self.w * o.z + self.z * o.w + self.x * o.y - self.y * o.x,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    /// Half a turn around the axis of the lens.
    pub const HALF_ROLL: Quat = Quat { x: 0.0, y: 0.0, z: 1.0, w: 0.0 };

    pub fn new(v: [f64; 4]) -> Quat {
        Quat { x: v[0], y: v[1], z: v[2], w: v[3] }.normalized()
    }

    pub fn array(self) -> [f64; 4] {
        [self.x, self.y, self.z, self.w]
    }

    pub fn norm(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt()
    }

    pub fn normalized(self) -> Quat {
        let n = self.norm();
        if n < 1.0e-9 || !n.is_finite() {
            return Quat::IDENTITY;
        }
        Quat { x: self.x / n, y: self.y / n, z: self.z / n, w: self.w / n }
    }

    pub fn inverse(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }

    pub fn dot(self, o: Quat) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// A turn of `v.length()` radians around `v`.
    pub fn from_vector(v: V3) -> Quat {
        let angle = length(v);
        if angle < 1.0e-9 {
            return Quat { x: v[0] / 2.0, y: v[1] / 2.0, z: v[2] / 2.0, w: 1.0 }.normalized();
        }
        let s = (angle / 2.0).sin() / angle;
        Quat { x: v[0] * s, y: v[1] * s, z: v[2] * s, w: (angle / 2.0).cos() }
    }

    /// The shortest turn, as an axis with the length of the angle in radians.
    pub fn vector(self) -> V3 {
        let q = if self.w < 0.0 { Quat { x: -self.x, y: -self.y, z: -self.z, w: -self.w } } else { self };
        let s = length([q.x, q.y, q.z]);
        if s < 1.0e-9 {
            return [2.0 * q.x, 2.0 * q.y, 2.0 * q.z];
        }
        let angle = 2.0 * s.atan2(q.w);
        scale([q.x, q.y, q.z], angle / s)
    }

    pub fn yaw(angle: f64) -> Quat {
        Quat::from_vector([0.0, angle, 0.0])
    }

    pub fn rotate(self, v: V3) -> V3 {
        let u = [self.x, self.y, self.z];
        let t = scale(cross(u, v), 2.0);
        add(add(v, scale(t, self.w)), cross(u, t))
    }

    /// Radians between two rotations.
    pub fn angle_to(self, o: Quat) -> f64 {
        length((self.inverse() * o).vector())
    }

    /// From one to the other along the shortest way.
    pub fn mix(self, o: Quat, t: f64) -> Quat {
        (self * Quat::from_vector(scale((self.inverse() * o).vector(), t))).normalized()
    }

    /// From its columns (where the X, Y and Z axes end up).
    pub fn from_axes(x: V3, y: V3, z: V3) -> Quat {
        let trace = x[0] + y[1] + z[2];
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            [(y[2] - z[1]) / s, (z[0] - x[2]) / s, (x[1] - y[0]) / s, s / 4.0]
        } else if x[0] > y[1] && x[0] > z[2] {
            let s = (1.0 + x[0] - y[1] - z[2]).sqrt() * 2.0;
            [s / 4.0, (x[1] + y[0]) / s, (z[0] + x[2]) / s, (y[2] - z[1]) / s]
        } else if y[1] > z[2] {
            let s = (1.0 + y[1] - x[0] - z[2]).sqrt() * 2.0;
            [(x[1] + y[0]) / s, s / 4.0, (y[2] + z[1]) / s, (z[0] - x[2]) / s]
        } else {
            let s = (1.0 + z[2] - x[0] - y[1]).sqrt() * 2.0;
            [(z[0] + x[2]) / s, (y[2] + z[1]) / s, s / 4.0, (x[1] - y[0]) / s]
        };
        Quat::new(q)
    }

    /// From where its right and its up point, corrected if they are not square.
    pub fn from_right_up(right: V3, up: V3) -> Option<Quat> {
        let x = unit(right);
        let z = unit(cross(x, up));
        if length(x) < 0.5 || length(z) < 0.5 {
            return None;
        }
        Some(Quat::from_axes(x, cross(z, x), z))
    }

    /// Unity's angles, in degrees: `[yaw, pitch, roll]`. The roll is applied
    /// first, then the pitch, then the yaw.
    pub fn unity_angles(self) -> [f64; 3] {
        let (x, y, z) = (self.rotate([1.0, 0.0, 0.0]), self.rotate(UP), self.rotate(FORWARD));
        let sin = (-z[1]).clamp(-1.0, 1.0);
        let pitch = sin.asin();
        let (yaw, roll) = if sin.abs() < 0.999_999_9 {
            (z[0].atan2(z[2]), x[1].atan2(y[1]))
        } else {
            // Looking straight up or down the yaw and the roll are the same turn.
            ((-x[2]).atan2(x[0]), 0.0)
        };
        [yaw.to_degrees(), pitch.to_degrees(), roll.to_degrees()]
    }

    pub fn from_unity_angles(yaw: f64, pitch: f64, roll: f64) -> Quat {
        let around = |axis: usize, degrees: f64| {
            let mut v = ZERO;
            v[axis] = degrees.to_radians();
            Quat::from_vector(v)
        };
        around(1, yaw) * around(0, pitch) * around(2, roll)
    }

    /// The turn around the vertical closest to this one, in radians, and how
    /// far it is from being only that.
    pub fn heading(self) -> (f64, f64) {
        let yaw = 2.0 * self.y.atan2(self.w);
        (wrap(yaw), self.angle_to(Quat::yaw(yaw)))
    }
}

/// A place and a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: V3,
    pub turn: Quat,
}

impl std::ops::Mul for Pose {
    type Output = Pose;

    fn mul(self, o: Pose) -> Pose {
        Pose { at: self.apply(o.at), turn: (self.turn * o.turn).normalized() }
    }
}

impl Pose {
    pub const IDENTITY: Pose = Pose { at: ZERO, turn: Quat::IDENTITY };

    pub fn new(at: V3, turn: Quat) -> Pose {
        Pose { at, turn }
    }

    pub fn apply(self, point: V3) -> V3 {
        add(self.at, self.turn.rotate(point))
    }

    pub fn inverse(self) -> Pose {
        let turn = self.turn.inverse();
        Pose { at: turn.rotate(scale(self.at, -1.0)), turn }
    }

    pub fn mix(self, o: Pose, t: f64) -> Pose {
        Pose { at: mix(self.at, o.at, t), turn: self.turn.mix(o.turn, t) }
    }

    pub fn is_finite(self) -> bool {
        finite(self.at) && self.turn.array().iter().all(|v| v.is_finite())
    }
}

/// How a space sits in another when the sizes differ too: a point goes through
/// the scale, the turn and the displacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub scale: f64,
    pub pose: Pose,
}

impl std::ops::Mul for Placement {
    type Output = Placement;

    fn mul(self, o: Placement) -> Placement {
        Placement { scale: self.scale * o.scale, pose: Pose { at: self.apply(o.pose.at), turn: (self.pose.turn * o.pose.turn).normalized() } }
    }
}

impl Placement {
    pub const IDENTITY: Placement = Placement { scale: 1.0, pose: Pose::IDENTITY };

    pub fn new(scale: f64, at: V3, turn: Quat) -> Placement {
        Placement { scale, pose: Pose { at, turn } }
    }

    pub fn rigid(pose: Pose) -> Placement {
        Placement { scale: 1.0, pose }
    }

    pub fn apply(self, point: V3) -> V3 {
        self.pose.apply(scale(point, self.scale))
    }

    /// Where a rigid thing of the inner space is in the outer one.
    pub fn place(self, inner: Pose) -> Pose {
        Pose { at: self.apply(inner.at), turn: (self.pose.turn * inner.turn).normalized() }
    }

    /// Where a rigid thing of the outer space is in the inner one.
    pub fn locate(self, outer: Pose) -> Pose {
        let back = self.pose.inverse() * outer;
        Pose { at: scale(back.at, 1.0 / self.scale), turn: back.turn }
    }

    pub fn inverse(self) -> Placement {
        let pose = self.pose.inverse();
        Placement { scale: 1.0 / self.scale, pose: Pose { at: scale(pose.at, 1.0 / self.scale), turn: pose.turn } }
    }

    /// Part of the way to another placement.
    pub fn mix(self, o: Placement, t: f64) -> Placement {
        Placement { scale: self.scale * (o.scale / self.scale).powf(t), pose: self.pose.mix(o.pose, t) }
    }
}

/// Solves `a · x = b`, with `a` square, by Gauss with partial pivoting. `None`
/// if the equations do not decide every unknown.
pub fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    let largest = a.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
    for column in 0..N {
        let pivot = (column..N).max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))?;
        if !(a[pivot][column].abs() > largest * 1.0e-12) {
            return None;
        }
        a.swap(column, pivot);
        b.swap(column, pivot);
        for row in column + 1..N {
            let factor = a[row][column] / a[column][column];
            if factor != 0.0 {
                for k in column..N {
                    a[row][k] -= factor * a[column][k];
                }
                b[row] -= factor * b[column];
            }
        }
    }
    for column in (0..N).rev() {
        for k in column + 1..N {
            b[column] -= a[column][k] * b[k];
        }
        b[column] /= a[column][column];
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// The sum of squares of a least squares problem, equation by equation.
#[derive(Clone)]
pub struct Normal<const N: usize> {
    pub a: [[f64; N]; N],
    pub b: [f64; N],
}

impl<const N: usize> Default for Normal<N> {
    fn default() -> Self {
        Normal { a: [[0.0; N]; N], b: [0.0; N] }
    }
}

impl<const N: usize> Normal<N> {
    /// Adds the equation `row · x = value`.
    pub fn add(&mut self, row: [f64; N], value: f64, weight: f64) {
        for i in 0..N {
            for j in 0..N {
                self.a[i][j] += weight * row[i] * row[j];
            }
            self.b[i] += weight * row[i] * value;
        }
    }

    pub fn solve(&self) -> Option<[f64; N]> {
        solve(self.a, self.b)
    }
}

/// Values (from the largest) and vectors of a symmetric matrix, by Jacobi.
pub fn eigen<const N: usize>(mut a: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut v = [[0.0; N]; N];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..60 {
        let off: f64 = (0..N).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        let on: f64 = (0..N).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1.0e-24 * on.max(1.0e-300) {
            break;
        }
        for p in 0..N {
            for q in p + 1..N {
                if a[p][q].abs() < 1.0e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..N {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..N {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..N).collect();
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    let mut values = [0.0; N];
    let mut vectors = [[0.0; N]; N];
    for (to, &from) in order.iter().enumerate() {
        values[to] = a[from][from];
        for k in 0..N {
            vectors[to][k] = v[k][from];
        }
    }
    (values, vectors)
}

/// The rotation that best takes each `from` to its `to`, with its weight
/// (Davenport's method). `None` if the directions do not decide it.
pub fn align(pairs: impl Iterator<Item = (V3, V3, f64)>) -> Option<Quat> {
    let mut b = [[0.0; 3]; 3];
    for (from, to, weight) in pairs {
        for i in 0..3 {
            for j in 0..3 {
                b[i][j] += weight * to[i] * from[j];
            }
        }
    }
    let trace = b[0][0] + b[1][1] + b[2][2];
    let z = [b[2][1] - b[1][2], b[0][2] - b[2][0], b[1][0] - b[0][1]];
    let mut k = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            k[i][j] = b[i][j] + b[j][i] - if i == j { trace } else { 0.0 };
        }
        k[i][3] = z[i];
        k[3][i] = z[i];
    }
    k[3][3] = trace;
    let (values, vectors) = eigen(k);
    // Two solutions as good as each other: the directions were all alike.
    if !(values[0] - values[1] > values[0].abs() * 1.0e-6) {
        return None;
    }
    Some(Quat::new(vectors[0]))
}

/// The rotation in the middle of several.
pub fn average(turns: impl Iterator<Item = Quat>) -> Option<Quat> {
    let mut sum = [[0.0; 4]; 4];
    let mut count = 0;
    for q in turns {
        let v = q.array();
        for i in 0..4 {
            for j in 0..4 {
                sum[i][j] += v[i] * v[j];
            }
        }
        count += 1;
    }
    (count > 0).then(|| Quat::new(eigen(sum).1[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        length(sub(a, b)) < 1.0e-9
    }

    #[test]
    fn rotations_turn_as_in_unity() {
        // A yaw of 90 degrees takes forward to the right; a pitch of 90, forward to down.
        assert!(close(Quat::from_unity_angles(90.0, 0.0, 0.0).rotate(FORWARD), [1.0, 0.0, 0.0]));
        assert!(close(Quat::from_unity_angles(0.0, 90.0, 0.0).rotate(FORWARD), [0.0, -1.0, 0.0]));
        // A roll of 90 takes the right up.
        assert!(close(Quat::from_unity_angles(0.0, 0.0, 90.0).rotate([1.0, 0.0, 0.0]), UP));
        assert!(Quat::HALF_ROLL.angle_to(Quat::from_unity_angles(0.0, 0.0, 180.0)) < 1.0e-9);
    }

    #[test]
    fn angles_come_back_also_when_looking_straight_up() {
        for [yaw, pitch, roll] in [[33.0, -21.0, 14.0], [-171.3, 64.2, -88.8], [179.9, 0.4, 91.7], [0.0, 0.0, 180.0], [20.0, 90.0, 0.0], [70.0, -90.0, 30.0], [10.0, 89.9999, 5.0]] {
            let q = Quat::from_unity_angles(yaw, pitch, roll);
            let [y, p, r] = q.unity_angles();
            assert!(q.angle_to(Quat::from_unity_angles(y, p, r)) < 1.0e-5, "{yaw} {pitch} {roll} -> {y} {p} {r}");
            assert!(p.abs() <= 90.0 && y.abs() <= 180.0 && r.abs() <= 180.0);
        }
    }

    #[test]
    fn poses_and_placements_undo() {
        let a = Pose::new([1.0, 2.0, -3.0], Quat::from_unity_angles(40.0, 10.0, -70.0));
        let b = Pose::new([0.2, -0.4, 0.9], Quat::from_unity_angles(-100.0, 50.0, 5.0));
        let back = a.inverse() * (a * b);
        assert!(close(back.at, b.at) && back.turn.angle_to(b.turn) < 1.0e-9);
        let p = Placement { scale: 1.7, pose: a };
        assert!(close(p.locate(p.place(b)).at, b.at));
        assert!(close(p.inverse().apply(p.apply([0.3, 0.2, 0.1])), [0.3, 0.2, 0.1]));
        let q = p * Placement::rigid(b);
        assert!(close(q.apply([1.0, 1.0, 1.0]), p.apply(b.apply([1.0, 1.0, 1.0]))));
        assert!(close(p.mix(q, 0.0).apply(UP), p.apply(UP)) && length(sub(p.mix(q, 1.0).apply(UP), q.apply(UP))) < 1.0e-9);
    }

    #[test]
    fn matrices_give_their_rotation() {
        for angles in [[10.0, 20.0, 30.0], [170.0, -80.0, 100.0], [-90.0, 0.0, 180.0], [180.0, 0.0, 0.0]] {
            let q = Quat::from_unity_angles(angles[0], angles[1], angles[2]);
            let (x, y) = (q.rotate([1.0, 0.0, 0.0]), q.rotate(UP));
            assert!(Quat::from_right_up(x, y).unwrap().angle_to(q) < 1.0e-6, "{angles:?}");
        }
        assert_eq!(Quat::from_right_up(UP, UP), None);
    }

    #[test]
    fn directions_give_the_rotation_between_them() {
        let q = Quat::from_unity_angles(75.0, -30.0, 160.0);
        let from = [[1.0, 0.0, 0.0], [0.0, 0.6, 0.8], [0.6, -0.8, 0.0]];
        let found = align(from.iter().map(|v| (*v, q.rotate(*v), 1.0))).unwrap();
        assert!(found.angle_to(q) < 1.0e-9);
        // A single direction leaves the turn around it undecided.
        assert_eq!(align([(UP, FORWARD, 1.0)].into_iter()), None);
        let middle = average([Quat::yaw(0.2), Quat::yaw(0.4), Quat::yaw(0.3)].into_iter()).unwrap();
        assert!((middle.heading().0 - 0.3).abs() < 1.0e-6);
    }

    #[test]
    fn least_squares() {
        let mut n = Normal::<2>::default();
        for x in 0..10 {
            let x = x as f64;
            n.add([x, 1.0], 3.0 * x - 2.0, 1.0);
        }
        let [a, b] = n.solve().unwrap();
        assert!((a - 3.0).abs() < 1.0e-9 && (b + 2.0).abs() < 1.0e-9);
        assert_eq!(solve([[1.0, 2.0], [2.0, 4.0]], [1.0, 2.0]), None);
    }
}
