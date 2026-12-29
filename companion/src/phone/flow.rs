//! How many images may be on their way to the phone at once (see "Pace" in
//! `docs/phone-link.md`).
//!
//! An image that left and was not seen yet waits somewhere: in Windows, in the
//! Wi-Fi, in the decoder of the phone. A few have to, or the way would be empty
//! for moments; any more only make all of them older. The phone says which ones
//! it has and which ones it showed, and from how long that takes comes how many
//! are worth having on the way. The ones that do not fit are not even encoded:
//! the next one that goes is always a fresh one.

use std::collections::VecDeque;

/// On their way, at the least and at the most.
const FEWEST: f64 = 2.0;
const MOST: f64 = 12.0;
/// How often it is thought again, in seconds.
const LOOK: f64 = 0.1;
/// Seconds of waiting in every image of a while, beyond what the way takes: a
/// late one now and then is the Wi-Fi, all of them are a queue.
const QUEUE: f64 = 0.015;
/// Without hearing of any image for this long one more goes: what was lost may
/// be the answer.
const SILENCE: f64 = 0.25;
/// The same, when the phone has them all: some decoders only give an image
/// after getting some more.
const HOLDING: f64 = 0.06;
const MOST_HELD: f64 = 8.0;
/// How long it takes to try again with fewer, with one of those decoders.
const HELD_FOR: f64 = 30.0;
/// The quickest way is remembered between once and twice this long.
const MEMORY: f64 = 5.0;

/// Images that could not go for lack of room, and what was in the way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub by_network: u32,
    pub by_phone: u32,
}

impl Held {
    /// Whether smaller images would help, with that many that did go.
    pub fn needs_smaller(self, sent: u32) -> bool {
        self.by_network > self.by_phone && self.by_network * 4 > sent
    }
}

pub struct Flow {
    /// The ones on their way: the number and when each one left.
    going: VecDeque<(u32, f64)>,
    window: f64,
    least: f64,
    least_at: f64,
    last: u32,
    arrived: u32,
    /// The phone said something of them; and it showed one.
    answers: bool,
    shows: bool,
    /// When one was last seen, or was let go without that.
    heard: f64,
    /// The shortest times, in this stretch and in the one before.
    quickest: [f64; 2],
    quickest_at: f64,
    /// Since the last time it was thought about.
    looked: f64,
    shortest: f64,
    seen: u32,
    most: usize,
    short: bool,
    held: Held,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow {
            going: VecDeque::new(),
            window: 4.0,
            least: FEWEST,
            least_at: 0.0,
            last: 0,
            arrived: 0,
            answers: false,
            shows: false,
            heard: 0.0,
            quickest: [f64::INFINITY; 2],
            quickest_at: 0.0,
            looked: 0.0,
            shortest: f64::INFINITY,
            seen: 0,
            most: 0,
            short: false,
            held: Held::default(),
        }
    }
}

/// Numbers start again after the last one.
fn reached(number: u32, by: u32) -> bool {
    by.wrapping_sub(number) < 1 << 31
}

impl Flow {
    pub fn sent(&mut self, number: u32, now: f64) {
        if self.going.is_empty() {
            self.heard = now;
        }
        self.going.push_back((number, now));
        self.last = number;
        self.most = self.most.max(self.going.len());
    }

    /// The phone has up to one of them, and showed up to another.
    pub fn seen(&mut self, arrived: u32, shown: u32, now: f64) {
        if !self.answers || reached(self.arrived, arrived) {
            self.arrived = arrived;
        }
        self.answers = true;
        let mut left = None;
        while let Some(&(_, at)) = self.going.front().filter(|(n, _)| reached(*n, shown)) {
            left = Some(at);
            self.going.pop_front();
        }
        let Some(left) = left else { return };
        (self.heard, self.shows) = (now, true);
        let took = now - left;
        if now - self.quickest_at > MEMORY {
            self.quickest = [self.quickest[1], f64::INFINITY];
            self.quickest_at = now;
        }
        self.quickest[1] = self.quickest[1].min(took);
        self.shortest = self.shortest.min(took);
        self.seen += 1;
        if now - self.looked >= LOOK && self.seen >= 4 {
            self.look(now);
        }
    }

