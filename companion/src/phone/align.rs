//! Joins the spaces: where the phone is in the room becomes where the camera
//! is in the world (see "Spaces" in `docs/phone-link.md`).
//!
//! The strip says in every frame where the head and the camera of the prop
//! were in the world. With that:
//!
//! - [`stage_of`] finds the stage, the frozen object the six parameters are
//!   measured from, and [`place_for`] gives the parameters for a place;
//! - [`Room`] follows how the room of SteamVR sits in the world, which changes
//!   whenever the user walks, turns or teleports.

use super::math::{self, Placement, Pose, Quat, V3, add, dot, length, scale, sub};
use super::strip::{Strip, flag};
use std::collections::VecDeque;

/// How far a parameter reaches, to each side, in units of the stage.
/// It must match `Spec.PhoneRange` in `VRCamSpec.cs`.
pub const RANGE: f64 = 100.0;
/// Where the lens is in the prop: `Spec.LensFront` in `VRCamSpec.cs`.
pub const LENS: V3 = [-0.076, 0.018, 0.009_15];
/// Where the lens is in a real phone, from its middle, in landscape with its top
/// at the left. No phone says it: it is about there in all of them.
pub const PHONE_LENS: V3 = [-0.058, 0.018, 0.004];

/// Longest hole between two samples that is filled in.
const LONGEST_GAP: f64 = 0.12;

/// Where something was over the last seconds, by a clock in seconds.
#[derive(Clone, Default)]
pub struct Track {
    samples: VecDeque<(f64, Pose)>,
    keep: f64,
}

impl Track {
    pub fn new(keep: f64) -> Track {
        Track { samples: VecDeque::new(), keep }
    }

