//! A tiny game for some players, the checks on it, and faults planted to see that they
//! notice them.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use lindworm_sim::{
    EntityId, Fx, Game, Pool, Rng, StateHash, StateHasher, System, Table, Tick, Vec2,
};

use super::meeting::Meeting;
use super::{Conditions, GuessError, check_peers, check_wrong_guesses};
use crate::{Recording, check_rollback};

/// What one player holds down.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Hold {
    x: i8,
    y: i8,
    fire: bool,
    /// Starts the level again.
    again: bool,
}

/// The variants of the rules, to plant faults.
const CORRECT: u8 = 0;
/// Coins count double.
const OTHER_RULE: u8 = 1;
/// Reads a value outside of the game.
const OUTSIDE: u8 = 2;
/// Keeps the best score in a value that a snapshot does not copy.
const FORGETS: u8 = 3;
/// Stops if two players fire in the same tick.
const STOPS_ON_A_GUESS: u8 = 4;

/// Only one test uses [`OUTSIDE`], because tests run at the same time.
static STEPS_OF_ALL_GAMES: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Player,
    Bullet,
    Coin,
}

impl StateHash for Kind {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_into(hasher);
    }
}

/// Players walk on a small field, shoot, and collect coins. Now and then a new level
/// begins, which removes everything but the players.
#[derive(Clone)]
struct Toy<const PLAYERS: u32> {
    /// Which variant of the rules runs. It is code, so it is not hashed.
    rules: u8,
    random: Rng,
    things: Pool<Kind>,
    place: Table<Vec2>,
    way: Table<Vec2>,
    players: Vec<EntityId>,
    scores: Vec<u32>,
    level: u32,
    best: Rc<Cell<u32>>,
}

/// The field goes from 0 to this in both directions.
const SIZE: i32 = 5;
/// Coins of all players together that end a level.
const PER_LEVEL: u32 = 6;

impl<const PLAYERS: u32> StateHash for Toy<PLAYERS> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Toy { rules: _, random, things, place, way, players, scores, level, best } = self;
        random.hash_into(hasher);
        things.hash_into(hasher);
        place.hash_into(hasher);
        way.hash_into(hasher);
        players.hash_into(hasher);
        scores.hash_into(hasher);
        level.hash_into(hasher);
        best.get().hash_into(hasher);
    }
}

fn cell(x: i32, y: i32) -> Vec2 {
    Vec2::new(Fx::int(x.clamp(0, SIZE)), Fx::int(y.clamp(0, SIZE)))
}

fn moved(from: Vec2, x: i8, y: i8) -> Vec2 {
    cell(from.x.floor() + i32::from(x), from.y.floor() + i32::from(y))
}

impl<const PLAYERS: u32> Toy<PLAYERS> {
    fn add(&mut self, kind: Kind, place: Vec2) -> EntityId {
        let id = self.things.add(kind);
        self.place.set(id, place);
        id
    }

    fn remove(&mut self, id: EntityId) {
        self.things.remove(id);
        self.place.remove(id);
        self.way.remove(id);
    }

    fn of_kind(&self, kind: Kind) -> Vec<(EntityId, Vec2)> {
        let ids = self.things.iter().filter(|(_, it)| **it == kind);
        ids.map(|(id, _)| (id, self.place[id])).collect()
    }

    /// Everything goes, and the players come back at places of their own.
    fn start_level(&mut self) {
        let old = std::mem::take(&mut self.things);
        self.things.continue_after(&old);
        self.place = Table::new();
        self.way = Table::new();
        self.players = (0..PLAYERS as i32)
            .map(|player| self.add(Kind::Player, cell(player * 2, player)))
            .collect();
        self.level += 1;
    }
}

fn walk<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, tick: &Tick<'_, Hold>) {
    for (id, hold) in game.players.clone().into_iter().zip(tick.inputs) {
        game.place[id] = moved(game.place[id], hold.x, hold.y);
        if hold.x != 0 || hold.y != 0 {
            game.way.set(id, moved(cell(2, 2), hold.x, hold.y) - cell(2, 2));
        }
    }
}

