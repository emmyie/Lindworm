//! A connection that exists only in memory. Time goes in steps, one for each tick that a
//! computer of usual speed does.

use lindworm_sim::Rng;

/// The stream of the random numbers of the connection. Any number would do.
const STREAM: u64 = 0x11;

/// How bad the connection between the computers of a [`check_peers`](super::check_peers)
/// is. All of it is the same every time, so a failure can be repeated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Conditions {
    /// Everything random about the connection comes from this.
    pub seed: u64,
    /// Steps that a message takes at least.
    pub delay: u32,
    /// Up to this many steps more, so that messages overtake each other.
    pub jitter: u32,
    /// How many of 100 messages are lost.
    pub lost: u32,
    /// How many of 100 arrive twice.
    pub doubled: u32,
    /// The first step in which nothing gets through, and for how many steps that goes on.
    pub silence: (u32, u32),
    /// How many ticks a computer may do with guesses before it waits. At least 1.
    pub max_ahead: u32,
    /// This player's computer only does one step in so many.
    pub slow: Option<(usize, u32)>,
    /// This player joins once the others are at this tick, and repeats everything up to
    /// there. Everybody knows from the start what its place does until then: what the
    /// recording says.
    pub late: Option<(usize, u32)>,
}

impl Conditions {
    /// Every message arrives, soon and in order.
    pub fn good(seed: u64) -> Conditions {
        Conditions {
            seed,
            delay: 2,
            jitter: 0,
            lost: 0,
            doubled: 0,
            silence: (0, 0),
            max_ahead: 8,
            slow: None,
            late: None,
        }
    }

    /// Late, lost, doubled and mixed up messages, and most of a second without any.
    pub fn bad(seed: u64) -> Conditions {
        Conditions {
            delay: 3,
            jitter: 6,
            lost: 20,
            doubled: 5,
            silence: (100, 40),
            ..Conditions::good(seed)
        }
    }

    fn is_silent(&self, step: u32) -> bool {
        let (first, length) = self.silence;
        step >= first && step - first < length
    }
}

/// What one computer tells another. It says again what the other may not have yet.
#[derive(Clone)]
pub(super) struct Message<I> {
    pub from: usize,
    /// The tick of the first of `inputs`, which are those of the sender.
    pub first_input: u32,
    pub inputs: Vec<I>,
    /// How many ticks had been done in the state of the first of `hashes`.
    pub first_hash: u32,
    /// Only of states that the sender made without a guess.
    pub hashes: Vec<u64>,
    /// How many ticks of the receiver's inputs the sender has.
    pub has_inputs: u32,
    /// How many of the receiver's hashes the sender has.
    pub has_hashes: u32,
}

struct Sent<I> {
    arrives: u32,
    /// Counts all that was sent, so that it shows which message is older.
    number: u64,
    to: usize,
    message: Message<I>,
}

pub(super) struct Link<I> {
    conditions: Conditions,
    random: Rng,
    on_the_way: Vec<Sent<I>>,
    number: u64,
    /// The newest number that arrived, for each receiver and sender.
    newest: Vec<Vec<u64>>,
    pub lost: u32,
    pub doubled: u32,
    /// Messages that arrived after a newer one of the same sender.
    pub overtaken: u32,
}

impl<I: Clone> Link<I> {
    pub fn new(conditions: Conditions, players: usize) -> Link<I> {
        Link {
            conditions,
            random: Rng::new(conditions.seed, STREAM),
            on_the_way: Vec::new(),
            number: 0,
            newest: vec![vec![0; players]; players],
            lost: 0,
            doubled: 0,
            overtaken: 0,
        }
    }

    pub fn send(&mut self, step: u32, to: usize, message: Message<I>) {
        if self.conditions.is_silent(step) || self.random.below(100) < self.conditions.lost {
            self.lost += 1;
            return;
        }
        if self.random.below(100) < self.conditions.doubled {
            self.doubled += 1;
            self.carry(step, to, message.clone());
        }
        self.carry(step, to, message);
    }

    fn carry(&mut self, step: u32, to: usize, message: Message<I>) {
        let jitter = self.random.below(self.conditions.jitter + 1);
        let arrives = step + 1 + self.conditions.delay + jitter;
        self.number += 1;
        self.on_the_way.push(Sent { arrives, number: self.number, to, message });
    }

    /// What has arrived for a computer by now, in the order in which it did.
    pub fn collect(&mut self, step: u32, to: usize) -> Vec<Message<I>> {
        let all = std::mem::take(&mut self.on_the_way).into_iter();
        let (mut arrived, rest): (Vec<_>, Vec<_>) =
            all.partition(|sent| sent.to == to && sent.arrives <= step);
        self.on_the_way = rest;
        arrived.sort_by_key(|sent| (sent.arrives, sent.number));
        for sent in &arrived {
            let newest = &mut self.newest[to][sent.message.from];
            self.overtaken += u32::from(sent.number < *newest);
            *newest = sent.number.max(*newest);
        }
        arrived.into_iter().map(|sent| sent.message).collect()
    }
}
