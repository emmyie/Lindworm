//! Does one thing at a time on a thread of its own, so that whoever asks does not wait for it.
//! Where there is no thread, as in a browser, it is done right away.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;

/// Rules can go deep into themselves, so the thread has as much room as that of a program.
const STACK: usize = 8 * 1024 * 1024;
const GONE: &str = "the thread of the rules stopped";

pub(crate) struct Helper<Task, Done> {
    work: fn(Task) -> Done,
    thread: Option<(Sender<Task>, Receiver<Done>)>,
    /// What was done right away.
    done: Option<Done>,
}

impl<Task: Send + 'static, Done: Send + 'static> Helper<Task, Done> {
    pub(crate) fn new(name: &str, work: fn(Task) -> Done) -> Helper<Task, Done> {
        let thread = if cfg!(target_family = "wasm") { None } else { start(name, work) };
        Helper { work, thread, done: None }
    }

    /// Whether it works while whoever asks goes on.
    pub(crate) fn is_threaded(&self) -> bool {
        self.thread.is_some()
    }

    /// Only one thing at a time: take it back before the next.
    pub(crate) fn hand_out(&mut self, task: Task) {
        match &self.thread {
            Some((tasks, _)) => tasks.send(task).expect(GONE),
            None => self.done = Some((self.work)(task)),
        }
    }

    /// What came of the task, once it is done. With `waits`, this waits for that, so only ask
    /// for it if something was handed out.
    pub(crate) fn take_back(&mut self, waits: bool) -> Option<Done> {
        let Some((_, done)) = &self.thread else { return self.done.take() };
        if waits {
            return Some(done.recv().expect(GONE));
        }
        match done.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => panic!("{GONE}"),
        }
    }
}

/// Nothing if the system has no thread left.
fn start<Task: Send + 'static, Done: Send + 'static>(
    name: &str,
    work: fn(Task) -> Done,
) -> Option<(Sender<Task>, Receiver<Done>)> {
    let (tasks, incoming) = channel::<Task>();
    let (outgoing, done) = channel::<Done>();
    let builder = thread::Builder::new().name(name.to_owned()).stack_size(STACK);
    // It ends once nobody can give it anything any more.
    let spawned = builder.spawn(move || {
        while let Ok(task) = incoming.recv() {
            if outgoing.send(work(task)).is_err() {
                break;
            }
        }
    });
    spawned.ok().map(|_| (tasks, done))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::*;

    /// Waits until it may answer.
    fn answer((may, number): (Receiver<()>, u32)) -> u32 {
        may.recv().unwrap();
        number + 1
    }

    #[test]
    fn who_asks_goes_on_while_the_work_is_done() {
        let mut helper = Helper::new("test", answer);
        if !helper.is_threaded() {
            return;
        }
        let (tell, may) = channel();
        helper.hand_out((may, 1));
        assert_eq!(helper.take_back(false), None);
        tell.send(()).unwrap();
        assert_eq!(helper.take_back(true), Some(2));
    }
}