fn shoot<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, tick: &Tick<'_, Hold>) {
    if game.rules == STOPS_ON_A_GUESS {
        assert!(tick.inputs.iter().filter(|hold| hold.fire).count() < 2, "planted");
    }
    for (id, hold) in game.players.clone().into_iter().zip(tick.inputs) {
        if hold.fire && tick.number.is_multiple_of(4) {
            let way = game.way.get(id).copied().unwrap_or(cell(1, 0));
            let bullet = game.add(Kind::Bullet, game.place[id]);
            game.way.set(bullet, way);
        }
    }
}

fn fly<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, _: &Tick<'_, Hold>) {
    for (id, place) in game.of_kind(Kind::Bullet) {
        let next = place + game.way[id];
        if next == cell(next.x.floor(), next.y.floor()) {
            game.place[id] = next;
        } else {
            game.remove(id);
        }
    }
}

fn drop_coins<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, _: &Tick<'_, Hold>) {
    if game.rules == OUTSIDE && STEPS_OF_ALL_GAMES.fetch_add(1, Ordering::Relaxed) % 97 == 96 {
        game.random.next_u32();
    }
    if game.random.below(5) == 0 && game.of_kind(Kind::Coin).len() < 8 {
        let [x, y] = [0, 1].map(|_| game.random.below(SIZE as u32 + 1) as i32);
        game.add(Kind::Coin, cell(x, y));
    }
}

fn collide<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, _: &Tick<'_, Hold>) {
    let worth = if game.rules == OTHER_RULE { 2 } else { 1 };
    for (coin, place) in game.of_kind(Kind::Coin) {
        let taker = game.players.iter().position(|id| game.place[*id] == place);
        let is_hit = game.of_kind(Kind::Bullet).iter().any(|(_, bullet)| *bullet == place);
        if let Some(player) = taker {
            game.scores[player] += worth;
        }
        if taker.is_some() || is_hit {
            game.remove(coin);
        }
    }
    if game.rules == FORGETS {
        let score = game.scores.iter().sum();
        game.best.set(game.best.get().max(score));
    }
}

fn next_level<const PLAYERS: u32>(game: &mut Toy<PLAYERS>, tick: &Tick<'_, Hold>) {
    let is_full = game.scores.iter().sum::<u32>() >= PER_LEVEL * game.level;
    // Only on some ticks, so that a level lasts.
    let is_asked = tick.number % 16 == 0 && tick.inputs.iter().any(|hold| hold.again);
    if is_full || is_asked {
        game.start_level();
    }
}

impl<const PLAYERS: u32> Game for Toy<PLAYERS> {
    type Input = Hold;
    /// The variant of the rules.
    type Start = u8;
    const NAME: &'static str = "toy";
    const PLAYERS: u32 = PLAYERS;
    const SYSTEMS: &'static [System<Toy<PLAYERS>>] = &[
        System { name: "walk", run: walk },
        System { name: "shoot", run: shoot },
        System { name: "fly", run: fly },
        System { name: "drop_coins", run: drop_coins },
        System { name: "collide", run: collide },
        System { name: "next_level", run: next_level },
    ];

    fn new(seed: u64, rules: &u8) -> Toy<PLAYERS> {
        let mut game = Toy {
            rules: *rules,
            random: Rng::new(seed, 0),
            things: Pool::new(),
            place: Table::new(),
            way: Table::new(),
            players: Vec::new(),
            scores: vec![0; PLAYERS as usize],
            level: 0,
            best: Rc::default(),
        };
        game.start_level();
        game
    }
}

/// Players who change what they hold now and then, as people do.
fn recording<const PLAYERS: u32>(rules: u8, seed: u64, ticks: u32) -> Recording<Toy<PLAYERS>> {
    let mut random = Rng::new(seed, 1);
    let mut held = vec![Hold::default(); PLAYERS as usize];
    let mut recording = Recording::new(seed, &rules);
    for _ in 0..ticks {
        for hold in &mut held {
            if random.below(8) == 0 {
                let [x, y] = [0, 1].map(|_| random.below(3) as i8 - 1);
                let fire = random.below(2) == 0;
                *hold = Hold { x, y, fire, again: random.below(20) == 0 };
            }
        }
        recording.push(&held);
    }
    recording
}

