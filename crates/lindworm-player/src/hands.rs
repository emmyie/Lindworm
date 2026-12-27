//! What is down on the keyboard with the mouse, or on one controller.

use lindworm_world::{Binding, Key, Stick};

/// A stick that nobody touches is rarely exactly in its middle.
pub const DEAD_ZONE: f32 = 0.2;
/// How far to push a stick to choose it, or to show that the controller is used.
const PUSHED: f32 = 0.6;

/// What there is to see on a device in one frame.
#[derive(Clone, Default)]
pub struct Seen {
    /// The number of the controller. Nothing for the keyboard.
    pub controller: Option<u32>,
    pub held: Vec<Key>,
    /// What went down since the last frame. Controllers do not tell that.
    pub tapped: Vec<Key>,
    /// Where the left and the right stick point.
    pub sticks: [[f32; 2]; 2],
}

#[derive(Default)]
pub struct Hands {
    pub controller: Option<u32>,
    /// Every key that is down, and those that were not in the frame before.
    held: Vec<Key>,
    pub new: Vec<Key>,
    /// What went down since the last tick, also if it is up again. Otherwise the game would
    /// miss a quick tap between two frames.
    tapped: Vec<Key>,
    /// What was down in the last tick.
    told: Vec<Key>,
    pub sticks: [[f32; 2]; 2],
    /// A stick that is pushed far.
    pub pushed: Option<Stick>,
    /// The same, if it was not in the frame before.
    pub new_push: Option<Stick>,
}

impl Hands {
    pub fn notice(&mut self, seen: Seen) {
        let Seen { controller, held, tapped, sticks } = seen;
        self.controller = controller;
        let is_new = |key: &Key| !self.held.contains(key) || tapped.contains(key);
        let is_up = |key: &Key| !held.contains(key);
        let new = held.iter().copied().filter(is_new);
        self.new = new.chain(tapped.iter().copied().filter(is_up)).collect();
        self.held = held;
        self.tapped.retain(|key| !tapped.contains(key));
        self.tapped.extend(tapped);
        self.sticks = sticks;
        let is_pushed = |stick: &Stick| length(sticks[*stick as usize]) > PUSHED;
        let pushed = [Stick::Left, Stick::Right].into_iter().find(is_pushed);
        self.new_push = pushed.filter(|_| pushed != self.pushed);
        self.pushed = pushed;
    }

    /// Whether nothing is held and no stick is pushed.
    pub fn is_idle(&self) -> bool {
        self.held.is_empty() && self.pushed.is_none()
    }

    /// Whether the next tick finds this key down. For `Shift`, `Control` and `Alt`, one of
    /// the two is enough.
    pub fn is_down(&self, key: Key) -> bool {
        match key.sides() {
            [] => (self.held.contains(&key) || self.tapped.contains(&key)) && !self.is_again(key),
            sides => sides.iter().any(|side| self.is_down(*side)),
        }
    }

    /// Whether the key was let go and pressed again since the last tick. A tick has to find it
    /// up in between, or the rules would think that it was held all the time.
    fn is_again(&self, key: Key) -> bool {
        self.told.contains(&key) && self.tapped.contains(&key)
    }

    pub fn is_used(&self, binding: Binding) -> bool {
        match binding {
            Binding::Key(key) => self.is_down(key),
            Binding::Keys(keys) => keys.iter().any(|key| self.is_down(*key)),
            Binding::Stick(stick) => length(self.sticks[stick as usize]) > DEAD_ZONE,
        }
    }

    /// A tick has got what is down.
    pub fn next_tick(&mut self) {
        let (told, again) = Key::ALL
            .iter()
            .filter(|key| self.is_down(**key) || self.is_again(**key))
            .partition(|key| !self.is_again(**key));
        // These follow in the next one.
        (self.told, self.tapped) = (told, again);
    }

    pub fn forget_taps(&mut self) {
        self.tapped.clear();
    }
}

pub fn length([x, y]: [f32; 2]) -> f32 {
    x.hypot(y)
}
