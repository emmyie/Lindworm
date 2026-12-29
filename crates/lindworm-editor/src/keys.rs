//! What the user does with the actions of the player, and the keys for them.

use lindworm_document::Change;
use lindworm_player::KeyReader;
use lindworm_world::{Action, ActionKind, Actions, Binding, is_action_name};

use crate::code::mentions::{self, Named};
use crate::languages::renaming_in_braces;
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
        let name = names
            .find(|name| self.actions().get(name).is_none())
            .expect("the search only ends with a name");
        let mut actions = self.actions().clone();
        actions.0.push(Action { name: name.clone(), kind, bindings, second: Vec::new() });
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
        self.add_key_for(name, binding, false);
    }

    /// The same for a second person at the same keyboard.
    pub fn add_second_key(&mut self, name: &str, binding: Binding) {
        self.add_key_for(name, binding, true);
    }

    fn add_key_for(&mut self, name: &str, binding: Binding, is_second: bool) {
        let mut actions = self.actions().clone();
        let action = actions.0.iter_mut().find(|action| action.name == name);
        let Some(Action { bindings, second, .. }) = action else { return };
        let (keys, others) = if is_second { (second, bindings) } else { (bindings, second) };
        if keys.contains(&binding) {
            return;
        }
        // One that was for the other person changes hands.
        others.retain(|other| *other != binding);
        keys.push(binding);
        self.set_actions(&format!("Add {} to {name}", binding.label()), actions);
    }

    /// Those for a second person count on after the others.
    pub fn remove_key(&mut self, name: &str, place: usize) {
        let mut actions = self.actions().clone();
        let action = actions.0.iter_mut().find(|action| action.name == name);
        let Some(action) = action.filter(|action| place < action.everything().count()) else {
            return;
        };
        let removed = match place.checked_sub(action.bindings.len()) {
            None => action.bindings.remove(place),
            Some(place) => action.second.remove(place),
        };
        self.set_actions(&format!("Take {} from {name}", removed.label()), actions);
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
        let renamed = |text: &str| renamed_in(text, old, new);
        let mut changes = self.in_every_scene(|scene| {
            let parts = scene
                .objects
                .iter()
                .flat_map(|object| object.parts.iter().map(move |part| (object.id, part)));
            let fields = parts.flat_map(|(object, part)| {
                part.fields.iter().map(move |field| (object, part, field))
            });
            let naming = fields.filter(|(.., (_, value))| renamed(value) != *value);
            let set = naming.map(|(object, component, (field, value))| Change::SetField {
                object,
                component: component.component.clone(),
                field: field.clone(),
                value: Some(renamed(value)),
            });
            set.collect()
        });
        changes.extend(renaming_in_braces(self.document.all(), self.tables(), renamed));
        changes.push(Change::SetActions(actions));
        let step = format!("Rename {old} to {new}");
        let renamed = [(old.to_owned(), new.to_owned())];
        let files = self.renaming_in_code(Named::Action, &renamed)?;
        if files.is_empty() {
            self.document.apply(&step, changes);
        } else {
            self.change_files(&step, files, changes)?;
        }
        self.tell_where_code_still_says(old);
        Ok(())
    }

    /// A text that may be meant as the action stays in the code, because it could as
    /// well be the name of something else.
    pub fn tell_where_code_still_says(&mut self, name: &str) {
        /// More do not fit into a message.
        const MOST: usize = 6;
        let mut places = Vec::new();
        for file in &self.code_files {
            let Some(text) = self.code_text(file) else { continue };
            let lines = mentions::unclear_lines(&text, name);
            places.extend(lines.into_iter().map(|line| format!("{file}, line {line}")));
        }
        if places.is_empty() {
            return;
        }
        let more = match places.len().saturating_sub(MOST) {
            0 => String::new(),
            more => format!("; and {more} more"),
        };
        places.truncate(MOST);
        let places = places.join("; ");
        self.say_with_undo(format!("The code still has \"{name}\" in: {places}{more}"));
    }
}