#[test]
fn the_toy_does_what_the_checks_need() {
    let recording = recording::<2>(CORRECT, 1, 600);
    let mut sim = recording.first_state();
    recording.ticks().for_each(|inputs| sim.step(inputs));
    let game = sim.game();
    assert!(game.level > 3, "{}", game.level);
    assert!(game.scores.iter().all(|score| *score > 0), "{:?}", game.scores);
}

#[test]
fn players_on_a_good_connection_guess_wrong_and_end_the_same() {
    let seen = check_peers(&recording::<2>(CORRECT, 1, 600), &Conditions::good(1)).unwrap();
    assert!(seen.rollbacks > 20 && seen.deepest >= 2, "{seen:?}");
    assert_eq!((seen.lost, seen.doubled, seen.overtaken), (0, 0, 0));
}

#[test]
fn players_on_a_bad_connection_end_the_same() {
    for seed in 0..12 {
        let conditions = Conditions::bad(seed);
        let seen = check_peers(&recording::<2>(CORRECT, seed, 600), &conditions).unwrap();
        assert!(seen.lost > 50 && seen.doubled > 5 && seen.overtaken > 20, "{seen:?}");
        // They reached the limit and waited, at the latest during the silence.
        assert!(seen.deepest == 8 && seen.waits > 20, "{seen:?}");
    }
}

#[test]
fn four_players_end_the_same_however_far_they_may_go_ahead() {
    for max_ahead in [1, 3, 8, 40] {
        let conditions = Conditions { max_ahead, ..Conditions::bad(5) };
        let seen = check_peers(&recording::<4>(CORRECT, 5, 400), &conditions).unwrap();
        assert!(seen.deepest <= max_ahead && seen.rollbacks > 0, "{max_ahead}: {seen:?}");
    }
}

#[test]
fn a_player_can_join_late_and_one_can_be_much_slower() {
    let recording = recording::<3>(CORRECT, 2, 600);
    let late = Conditions { late: Some((2, 400)), ..Conditions::bad(2) };
    let seen = check_peers(&recording, &late).unwrap();
    // The others were at tick 400 when it began at tick 0, and waited for it.
    assert!(seen.waits > 20 && seen.steps > 600, "{seen:?}");
    let slow = Conditions { slow: Some((0, 5)), ..Conditions::bad(3) };
    let seen = check_peers(&recording, &slow).unwrap();
    assert!(seen.steps >= 5 * 599 && seen.waits > 1000, "{seen:?}");
    check_peers(&recording, &Conditions { late: slow.late, ..slow }).unwrap();
}

#[test]
fn a_connection_that_loses_everything_is_named() {
    let conditions = Conditions { lost: 100, ..Conditions::good(9) };
    let error = check_peers(&recording::<2>(CORRECT, 1, 100), &conditions).unwrap_err();
    let text = error.to_string();
    assert!(text.starts_with("connection with seed 9: no end after"), "{text}");
    assert!(text.contains("player 1 is at tick 8 and heard the others up to tick 0"), "{text}");
}

/// Two computers, of which the second one starts from something else.
fn meet(first: Recording<Toy<2>>, second: Recording<Toy<2>>) -> GuessError {
    let truth = first.clone();
    let mut meeting = Meeting::new(&[first, second], Conditions::bad(7));
    meeting.hold(&truth).unwrap_err()
}

#[test]
fn computers_that_agree_are_still_compared_with_the_truth() {
    let (truth, mut other) = (recording::<2>(CORRECT, 1, 100), recording(CORRECT, 1, 100));
    other.seed = 2;
    let mut meeting = Meeting::new(&[other.clone(), other], Conditions::good(1));
    let error = meeting.hold(&truth).unwrap_err();
    assert!(error.to_string().contains("agree with each other, but after 0 ticks"), "{error}");
}

