//! Space held over the scene takes hold of the view, which the left button then
//! drags, for computers without a middle button. Space also watches a run again,
//! and a tap of it still does that.

use lindworm_app::{Controls, KeyCode};
use lindworm_ui::{Shortcut, Ui};

use crate::actions::{self, Action};
use crate::workspace::Workspace;

#[derive(Default)]
pub struct Hand {
    /// Space went down over the scene, and is still down.
    is_held: bool,
    /// Nothing was dragged since then.
    is_tap: bool,
}

impl Hand {
    pub fn is_held(&self) -> bool {
        self.is_held
    }

    /// The view was dragged, so that letting go of Space does nothing more.
    pub fn drag(&mut self) {
        self.is_tap = false;
    }

    /// What the shortcuts of this frame do. While Space is held over the scene, `own`,
    /// the action that it is the key of, waits until it is let go without a drag.
    fn follow(
        &mut self,
        went_down: bool,
        is_down: bool,
        may_hold: bool,
        own: Option<Action>,
        action: Option<Action>,
    ) -> Option<Action> {
        if went_down && may_hold {
            (self.is_held, self.is_tap) = (true, true);
        }
        if !self.is_held {
            return action;
        }
        // Other keys work as always.
        let action = action.filter(|action| Some(*action) != own);
        if is_down {
            return action;
        }
        self.is_held = false;
        action.or(own.filter(|_| self.is_tap))
    }
}

/// Reads the Space key, and returns what the shortcuts of this frame do.
pub fn use_space(
    workspace: &mut Workspace,
    ui: &Ui,
    controls: &Controls,
    action: Option<Action>,
) -> Option<Action> {
    let is_busy = workspace.view.scene.is_dragging() || actions::keys_are_taken(workspace, ui);
    let may_hold = workspace.view.scene.mouse.is_some() && !is_busy;
    let space = KeyCode::Space;
    let own = workspace.commands.user_of(Shortcut::key(space)).map(|info| info.action);
    let hand = &mut workspace.view.scene.hand;
    hand.follow(controls.pressed(space), controls.key(space), may_hold, own, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_over_the_scene_acts_only_if_nothing_was_dragged_with_it() {
        let (mut hand, again) = (Hand::default(), Some(Action::WatchAgain));
        // Elsewhere, it acts as it goes down.
        assert_eq!(hand.follow(true, true, false, again, again), again);

        // Over the scene, it waits to be let go.
        assert_eq!(hand.follow(true, true, true, again, again), None);
        let save = Some(Action::Save);
        assert_eq!(hand.follow(false, true, true, again, save), save, "other keys still work");
        assert_eq!(hand.follow(false, false, false, again, None), again);

        hand.follow(true, true, true, again, again);
        hand.drag();
        assert_eq!(hand.follow(false, false, true, again, None), None);

        // Down and up again within a single frame.
        assert_eq!(hand.follow(true, false, true, again, again), again);
        assert!(!hand.is_held());

        // The user gave Space no action, and it still moves the view.
        assert_eq!(hand.follow(true, true, true, None, None), None);
        assert!(hand.is_held());
        assert_eq!(hand.follow(false, false, true, None, None), None);
    }
}
