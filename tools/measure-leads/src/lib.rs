//! Shared parts of the measurement harnesses: a counting allocator and a step timer.
//! The ways of measuring are the same as in `tools/bench`.

pub mod counting {
    //! Counts what is asked of the system for memory, on all threads.

    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    static TIMES: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);

    pub struct Counting;

    // SAFETY: everything goes to the allocator of the system as it came.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            TIMES.fetch_add(1, Relaxed);
            BYTES.fetch_add(layout.size() as u64, Relaxed);
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            TIMES.fetch_add(1, Relaxed);
            BYTES.fetch_add(size as u64, Relaxed);
            unsafe { System.realloc(pointer, layout, size) }
        }
    }

    /// How often memory was asked for so far, and how much.
    pub fn asked() -> [u64; 2] {
        [TIMES.load(Relaxed), BYTES.load(Relaxed)]
    }
}

use std::time::Instant;

/// The resident memory of this process in bytes, as the system reports it. Linux only;
/// everywhere else it is 0, and the memory mode of the harness says nothing.
pub fn rss() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb = rest.trim().trim_end_matches("kB").trim();
                return kb.parse::<u64>().unwrap_or(0) * 1024;
            }
        }
    }
    0
}

/// The times of one step, and what it asked for.
pub struct Step {
    pub name: String,
    pub millis: Vec<f64>,
    /// Asked over all measured runs: [times, bytes].
    pub asked: [u64; 2],
}

impl Step {
    pub fn new(name: &str) -> Step {
        Step { name: name.to_string(), millis: Vec::new(), asked: [0, 0] }
    }

    pub fn run<T>(&mut self, measured: bool, work: impl FnOnce() -> T) -> T {
        let [times, bytes] = counting::asked();
        let start = Instant::now();
        let result = work();
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        if measured {
            let [later, more] = counting::asked();
            self.millis.push(millis);
            self.asked = [self.asked[0] + later - times, self.asked[1] + more - bytes];
        }
        result
    }

    pub fn median(&self) -> f64 {
        let mut sorted = self.millis.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() / 2]
    }

    pub fn worst(&self) -> f64 {
        self.millis.iter().copied().fold(f64::NAN, f64::max)
    }

    /// One line of report. Asks and KB are per measured run, as in `tools/bench`.
    pub fn report(&self) -> String {
        let count = self.millis.len() as u64;
        let [times, bytes] = self.asked.map(|asked| asked / count.max(1));
        format!(
            "  {:<22} median {:>9.3} ms  worst {:>9.3} ms  {:>8} asks  {:>9} KB  (n={})",
            self.name,
            self.median(),
            self.worst(),
            times,
            bytes / 1024,
            count
        )
    }
}
