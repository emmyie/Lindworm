//! Work in the background that runs other programs and can be stopped.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

pub enum Message {
    /// What it does now.
    Step(String),
    Done(Result<(), String>),
}

/// Runs programs and reports what it does, inside of the thread of the work.
pub struct Job {
    sender: Sender<Message>,
    current: Arc<Mutex<Current>>,
}

#[derive(Default)]
struct Current {
    program: Option<Child>,
    is_stopped: bool,
}

/// Receives what the work reports. The work stops when this is dropped.
pub struct Remote {
    receiver: Receiver<Message>,
    current: Arc<Mutex<Current>>,
}

pub fn start(work: impl FnOnce(&Job) -> Result<(), String> + Send + 'static) -> Remote {
    let (sender, receiver) = mpsc::channel();
    let current = Arc::<Mutex<Current>>::default();
    let job = Job { sender, current: current.clone() };
    thread::spawn(move || {
        let result = work(&job);
        // Nobody may be interested any more.
        let _ = job.sender.send(Message::Done(result));
    });
    Remote { receiver, current }
}

fn lock(current: &Mutex<Current>) -> MutexGuard<'_, Current> {
    current.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    pub fn next(&mut self) -> Option<Message> {
        match self.receiver.try_recv() {
            Ok(message) => Some(message),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Message::Done(Err("The work stopped unexpectedly.".to_owned())))
            }
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        let mut current = lock(&self.current);
        current.is_stopped = true;
        if let Some(program) = &mut current.program {
            // It may have ended by itself.
            let _ = program.kill();
        }
    }
}

impl Job {
    /// Work that nobody watches or stops.
    pub fn unwatched() -> Job {
        Job { sender: mpsc::channel().0, current: Arc::default() }
    }

    pub fn say(&self, step: impl Into<String>) {
        // Nobody may be interested any more.
        let _ = self.sender.send(Message::Step(step.into()));
    }

    /// Runs a program to its end. Tells which crate cargo is at.
    ///
    /// # Errors
    ///
    /// If it cannot be started. How it ended is in the output.
    pub fn run(&self, command: &mut Command) -> Result<Output, String> {
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut stdout, stderr) = {
            let mut current = lock(&self.current);
            if current.is_stopped {
                return Err("Stopped.".to_owned());
            }
            let mut program = command.spawn().map_err(|error| {
                format!("Cannot run {}: {error}.", command.get_program().display())
            })?;
            let asked_for = || "a pipe was asked for".to_owned();
            let stdout = program.stdout.take().ok_or_else(asked_for)?;
            let stderr = program.stderr.take().ok_or_else(asked_for)?;
            current.program = Some(program);
            (stdout, stderr)
        };
        let failed = |error: std::io::Error| error.to_string();
        // Both have to be read at once, or the program waits when one is full.
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        });
        let mut messages = Vec::new();
        for line in BufReader::new(stderr).split(b'\n') {
            let line = line.map_err(failed)?;
            let text = String::from_utf8_lossy(&line);
            if let Some(krate) = text.trim_start().strip_prefix("Compiling ") {
                let name = krate
                    .split(' ')
                    .next()
                    .ok_or_else(|| "a split yields a first word".to_owned())?;
                self.say(format!("Building {name}"));
            }
            messages.extend(line);
            messages.push(b'\n');
        }
        let stdout = reader
            .join()
            .map_err(|_| "reading the output panicked".to_owned())
            .and_then(|result| result.map_err(failed))?;
        let program = lock(&self.current).program.take();
        let status = program.ok_or("The program is gone.")?.wait().map_err(failed)?;
        Ok(Output { status, stdout, stderr: messages })
    }

    /// Runs a program that has to succeed, and returns what it prints.
    ///
    /// # Errors
    ///
    /// If it cannot be started or fails, with what it says about that.
    pub fn read(&self, command: &mut Command) -> Result<String, String> {
        let output = self.run(command)?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let problem = String::from_utf8_lossy(&output.stderr);
        Err(format!("{}: {}", command.get_program().display(), problem.trim()))
    }
}
