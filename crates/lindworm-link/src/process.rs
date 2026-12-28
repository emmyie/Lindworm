use std::io::{self, Read};
use std::mem;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use crate::framing::{self, Piece, Splitter};
use crate::listed::Listed;
use crate::maps::Maps;
use crate::{FromGame, ToGame};

/// The version of the engine that this program was built with.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Tells the game that the editor started it.
pub(crate) const MARK_OF_THE_EDITOR: &str = "LINDWORM_EDITOR";

/// How many messages and printed texts can wait for the editor. A game that sends
/// more has to wait itself, and cannot fill the memory. Repeating a run sends a
/// message for each tick, which should not wait for the next frame of the editor.
const MOST_WAITING: usize = 4096;
/// How many bytes are read at once, which is also the longest text that waits.
const READ_AT_ONCE: usize = 1 << 14;

/// Keeps Windows from opening a console window for a program. Other systems never
/// do that.
pub fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// A running game. Dropping it ends the game.
pub struct GameProcess {
    child: Child,
    messages: Sender<ToGame>,
    received: Receiver<Received>,
}

#[derive(Debug)]
pub enum Received {
    Message(FromGame),
    /// Something the game printed.
    Output(String),
    /// The game sent something that the editor cannot read, because it was built
    /// with another version of the engine.
    OtherVersion,
    /// The game is gone, and nothing more will come.
    Ended,
}

impl GameProcess {
    /// # Errors
    ///
    /// If the program cannot be started.
    pub fn start(program: &Path, folder: &Path) -> io::Result<GameProcess> {
        let mut command = Command::new(program);
        hide_console(&mut command);
        command.current_dir(folder).env(MARK_OF_THE_EDITOR, "1");
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = start_new(&mut command)?;
        let missing = || io::Error::other("the game has no connection to the editor");
        let mut input = child.stdin.take().ok_or_else(missing)?;
        let output = child.stdout.take().ok_or_else(missing)?;
        let errors = child.stderr.take().ok_or_else(missing)?;

        // A game that hangs does not read, so writing must not block the editor.
        let (messages, to_write) = mpsc::channel::<ToGame>();
        thread::spawn(move || {
            for message in to_write {
                if framing::write(&mut input, &message).is_err() {
                    break;
                }
            }
        });
        let (sender, received) = mpsc::sync_channel(MOST_WAITING);
        let error_sender = sender.clone();
        let errors = thread::spawn(move || read(errors, &error_sender));
        thread::spawn(move || {
            read(output, &sender);
            // A game often says why it ends on the error stream, which must be in first.
            // The thread does not panic.
            let _ = errors.join();
            // The editor may be gone already.
            let _ = sender.send(Received::Ended);
        });
        Ok(GameProcess { child, messages, received })
    }

    /// A message to a game that has ended is lost. [`Received::Ended`] tells.
    pub fn send(&self, message: ToGame) {
        let _ = self.messages.send(message);
    }

    /// Returns at once, with nothing if nothing came.
    pub fn receive(&self) -> Option<Received> {
        self.received.try_recv().ok()
    }

    /// Returns nothing if nothing came in this time.
    pub fn wait(&self, longest: Duration) -> Option<Received> {
        self.received.recv_timeout(longest).ok()
    }
}

/// Starts a program that may have been written just now. Linux refuses to start a
/// file that is still open for writing somewhere. If another program was started
/// while this one was written, it has that file open too, for a moment.
fn start_new(command: &mut Command) -> io::Result<Child> {
    for _ in 0..100 {
        match command.spawn() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(5));
            }
            started => return started,
        }
    }
    command.spawn()
}

impl Drop for GameProcess {
    fn drop(&mut self) {
        // It may have ended by itself.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read(mut from: impl Read, to: &SyncSender<Received>) {
    let mut splitter = Splitter::default();
    let mut buffer = vec![0; READ_AT_ONCE];
    let mut is_past = false;
    let mut maps = Maps::default();
    let mut listed = Listed::default();
    while let Ok(length @ 1..) = from.read(&mut buffer) {
        for piece in splitter.push(&buffer[..length]) {
            let received = match piece {
                Piece::Message(FromGame::Past(starts)) => {
                    is_past = starts;
                    continue;
                }
                Piece::Text(_) if is_past => continue,
                // Messages of another version can be read as something else than what
                // was meant, so the first one says which version it is.
                Piece::Message(FromGame::Ready { engine, .. }) if engine != VERSION => {
                    Received::OtherVersion
                }
                Piece::Message(mut message) => {
                    if let FromGame::Moment(moment) = &mut message {
                        maps.unpack(&mut moment.views);
                        let changed = Arc::unwrap_or_clone(mem::take(&mut moment.objects));
                        moment.objects =
                            listed.unpack(changed, &mem::take(&mut moment.gone_objects));
                    }
                    Received::Message(message)
                }
                Piece::Text(text) => Received::Output(text),
                Piece::Unreadable => Received::OtherVersion,
            };
            if to.send(received).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_of_another_version_is_noticed() {
        let ready = |engine: &str| {
            let engine = engine.to_owned();
            let ready = FromGame::Ready {
                engine,
                tables: Vec::new(),
                components: Vec::new(),
                bots: Vec::new(),
                checks: Vec::new(),
                rules: Vec::new(),
            };
            let mut bytes = Vec::new();
            framing::write(&mut bytes, &ready).expect("memory takes all");
            let (sender, received) = mpsc::sync_channel(1);
            read(bytes.as_slice(), &sender);
            received.try_recv().expect("something came")
        };
        assert!(matches!(ready(VERSION), Received::Message(FromGame::Ready { .. })));
        assert!(matches!(ready("0.0.1"), Received::OtherVersion));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_was_just_written_starts() {
        use std::fs::{self, File, Permissions};
        use std::os::unix::fs::PermissionsExt;

        let name = format!("lindworm-busy-{}", std::process::id());
        let program = std::env::temp_dir().join(name);
        fs::write(&program, "#!/bin/sh\nexit 7\n").unwrap();
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
        let still_open = File::options().write(true).open(&program).unwrap();
        let other = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            drop(still_open);
        });
        let mut child = start_new(&mut Command::new(&program)).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(7));
        other.join().unwrap();
        fs::remove_file(program).unwrap();
    }
}
