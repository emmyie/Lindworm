use alloc::vec::Vec;
use core::ops::Deref;

use crate::{Pad, PadBits, Translation};

/// What everybody at the computer does during one tick.
///
/// The first [`Pad`] belongs to no player. It has the mouse, the window, what is typed, and
/// what is pressed on a controller or keyboard that nobody plays with. After it comes one for
/// each player who is there. If somebody plays alone, the first one is all there is.
///
/// ```
/// use lindworm_world::{Button, Pad, Pads};
///
/// let alone = Pad::new([Button::Space].into_iter(), [0, 0]);
/// assert_eq!(Pads::from(alone).len(), 1);
///
/// // Player 1 does nothing, and player 2 presses the key.
/// let both = Pads::of_players([Pad::default(), alone]);
/// assert_eq!(both.len(), 3);
/// ```
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pads(Vec<Pad>);

impl Default for Pads {
    fn default() -> Pads {
        Pad::default().into()
    }
}

impl From<Pad> for Pads {
    fn from(pad: Pad) -> Pads {
        Pads(Vec::from([pad]))
    }
}

impl From<&[Pad]> for Pads {
    fn from(pads: &[Pad]) -> Pads {
        // The same input always looks the same.
        let count = pads.iter().rposition(|pad| *pad != Pad::default()).map_or(1, |last| last + 1);
        if pads.is_empty() { Pads::default() } else { Pads(pads[..count].to_vec()) }
    }
}

/// For everything that wants a list, such as [`Sim::step`](crate::Sim::step).
impl Deref for Pads {
    type Target = [Pad];

    fn deref(&self) -> &[Pad] {
        &self.0
    }
}

impl Pads {
    /// One pad for each player, from player 1 on. The mouse and the window are those of the
    /// first one.
    pub fn of_players(players: impl IntoIterator<Item = Pad>) -> Pads {
        let mut pads = Pads::default();
        for (player, pad) in (1..).zip(players) {
            if player == 1 {
                pads = pad.of_nobody().into();
            }
            pads = pads.with_player(player, pad);
        }
        pads
    }

    /// The same, and this player is there and does this. The first one has the number 1. With
    /// 0, it is for no player.
    pub fn with_player(mut self, player: i32, pad: Pad) -> Pads {
        let player = player.max(0);
        let missing = (0..=player).skip(self.0.len());
        self.0.extend(missing.map(|_| Pad::default()));
        if let Some((_, own)) = (0..).zip(&mut self.0).find(|(number, _)| *number == player) {
            *own = if player == 0 { pad } else { pad.of_player() };
        }
        self
    }

    /// What belongs to no player, or what somebody does who plays alone.
    pub fn first(&self) -> Pad {
        self.0.first().copied().unwrap_or_default()
    }

    /// The same, but this belongs to no player.
    pub fn with_first(self, pad: Pad) -> Pads {
        self.with_player(0, pad)
    }

    /// The same, but nobody turns the wheel of the mouse.
    pub fn without_wheel(&self) -> Pads {
        Pads(self.0.iter().map(|pad| pad.with_wheel(0)).collect())
    }

    /// Each pad as numbers. See [`Pad::to_bits`].
    pub fn to_bits(&self) -> Vec<PadBits> {
        self.0.iter().map(|pad| pad.to_bits()).collect()
    }

    /// The reverse of [`Pads::to_bits`]. It accepts any values.
    pub fn from_bits(bits: &[PadBits]) -> Pads {
        let pads: Vec<Pad> = bits.iter().map(|bits| Pad::from_bits(*bits)).collect();
        pads.as_slice().into()
    }

    /// See [`Pad::held_on`].
    pub fn held_on(&self) -> Pads {
        Pads(self.0.iter().map(|pad| pad.held_on()).collect())
    }

    /// See [`Pad::translated`].
    pub fn translated(&self, translation: &Translation) -> Pads {
        Pads(self.0.iter().map(|pad| pad.translated(translation)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    #[test]
    fn everybody_fits_into_numbers() {
        let jump = Pad::default().with_actions([3].into_iter(), Default::default());
        let mouse = Pad::new([Button::MouseLeft].into_iter(), [5, 6]).with_window(900);
        let pads = Pads::of_players([mouse, jump, Pad::default()]);
        assert_eq!(pads.len(), 4, "player 3 is there and does nothing");
        assert_eq!((pads.first().mouse(), pads.first().window()), ([5, 6], 900));
        assert_eq!(Pads::from_bits(&pads.to_bits()), pads);

        // Nobody is there who could not be left out.
        let long = [Pad::default().to_bits(); 5];
        assert_eq!(Pads::from_bits(&long), Pads::default());
        assert_eq!(Pads::from_bits(&[]), Pads::default());
    }
}
