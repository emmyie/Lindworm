//! One computer: it has the game, the inputs of its own player, and what it heard of the
//! others.

use std::collections::VecDeque;

use lindworm_sim::{Game, Sim};

use super::link::Message;
use crate::{Crash, Recording, step_or_crash};

/// How many inputs or hashes one message has at most.
const PER_MESSAGE: usize = 32;

/// A tick that was done, and that may have to be done again.
struct Guessed<G: Game> {
    before: Sim<G>,
    inputs: Vec<G::Input>,
    /// The hash of the state after it.
    after: u64,
}

/// A guess that was wrong, and made the computer go back.
pub(super) struct Correction<I> {
    pub player: usize,
    pub tick: u32,
    pub guessed: I,
    pub real: I,
    /// The tick that the computer was at.
    pub from: u32,
}

pub(super) struct Peer<G: Game> {
    pub me: usize,
    /// What this computer starts from, and what its player does.
    recording: Recording<G>,
    pub sim: Sim<G>,
    /// Each tick that was done while an input of it, or of a tick before, was a guess.
    ahead: VecDeque<Guessed<G>>,
    /// What each player really did, from tick 0 on, as far as this computer knows.
    pub known: Vec<Vec<G::Input>>,
    /// Of the states without guesses: first before tick 0, then after every tick.
    pub hashes: Vec<u64>,
    /// The same as each other computer told it.
    theirs: Vec<Vec<u64>>,
    /// How many of `theirs` were compared with `hashes`.
    compared: Vec<usize>,
    /// How many of this computer's inputs and hashes each other one has.
    has_inputs: Vec<u32>,
    has_hashes: Vec<u32>,
    pub corrections: Vec<Correction<G::Input>>,
    /// A planted fault: it also tells hashes of states that were guessed.
    #[cfg(test)]
    pub tells_guesses: bool,
}

