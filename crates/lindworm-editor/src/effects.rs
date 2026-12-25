//! Ready-made effects, such as fire or a level that fades. The first one that is added makes
//! a scene in the project, which is then the user's own to change.

use lindworm_document::Change;
use lindworm_world::SceneObject;

use crate::actions::part;
use crate::ready::making;
use crate::stage::vector;
use crate::workspace::{Screen, Workspace};

/// What can be added.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Sparks,
    Explosion,
    Smoke,
    Fire,
    Rain,
    Snow,
    Fade,
    Circle,
    Wipe,
}

impl Effect {
    pub const ALL: [Effect; 9] = [
        Effect::Sparks,
        Effect::Explosion,
        Effect::Smoke,
        Effect::Fire,
        Effect::Rain,
        Effect::Snow,
        Effect::Fade,
        Effect::Circle,
        Effect::Wipe,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Effect::Sparks => "Sparks",
            Effect::Explosion => "Explosion",
            Effect::Smoke => "Smoke",
            Effect::Fire => "Fire",
            Effect::Rain => "Rain",
            Effect::Snow => "Snow",
            Effect::Fade => "Fade",
            Effect::Circle => "Circle",
            Effect::Wipe => "Wipe",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Effect::Sparks | Effect::Explosion => "once",
            Effect::Smoke | Effect::Fire | Effect::Rain | Effect::Snow => "goes on",
            Effect::Fade | Effect::Circle | Effect::Wipe => "between levels",
        }
    }

    /// Whether it covers the screen while the level changes. Rules and buttons open it, so
    /// it is not placed in a scene.
    pub fn is_transition(self) -> bool {
        matches!(self, Effect::Fade | Effect::Circle | Effect::Wipe)
    }

    fn scene(self) -> String {
        format!("parts/{}", self.name().to_lowercase())
    }

    fn text(self) -> &'static str {
        match self {
            Effect::Sparks => include_str!("../template/effects/sparks.scene"),
            Effect::Explosion => include_str!("../template/effects/explosion.scene"),
            Effect::Smoke => include_str!("../template/effects/smoke.scene"),
            Effect::Fire => include_str!("../template/effects/fire.scene"),
            Effect::Rain => include_str!("../template/effects/rain.scene"),
            Effect::Snow => include_str!("../template/effects/snow.scene"),
            Effect::Fade => include_str!("../template/effects/fade.scene"),
            Effect::Circle => include_str!("../template/effects/circle.scene"),
            Effect::Wipe => include_str!("../template/effects/wipe.scene"),
        }
    }
}

/// The ready-made scene with this name.
pub fn scene_text(name: &str) -> Option<&'static str> {
    Effect::ALL.into_iter().find(|effect| effect.scene() == name).map(Effect::text)
}

impl Workspace {
    /// Adds a copy to the scene and selects it. A transition is only shown, because it does
    /// not belong into another scene.
    pub fn add_effect(&mut self, effect: Effect) {
        let scene = effect.scene();
        if !effect.is_transition()
            && let Err(problem) = self.can_place_ready(&scene)
        {
            return self.complain(problem);
        }
        let mut changes = making(&self.document, &scene).unwrap_or_default();
        let step = format!("Add {}", effect.name());
        if effect.is_transition() {
            if !changes.is_empty() {
                self.document.apply(&step, changes);
            }
            self.show_scene(&scene);
            return self.say(format!(
                "Change a level with world.open_level_with(\"level\", \"{scene}\"), or choose it \
                 as Through of a button"
            ));
        }
        self.screen = if self.screen == Screen::Play { Screen::Scene } else { self.screen };
        let position = self.view.place_for_new();
        let position = position.unwrap_or_else(|| self.view.middle_of_scene(self.snap));
        let id = self.document.new_id();
        let object = SceneObject {
            id,
            name: self.document.free_name(effect.name()),
            from: Some(scene),
            parent: None,
            parts: vec![part("place", &[("position", &vector(position))])],
        };
        changes.push(Change::Insert(vec![(self.document.scene().objects.len(), object)]));
        self.document.apply(&step, changes);
        self.selection = vec![id];
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::{MAIN, Scene};

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn every_effect_fits_an_empty_project_and_is_undone_at_once() {
        for effect in Effect::ALL {
            let name = effect.name();
            let mut bench = Bench::empty(&format!("effect-{}", name.to_lowercase()), "Effects");
            let workspace = &mut bench.workspace;
            workspace.update_stage();
            let before = workspace.document.all().clone();
            workspace.add_effect(effect);
            workspace.update_stage();
            let issues = lindworm_world::check::<crate::stage::World>(workspace.document.all());
            assert_eq!(issues, [], "{name}");
            assert_eq!(workspace.document.name() == MAIN, !effect.is_transition(), "{name}");
            // The second one is a copy of the same scene.
            workspace.show_scene(MAIN);
            workspace.add_effect(effect);
            let count = workspace.document.all().others.len();
            assert_eq!(count, before.others.len() + 1, "{name}");
            while workspace.undo().is_some() {}
            assert_eq!(*workspace.document.all(), before, "{name}");
        }
    }

    #[test]
    fn particles_fly_in_the_editor_and_go_on_when_a_value_changes() {
        let mut bench = Bench::empty("effect-stage", "Effects");
        let workspace = &mut bench.workspace;
        workspace.add_effect(Effect::Smoke);
        workspace.update_stage();
        let dots = |workspace: &Workspace| {
            let items = workspace.stage.scenery.items.iter();
            let count = items.filter_map(|item| match &item.look {
                lindworm_link::DrawnLook::Particles(swarm) => Some(swarm.dots.len()),
                _ => None,
            });
            count.sum::<usize>()
        };
        assert_eq!(dots(workspace), 0);
        workspace.stage.flow(120, &[]);
        let there = dots(workspace);
        assert!(there > 15, "{there}");
        let id = workspace.selection[0];
        workspace.selection = vec![id];
        workspace.set_fields("particles", "speed", vec![(id, "9".to_owned())], None);
        workspace.update_stage();
        assert_eq!(dots(workspace), there);
    }

    #[test]
    fn bursts_repeat_and_what_is_off_only_shows_while_it_is_selected() {
        let scene = |on: bool| {
            let text = format!(
                "lindworm-scene 1\n\nobject 00000001 One\n  place\n  particles\n    burst 5\n    \
                 life 0.2\n    on {on}\n    rate 0\n"
            );
            crate::stage::Stage::new(&Scene::parse(&text).unwrap())
        };
        let seen = |on: bool, chosen: &[u32]| {
            let mut stage = scene(on);
            let is_seen = (0..300).map(|_| {
                stage.flow(1, chosen);
                let look = &stage.scenery.items[0].look;
                matches!(look, lindworm_link::DrawnLook::Particles(it) if !it.dots.is_empty())
            });
            let is_seen: Vec<bool> = is_seen.collect();
            is_seen.windows(2).filter(|pair| !pair[0] && pair[1]).count()
        };
        assert!(seen(true, &[]) >= 2);
        assert_eq!(seen(false, &[]), 0);
        assert!(seen(false, &[1]) >= 2);
    }
}