    pub fn push(&mut self, time: f64, pose: Pose) {
        if let Some((last, _)) = self.samples.back() {
            // The clock went back: what was before does not serve.
            if time < last - 0.5 {
                self.samples.clear();
            } else if time <= *last {
                return;
            }
        }
        self.samples.push_back((time, pose));
        while self.samples.front().is_some_and(|(first, _)| *first < time - self.keep) {
            self.samples.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn span(&self) -> Option<(f64, f64)> {
        Some((self.samples.front()?.0, self.samples.back()?.0))
    }

    pub fn since(&self, time: f64) -> impl Iterator<Item = (f64, Pose)> + '_ {
        self.samples.iter().copied().filter(move |(t, _)| *t >= time)
    }

    pub fn last(&self) -> Option<(f64, Pose)> {
        self.samples.back().copied()
    }

    /// The last sample up to that moment: when it is from, and for how long
    /// exactly the same was being said.
    pub fn before(&self, time: f64) -> Option<(f64, f64)> {
        let next = self.samples.partition_point(|(t, _)| *t <= time);
        let (then, said) = *self.samples.get(next.checked_sub(1)?)?;
        let since = self.samples.range(..next).rev().take_while(|(_, pose)| *pose == said).last()?.0;
        let until = self.samples.range(next..).find(|(_, pose)| *pose != said).or(self.samples.back())?.0;
        Some((then, until - since))
    }

    /// Where it was at that moment, between the two samples around it.
    pub fn at(&self, time: f64) -> Option<Pose> {
        let after = self.samples.partition_point(|(t, _)| *t < time);
        let (t1, p1) = *self.samples.get(after)?;
        if t1 == time {
            return Some(p1);
        }
        let (t0, p0) = *self.samples.get(after.checked_sub(1)?)?;
        (t1 - t0 <= LONGEST_GAP).then(|| p0.mix(p1, (time - t0) / (t1 - t0)))
    }
}

/// How the cameras sit inside the prop: upright, or half a turn around the lens
/// for a left-handed user.
fn inside(left_handed: bool) -> Quat {
    if left_handed { Quat::HALF_ROLL } else { Quat::IDENTITY }
}

/// What the six parameters say, inside the stage.
fn inner(place: &[f32; 6]) -> Pose {
    let p = place.map(|v| v as f64);
    let degrees = |v: f64| (v - 0.5) * 360.0;
    Pose::new(scale([p[0], p[1], p[2]], RANGE), Quat::from_unity_angles(degrees(p[3]), degrees(p[4]), degrees(p[5])))
}

/// The stage, from a frame: what the parameters said and where they left the camera.
pub fn stage_of(strip: &Strip) -> Placement {
    let turn = strip.camera.turn * inside(strip.flags & flag::LEFT_HANDED != 0).inverse();
    let at = sub(strip.camera.at, turn.rotate(scale(LENS, strip.scale)));
    let inner = inner(&strip.place);
    let stage = (turn * inner.turn.inverse()).normalized();
    Placement::new(strip.scale, sub(at, stage.rotate(scale(inner.at, strip.scale))), stage)
}

/// The six parameters that leave the camera at that place of the world, or
/// `None` if it is out of their reach.
pub fn place_for(stage: &Placement, camera: Pose, left_handed: bool) -> Option<[f32; 6]> {
    let turn = camera.turn * inside(left_handed).inverse();
    let prop = Pose::new(sub(camera.at, turn.rotate(scale(LENS, stage.scale))), turn);
    let inner = stage.locate(prop);
    let [yaw, pitch, roll] = inner.turn.unity_angles();
    let part = |degrees: f64| (degrees / 360.0 + 0.5) as f32;
    let at = scale(inner.at, 1.0 / RANGE);
    let place = [at[0] as f32, at[1] as f32, at[2] as f32, part(yaw), part(pitch), part(roll)];
    (at.iter().all(|v| v.abs() < 0.99) && place.iter().all(|v| v.is_finite())).then_some(place)
}

/// Where the camera of the prop goes for its body to be where the real phone is,
/// middle with middle. The prop is larger than a phone, and more so for a small
/// avatar: with the lenses together it would turn around one of its ends, and
/// not around the hand that holds it. `phone` is the real lens in the world and
/// `size` how much a meter of the user is there.
pub fn camera_for(phone: Pose, size: f64, prop: f64, left_handed: bool) -> Pose {
    let middle = sub(phone.at, phone.turn.rotate(scale(PHONE_LENS, size)));
    let body = phone.turn * inside(left_handed).inverse();
    Pose::new(add(middle, body.rotate(scale(LENS, prop))), phone.turn)
}

/// What the animator of the prop makes of one of the three parameters of the
/// place: it mixes the clip of one end with the clip of the other.
pub fn rounded(value: f32) -> f32 {
    let part = (value + 1.0) * 0.5;
    part - (1.0 - part)
}

/// How far the prop is from the stage, as a part of the reach (0 to 1).
pub fn reach(place: &[f32; 6]) -> f32 {
    place[..3].iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The turn that was asked for with those parameters, and when. The game says in
/// every frame which ones it used, so this says to which of the commands an image
/// belongs.
#[derive(Default)]
pub struct Commands(VecDeque<Command>);

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub place: [f32; 6],
    /// How the phone was turned, in its own space.
    pub turn: Quat,
    pub sent: f64,
}

impl Commands {
    const KEEP: usize = 512;
    /// The animator of the game mixes two clips for each place, and that rounds
    /// it: 3e-8 was measured inside VRChat. This is a tenth of a millimeter.
    const ROUNDING: f32 = 1.0e-6;

    pub fn push(&mut self, command: Command) {
        self.0.push_back(command);
        if self.0.len() > Commands::KEEP {
            self.0.pop_front();
        }
    }

