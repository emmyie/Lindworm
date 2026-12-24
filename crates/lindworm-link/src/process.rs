use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use crate::framing::{self, Piece, Splitter};
use crate::{FromGame, ToGame};

/// The version of the engine that this program was built with.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Tells the game that the editor started it.
pub(crate) const MARK_OF_THE_EDITOR: &str = "LINDWORM_EDITOR";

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
        let mut child = command
            .current_dir(folder)
            .env(MARK_OF_THE_EDITOR, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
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
        let (sender, received) = mpsc::channel();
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

impl Drop for GameProcess {
    fn drop(&mut self) {
        // It may have ended by itself.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read(mut from: impl Read, to: &Sender<Received>) {
    let mut splitter = Splitter::default();
    let mut buffer = vec![0; 1 << 16];
    let mut is_past = false;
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
                Piece::Message(message) => Received::Message(message),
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
            let ready = FromGame::Ready { engine, components: Vec::new(), bots: Vec::new() };
            let mut bytes = Vec::new();
            framing::write(&mut bytes, &ready).expect("memory takes all");
            let (sender, received) = mpsc::channel();
            read(bytes.as_slice(), &sender);
            received.try_recv().expect("something came")
        };
        assert!(matches!(ready(VERSION), Received::Message(FromGame::Ready { .. })));
        assert!(matches!(ready("0.0.1"), Received::OtherVersion));
    }
}
