//! All computers of a run and the connection between them, step by step.

use std::fmt::Debug;

use lindworm_sim::Game;

use super::GuessError;
use super::link::{Conditions, Link};
use super::peer::Peer;
use crate::{Crash, Recording, play};

/// How many ticks a computer that joined late does in one step, until it has caught up.
const CATCH_UP: u32 = 8;

/// What happened during a [`check_peers`] that found nothing wrong. A test can ask it
/// whether the check had something to do.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Seen {
    pub steps: u32,
    /// How often a computer went back after a wrong guess, and the most ticks at once.
    pub rollbacks: u32,
    pub deepest: u32,
    /// How often a computer did not do a tick, because it was too far ahead.
    pub waits: u32,
    pub lost: u32,
    pub doubled: u32,
    /// Messages that arrived after a newer one of the same sender.
    pub overtaken: u32,
}

/// Plays a run with one computer for each player. Each knows the inputs of its own player,
/// hears of the others over a connection that is as bad as `conditions` say, guesses what
/// is missing, and goes back to the first wrong guess. The computers compare the hashes of
/// all ticks without guesses, and at the end each is compared with a run that knew all
/// inputs from the start.
///
/// # Errors
///
/// If two computers come to another state, if a rule panics, or if they never get to the
/// end, for example because every message is lost.
///
/// # Panics
///
/// If the game has only one player, for which there is
/// [`check_wrong_guesses`](super::check_wrong_guesses), or if `conditions` name a player
/// that the game does not have, or a `max_ahead` of 0.
pub fn check_peers<G: Game>(
    recording: &Recording<G>,
    conditions: &Conditions,
) -> Result<Seen, GuessError>
where
    G::Input: PartialEq + Default + Debug,
{
    let starts = vec![recording.clone(); G::PLAYERS as usize];
    Meeting::new(&starts, *conditions).hold(recording)
}

pub(super) struct Meeting<G: Game> {
    conditions: Conditions,
    pub peers: Vec<Peer<G>>,
    link: Link<G::Input>,
    has_joined: bool,
    seen: Seen,
}