    pub fn find(&self, place: &[f32; 6]) -> Option<Command> {
        let parts = |c: &Command| -> [f32; 6] { std::array::from_fn(|i| (c.place[i] - place[i]).abs()) };
        let near = self.0.iter().rev().map(|c| (parts(c), c)).filter(|(off, _)| off.iter().all(|v| *v <= Commands::ROUNDING));
        // Of two that are alike, the last one.
        near.min_by(|(a, _), (b, _)| a.iter().sum::<f32>().total_cmp(&b.iter().sum())).map(|(_, c)| *c)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// How the clock of the game is behind the poses of SteamVR. What the strip
/// says is compared with what the headset did: the delay with which both turn
/// alike is the one sought.
struct Delay {
    /// Turns of the head in the world, with the moment of the game's clock.
    frames: VecDeque<(f64, Quat)>,
    /// Smallest difference between the arrival and the game's clock, by second.
    offsets: VecDeque<(f64, f64)>,
    value: f64,
    known: bool,
    next: f64,
}

impl Delay {
    const WINDOW: f64 = 2.0;
    const EVERY: f64 = 0.4;
    /// Range searched, in seconds: the arrival already includes the way through
    /// the capture, so the head was read some time before.
    const RANGE: (f64, f64) = (-0.03, 0.15);
    const STEP: f64 = 0.003;
    /// Turn between two frames beyond which it is a jump of the user, not of the head.
    const JUMP: f64 = 0.05;

    fn new() -> Delay {
        Delay { frames: VecDeque::new(), offsets: VecDeque::new(), value: 0.035, known: false, next: 0.0 }
    }

    /// The moment of a frame by the companion's clock, without the jitter of
    /// the capture: the game's own clock plus the smallest delay seen.
    fn moment(&mut self, utc: f64, arrival: f64) -> f64 {
        let offset = arrival - utc;
        if self.offsets.back().is_some_and(|(_, last)| (last - offset).abs() > 0.5) {
            // Someone set the clock.
            self.offsets.clear();
            self.frames.clear();
        }
        match self.offsets.back_mut() {
            Some((since, least)) if arrival - *since < 1.0 => *least = least.min(offset),
            _ => self.offsets.push_back((arrival, offset)),
        }
        while self.offsets.front().is_some_and(|(since, _)| *since < arrival - 10.0) {
            self.offsets.pop_front();
        }
        utc + self.offsets.iter().map(|(_, o)| *o).fold(f64::INFINITY, f64::min)
    }

    fn observe(&mut self, moment: f64, head: Quat, room: &Track) {
        if self.frames.back().is_some_and(|(last, _)| moment <= *last) {
            return;
        }
        self.frames.push_back((moment, head));
        while self.frames.front().is_some_and(|(first, _)| *first < moment - Delay::WINDOW) {
            self.frames.pop_front();
        }
        if moment >= self.next {
            self.next = moment + Delay::EVERY;
            if let Some(found) = self.search(room) {
                // The first one is taken as it is; afterwards, slowly.
                self.value += (found - self.value) * if self.known { 0.25 } else { 1.0 };
                self.known = true;
            }
        }
    }

    fn search(&self, room: &Track) -> Option<f64> {
        // How much the head turned from one frame to the next, in the world.
        // That does not depend on how the room sits in it.
        let steps: Vec<(f64, f64, V3)> = self
            .frames
            .iter()
            .zip(self.frames.iter().skip(2))
            .map(|((t0, a), (t1, b))| (*t0, *t1, (a.inverse() * *b).vector()))
            .filter(|(t0, t1, turn)| t1 - t0 < 0.1 && length(*turn) < 0.35)
            .collect();
        // Without enough movement every delay looks the same.
        let moved: f64 = steps.iter().map(|(_, _, turn)| dot(*turn, *turn)).sum();
        if steps.len() < 25 || moved < 0.002 {
            return None;
        }
        let cost = |delay: f64| -> Option<f64> {
            let (mut sum, mut count) = (0.0, 0);
            for (t0, t1, turn) in &steps {
                let (Some(a), Some(b)) = (room.at(t0 - delay), room.at(t1 - delay)) else { continue };
                let off = length(sub(*turn, (a.turn.inverse() * b.turn).vector()));
                sum += off.min(Delay::JUMP).powi(2);
                count += 1;
            }
            (count * 2 > steps.len()).then(|| sum / count as f64 * steps.len() as f64)
        };
        best_of(Delay::RANGE.0, Delay::RANGE.1, Delay::STEP, cost).filter(|(_, least)| *least < moved * 0.2).map(|(delay, _)| delay)
    }
}

/// Where a function is smallest between two values, by steps and then with the
/// parabola through the best one and its neighbors. Gives the place and the value.
pub fn best_of(from: f64, to: f64, step: f64, cost: impl Fn(f64) -> Option<f64>) -> Option<(f64, f64)> {
    let count = ((to - from) / step).round() as usize;
    let costs: Vec<Option<f64>> = (0..=count).map(|i| cost(from + step * i as f64)).collect();
    let best = (0..=count).filter(|&i| costs[i].is_some()).min_by(|&i, &j| costs[i].unwrap().total_cmp(&costs[j].unwrap()))?;
    // At an end the smallest one may be outside.
    if best == 0 || best == count {
        return None;
    }
    let (Some(a), Some(b), Some(c)) = (costs[best - 1], costs[best], costs[best + 1]) else { return None };
    let bend = a - 2.0 * b + c;
    let shift = if bend > 0.0 { ((a - c) / (2.0 * bend)).clamp(-0.5, 0.5) } else { 0.0 };
    Some((from + step * (best as f64 + shift), b))
}

/// How the room of SteamVR sits in the world of the game.
///
/// While the user stands there it does not change, and what is measured in each
/// frame differs from it by the errors of the measurement. So it is held still
/// inside a small margin, where it only corrects itself slowly, and pulled
/// along as soon as it goes out of it: that is the user going somewhere.
pub struct Room {
    delay: Delay,
    held: Option<Placement>,
    /// Size of the world for the user: how much the camera moves for each
    /// meter, over the scale of the avatar, which may change at any moment.
    size: Option<f64>,
    /// Where the head was in the world and in the room, to check the size.
    paired: VecDeque<(f64, V3, V3)>,
    checked: f64,
    /// Frames in a row in which the heading was outside the margin.
    turned: u32,
    time: f64,
}

impl Default for Room {
    fn default() -> Self {
        Room::new()
    }
}

impl Room {
    /// Margin of the place, in meters of the room.
    const LEASH: f64 = 0.015;
    /// Margins of the heading: the one of the measurement and the one that is
    /// clearly a turn of the user.
    const SWAY: f64 = 0.03;
    const SNAP: f64 = 0.14;
    /// Time it takes to correct itself inside the margin, in seconds.
    const SETTLE: f64 = 1.5;

    pub fn new() -> Room {
        Room { delay: Delay::new(), held: None, size: None, paired: VecDeque::new(), checked: 0.0, turned: 0, time: 0.0 }
    }

    pub fn placement(&self) -> Option<Placement> {
        self.held
    }

    /// Delay between the poses of SteamVR and the frames, if it was measured.
    pub fn delay(&self) -> Option<f64> {
        self.delay.known.then_some(self.delay.value)
    }

    /// The size of the world for the user, from how high the eyes are: in the
    /// world, over the floor where the avatar stands; and in the room.
    /// Only when both stand on the floor, which is when phone mode starts.
    /// `avatar` is the scale of the prop at that moment.
    pub fn measure_size(&mut self, eyes_in_world: f64, eyes_in_room: f64, avatar: f64) -> Option<f64> {
        let size = eyes_in_world / eyes_in_room;
        if !(0.4..2.5).contains(&eyes_in_room) || !(0.02..60.0).contains(&size) {
            return None;
        }
        if self.size.is_none_or(|old| (size / avatar / old - 1.0).abs() > 0.02) {
            self.size = Some(size / avatar);
            self.held = None;
        }
        Some(size)
    }

    /// The size once more, from how much the head moves on each side. The height
    /// misleads when the game raises a user that plays sitting down.
    fn check_size(&mut self, moment: f64, in_world: V3, in_room: V3, turn: Quat, avatar: f64) {
        self.paired.push_back((moment, in_world, in_room));
        while self.paired.front().is_some_and(|(first, ..)| *first < moment - 2.5) {
            self.paired.pop_front();
        }
        if moment - self.checked < 0.5 || self.paired.len() < 40 {
            return;
        }
        self.checked = moment;
        let count = self.paired.len() as f64;
        let (world, room) = self.paired.iter().fold(([0.0; 3], [0.0; 3]), |(w, r), (_, a, b)| (add(w, *a), add(r, *b)));
        let (world, room) = (scale(world, 1.0 / count), scale(room, 1.0 / count));
        let (mut along, mut ours, mut theirs) = (0.0, 0.0, 0.0);
        for (_, a, b) in &self.paired {
            let (a, b) = (sub(*a, world), turn.rotate(sub(*b, room)));
            along += dot(a, b);
            ours += dot(b, b);
            theirs += dot(a, a);
        }
        // It takes a clear movement, and one that only the head made: walking
        // with the stick leaves a remainder.
        if ours / count < 0.03f64.powi(2) || along <= 0.0 || theirs - along * along / ours > theirs * 0.02 {
            return;
        }
        let found = along / ours / avatar;
        if let Some(size) = &mut self.size {
            if (found / *size - 1.0).abs() > 0.015 {
                *size += (found - *size) * 0.5;
            }
        } else {
            self.size = Some(found);
        }
    }

    /// Takes a frame: when it was drawn by the game's clock (`utc`, seconds),
    /// when it arrived, and where the head was in it. `room` has where the
    /// headset was; if it sleeps, its last place still holds. `avatar` is the
    /// scale of the prop.
    pub fn observe(&mut self, utc: f64, arrival: f64, head: Pose, avatar: f64, room: &Track) -> Option<Placement> {
        let moment = self.delay.moment(utc, arrival);
        self.delay.observe(moment, head.turn, room);
        let (last, resting) = room.last()?;
        let wanted = moment - self.delay.value;
        let headset = if wanted >= last { resting } else { room.at(wanted)? };
        let size = self.size.unwrap_or(1.0) * avatar;

        let (heading, tilt) = (head.turn * headset.turn.inverse()).heading();
        let before = self.held;
        let passed = (arrival - self.time).clamp(0.0, 0.1);
        self.time = arrival;
        let slowly = 1.0 - (-passed / Room::SETTLE).exp();
        // Faster turns of the head make a worse measurement.
        let calm = room.at(wanted - 0.05).map(|p| 1.0 / (1.0 + (p.turn.angle_to(headset.turn) / 0.05 / 0.35).powi(2))).unwrap_or(1.0);

        let turn = match before {
            None => Quat::yaw(heading),
            Some(held) => {
                let old = held.pose.turn.heading().0;
                let off = math::wrap(heading - old);
                self.turned = if off.abs() > Room::SWAY { self.turned + 1 } else { 0 };
                if off.abs() > Room::SNAP || self.turned >= 4 {
                    self.turned = 0;
                    // Turning with the stick: what is measured, minus the margin.
                    let kept = if off.abs() > Room::SNAP { 0.0 } else { Room::SWAY * 0.5 * off.signum() };
                    Quat::yaw(heading - kept)
                } else {
                    Quat::yaw(old + off * slowly * calm)
                }
            }
        };
        // A seat that is tilted takes the whole room with it.
        let turn = if tilt > 0.1 { (head.turn * headset.turn.inverse()).normalized() } else { turn };
        let measured = sub(head.at, turn.rotate(scale(headset.at, size)));
        let at = match before {
            // After a turn around the head the origin of the room is elsewhere:
            // there is nothing to compare with.
            Some(held) if held.pose.turn.angle_to(turn) < Room::SNAP && (held.scale / size - 1.0).abs() < 0.2 => {
                // Compared where the head is, so that turning does not count as walking.
                let there = add(held.pose.at, held.pose.turn.rotate(scale(headset.at, size)));
                let off = sub(head.at, there);
                let margin = Room::LEASH * size;
                let far = length(off);
                let follow = if far > margin { scale(off, 1.0 - margin / far) } else { scale(off, slowly * calm) };
                sub(add(there, follow), turn.rotate(scale(headset.at, size)))
            }
            _ => measured,
        };
        self.held = Some(Placement::new(size, at, turn));
        if wanted < last {
            self.check_size(moment, head.at, headset.at, turn, avatar);
        }
        self.held
    }
}

#[cfg(test)]
mod tests {
    use super::super::strip::tests::sample;
    use super::*;

    fn close(a: Pose, b: Pose) -> bool {
        length(sub(a.at, b.at)) < 2.0e-4 && a.turn.angle_to(b.turn) < 2.0e-5 * 10.0
    }

    #[test]
    fn stage_and_parameters_undo_each_other() {
        let stage = Placement::new(1.3, [3.0, 0.5, -2.0], Quat::yaw(0.7));
        for (camera, left) in [
            (Pose::new([3.4, 1.7, -1.2], Quat::from_unity_angles(33.0, -21.0, 14.0)), false),
            (Pose::new([-40.0, 9.0, 60.0], Quat::from_unity_angles(-171.0, 64.0, -88.0)), true),
            (Pose::new([3.0, 1.5, -2.0], Quat::from_unity_angles(10.0, 90.0, 0.0)), false),
        ] {
            let place = place_for(&stage, camera, left).unwrap();
            // What the game does with them.
            let inner = inner(&place);
            let prop = stage.place(inner);
            let drawn = Pose::new(add(prop.at, prop.turn.rotate(scale(LENS, stage.scale))), prop.turn * inside(left));
            assert!(close(drawn, camera), "{drawn:?} {camera:?}");
            let strip = Strip { camera: drawn, place, scale: 1.3, flags: if left { flag::LEFT_HANDED } else { 0 }, ..sample() };
            let found = stage_of(&strip);
            assert!(close(found.pose, stage.pose), "{found:?}");
        }
        assert_eq!(place_for(&stage, Pose::new([500.0, 0.0, 0.0], Quat::IDENTITY), false), None);
    }

    #[test]
    fn commands_are_found_by_their_values() {
        let mut commands = Commands::default();
        for i in 0..600 {
            commands.push(Command { place: [i as f32 * 0.001, 0.0, 0.0, 0.5, 0.5, 0.5], turn: Quat::yaw(i as f64 * 0.001), sent: i as f64 });
        }
        assert_eq!(commands.find(&[599.0 * 0.001, 0.0, 0.0, 0.5, 0.5, 0.5]).unwrap().sent, 599.0);
        assert!(commands.find(&[0.001, 0.0, 0.0, 0.5, 0.5, 0.5]).is_none());
        assert!(commands.find(&[0.5991, 0.0, 0.0, 0.5, 0.5, 0.5]).is_none());
        // As the game gives them back.
        for i in 100..600 {
            let place = [rounded(i as f32 * 0.001), rounded(0.0), rounded(0.0), 0.5, 0.5, 0.5];
            assert_eq!(commands.find(&place).unwrap().sent, i as f64);
        }
        assert!(commands.find(&[f32::NAN, 0.0, 0.0, 0.5, 0.5, 0.5]).is_none());
    }

    #[test]
    fn track_fills_in_between_samples_but_not_holes() {
        let mut track = Track::new(1.0);
        track.push(0.0, Pose::new([0.0; 3], Quat::IDENTITY));
        track.push(0.1, Pose::new([1.0, 0.0, 0.0], Quat::yaw(0.2)));
        track.push(0.5, Pose::new([2.0, 0.0, 0.0], Quat::IDENTITY));
        let middle = track.at(0.05).unwrap();
        assert!((middle.at[0] - 0.5).abs() < 1.0e-9 && (middle.turn.heading().0 - 0.1).abs() < 1.0e-9);
        assert!(track.at(0.3).is_none() && track.at(0.6).is_none() && track.at(-0.1).is_none());
        track.push(1.2, Pose::IDENTITY);
        assert_eq!(track.span(), Some((0.5, 1.2)));
    }

    /// A user that moves the head, seen by both sides: the room at 250 Hz and
    /// the game at 72, with its own clock and a delay.
    struct Player {
        room: Track,
        world: Placement,
        delay: f64,
    }

    impl Player {
        fn head(t: f64) -> Pose {
            Pose::new(
                [0.12 * (t * 1.3).sin(), 1.62 + 0.02 * (t * 2.1).sin(), 0.1 * (t * 0.9).cos()],
                Quat::from_unity_angles(35.0 * (t * 1.7).sin(), 12.0 * (t * 2.3).cos(), 4.0 * (t * 1.1).sin()),
            )
        }

        /// Runs from one moment to another. `each` receives the truth and what was found.
        fn run(&mut self, room: &mut Room, from: f64, to: f64, walk: impl Fn(f64) -> Placement, mut each: impl FnMut(f64, Placement, Placement)) {
            const CLOCK: f64 = 1.7e9;
            let (mut t, mut frame) = (from, from);
            while t < to {
                self.room.push(t, Player::head(t));
                while frame + self.delay <= t {
                    self.world = walk(frame);
                    let noise = 1.0e-3 * ((frame * 977.0).sin() + 1.0);
                    let arrival = frame + self.delay + noise;
                    if let Some(found) = room.observe(CLOCK + (frame * 1000.0).floor() / 1000.0, arrival, self.world.place(Player::head(frame)), 1.0, &self.room) {
                        each(frame, self.world, found);
                    }
                    frame += 1.0 / 72.0;
                }
                t += 0.004;
            }
        }
    }

    #[test]
    fn room_is_found_and_stays_still_while_the_head_moves() {
        let world = Placement::new(0.8, [10.0, 0.0, -4.0], Quat::yaw(1.1));
        let mut player = Player { room: Track::new(5.0), world, delay: 0.052 };
        let mut room = Room::new();
        assert!(room.measure_size(1.62 * 0.8, 1.62, 1.0).is_some());
        assert_eq!(room.measure_size(1.3, 0.1, 1.0), None);
        // A point of the room, where the phone would be: half a meter in front of the user.
        let phone = [0.1, 1.4, 0.55];
        let (mut worst, mut jitter, mut last) = (0.0f64, 0.0f64, None);
        player.run(&mut room, 0.0, 12.0, |_| world, |t, truth, found| {
            if t < 4.0 {
                return;
            }
            let at = found.apply(phone);
            worst = worst.max(length(sub(at, truth.apply(phone))));
            jitter = last.replace(at).map_or(jitter, |before| jitter.max(length(sub(at, before))));
        });
        let delay = room.delay().unwrap();
        assert!((delay - 0.052).abs() < 0.004, "delay {delay}");
        assert!(worst < 0.012 && jitter < 0.001, "off by {worst} m, {jitter} m from frame to frame");
    }

    #[test]
    fn room_follows_walks_turns_and_teleports() {
        let start = Placement::new(1.0, [0.0; 3], Quat::IDENTITY);
        let mut player = Player { room: Track::new(5.0), world: start, delay: 0.04 };
        let mut room = Room::new();
        room.measure_size(1.62, 1.62, 1.0);
        let phone = [0.1, 1.4, 0.55];
        // Walks from second 4 to 6, turns 30 degrees around the head at 7 and teleports at 8.
        let walk = |t: f64| {
            let mut w = start;
            w.pose.at[2] += 3.0 * (t - 4.0).clamp(0.0, 2.0);
            if t >= 7.0 {
                let head = w.apply(Player::head(7.0).at);
                w.pose.turn = Quat::yaw(30f64.to_radians());
                w.pose.at = sub(head, w.pose.turn.rotate(Player::head(7.0).at));
            }
            if t >= 8.0 {
                w.pose.at = add(w.pose.at, [50.0, 2.0, 0.0]);
            }
            w
        };
        let (mut walking, mut after) = (0.0f64, 0.0f64);
        player.run(&mut room, 0.0, 10.0, walk, |t, truth, found| {
            let off = length(sub(found.apply(phone), truth.apply(phone)));
            if (4.2..6.0).contains(&t) {
                walking = walking.max(off);
            } else if (7.02..7.98).contains(&t) || t > 8.02 {
                after = after.max(off);
            }
        });
        assert!(walking < 0.03, "{walking} m behind while walking");
        assert!(after < 0.03, "{after} m off after turning and teleporting");
    }

    #[test]
    fn sleeping_headset_keeps_its_last_place() {
        let mut track = Track::new(5.0);
        track.push(1.0, Pose::new([0.0, 1.6, 0.0], Quat::IDENTITY));
        let mut room = Room::new();
        room.measure_size(1.6, 1.6, 1.0);
        // Ten seconds later the headset says nothing, and the game still draws.
        let found = room.observe(100.0, 11.0, Pose::new([5.0, 1.6, 5.0], Quat::yaw(0.5)), 1.0, &track).unwrap();
        assert!(length(sub(found.apply([0.0, 1.6, 0.0]), [5.0, 1.6, 5.0])) < 1.0e-9);
        assert!((found.pose.turn.heading().0 - 0.5).abs() < 1.0e-9);
        assert!(Room::new().observe(1.0, 1.0, Pose::IDENTITY, 1.0, &Track::new(1.0)).is_none());
        // The avatar grows to twice its size: so does the room.
        let grown = room.observe(100.1, 11.1, Pose::new([5.0, 3.2, 5.0], Quat::yaw(0.5)), 2.0, &track).unwrap();
        assert_eq!(grown.scale, 2.0);
        assert!(length(sub(grown.apply([0.0, 1.6, 0.0]), [5.0, 3.2, 5.0])) < 1.0e-9);
    }

    #[test]
    fn size_is_corrected_when_the_height_misleads() {
        // Someone sitting down whom the game raises: the height says 1.4 and it is 1.
        let world = Placement::new(1.0, [2.0, 0.65, 3.0], Quat::yaw(-0.6));
        let mut player = Player { room: Track::new(5.0), world, delay: 0.045 };
        let mut room = Room::new();
        room.measure_size(1.62 * 1.4, 1.62, 1.0);
        let mut last = 0.0;
        player.run(&mut room, 0.0, 14.0, |_| world, |_, _, found| last = found.scale);
        assert!((last - 1.0).abs() < 0.02, "{last}");
    }
}
