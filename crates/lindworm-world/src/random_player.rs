//! A player who looks at nothing.

use alloc::vec::Vec;

use lindworm_sim::Rng;

use crate::{ActionKind, Actions, Button, Entry, Pad, Pads, Ways};

/// Presses anything, to find what breaks the rules of a game. The same seed always
/// presses the same.
///
/// ```
/// use lindworm_world::{Actions, RandomPlayer};
///
/// let pads = |seed: u64| {
///     let mut player = RandomPlayer::new(seed, &Actions::default());
///     (0..600).map(|_| player.press()).collect::<Vec<_>>()
/// };
/// assert_eq!(pads(1), pads(1));
/// assert_ne!(pads(1), pads(2));
/// ```
#[derive(Clone)]
pub struct RandomPlayer {
    random: Rng,
    /// For what came later than the rest, so that the same seed still presses the same.
    more: Rng,
    /// How many there are.
    actions: u32,
    directions: u32,
    pad: Pad,
    window: u16,
    uses_controller: bool,
    /// Those with a higher number, if others can play as well.
    others: Vec<Other>,
}

/// Somebody who comes and goes.
#[derive(Clone)]
struct Other {
    player: RandomPlayer,
    is_here: bool,
    is_lost: bool,
}

impl RandomPlayer {
    /// What the editor calls it among the bots of a game.
    pub const NAME: &str = "random";

    /// How many ticks something is held, on average. With something else in every tick,
    /// a player would stay where it is.
    const HELD: u32 = 20;
    const MOST_PLAYERS: i32 = 8;

    /// Half the height of the view, so that the mouse is sometimes outside of it.
    const FARTHEST: u32 = 2 * Pad::MOUSE_UNIT as u32;

    /// Someone who knows these actions, and also uses the keys and the mouse.
    pub fn new(seed: u64, actions: &Actions) -> RandomPlayer {
        // Apart from the numbers of the game itself, which begin with the same seed.
        let (random, more) = (Rng::new(seed, 0x9A2D), Rng::new(seed, 0x9A2E));
        let count = |kind| actions.of_kind(kind).count() as u32;
        let (actions, directions) = (count(ActionKind::Button), count(ActionKind::Direction));
        RandomPlayer {
            random,
            more,
            actions,
            directions,
            pad: Pad::default(),
            window: 0,
            uses_controller: false,
            others: Vec::new(),
        }
    }

    /// What everybody does in the next tick, if so many can play. See
    /// [`Keys::places`](crate::Keys::places). They come and go, and sometimes a controller is
    /// unplugged. There are never more than eight.
    pub fn press_for(&mut self, places: i32) -> Pads {
        let first = self.press();
        if places < 2 {
            return first.into();
        }
        // A game can also let everybody join who wants to.
        let places = places.min(Self::MOST_PLAYERS);
        for number in (2..=places).skip(self.others.len()) {
            // Apart from this one, and from all others.
            let mut player = self.clone();
            player.others.clear();
            let seed = u64::from(self.more.next_u32()) << 32 | u64::from(number.unsigned_abs());
            (player.random, player.more) = (Rng::new(seed, 0x9A2D), Rng::new(seed, 0x9A2E));
            self.others.push(Other { player, is_here: false, is_lost: false });
        }
        let others = (2..=places).zip(&mut self.others);
        others.fold(Pads::of_players([first]), |pads, (number, other)| match other.press() {
            Some(pad) => pads.with_player(number, pad),
            None => pads,
        })
    }

    /// What is held in the next tick.
    pub fn press(&mut self) -> Pad {
        if self.random.below(Self::HELD) == 0 {
            let pad = self.choose();
            self.pad = self.change_window(pad);
        }
        self.type_and_scroll()
    }

    /// Sometimes the player takes the controller, or makes the window narrow or wide.
    fn change_window(&mut self, new: Pad) -> Pad {
        const SHAPES: [u16; 4] = [0, Pad::WINDOW_UNIT / 2, Pad::WINDOW_UNIT, 3 * Pad::WINDOW_UNIT];
        if self.more.below(10) == 0 {
            self.window = self.one_of(&SHAPES).unwrap_or_default();
            self.uses_controller = !self.uses_controller;
        }
        new.with_window(self.window).with_controller(self.uses_controller)
    }

