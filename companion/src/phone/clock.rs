//! The clock everything of the phone link is measured with: it only goes
//! forward, and starts with the app.

use std::sync::OnceLock;
use std::time::Instant;

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Nanoseconds. The first second is skipped so that nothing measured before
/// the first call falls below zero.
pub fn ns() -> u64 {
    start().elapsed().as_nanos() as u64 + 1_000_000_000
}

/// The same, in seconds.
pub fn now() -> f64 {
    ns() as f64 * 1.0e-9
}

/// The system's performance counter, in seconds: the same for every program.
pub fn system() -> f64 {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut count, mut frequency) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    count as f64 / frequency.max(1) as f64
}

/// A moment of the system's performance counter, in units of 100 ns (what the
/// capture and the encoder use), in seconds of this clock.
pub fn from_system(hundreds: i64) -> f64 {
    now() - (system() - hundreds as f64 * 1.0e-7)
}