    fn look(&mut self, now: f64) {
        let way = self.quickest[0].min(self.quickest[1]);
        if self.shortest - way > QUEUE {
            // As many as fill the way, and not the queue.
            self.window = self.most as f64 * way / self.shortest + 0.5;
        } else if self.short {
            self.window += 0.5;
        } else {
            // It does not get ahead of what is used: it would let a queue grow.
            self.window = self.window.min(self.most as f64 + 1.0);
        }
        if self.least > FEWEST && now - self.least_at > HELD_FOR {
            self.least -= 1.0;
            self.least_at = now;
        }
        self.window = self.window.clamp(self.least, MOST);
        (self.looked, self.shortest, self.seen, self.most, self.short) = (now, f64::INFINITY, 0, self.going.len(), false);
    }

    /// Whether one more may go, with that many still being encoded.
    pub fn room(&mut self, inside: usize, now: f64) -> bool {
        if !self.answers || ((self.going.len() + inside) as f64) < self.window.floor() {
            return true;
        }
        let holding = self.shows && self.arrived == self.last && inside == 0;
        if now - self.heard > if holding { HOLDING } else { SILENCE } {
            if holding || self.arrived == self.last {
                self.least = (self.least + 1.0).min(MOST_HELD);
                self.least_at = now;
                self.window = self.window.max(self.least);
            }
            self.heard = now;
            return true;
        }
        self.short = true;
        if self.last.wrapping_sub(self.arrived) >= 2 {
            self.held.by_network += 1;
        } else {
            self.held.by_phone += 1;
        }
        false
    }

