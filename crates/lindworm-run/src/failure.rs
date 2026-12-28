//! What goes wrong in a run, and how to tell it to somebody.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use lindworm_sim::Sim;
use lindworm_world::{ActionKind, Actions, Button, Pad, PadBits, Pads, Project, Ways};

use crate::run_file::RunFile;
use crate::{message_of, step_or_crash};

/// How much of what was pressed is written out in a message.
const MOST_LINES: usize = 30;

/// A check that does not hold, or a rule that panics.
#[derive(Clone, Debug)]
pub(crate) enum Wrong {
    Check { name: &'static str, said: String },
    Panic { system: &'static str, said: String },
}

impl Wrong {
    /// Whether it is the same mistake. Its words can name other places or objects.
    pub(crate) fn is_like(&self, other: &Wrong) -> bool {
        match (self, other) {
            (Wrong::Check { name: a, .. }, Wrong::Check { name: b, .. }) => a == b,
            (Wrong::Panic { system: a, said: x }, Wrong::Panic { system: b, said: y }) => {
                a == b && without_numbers(x) == without_numbers(y)
            }
            _ => false,
        }
    }
}

fn without_numbers(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_ascii_digit()).collect()
}

/// Does one tick, and says what is wrong after it. A rule that panics leaves a half
/// updated state, which must not be used again.
pub(crate) fn step_and_check<W: Project>(sim: &mut Sim<W>, pads: &Pads) -> Option<Wrong> {
    if let Err(crash) = step_or_crash(sim, pads) {
        return Some(Wrong::Panic { system: crash.system, said: crash.message });
    }
    W::CHECKS.iter().find_map(|(name, check)| {
        let said = catch_unwind(AssertUnwindSafe(|| check(sim.game())))
            .unwrap_or_else(|panic| Some(format!("it stopped: {}", message_of(&*panic))))?;
        Some(Wrong::Check { name, said })
    })
}

/// A run in which a rule panics or a [check](lindworm_world::Check) does not hold.
///
/// Printed, it says what is wrong, when, and what was pressed to get there. `unwrap`
/// prints the same.
pub struct Failure {
    /// The run, which fails in its last tick. `run.write()` is the text of a file for
    /// [`RunFile::parse`].
    pub run: RunFile,
    /// How many ticks the run had before it was made shorter.
    pub ticks_before: u32,
    pub(crate) wrong: Wrong,
    /// Whether it fails the same way when it is repeated from the start.
    pub(crate) repeats: bool,
}

impl Failure {
    /// Whether the run fails the same way when it is repeated from the start. It does
    /// not if the rules use something outside of the world.
    pub fn repeats(&self) -> bool {
        self.repeats
    }

    /// The name of the check that does not hold, or nothing if a rule panics.
    pub fn check(&self) -> Option<&'static str> {
        match self.wrong {
            Wrong::Check { name, .. } => Some(name),
            Wrong::Panic { .. } => None,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tick = self.run.pads.len();
        match &self.wrong {
            Wrong::Check { name, said } => {
                writeln!(f, "tick {tick} broke the check {name}: {said}")?;
            }
            Wrong::Panic { system, said } => {
                writeln!(f, "the rules stopped at tick {tick} in system `{system}`: {said}")?;
            }
        }
        if !self.repeats {
            writeln!(
                f,
                "It does not happen again when the run is repeated, so the rules use something \
                 outside of the world."
            )?;
        }
        let seed = self.run.seed;
        let before = self.ticks_before;
        writeln!(
            f,
            "The run has the seed {seed}. Before it was made shorter, it had {before} ticks."
        )?;
        writeln!(f, "What is pressed, from the first tick on:")?;
        let mut rows = self.run.pads.chunk_by(|a, b| a == b);
        for same in rows.by_ref().take(MOST_LINES) {
            writeln!(f, "  {} x {}", same.len(), held_by_all(&same[0], &self.run.scenes.actions))?;
        }
        let left = rows.count();
        if left > 0 {
            writeln!(f, "  and {left} more changes")?;
        }
        Ok(())
    }
}

/// The same, so that `unwrap` shows it in a test.
impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\n{self}")
    }
}

/// Everything that all pads hold, by name.
fn held_by_all(pads: &Pads, actions: &Actions) -> String {
    let by_player = (1..).zip(&pads[1..]).filter(|(_, pad)| **pad != Pad::default());
    let mut names: Vec<String> = by_player
        .map(|(player, pad)| format!("player {player}: {}", held(*pad, actions)))
        .collect();
    if names.is_empty() || pads.first() != Pad::default() {
        names.insert(0, held(pads.first(), actions));
    }
    names.join("; ")
}

