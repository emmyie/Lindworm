//! What the user does with the actions of the player, and the keys for them.

use lindworm_document::Change;
use lindworm_player::KeyReader;
use lindworm_world::{Action, ActionKind, Actions, Binding, is_action_name};

use crate::code::mentions::Named;
use crate::workspace::Workspace;

impl Workspace {
    pub fn actions(&self) -> &Actions {
        &self.document.all().actions
    }

    fn set_actions(&mut self, step: &str, actions: Actions) {
        self.document.apply(step, [Change::SetActions(actions)]);
    }

    /// Lets the game use the keys as they are in the project now.
    pub fn know_actions(&mut self) {
        if self.keys.first() != self.actions() {
            self.keys = KeyReader::new(self.actions());
        }
    }

    /// Forgets the keys that the player chose in a game.
    pub fn use_first_keys(&mut self) {
        self.keys = KeyReader::new(self.actions());
    }

    /// Adds an action, and returns its name.
    pub fn add_action(&mut self, kind: ActionKind, bindings: Vec<Binding>) -> String {
        let first = match kind {
            ActionKind::Button => "action",
            ActionKind::Direction => "move",
        };
        let numbered = (2..).map(|number| format!("{first}_{number}"));
        let mut names = std::iter::once(first.to_owned()).chain(numbered);
        let name = names.find(|name| self.actions().get(name).is_none()).unwrap_or_default();
        let mut actions = self.actions().clone();
        actions.0.push(Action { name: name.clone(), kind, bindings });
        self.set_actions("Add action", actions);
        name
    }

    pub fn remove_action(&mut self, name: &str) {
        let mut actions = self.actions().clone();
        actions.0.retain(|action| action.name != name);
        self.set_actions("Remove action", actions);
    }

    /// Lets this key do the action as well.
    pub fn add_key(&mut self, name: &str, binding: Binding) {
        let mut actions = self.actions().clone();
        let action = actions.0.iter_mut().find(|action| action.name == name);
        let Some(action) = action.filter(|action| !action.bindings.contains(&binding)) else {
            return;
        };
        action.bindings.push(binding);
        self.set_actions(&format!("Add {} to {name}", binding.label()), actions);
    }

    pub fn remove_key(&mut self, name: &str, place: usize) {
        let mut actions = self.actions().clone();
        let action = actions.0.iter_mut().find(|action| action.name == name);
        let Some(action) = action.filter(|action| place < action.bindings.len()) else { return };
        let label = action.bindings.remove(place).label();
        self.set_actions(&format!("Take {label} from {name}"), actions);
    }

    /// Renames an action, also in the code and in texts such as `Press {jump}`.
    pub fn rename_action(&mut self, old: &str, typed: &str) -> Result<(), String> {
        let new = typed.trim();
        if new == old {
            return Ok(());
        }
        if !is_action_name(new) {
            return Err("The name of an action has only letters, digits and _.".to_owned());
        }
        if self.actions().get(new).is_some() {
            return Err(format!("There already is an action called {new}."));
        }
        let mut actions = self.actions().clone();
        let Some(action) = actions.0.iter_mut().find(|action| action.name == old) else {
            return Ok(());
        };
        new.clone_into(&mut action.name);
        let (before, after) = (format!("{{{old}}}"), format!("{{{new}}}"));
        let mut changes = self.in_every_scene(|scene| {
            let parts = scene
                .objects
                .iter()
                .flat_map(|object| object.parts.iter().map(move |part| (object.id, part)));
            let fields = parts.flat_map(|(object, part)| {
                part.fields.iter().map(move |field| (object, part, field))
            });
            let naming = fields.filter(|(.., (_, value))| value.contains(&before));
            let set = naming.map(|(object, component, (field, value))| Change::SetField {
                object,
                component: component.component.clone(),
                field: field.clone(),
                value: Some(value.replace(&before, &after)),
            });
            set.collect()
        });
        changes.push(Change::SetActions(actions));
        let step = format!("Rename {old} to {new}");
        let renamed = [(old.to_owned(), new.to_owned())];
        let files = self.renaming_in_code(Named::Action, &renamed)?;
        if files.is_empty() {
            self.document.apply(&step, changes);
            return Ok(());
        }
        self.change_files(&step, files, changes)
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Key, Part};

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn a_new_name_reaches_the_code_and_the_texts() {
        let mut bench = Bench::empty("rename-action", "Names");
        let workspace = &mut bench.workspace;
        let code = "pub fn hop(world: &mut World) {\n    if world.keys.pressed(\"action\") {\n        \
                    world.log.write(\"action\".to_owned());\n    }\n}\n";
        workspace.folder.write("src/hop.rs", code).unwrap();
        workspace.look_at_files();
        let name = workspace.add_action(ActionKind::Button, Vec::new());
        assert_eq!(name, "action");
        workspace.add_key(&name, Binding::Key(Key::Space));
        workspace.add_key(&name, Binding::Key(Key::Space));
        assert_eq!(workspace.actions().0[0].bindings, [Binding::Key(Key::Space)]);
        let text = Part {
            component: "text".to_owned(),
            fields: vec![("text".to_owned(), "Press {action}".to_owned())],
        };
        workspace.add_object("Hint", None, [0.0; 2], vec![text]);
        assert!(workspace.save());

        let before = bench.state();
        let workspace = &mut bench.workspace;
        for wrong in ["", "two words", "{jump}"] {
            assert!(workspace.rename_action("action", wrong).is_err(), "{wrong}");
        }
        workspace.rename_action("action", "jump").unwrap();
        let renamed = workspace.folder.read("src/hop.rs").unwrap();
        assert!(renamed.contains("pressed(\"jump\")"), "{renamed}");
        assert!(renamed.contains("write(\"action\""), "other texts stay: {renamed}");
        assert!(workspace.document.all().write().contains("text Press {jump}"));
        bench.check_undo(&before);
    }
}