    /// The ones that did not fit since the last time this was asked.
    pub fn held(&mut self) -> Held {
        std::mem::take(&mut self.held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A network and a phone: what each image takes in each of the two, in
    /// seconds, one after the other; and the images the decoder keeps inside.
    #[derive(Clone, Copy)]
    struct Way {
        travel: f64,
        network: f64,
        decoder: f64,
        keeps: usize,
        /// Nothing goes through until that moment.
        opens: f64,
    }

    #[derive(Default)]
    struct Seen {
        /// When each one was seen, and how old it was.
        images: Vec<(f64, f64)>,
        held: Held,
    }

    impl Seen {
        fn between(&self, from: f64, to: f64) -> (f64, f64, f64) {
            let mut ages: Vec<f64> = self.images.iter().filter(|(at, _)| (from..to).contains(at)).map(|(_, age)| *age).collect();
            ages.sort_by(f64::total_cmp);
            (ages.len() as f64 / (to - from), ages[ages.len() / 2] * 1.0e3, ages[ages.len() * 95 / 100] * 1.0e3)
        }
    }

    /// The game gives 72 images a second for that long. One of each so many answers is lost.
    fn run(seconds: f64, lose: u32, way: impl Fn(f64) -> Way) -> Seen {
        let (mut flow, mut out) = (Flow::default(), Seen::default());
        let (mut arriving, mut inside, mut answers) = (VecDeque::new(), VecDeque::new(), VecDeque::new());
        let (mut network_free, mut decoder_free, mut number, mut next, mut count) = (0.0f64, 0.0f64, u32::MAX - 100, 0.0, 0);
        let mut told = (number, number.wrapping_sub(1));
        for step in 0..(seconds * 2000.0) as usize {
            let now = step as f64 * 0.0005;
            let w = way(now);
            if now >= next {
                next += 1.0 / 72.0;
                if flow.room(0, now) {
                    flow.sent(number, now);
                    network_free = network_free.max(now).max(w.opens) + w.network;
                    arriving.push_back((number, now, network_free + w.travel));
                    number = number.wrapping_add(1);
                }
            }
            let mut said = false;
            while arriving.front().is_some_and(|(_, _, at)| now >= *at) {
                let (number, left, at) = arriving.pop_front().unwrap();
                decoder_free = decoder_free.max(at) + w.decoder;
                inside.push_back((number, left, decoder_free));
                told.0 = number;
                said = true;
            }
            while inside.len() > w.keeps && inside.front().is_some_and(|(_, _, at)| now >= *at) {
                let (number, left, _) = inside.pop_front().unwrap();
                out.images.push((now, now - left));
                told.1 = number;
                said = true;
            }
            if said {
                count += 1;
                if lose == 0 || count % lose != 0 {
                    answers.push_back((told, now + w.travel));
                }
            }
            while answers.front().is_some_and(|(_, at)| now >= *at) {
                let ((arrived, shown), _) = answers.pop_front().unwrap();
                flow.seen(arrived, shown, now);
            }
        }
        out.held = flow.held();
        out
    }

    const GOOD: Way = Way { travel: 0.003, network: 0.004, decoder: 0.009, keeps: 0, opens: 0.0 };

    #[test]
    fn a_good_network_carries_every_image() {
        let (rate, usual, late) = run(10.0, 0, |_| GOOD).between(1.0, 10.0);
        println!("{rate:.0} images/s, {usual:.0} ms, {late:.0} ms at most");
        assert!(rate > 71.0 && late < 20.0);
        // And one that is far away too: more of them have to be going.
        let (rate, usual, late) = run(10.0, 0, |_| Way { travel: 0.04, ..GOOD }).between(2.0, 10.0);
        println!("far: {rate:.0} images/s, {usual:.0} ms, {late:.0} ms at most");
        assert!(rate > 70.0 && late < 65.0);
    }

    #[test]
    fn an_uneven_wifi_does_not_slow_it_down() {
        // Up to 25 ms more now and then, in no particular order.
        let uneven = |t: f64| Way { travel: 0.003 + 0.025 * ((t * 40.0).floor() * 0.618_034).fract().powi(3), ..GOOD };
        let (rate, usual, late) = run(20.0, 0, uneven).between(2.0, 20.0);
        println!("uneven: {rate:.0} images/s, {usual:.0} ms, {late:.0} ms at most");
        assert!(rate > 66.0 && usual < 30.0 && late < 60.0);
    }

    #[test]
    fn images_do_not_pile_up_in_a_slow_phone_nor_in_a_slow_network() {
        for (name, way) in [("phone", Way { decoder: 0.035, ..GOOD }), ("network", Way { network: 0.035, ..GOOD })] {
            let seen = run(40.0, 0, move |t| if t < 5.0 { GOOD } else { way });
            let (rate, usual, late) = seen.between(6.0, 40.0);
            println!("slow {name}: {rate:.1} images/s, {usual:.0} ms, {late:.0} ms at most, {:?}", seen.held);
            // It gives what it can, 28.6, and the images are two or three turns old.
            assert!(rate > 27.0 && usual < 95.0 && late < 135.0);
            assert_eq!(seen.held.needs_smaller(seen.images.len() as u32), name == "network");
        }
    }

    #[test]
    fn it_recovers_at_once_from_a_cut() {
        // For one second nothing goes through.
        let seen = run(8.0, 0, |t| if (3.0..4.0).contains(&t) { Way { opens: 4.0, ..GOOD } } else { GOOD });
        let (rate, usual, late) = seen.between(4.1, 8.0);
        println!("after the cut: {rate:.0} images/s, {usual:.0} ms, {late:.0} ms at most");
        assert!(rate > 70.0 && late < 25.0);
    }

    #[test]
    fn a_decoder_that_keeps_some_images_still_shows_them_all() {
        for keeps in [1, 3, 6] {
            let (rate, usual, _) = run(12.0, 0, move |_| Way { keeps, ..GOOD }).between(4.0, 12.0);
            println!("keeps {keeps}: {rate:.0} images/s, {usual:.0} ms");
            assert!(rate > 68.0 && usual < 25.0 + 14.0 * keeps as f64);
        }
    }

    #[test]
    fn lost_answers_do_not_stop_it() {
        let (rate, usual, late) = run(10.0, 3, |_| GOOD).between(1.0, 10.0);
        println!("a third of the answers lost: {rate:.0} images/s, {usual:.0} ms, {late:.0} ms at most");
        assert!(rate > 70.0);
        // All of them: one now and then, to find out whether it is there again.
        let mut flow = Flow::default();
        flow.seen(0, 0, 0.0);
        let sent = (1..=1000u32).filter(|i| flow.room(0, *i as f64 * 0.01).then(|| flow.sent(*i, *i as f64 * 0.01)).is_some()).count();
        assert!((36..50).contains(&sent), "{sent}");
    }

    #[test]
    fn a_phone_that_says_nothing_of_the_images_gets_them_all() {
        let mut flow = Flow::default();
        assert!((0..100).all(|i| flow.room(3, i as f64) && { flow.sent(i, i as f64); true }));
    }
}
