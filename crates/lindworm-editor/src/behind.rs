//! Work that takes longer than a frame, on a thread of its own, so that the window stays
//! usable, can say how far it is, and can stop it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// What the thread of the work and the window both see.
#[derive(Clone, Default)]
pub struct Watch {
    is_stopped: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    all: Arc<AtomicUsize>,
}

impl Watch {
    /// Notes how far the work is, and says whether to go on. `all` is 0 if nobody knows
    /// how much there is.
    pub fn go_on(&self, done: usize, all: usize) -> bool {
        self.done.store(done, Ordering::Relaxed);
        self.all.store(all, Ordering::Relaxed);
        !self.is_stopped.load(Ordering::Relaxed)
    }
}

/// Work that goes on. It is stopped when this is dropped.
pub struct Behind<T> {
    result: Receiver<Option<T>>,
    watch: Watch,
}

/// `work` returns nothing if it was told to stop.
pub fn start<T: Send + 'static>(
    work: impl FnOnce(&Watch) -> Option<T> + Send + 'static,
) -> Behind<T> {
    let (sender, result) = mpsc::channel();
    let watch = Watch::default();
    let own = watch.clone();
    thread::spawn(move || {
        // Nobody may be interested any more.
        let _ = sender.send(work(&own));
    });
    Behind { result, watch }
}

impl<T> Behind<T> {
    /// What came out, if the work is over. There is nothing in it if the work was
    /// stopped, or stopped unexpectedly.
    pub fn result(&self) -> Option<Option<T>> {
        self.wait(Duration::ZERO)
    }

    pub fn wait(&self, longest: Duration) -> Option<Option<T>> {
        match self.result.recv_timeout(longest) {
            Ok(result) => Some(result),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(None),
        }
    }

    /// How much is done, and how much there is, or 0 if nobody knows.
    pub fn so_far(&self) -> (usize, usize) {
        (self.watch.done.load(Ordering::Relaxed), self.watch.all.load(Ordering::Relaxed))
    }
}

impl<T> Drop for Behind<T> {
    fn drop(&mut self) {
        self.watch.is_stopped.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_work_is_told_to_stop() {
        let (sender, stopped) = mpsc::channel();
        let work = start(move |watch| {
            while watch.go_on(1, 2) {
                thread::yield_now();
            }
            sender.send(()).expect("the test waits");
            None::<()>
        });
        assert_eq!(work.result(), None);
        drop(work);
        assert_eq!(stopped.recv_timeout(Duration::from_secs(10)), Ok(()));
    }
}