impl<G: Game> Peer<G>
where
    G::Input: PartialEq + Default,
{
    pub fn new(me: usize, recording: &Recording<G>) -> Peer<G> {
        let players = G::PLAYERS as usize;
        let sim = recording.first_state();
        Peer {
            me,
            recording: recording.clone(),
            hashes: vec![sim.hash()],
            sim,
            ahead: VecDeque::new(),
            known: vec![Vec::new(); players],
            theirs: vec![Vec::new(); players],
            compared: vec![0; players],
            has_inputs: vec![0; players],
            has_hashes: vec![0; players],
            corrections: Vec::new(),
            #[cfg(test)]
            tells_guesses: false,
        }
    }

    pub fn length(&self) -> u32 {
        self.recording.ticks().count() as u32
    }

    /// The last tick that was done without any guess before it.
    fn confirmed(&self) -> u32 {
        self.sim.tick().saturating_sub(self.ahead.len() as u32)
    }

    /// The ticks of inputs that it has of every other player.
    pub fn heard(&self) -> u32 {
        let others = self.known.iter().enumerate().filter(|(player, _)| *player != self.me);
        others.map(|(_, known)| known.len() as u32).min().unwrap_or(0)
    }

    pub fn receive(&mut self, message: Message<G::Input>) {
        let from = message.from;
        append(&mut self.known[from], message.first_input, &message.inputs);
        append(&mut self.theirs[from], message.first_hash, &message.hashes);
        self.has_inputs[from] = self.has_inputs[from].max(message.has_inputs);
        self.has_hashes[from] = self.has_hashes[from].max(message.has_hashes);
    }

    /// Goes back to the first wrong guess, and does the ticks since then again.
    pub fn correct(&mut self) -> Result<(), Crash> {
        let Some((back, player)) = self.first_wrong_guess() else { return Ok(()) };
        let tick = self.confirmed() + back as u32;
        let from = self.sim.tick();
        let guessed = self.ahead[back].inputs[player];
        let real = self.known[player][tick as usize];
        self.corrections.push(Correction { player, tick, guessed, real, from });
        self.sim = self.ahead[back].before.clone();
        self.ahead.truncate(back);
        while self.sim.tick() < from {
            self.advance()?;
        }
        Ok(())
    }

    /// The place in `ahead` and the player of it.
    fn first_wrong_guess(&self) -> Option<(usize, usize)> {
        let first = self.confirmed() as usize;
        self.ahead.iter().enumerate().find_map(|(place, tick)| {
            let used = &tick.inputs;
            let is_wrong = |player: &usize| {
                let real = self.known[*player].get(first + place);
                real.is_some_and(|real| *real != used[*player])
            };
            Some((place, (0..used.len()).find(is_wrong)?))
        })
    }

    /// Does the next tick. What it has not heard, it guesses: a player goes on as before.
    pub fn advance(&mut self) -> Result<(), Crash> {
        let tick = self.sim.tick() as usize;
        if self.known[self.me].len() == tick {
            let own = self.recording.inputs_at(self.sim.tick()).expect("not after the end");
            self.known[self.me].push(own[self.me]);
        }
        let guess =
            |known: &Vec<G::Input>| known.get(tick).or(known.last()).copied().unwrap_or_default();
        let inputs: Vec<G::Input> = self.known.iter().map(guess).collect();
        let before = self.sim.clone();
        step_or_crash(&mut self.sim, &inputs)?;
        let after = self.sim.hash();
        self.ahead.push_back(Guessed { before, inputs, after });
        #[cfg(test)]
        if self.tells_guesses {
            self.note_hash(self.sim.tick(), after);
        }
        Ok(())
    }

    /// Takes the hashes of the ticks that no guess is left in. Call [`Peer::correct`] first.
    pub fn confirm(&mut self) {
        loop {
            let tick = self.confirmed();
            if self.known.iter().any(|known| known.len() <= tick as usize) {
                break;
            }
            let Some(done) = self.ahead.pop_front() else { break };
            self.note_hash(tick + 1, done.after);
        }
    }

    fn note_hash(&mut self, tick: u32, hash: u64) {
        if self.hashes.len() == tick as usize {
            self.hashes.push(hash);
        }
    }

    /// The first tick where another computer has another state, and which one.
    pub fn first_difference(&mut self) -> Option<(usize, u32)> {
        for (other, theirs) in self.theirs.iter().enumerate() {
            while self.compared[other] < theirs.len().min(self.hashes.len()) {
                let tick = self.compared[other];
                if theirs[tick] != self.hashes[tick] {
                    return Some((other, tick as u32));
                }
                self.compared[other] += 1;
            }
        }
        None
    }

    pub fn message_for(&self, other: usize) -> Message<G::Input> {
        let first_input = self.has_inputs[other];
        let first_hash = self.has_hashes[other];
        Message {
            from: self.me,
            first_input,
            inputs: part(&self.known[self.me], first_input),
            first_hash,
            hashes: part(&self.hashes, first_hash),
            has_inputs: self.known[other].len() as u32,
            has_hashes: self.theirs[other].len() as u32,
        }
    }

    /// Whether it has done all ticks, and compared them with all other computers.
    pub fn is_done(&self) -> bool {
        let all = self.length() as usize + 1;
        let mut others = self.compared.iter().enumerate().filter(|(other, _)| *other != self.me);
        self.sim.tick() == self.length()
            && self.ahead.is_empty()
            && others.all(|(_, compared)| *compared == all)
    }
}

/// What a message has from `first` on.
fn part<T: Clone>(all: &[T], first: u32) -> Vec<T> {
    all.iter().skip(first as usize).take(PER_MESSAGE).cloned().collect()
}

/// Adds what is new of a part that begins at `first`, if nothing is missing before it.
/// A part that begins after a gap is dropped without a word. That is on purpose: the
/// sender tells everything again in a later message, and nothing is done with half a part.
fn append<T: Clone>(all: &mut Vec<T>, first: u32, part: &[T]) {
    if let Some(known) = all.len().checked_sub(first as usize) {
        all.extend(part.iter().skip(known).cloned());
    }
}
