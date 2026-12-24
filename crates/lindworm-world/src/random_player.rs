//! A player who looks at nothing.

use alloc::vec::Vec;

use lindworm_sim::Rng;

use crate::{ActionKind, Actions, Button, Pad, Ways};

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
    /// How many there are.
    actions: u32,
    directions: u32,
    pad: Pad,
}

impl RandomPlayer {
    /// What the editor calls it among the bots of a game.
    pub const NAME: &str = "random";

    /// How many ticks something is held, on average. With something else in every tick,
    /// a player would stay where it is.
    const HELD: u32 = 20;

    /// Half the height of the view, so that the mouse is sometimes outside of it.
    const FARTHEST: u32 = 2 * Pad::MOUSE_UNIT as u32;

    /// Someone who knows these actions, and also uses the keys and the mouse.
    pub fn new(seed: u64, actions: &Actions) -> RandomPlayer {
        // Apart from the numbers of the game itself, which begin with the same seed.
        let random = Rng::new(seed, 0x9A2D);
        let count = |kind| actions.of_kind(kind).count() as u32;
        let (actions, directions) = (count(ActionKind::Button), count(ActionKind::Direction));
        RandomPlayer { random, actions, directions, pad: Pad::default() }
    }

    /// What is held in the next tick.
    pub fn press(&mut self) -> Pad {
        if self.random.below(Self::HELD) == 0 {
            self.pad = self.choose();
        }
        self.pad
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
        let changes = pads.windows(2).filter(|pair| pair[0] != pair[1]);
        assert!((800..1200).contains(&changes.count()), "held for a while");
    }
}