#[test]
fn another_rule_on_one_computer_is_noticed() {
    let error = meet(recording(CORRECT, 1, 600), recording(OTHER_RULE, 1, 600));
    let text = error.to_string();
    // The first coin that somebody takes counts differently.
    assert!(error.tick > 0 && error.tick < 100, "{text}");
    assert!(text.contains("first differ after"), "{text}");
    assert!(text.contains("That of player 1 differs from a run that knew all inputs."), "{text}");
    assert!(!text.contains("That of player 0"), "{text}");
}

#[test]
fn another_seed_on_one_computer_is_noticed() {
    let mut second = recording(CORRECT, 1, 600);
    second.seed = 2;
    let error = meet(recording(CORRECT, 1, 600), second);
    assert_eq!(error.tick, 0, "{error}");
}

#[test]
fn a_value_outside_of_the_game_is_noticed() {
    let recording = recording::<2>(OUTSIDE, 1, 600);
    let error = check_peers(&recording, &Conditions::bad(1)).unwrap_err();
    assert!(error.to_string().contains("first differ after"), "{error}");
}

#[test]
fn a_snapshot_that_misses_something_is_noticed() {
    let recording = recording::<2>(FORGETS, 1, 600);
    let error = check_peers(&recording, &Conditions::bad(1)).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("Its last wrong guess before that was at tick"), "{text}");
}

/// The hashes of guessed ticks differ without anything being wrong with the game, which
/// is why only confirmed ones are told.
#[test]
fn the_hash_of_a_guessed_tick_would_be_noticed() {
    let recording = recording::<2>(CORRECT, 1, 600);
    let mut meeting = Meeting::new(&[recording.clone(), recording.clone()], Conditions::bad(1));
    meeting.peers[1].tells_guesses = true;
    let error = meeting.hold(&recording).unwrap_err();
    assert_eq!(error.peer, Some(0), "{error}");
    assert!(error.to_string().contains("That of player 1 differs"), "{error}");
}

/// Players who take turns to fire, so that both never do it at once. A guess that one
/// of them goes on can break that.
#[cfg(panic = "unwind")]
fn taking_turns() -> Recording<Toy<2>> {
    let mut recording = Recording::new(3, &STOPS_ON_A_GUESS);
    for tick in 0..300 {
        let holds = [0, 1].map(|player| Hold { fire: tick / 20 % 2 == player, ..Hold::default() });
        recording.push(&holds);
    }
    recording
}

#[test]
#[cfg(panic = "unwind")]
fn rules_that_stop_on_a_guess_are_named() {
    let recording = taking_turns();
    crate::play(&recording).unwrap();
    let error = check_wrong_guesses(&recording, 4..=4).unwrap_err().to_string();
    assert!(error.contains("in system `shoot`: planted, with inputs that were guessed"), "{error}");
    let error = check_peers(&recording, &Conditions::bad(3)).unwrap_err().to_string();
    assert!(error.contains("It had guessed the inputs of the players ["), "{error}");
}

#[test]
fn right_rules_pass_with_wrong_guesses_of_any_depth() {
    let one = recording::<1>(CORRECT, 1, 600);
    for depths in [1..=1, 2..=2, 8..=8, 60..=60, 1..=30, 700..=700] {
        check_wrong_guesses(&one, depths).unwrap();
    }
    check_wrong_guesses(&recording::<4>(CORRECT, 1, 300), 1..=12).unwrap();
}

/// Repeating the same inputs writes the same value again, and so misses it.
#[test]
fn only_wrong_guesses_notice_a_best_score_that_is_not_copied() {
    let recording = recording::<1>(FORGETS, 1, 600);
    check_rollback(&recording, 8).unwrap();
    let error = check_wrong_guesses(&recording, 8..=8).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("it went back 8 ticks to tick"), "{text}");
    assert!(text.contains("after guessing [Hold"), "{text}");
}

#[test]
#[should_panic(expected = "no guess can be wrong")]
fn a_recording_without_anything_to_guess_is_refused() {
    let mut recording = Recording::<Toy<1>>::new(1, &CORRECT);
    (0..50).for_each(|_| recording.push(&[Hold::default()]));
    let _ = check_wrong_guesses(&recording, 8..=8);
}
