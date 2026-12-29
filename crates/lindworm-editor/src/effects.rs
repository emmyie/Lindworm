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
        let Some(mut changes) = making(&self.document, &scene) else {
            return self.complain(format!("Cannot make the scene {scene}"));
        };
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
    use lindworm_world::{MAIN, Rng, Scene};

    use super::*;
    use crate::marks::Mark;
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
        let dots = |workspace: &Workspace| dots(workspace).len();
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

    /// Where all particles are that the scene shows.
    fn dots(workspace: &Workspace) -> Vec<[f32; 2]> {
        let swarms = workspace.stage.scenery.items.iter().filter_map(|item| match &item.look {
            lindworm_link::DrawnLook::Particles(swarm) => Some(swarm),
            _ => None,
        });
        swarms.flat_map(|swarm| swarm.dots.iter().map(|dot| dot.center)).collect()
    }

    #[test]
    fn particles_do_not_fly_on_in_another_scene() {
        let mut bench = Bench::empty("effect-scenes", "Effects");
        let workspace = &mut bench.workspace;
        // Both have their particles on their second object.
        for effect in [Effect::Fire, Effect::Snow] {
            workspace.add_effect(effect);
        }
        workspace.show_scene("parts/fire");
        workspace.update_stage();
        workspace.stage.flow(120, &[]);
        assert!(dots(workspace).len() > 15);
        workspace.show_scene("parts/snow");
        workspace.update_stage();
        assert_eq!(dots(workspace), [[0.0; 2]; 0]);
    }

    #[test]
    fn effects_stand_any_order_of_edits() {
        let mut bench = Bench::empty("effect-edits", "Effects");
        let workspace = &mut bench.workspace;
        workspace.update_stage();
        let before = workspace.document.all().clone();
        let mut random = Rng::new(7, 0);
        let mut most = 0;
        for step in 0..400 {
            let effect = Effect::ALL.into_iter().cycle().nth(random.below(9) as usize).unwrap();
            let scenes: Vec<String> =
                workspace.document.all().others.iter().map(|(name, _)| name.clone()).collect();
            let ids: Vec<u32> = workspace.document.scene().objects.iter().map(|it| it.id).collect();
            if let Some(id) = ids.get(random.below(ids.len().max(1) as u32) as usize) {
                workspace.select(Some(*id));
            }
            let value = ["0", "0.01", "1", "-3", "10", "200", "32767"][random.below(7) as usize];
            match random.below(12) {
                0 | 1 => workspace.add_effect(effect),
                2 => workspace.delete_selected(),
                3 => workspace.duplicate_selected(None),
                4 | 5 => drop(workspace.undo()),
                6 => drop(workspace.redo()),
                7 => match scenes.get(random.below(12) as usize) {
                    Some(name) => workspace.show_scene(name),
                    None => workspace.show_scene(MAIN),
                },
                8 => workspace.toggle_mark(Mark::Hidden, &workspace.selection.clone()),
                9 => workspace.change_window(),
                _ => {
                    let fields = ["rate", "life", "burst", "seconds", "size", "speed", "stretch"];
                    let field = fields[random.below(7) as usize];
                    let chosen = workspace.selection.iter().copied();
                    let has = |id: &u32| {
                        workspace
                            .document
                            .scene()
                            .get(*id)
                            .is_some_and(|it| it.part("particles").is_some())
                    };
                    let chosen: Vec<_> =
                        chosen.filter(has).map(|id| (id, value.to_owned())).collect();
                    workspace.set_fields("particles", field, chosen, None);
                }
            }
            workspace.update_stage();
            workspace.stage.flow(random.below(20), &workspace.selection.clone());
            let dots = dots(workspace);
            most = most.max(dots.len());
            assert!(dots.iter().flatten().all(|at| at.is_finite()), "step {step}");
        }
        assert!(most > 500, "{most}");
        while workspace.undo().is_some() {}
        assert_eq!(*workspace.document.all(), before);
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
