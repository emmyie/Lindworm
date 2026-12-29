//! How many threads there should be.

use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::available_parallelism;

/// Zero until somebody asks or decides.
static CORES: AtomicU32 = AtomicU32::new(0);

/// What the computer really has, zero until somebody asks. [`use_cores`] does not touch this.
static DETECTED: AtomicU32 = AtomicU32::new(0);

/// What the game asks for at most, or 0.
static LIMIT: AtomicU32 = AtomicU32::new(0);

/// How many real cores the computer has, however many the game asks for.
fn detected() -> u32 {
    match DETECTED.load(Ordering::Relaxed) {
        0 => {
            let found = found();
            // Somebody may have asked meanwhile.
            let _ = DETECTED.compare_exchange(0, found, Ordering::Relaxed, Ordering::Relaxed);
            DETECTED.load(Ordering::Relaxed)
        }
        detected => detected,
    }
}

/// How many threads work together at most.
///
/// These are the real cores of the processor. Most of them can run two threads, but the second
/// one adds little to work like physics. It also makes everybody wait as soon as another program
/// needs one of them. A game can ask for fewer, see [`limit_cores`].
pub fn cores() -> u32 {
    let found = match CORES.load(Ordering::Relaxed) {
        0 => {
            let found = detected();
            // Somebody may have decided meanwhile.
            let _ = CORES.compare_exchange(0, found, Ordering::Relaxed, Ordering::Relaxed);
            CORES.load(Ordering::Relaxed)
        }
        cores => cores,
    };
    match LIMIT.load(Ordering::Relaxed) {
        0 => found,
        limit => found.min(limit),
    }
}

/// Uses at most this many cores from now on, or all of them with 0.
pub fn limit_cores(count: u32) {
    LIMIT.store(count, Ordering::Relaxed);
}

/// How many real cores the computer has, however many the game asks for.
pub fn cores_of_computer() -> u32 {
    detected()
}

/// Uses this many cores from now on, but at least one. Runs stay the same with any number.
pub fn use_cores(count: u32) {
    CORES.store(count.max(1), Ordering::Relaxed);
}

fn found() -> u32 {
    // A page in a browser has one thread for its rules.
    if cfg!(target_family = "wasm") {
        return 1;
    }
    // This also knows about limits for this program.
    let threads = available_parallelism().map_or(1, |count| count.get() as u32);
    // Most processors with this many threads run two of them on each core.
    let guess = if threads < 4 { threads } else { threads / 2 };
    real_cores(threads).unwrap_or(guess).clamp(1, threads)
}

#[cfg(target_os = "linux")]
fn real_cores(threads: u32) -> Option<u32> {
    use std::collections::BTreeSet;
    use std::fs::read_to_string;

    // The numbers can have gaps, so look past a missing CPU instead of stopping at it.
    let cap = threads.saturating_mul(2);
    let mut cores = BTreeSet::new();
    for number in 0..cap {
        let folder = format!("/sys/devices/system/cpu/cpu{number}/topology");
        // The threads that share a core all have the same list.
        let Ok(siblings) = read_to_string(format!("{folder}/thread_siblings_list")) else {
            continue;
        };
        cores.insert(siblings);
    }
    u32::try_from(cores.len()).ok().filter(|count| *count > 0)
}

/// Whoever opens the window asks Windows and calls [`use_cores`].
#[cfg(not(target_os = "linux"))]
fn real_cores(_threads: u32) -> Option<u32> {
    None
}