/// A text with the new name of an action in its braces, such as `{jump}` or `{jump 2}`.
fn renamed_in(text: &str, old: &str, new: &str) -> String {
    let start = format!("{{{old}");
    let mut parts = text.split(&start);
    let mut renamed = parts.next().expect("a split always yields a first part").to_owned();
    for part in parts {
        // What is left before the closing brace is nothing, or the number of a player.
        let is_key = part.split_once('}').is_some_and(|(rest, _)| {
            rest.is_empty() || rest.strip_prefix(' ').is_some_and(|it| it.parse::<u32>().is_ok())
        });
        if is_key {
            renamed.push('{');
            renamed.push_str(new);
        } else {
            renamed.push_str(&start);
        }
        renamed.push_str(part);
    }
    renamed
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, KeyCode};
    use lindworm_world::{Key, Pads, Part};

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn a_game_does_not_get_what_was_tapped_before_it_ran() {
        let mut bench = Bench::empty("tapped-keys", "Keys");
        let workspace = &mut bench.workspace;
        let mut controls = Controls::default();
        controls.tap(KeyCode::Space);
        workspace.keys.read(&controls);
        assert!(workspace.keys.pads([0, 0]) != Pads::default());
        workspace.update(Duration::ZERO, |_| Pads::default().to_bits());
        assert_eq!(workspace.keys.pads([0, 0]), Pads::default());
    }

    /// It is for the first person, or for a second one, but never for both.
    fn a_key_changes_hands(workspace: &mut Workspace, action: &str) {
        let keys = |workspace: &Workspace| workspace.actions().0[0].keys().collect::<Vec<_>>();
        workspace.add_key(action, Binding::Key(Key::K));
        workspace.add_second_key(action, Binding::Key(Key::Enter));
        workspace.add_second_key(action, Binding::Key(Key::Space));
        assert_eq!(keys(workspace), ["K", "second Enter", "second Space"]);
        workspace.remove_key(action, 1);
        workspace.add_key(action, Binding::Key(Key::Space));
        assert_eq!(keys(workspace), ["K", "Space"]);
        workspace.remove_key(action, 0);
        workspace.remove_key(action, 7);
        assert_eq!(keys(workspace), ["Space"]);
    }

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
        a_key_changes_hands(workspace, &name);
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

    #[test]
    fn a_new_name_reaches_lists_for_act_and_tells_about_the_rest() {
        let mut bench = Bench::empty("rename-listed-action", "Names");
        let workspace = &mut bench.workspace;
        let code = "fn bot(world: &World) {\n    \
                    let held: &[&str] = if is_close { &[\"action\"] } else { &[] };\n    \
                    world.act(held, &[], at)\n}\n\
                    fn test() {\n    press(&mut sim, &[\"action\"]);\n    \
                    world.sounds.play(\"action\");\n}\n";
        workspace.folder.write("src/bot.rs", code).unwrap();
        workspace.look_at_files();
        workspace.add_action(ActionKind::Button, Vec::new());
        assert!(workspace.save());

        workspace.rename_action("action", "jump").unwrap();
        let renamed = workspace.folder.read("src/bot.rs").unwrap();
        assert!(renamed.contains("{ &[\"jump\"] }"), "{renamed}");
        assert!(renamed.contains("press(&mut sim, &[\"action\"])"), "{renamed}");
        let notice = workspace.notice.as_ref().expect("a message");
        assert!(notice.text.ends_with(": bot.rs, line 6"), "{}", notice.text);
    }

    #[test]
    fn the_keys_of_a_player_are_renamed_in_texts_as_well() {
        let text = "{use}, {use 2}, {used} and {use|one=a} {use";
        let renamed = renamed_in(text, "use", "act");
        assert_eq!(renamed, "{act}, {act 2}, {used} and {use|one=a} {use");
    }
}