impl<G: Game> Meeting<G>
where
    G::Input: PartialEq + Default + Debug,
{
    /// `starts` has for each computer what it starts from. They are the same, unless a
    /// test plants a difference.
    pub fn new(starts: &[Recording<G>], conditions: Conditions) -> Meeting<G> {
        let players = G::PLAYERS as usize;
        assert!(players >= 2, "one player alone has nobody to guess: use check_wrong_guesses");
        assert!(conditions.max_ahead > 0, "a computer that may not go ahead at all never starts");
        assert!(conditions.slow.is_none_or(|(player, every)| player < players && every > 0));
        assert!(conditions.late.is_none_or(|(player, _)| player < players));
        let mut peers: Vec<Peer<G>> =
            starts.iter().enumerate().map(|(me, start)| Peer::new(me, start)).collect();
        if let Some((late, tick)) = conditions.late {
            let before = starts[late].ticks().take(tick as usize).map(|inputs| inputs[late]);
            let before: Vec<G::Input> = before.collect();
            peers.iter_mut().for_each(|peer| peer.known[late].clone_from(&before));
        }
        Meeting {
            conditions,
            peers,
            link: Link::new(conditions, players),
            has_joined: conditions.late.is_none(),
            seen: Seen::default(),
        }
    }

    /// Goes on until every computer is done. `truth` is the run that knows all inputs.
    pub fn hold(&mut self, truth: &Recording<G>) -> Result<Seen, GuessError> {
        let expected = play(truth).map_err(|error| self.error(None, 0, &error.to_string()))?;
        let length = expected.len() as u32 - 1;
        // Far more than any connection needs that lets something through.
        let limit = length
            .saturating_add(100)
            .saturating_mul(100)
            .saturating_add(self.conditions.silence.1);
        for step in 0..limit {
            self.let_join(length);
            for me in 0..self.peers.len() {
                if self.is_awake(me, step) {
                    self.turn(me, step, &expected)?;
                }
            }
            if self.peers.iter().all(Peer::is_done) {
                self.compare_with(&expected)?;
                return Ok(self.sum_up(step + 1));
            }
        }
        Err(self.stuck(limit))
    }

    fn let_join(&mut self, length: u32) {
        let Some((late, tick)) = self.conditions.late else { return };
        let mut others = self.peers.iter().filter(|peer| peer.me != late);
        self.has_joined |= others.all(|peer| peer.sim.tick() >= tick.min(length));
    }

    fn is_here(&self, me: usize) -> bool {
        self.has_joined || self.conditions.late.is_none_or(|(late, _)| late != me)
    }

    fn is_awake(&self, me: usize, step: u32) -> bool {
        let is_resting = |(slow, every)| slow == me && !step.is_multiple_of(every);
        self.is_here(me) && !self.conditions.slow.is_some_and(is_resting)
    }

    fn turn(&mut self, me: usize, step: u32, expected: &[u64]) -> Result<(), GuessError> {
        for message in self.link.collect(step, me) {
            self.peers[me].receive(message);
        }
        self.peers[me].correct().map_err(|crash| self.crashed(me, &crash))?;
        self.peers[me].confirm();
        self.run(me).map_err(|crash| self.crashed(me, &crash))?;
        self.peers[me].confirm();
        if let Some((other, tick)) = self.peers[me].first_difference() {
            return Err(self.differ(me, other, tick, expected));
        }
        for other in (0..self.peers.len()).filter(|other| *other != me) {
            // Nobody is there yet to get it.
            if self.is_here(other) {
                let message = self.peers[me].message_for(other);
                self.link.send(step, other, message);
            }
        }
        Ok(())
    }

    /// Does the ticks of one step: none if it is too far ahead, and more than one if it
    /// joined late and is still behind.
    fn run(&mut self, me: usize) -> Result<(), Crash> {
        let is_late = self.conditions.late.is_some_and(|(late, _)| late == me);
        let peer = &mut self.peers[me];
        for _ in 0..if is_late { CATCH_UP } else { 1 } {
            if peer.sim.tick() == peer.length() {
                break;
            }
            if peer.sim.tick() >= peer.heard() + self.conditions.max_ahead {
                self.seen.waits += 1;
                break;
            }
            peer.advance()?;
            if peer.sim.tick() >= peer.heard() {
                break;
            }
        }
        Ok(())
    }

    fn compare_with(&self, expected: &[u64]) -> Result<(), GuessError> {
        for peer in &self.peers {
            let same = expected.iter().zip(&peer.hashes).take_while(|(a, b)| a == b).count();
            if same < expected.len() {
                let message = format!(
                    "the computers agree with each other, but after {same} ticks they differ \
                     from a run that knew all inputs from the start. Going back, or a \
                     snapshot, changes the state of all of them in the same way."
                );
                return Err(self.error(Some(peer.me), same as u32, &message));
            }
        }
        Ok(())
    }

    fn sum_up(&self, steps: u32) -> Seen {
        let corrections = || self.peers.iter().flat_map(|peer| &peer.corrections);
        Seen {
            steps,
            rollbacks: corrections().count() as u32,
            deepest: corrections().map(|it| it.from - it.tick).max().unwrap_or(0),
            lost: self.link.lost,
            doubled: self.link.doubled,
            overtaken: self.link.overtaken,
            ..self.seen
        }
    }

    fn error(&self, peer: Option<usize>, tick: u32, what: &str) -> GuessError {
        let seed = self.conditions.seed;
        let who = peer.map_or(String::new(), |peer| format!(", computer of player {peer}"));
        let message = format!("connection with seed {seed}{who}: {what}");
        GuessError { peer, tick, message }
    }

    fn differ(&self, me: usize, other: usize, tick: u32, expected: &[u64]) -> GuessError {
        let is_wrong = |peer: &usize| {
            self.peers[*peer].hashes.get(tick as usize) != expected.get(tick as usize)
        };
        // If neither is known to be wrong yet, the other one told more than it has.
        let mut wrong: Vec<usize> = [me, other].into_iter().filter(is_wrong).collect();
        if wrong.is_empty() {
            wrong.push(other);
        }
        let who: Vec<String> = wrong.iter().map(|peer| self.story(*peer, tick)).collect();
        let message = format!(
            "it noticed that it and the computer of player {other} first differ after {tick} \
             ticks. {}",
            who.join(" ")
        );
        self.error(Some(me), tick, &message)
    }

    /// What is known about a computer that differs from a run that knew all inputs.
    fn story(&self, peer: usize, tick: u32) -> String {
        let start = format!("That of player {peer} differs from a run that knew all inputs.");
        let before = self.peers[peer].corrections.iter().filter(|it| it.tick < tick);
        let Some(last) = before.max_by_key(|it| (it.tick, it.from)) else {
            return format!("{start} It had not gone back before that, so going back is not why.");
        };
        format!(
            "{start} Its last wrong guess before that was at tick {}, for player {}: {:?} and \
             not {:?}. It went back there from tick {}.",
            last.tick, last.player, last.guessed, last.real, last.from
        )
    }

    fn crashed(&self, me: usize, crash: &Crash) -> GuessError {
        let known = self.peers[me].known.iter().enumerate();
        let guessed: Vec<usize> = known
            .filter(|(_, known)| known.len() <= crash.tick as usize)
            .map(|(player, _)| player)
            .collect();
        let message = format!("{crash}. It had guessed the inputs of the players {guessed:?}.");
        self.error(Some(me), crash.tick, &message)
    }

    fn stuck(&self, steps: u32) -> GuessError {
        let places: Vec<String> = self
            .peers
            .iter()
            .map(|peer| {
                let (me, at, heard) = (peer.me, peer.sim.tick(), peer.heard());
                format!("player {me} is at tick {at} and heard the others up to tick {heard}")
            })
            .collect();
        let tick = self.peers.iter().map(|peer| peer.sim.tick()).min().unwrap_or(0);
        let message = format!("no end after {steps} steps: {}.", places.join(", "));
        self.error(None, tick, &message)
    }
}