/// Everything that one pad holds, by name.
fn held(pad: Pad, actions: &Actions) -> String {
    let bits = pad.to_bits();
    let is_held = |part: Pad| overlaps(bits, part.to_bits());
    let mut names = Vec::new();
    let buttons = Button::ALL.iter().filter(|button| is_held(button_part(**button)));
    names.extend(buttons.map(|button| format!("{button:?}")));
    for (place, action) in (0..).zip(actions.of_kind(ActionKind::Button)) {
        if is_held(action_part(place)) {
            names.push(action.name.clone());
        }
    }
    for (place, action) in (0..Ways::default().len()).zip(actions.of_kind(ActionKind::Direction)) {
        let way = way_of(pad, place);
        if way != [0, 0] {
            let [x, y] = way.map(|part| f32::from(part) / f32::from(Pad::WAY_UNIT));
            names.push(format!("{} ({x:.1}, {y:.1})", action.name));
        }
    }
    if pad.mouse() != [0, 0] {
        let [x, y] = pad.mouse().map(|part| f32::from(part) / f32::from(Pad::MOUSE_UNIT));
        names.push(format!("mouse at ({x:.1}, {y:.1})"));
    }
    names.extend(pad.letter().map(|letter| format!("letter {letter:?}")));
    if pad.wheel() != 0 {
        names.push(format!("wheel {}", pad.wheel()));
    }
    if pad.window() != 0 {
        let shape = f32::from(pad.window()) / f32::from(Pad::WINDOW_UNIT);
        names.push(format!("a window of {shape:.2} : 1"));
    }
    if pad.uses_controller() {
        names.push("a controller".to_owned());
    }
    if pad.is_lost() {
        names.push("a controller that was unplugged".to_owned());
    }
    if names.is_empty() { "nothing".to_owned() } else { names.join(", ") }
}

fn overlaps(a: PadBits, b: PadBits) -> bool {
    a.iter().zip(b).any(|(a, b)| a & b != 0)
}

/// A pad that only holds this button. Its bits are where every pad has it, and the
/// same goes for the other parts.
pub(crate) fn button_part(button: Button) -> Pad {
    Pad::new([button].into_iter(), [0, 0])
}

pub(crate) fn action_part(place: u32) -> Pad {
    Pad::default().with_actions([place].into_iter(), Ways::default())
}

/// A pad that only holds this direction.
pub(crate) fn way_part(place: usize, way: [i8; 2]) -> Pad {
    let mut ways = Ways::default();
    ways[place] = way;
    Pad::default().with_actions(std::iter::empty(), ways)
}

/// Where a direction of a pad points, which it only tells as bits.
pub(crate) fn way_of(pad: Pad, place: usize) -> [i8; 2] {
    let bits = pad.to_bits();
    [[-1, 0], [0, -1]].map(|all| {
        let mask = way_part(place, all).to_bits();
        let at = mask.iter().zip(bits).find(|(mask, _)| **mask != 0);
        at.map_or(0, |(mask, bits)| (bits >> mask.trailing_zeros()) as u8 as i8)
    })
}

/// Every single thing that can be let go. Each has all bits that it can ever use.
pub(crate) fn parts() -> impl Iterator<Item = PadBits> {
    // No letter has all of them.
    let [some, others] =
        ['\u{fffff}', char::MAX].map(|letter| Pad::default().with_letter(Some(letter)).to_bits());
    let letter = std::array::from_fn(|at| some[at] | others[at]);
    let buttons = Button::ALL.iter().map(|button| button_part(*button));
    let actions = (0..u128::BITS).map(action_part);
    let ways = (0..Ways::default().len()).map(|place| way_part(place, [-1, -1]));
    let nothing = Pad::default();
    let others = [
        nothing.with_mouse([-1, -1]),
        nothing.with_switched_window(),
        nothing.with_wheel(-1),
        nothing.with_window(u16::MAX),
        nothing.with_controller(true),
        nothing.of_player(),
        only_lost(),
    ];
    let whole = buttons.chain(actions).chain(ways).chain(others).map(Pad::to_bits);
    whole.chain([letter])
}

/// What a pad whose controller is gone has more than others.
fn only_lost() -> Pad {
    let [lost, here] = [Pad::lost(), Pad::default().of_player()].map(Pad::to_bits);
    Pad::from_bits(std::array::from_fn(|at| lost[at] & !here[at]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_that_a_pad_can_hold_can_be_let_go() {
        let mut left = [u128::MAX; 3];
        for part in parts() {
            left.iter_mut().zip(part).for_each(|(left, part)| *left &= !part);
        }
        assert_eq!(Pad::from_bits(left), Pad::default());
    }

    #[test]
    fn letters_and_windows_are_told() {
        let pad = Pad::default().with_letter(Some('x')).with_window(1024 * 4 / 3);
        assert_eq!(held(pad, &Actions::default()), "letter 'x', a window of 1.33 : 1");
        let all = |pads: Pads| held_by_all(&pads, &Actions::default());
        let space = button_part(Button::Space);
        assert_eq!(all(space.into()), "Space");
        let both = Pads::of_players([Pad::default(), space]);
        assert_eq!(all(both), "player 1: nothing; player 2: Space");
    }
}
