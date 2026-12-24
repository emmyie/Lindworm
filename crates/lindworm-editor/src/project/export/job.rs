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

/// What the work itself gets.
pub struct Job {
    sender: Sender<Message>,
    current: Arc<Mutex<Current>>,
}

#[derive(Default)]
struct Current {
    program: Option<Child>,
    is_stopped: bool,
}

/// What whoever started the work gets. The work stops when this is gone.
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
                Some(Message::Done(Err("The export stopped unexpectedly.".to_owned())))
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
        // See above.
        let _ = self.sender.send(Message::Step(step.into()));
    }

    /// Runs a program to its end. Tells which crate cargo is at.
    ///
    /// # Errors
    ///
    /// If it cannot be started. How it ended is in the output.
    pub fn run(&self, command: &mut Command) -> Result<Output, String> {
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (stdout, stderr) = {
            let mut current = lock(&self.current);
            if current.is_stopped {
                return Err("Stopped.".to_owned());
            }
            let mut program = command.spawn().map_err(|error| {
                format!("Cannot run {}: {error}.", command.get_program().display())
            })?;
            let pipes = (program.stdout.take(), program.stderr.take());
            current.program = Some(program);
            pipes
        };
        let failed = |error: std::io::Error| error.to_string();
        // Both have to be read at once, or the program waits when one is full.
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.map_or(Ok(0), |mut stdout| stdout.read_to_end(&mut bytes)).map(|_| bytes)
        });
        let mut messages = Vec::new();
        for line in stderr.into_iter().flat_map(|stderr| BufReader::new(stderr).split(b'\n')) {
            let line = line.map_err(failed)?;
            let text = String::from_utf8_lossy(&line);
            if let Some(krate) = text.trim_start().strip_prefix("Compiling ") {
                self.say(format!("Building {}", krate.split(' ').next().unwrap_or(krate)));
            }
            messages.extend(line);
            messages.push(b'\n');
        }
        let stdout = reader.join().unwrap_or_else(|_| Ok(Vec::new())).map_err(failed)?;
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
