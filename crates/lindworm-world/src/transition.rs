//! Covers the screen while the level changes.

use alloc::format;
use alloc::string::String;

use lindworm_sim::{EntityId, Fx, Vec2};

use crate::load::{find, find_part, try_add_scene};
use crate::project::Project;
use crate::timer::nearest_ticks_of;
use crate::{Component, Scene, SceneFile};

/// Covers the screen while the level changes. Every tween inside of it covers something
/// first, and goes back when the new level is there. Put it next to an overlay, and open a
/// level with `world.open_level_with("cave", "parts/fade")`.
#[derive(Component, Debug)]
pub struct Transition {
    /// How many seconds it takes to cover the screen. Tweens inside of it should be done by
    /// then.
    #[default(0.5)]
    #[range(0..=3)]
    pub closes: Fx,
    /// How many seconds it stays covered.
    #[default(0.1)]
    #[range(0..=3)]
    pub stays: Fx,
    /// How many seconds it takes to show the new level.
    #[default(0.5)]
    #[range(0..=3)]
    pub opens: Fx,
    /// The level behind it. It is empty once that is open.
    #[hidden]
    pub level: SceneFile,
    /// Ticks since it began.
    #[hidden]
    pub time: u32,
}

/// What a transition does after a tick.
enum Next {
    Nothing,
    OpenLevel,
    Remove,
}

impl Transition {
    /// How much of the screen it covers, from 0 to 1 and back to 0, for rules that draw one
    /// by themselves.
    pub fn covered(&self) -> Fx {
        let (closes, _, _) = self.ticks();
        // Neither is larger than an `i32`.
        Fx::ratio(self.ticks_for_tweens() as i32, closes.max(1) as i32).min(Fx::ONE)
    }

    /// With more bits than each of them needs, so that they can be added and multiplied.
    fn ticks(&self) -> (u64, u64, u64) {
        let ticks = |seconds: Fx| u64::from(nearest_ticks_of(seconds));
        (ticks(self.closes), ticks(self.stays), ticks(self.opens))
    }

    /// How far the tweens inside of it are. They all go back in the time that it opens.
    pub(crate) fn ticks_for_tweens(&self) -> u32 {
        let (time, (closes, stays, opens)) = (u64::from(self.time), self.ticks());
        if time <= closes + stays {
            return time.min(closes) as u32;
        }
        let opened = time - closes - stays;
        if opened >= opens { 0 } else { (closes - closes * opened / opens) as u32 }
    }

    fn advance(&mut self) -> Next {
        self.time = self.time.saturating_add(1);
        let (time, (closes, stays, opens)) = (u64::from(self.time), self.ticks());
        if time == (closes + stays).max(1) {
            Next::OpenLevel
        } else if time >= closes + stays + opens {
            Next::Remove
        } else {
            Next::Nothing
        }
    }
}

/// Adds a transition that opens a level as soon as the screen is covered. If there is one
/// already, that one opens this level instead.
///
/// # Panics
///
/// If one of the scenes does not exist, or if the second has no transition at its top.
#[track_caller]
pub fn begin_transition(
    world: &mut impl Project,
    all: &Scene,
    level: SceneFile,
    scene: &SceneFile,
) -> EntityId {
    match try_begin_transition(world, all, level, scene) {
        Ok(id) => id,
        Err(problem) => panic!("{problem}"),
    }
}

/// Begins a transition like [`begin_transition`], but gives the problem back instead
/// of panicking. For names that came from a scene file, which is reported when it is
/// loaded. Everything that can be refused is refused before the world changes.
pub(crate) fn try_begin_transition(
    world: &mut impl Project,
    all: &Scene,
    level: SceneFile,
    scene: &SceneFile,
) -> Result<EntityId, String> {
    // Now, and not only once the screen is covered.
    find(all, &level.0)?;
    let (name, _, top) = find_part(all, &scene.0)?;
    if !has_part(all, top, "transition", DEEPEST)? {
        return Err(format!("`{name}` has no transition on its outermost object"));
    }
    // The last wish counts.
    world.interface().beginning.forget_level();
    let table = world.transitions();
    let closing = table.iter_mut().find(|(_, transition)| !transition.level.0.is_empty());
    if let Some((id, transition)) = closing {
        transition.level = level;
        return Ok(id);
    }
    // Nothing that try_add_scene can refuse is left: the names were found above,
    // and a circle in the copies is reported as an issue, not given back.
    let id = try_add_scene(world, all, &scene.0, Vec2::ZERO)?;
    let transition = world
        .transitions()
        .get_mut(id)
        .expect("the check above says the outermost object has a transition");
    transition.level = level;
    if let Some(overlay) = world.interface().overlay.get_mut(id) {
        // Without it, the level would never open.
        overlay.closes = false;
    }
    Ok(id)
}

/// How deep a chain of scenes that copy each other may go, as in regions. The bound
/// is also what stops a circle here: unlike the copy itself, this walk keeps no list
/// of the scenes it has seen.
const DEEPEST: u32 = 16;

/// Whether the outermost object has the component, also through the scenes it
/// copies. A chain deeper than DEEPEST, or one that goes in a circle, is an error.
/// A chain that simply ends without the component is not.
fn has_part(
    all: &Scene,
    top: &crate::SceneObject,
    component: &str,
    deep: u32,
) -> Result<bool, String> {
    if top.part(component).is_some() {
        return Ok(true);
    }
    match &top.from {
        None => Ok(false),
        _ if deep == 0 => Err("a chain of copies is too deep or goes in a circle".into()),
        Some(from) => {
            let (name, _, top) = find_part(all, from)?;
            has_part(all, top, component, deep - 1)
                .map_err(|problem| format!("`{name}`: {problem}"))
        }
    }
}

/// Runs at the end of every tick, also in a pause.
pub fn advance_transitions(world: &mut impl Project) {
    for id in world.transitions().ids() {
        let Some(transition) = world.transitions().get_mut(id) else { continue };
        let next = transition.advance();
        let level = core::mem::take(&mut transition.level);
        match next {
            Next::Nothing => world.transitions()[id].level = level,
            Next::Remove => world.tables_mut().0.remove(id),
            Next::OpenLevel => {
                let interface = world.interface();
                // What a rule asked for in this very tick came later, so that counts.
                if !level.0.is_empty() && !interface.beginning.has_next() {
                    interface.beginning.open_level(level.0);
                }
                // The game stands still until the new level can be seen.
                if let Some(overlay) = interface.overlay.get_mut(id) {
                    overlay.pauses = false;
                }
            }
        }
    }
}
