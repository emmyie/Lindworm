use alloc::string::String;

use crate::{StateHash, StateHasher};

/// What a system may know about the current tick.
pub struct Tick<'a, I> {
    pub number: u32,
    /// One input per player. There can be more than [`Game::PLAYERS`].
    pub inputs: &'a [I],
}

/// One named step of the rules.
pub struct System<G: Game> {
    pub name: &'static str,
    pub run: fn(&mut G, &Tick<'_, G::Input>),
}

/// The complete state of a game, and the rules that change it.
pub trait Game: Clone + StateHash + 'static {
    /// What one player does during one tick, as integers.
    type Input: Copy + 'static;
    /// What a run starts from besides its seed, such as a scene. Use `()` for a game
    /// that always starts the same way.
    type Start: Clone + 'static;

    const NAME: &'static str;
    /// How many inputs every tick has at least. In a game that people can join, some ticks
    /// have more.
    const PLAYERS: u32;
    /// Every rule, in the order it runs each tick.
    const SYSTEMS: &'static [System<Self>];

    /// The state before the first tick. It may depend on nothing but `seed` and
    /// `start`.
    fn new(seed: u64, start: &Self::Start) -> Self;

    /// Calls `part` with each part of the state and its name, in the order in which
    /// [`StateHash`] takes them. A check that fails can then say where two states differ.
    fn hash_parts(&self, part: &mut dyn FnMut(&'static str, &dyn StateHash)) {
        part("the state", self);
    }

    /// The same state, in which everything that is only kept to save time is worked out
    /// from nothing. A check goes on with it to notice a shortcut that became wrong. A
    /// game without any can leave this as it is.
    fn rebuilt(&self) -> Self {
        self.clone()
    }

    /// Roughly how much memory a copy of the state takes. Whoever keeps many copies keeps
    /// fewer of a large one. With 0, it does not matter.
    fn bytes(&self) -> u64 {
        0
    }

    /// Says in words what differs in one of the [parts](Game::hash_parts) from the same
    /// part of the state that was `expected`, if more can be told than the name of the part.
    fn describe_difference(&self, expected: &Self, part: &'static str) -> Option<String> {
        let _ = (expected, part);
        None
    }
}

/// A running game: its state plus the tick number. Clone it for a snapshot.
#[derive(Clone)]
pub struct Sim<G> {
    tick: u32,
    game: G,
}

impl<G: Game> Sim<G> {
    pub fn new(seed: u64, start: &G::Start) -> Sim<G> {
        Sim { tick: 0, game: G::new(seed, start) }
    }

    /// How many ticks have been completed.
    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn game(&self) -> &G {
        &self.game
    }

    /// Advances the game by one tick.
    ///
    /// # Panics
    ///
    /// If `inputs` holds fewer than [`Game::PLAYERS`], or if a rule panics.
    #[track_caller]
    pub fn step(&mut self, inputs: &[G::Input]) {
        self.step_observed(inputs, &mut |_| {});
    }

    /// Like [`Sim::step`], but reports the name of each system before it runs,
    /// so that a panic can be traced to a system.
    #[track_caller]
    pub fn step_observed(
        &mut self,
        inputs: &[G::Input],
        before_system: &mut dyn FnMut(&'static str),
    ) {
        assert!(
            u32::try_from(inputs.len()).is_ok_and(|count| count >= G::PLAYERS),
            "{} needs one input for each of its {} players, but got {}",
            G::NAME,
            G::PLAYERS,
            inputs.len()
        );
        let tick = Tick { number: self.tick, inputs };
        for system in G::SYSTEMS {
            before_system(system.name);
            (system.run)(&mut self.game, &tick);
        }
        self.tick += 1;
    }

    /// The same game with its state [rebuilt](Game::rebuilt).
    pub fn rebuilt(&self) -> Sim<G> {
        Sim { tick: self.tick, game: self.game.rebuilt() }
    }

    /// Sums up the tick number and the complete state. Two runs that have the
    /// same hash after every tick are taken to be identical.
    pub fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.tick.hash_into(&mut hasher);
        self.game.hash_into(&mut hasher);
        hasher.finish()
    }
}