    /// Both are only there for one tick.
    fn type_and_scroll(&mut self) -> Pad {
        const LETTERS: [char; 6] = ['a', 'Z', ' ', '{', '\u{e9}', Entry::DELETE];
        let is_typing = self.more.below(8) == 0;
        let letter = if is_typing { self.one_of(&LETTERS) } else { None };
        let is_turning = self.more.below(30) == 0;
        let wheel = if is_turning { self.one_of(&[-3, -1, 1, 3]) } else { None };
        self.pad.with_letter(letter).with_wheel(wheel.unwrap_or_default())
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> Option<T> {
        let place = self.more.below(all.len() as u32);
        (0..).zip(all).find(|(at, _)| *at == place).map(|(_, one)| *one)
    }

    fn choose(&mut self) -> Pad {
        let buttons = self.some_of(Button::ALL.len() as u32);
        let all = Button::ALL.iter().zip(0..);
        let held = all.filter(|(_, place)| buttons.contains(place)).map(|(button, _)| *button);
        let mouse = [(); 2].map(|()| {
            let place = self.random.below(2 * Self::FARTHEST) as i32 - Self::FARTHEST as i32;
            place as i16
        });
        let actions = self.some_of(self.actions);
        let mut ways = Ways::default();
        for (way, _) in ways.iter_mut().zip(0..self.directions) {
            // Nothing is pushed in one of four cases.
            if self.random.below(4) > 0 {
                let [x, y, ..] = self.random.next_u32().to_le_bytes();
                *way = [x, y].map(u8::cast_signed);
            }
        }
        Pad::new(held, mouse).with_actions(actions.into_iter(), ways)
    }

    /// Up to three of these numbers, from 0.
    fn some_of(&mut self, count: u32) -> Vec<u32> {
        let most = if count == 0 { 0 } else { self.random.below(4) };
        (0..most).map(|_| self.random.below(count)).collect()
    }
}

impl Other {
    fn press(&mut self) -> Option<Pad> {
        /// How many ticks it takes on average until this one joins or leaves.
        const COMES: u32 = 60;
        const GOES: u32 = 900;

        let changes = self.player.more.below(if self.is_here { GOES } else { COMES }) == 0;
        self.is_here ^= changes;
        self.is_lost &= self.is_here;
        self.is_lost ^= self.is_here && self.player.more.below(GOES) == 0;
        let pad = self.player.press().with_letter(None);
        self.is_here.then(|| if self.is_lost { Pad::lost() } else { pad })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_pressed_at_some_time() {
        let text = "lindworm-actions 1\n\ndirection move\n\nbutton jump\n\nbutton shoot\n";
        let mut player = RandomPlayer::new(3, &Actions::parse(text).unwrap());
        let pads: Vec<Pad> = (0..20_000).map(|_| player.press()).collect();
        let held = |pad: Pad| pads.iter().any(|other| other.to_bits()[0] & pad.to_bits()[0] != 0);
        for button in Button::ALL {
            assert!(held(Pad::new([*button].into_iter(), [0, 0])), "{button:?}");
        }
        let action = |place| Pad::default().with_actions([place].into_iter(), Ways::default());
        assert!(held(action(0)) && held(action(1)) && !held(action(2)));
        let held: Vec<Pad> = pads.iter().map(|pad| pad.held_on()).collect();
        let changes = held.windows(2).filter(|pair| pair[0] != pair[1]);
        assert!((800..1200).contains(&changes.count()), "held for a while");
        assert!(pads.iter().any(|pad| *pad != pad.held_on()), "types and scrolls");
    }

    #[test]
    fn others_come_and_go() {
        let actions = Actions::parse("lindworm-actions 1\n\nbutton jump\n").unwrap();
        let mut player = RandomPlayer::new(3, &actions);
        let pads: Vec<Pads> = (0..20_000).map(|_| player.press_for(3)).collect();
        let ticks = |is_so: &dyn Fn(&Pads) -> bool| pads.iter().filter(|pads| is_so(pads)).count();
        assert!(ticks(&|pads| pads.len() == 4) > 5000, "all of them are there");
        assert!(ticks(&|pads| pads.len() == 2) > 50, "or only player 1");
        assert!(ticks(&|pads| pads.contains(&Pad::lost())) > 500);
        assert!(ticks(&|pads| pads.len() == 4 && pads[2] != pads[3]) > 5000, "each on their own");

        let mut alone = RandomPlayer::new(3, &actions);
        assert!((0..100).all(|_| alone.press_for(1).len() == 1));
    }
}
