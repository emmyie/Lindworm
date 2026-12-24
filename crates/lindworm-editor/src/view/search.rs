use lindworm_ui::{Entry, Icon, Id, Key, ROW, Rect, Ui};

use super::tree::object_icon;
use super::{component_icon, show_file};
use crate::actions::{self, ACTIONS, Action, Request};
use crate::assets::Asset;
use crate::names::title;
use crate::workspace::{Screen, Workspace};

/// Something that can be found, and what choosing it does.
struct Found {
    entry: Entry,
    goal: Goal,
    /// Better matches have lower numbers.
    rank: u32,
}

#[derive(Clone)]
enum Goal {
    Do(Action),
    /// The name of a scene, and an object in it.
    Select(String, u32),
    Show(String),
    Open(String),
    /// A picture or a sound.
    ShowFile(Asset, String),
    /// Gives a component to the selected objects.
    Add(String),
    /// Selects everything that has a component.
    SelectWith(String),
}

/// What was typed so far, and the place in the list.
#[derive(Default)]
pub struct Search {
    text: String,
    marked: usize,
}

/// The box that finds actions, scenes, objects and files by name. Returns the search as
/// long as it goes on, and what the window has to do.
pub fn show(
    workspace: &mut Workspace,
    ui: &mut Ui,
    search: Search,
) -> (Option<Search>, Option<Request>) {
    let Search { mut text, mut marked } = search;
    let id = Id::new("search everything");
    let field = id.with("field");
    if !ui.is_open(id) {
        ui.open(id);
        ui.type_in(field, "");
    }
    let [width, _] = ui.window_size();
    // The menu opens below this line.
    let anchor = Rect::new((width - 560.0) / 2.0, 52.0, 560.0, 0.0);
    let goal = ui.menu_area(id, anchor, [560.0, 372.0], |ui, area| {
        let mut area = area.inset(8.0, 8.0);
        let hint = "Search actions, scenes, objects, components and files";
        if ui.live_field(field, area.cut_top(32.0), &mut text, hint) {
            marked = 0;
        }
        area.cut_top(6.0);
        let found = find(workspace, &text);
        if ui.input.key(Key::Down) {
            marked += 1;
        }
        if ui.input.key(Key::Up) {
            marked = marked.saturating_sub(1);
        }
        marked = marked.min(found.len().saturating_sub(1));
        let list = id.with("list");
        if ui.input.key(Key::Down) || ui.input.key(Key::Up) {
            ui.scroll_to(list, area.height, marked as f32 * ROW, ROW);
        }
        let mut chosen = None;
        ui.scroll(list, area, |ui, content| {
            let mut rest = content;
            for (place, item) in found.iter().enumerate() {
                if ui.entry(rest.cut_top(ROW), &item.entry, place == marked) {
                    chosen = Some(item.goal.clone());
                }
            }
            rest.top - content.top
        });
        if ui.input.key(Key::Enter) {
            chosen = found.get(marked).map(|item| item.goal.clone());
        }
        chosen
    });
    // It was closed by a click elsewhere, or with Escape.
    let Some(goal) = goal else { return (None, None) };
    let Some(goal) = goal else { return (Some(Search { text, marked }), None) };
    ui.close();
    ui.finish_typing();
    (None, reach(workspace, ui, goal))
}

fn reach(workspace: &mut Workspace, ui: &mut Ui, goal: Goal) -> Option<Request> {
    match goal {
        Goal::Do(action) => return actions::perform(workspace, ui, action),
        Goal::Open(file) => workspace.show_code(&file, None),
        Goal::ShowFile(asset, name) => show_file(workspace, asset, &name),
        Goal::Add(component) => {
            workspace.add_component(&component);
            workspace.view.inspector.marked = Some(component.clone());
            let name = title(&component);
            workspace.say_with_undo(format!("{name} added to {}", workspace.selection_name()));
        }
        Goal::SelectWith(component) => {
            let objects = &workspace.document.scene().objects;
            let has = objects.iter().filter(|object| object.part(&component).is_some());
            workspace.selection = has.map(|object| object.id).collect();
            workspace.watch_selection();
        }
        Goal::Show(scene) => workspace.show_scene(&scene),
        Goal::Select(scene, object) => {
            // Going to another scene forgets the selection.
            workspace.document.open(&scene);
            workspace.update_stage();
            workspace.select(Some(object));
            workspace.view.zoom_to = Some(vec![object]);
            if !workspace.screen.has_inspector() {
                workspace.screen = Screen::Scene;
            }
        }
    }
    None
}

fn find(workspace: &Workspace, text: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let mut add_ranked = |rank, name: &str, icon: Option<Icon>, hint: String, goal: Goal| {
        if let Some(rank) = rank {
            let entry = Entry { icon, text: name.to_owned(), hint, ..Entry::default() };
            found.push(Found { entry, goal, rank });
        }
    };
    let mut add = |name: &str, icon: Option<Icon>, hint: String, goal: Goal| {
        add_ranked(rank(name, text), name, icon, hint, goal);
    };
    for info in ACTIONS.iter().filter(|info| info.action != Action::Search) {
        if actions::is_possible(workspace, info.action) {
            add(info.name, info.icon, info.shortcut.text(), Goal::Do(info.action));
        }
    }
    let open = workspace.document.name();
    let mut scenes: Vec<_> = workspace.document.scenes().collect();
    for (name, _) in &scenes {
        add(name, Some(Icon::Layers), "Scene".to_owned(), Goal::Show((*name).to_owned()));
    }
    // What is in the open one comes first.
    scenes.sort_by_key(|(name, _)| *name != open);
    for (scene_name, scene) in scenes {
        for object in &scene.objects {
            let icon = object_icon(workspace, Some(object)).0;
            let hint = if scene_name == open { "Object" } else { scene_name };
            let goal = Goal::Select(scene_name.to_owned(), object.id);
            add(&object.name, Some(icon), hint.to_owned(), goal);
        }
    }
    for file in &workspace.code_files {
        add(file, Some(Icon::FileCode), "Code".to_owned(), Goal::Open(file.clone()));
    }
    // The rest only for a search, because there is much of it.
    let is_empty = text.trim().is_empty();
    for asset in Asset::ALL.into_iter().filter(|_| !is_empty) {
        let icon = if asset == Asset::Sound { Icon::Volume } else { Icon::Image };
        for name in workspace.assets(asset) {
            let goal = Goal::ShowFile(asset, name.clone());
            add(&name, Some(icon), title(asset.word()), goal);
        }
    }
    let components = if is_empty { &[] } else { workspace.components() };
    let objects = &workspace.document.scene().objects;
    for info in components {
        let (name, icon) = (title(&info.name), Some(component_icon(&info.name)));
        let lacks = |id: &u32| {
            let object = workspace.document.scene().get(*id);
            object.is_some_and(|object| object.part(&info.name).is_none())
        };
        // The words around the name would fit too often.
        let rank_of = |shown: &str| {
            let by_name = rank(&name, text).filter(|rank| *rank < LETTERS_ONLY);
            by_name.or(rank(shown, text).filter(|rank| *rank == 0))
        };
        if workspace.selection.iter().any(lacks) {
            let shown = format!("Add {name} to {}", workspace.selection_name());
            let goal = Goal::Add(info.name.clone());
            add_ranked(rank_of(&shown), &shown, icon, "Component".to_owned(), goal);
        }
        let count = objects.iter().filter(|object| object.part(&info.name).is_some()).count();
        if count > 0 {
            let shown = format!("Select all with {name}");
            let goal = Goal::SelectWith(info.name.clone());
            add_ranked(rank_of(&shown), &shown, icon, count.to_string(), goal);
        }
    }
    found.sort_by_key(|item| item.rank);
    found
}

/// The rank if the letters are there, but not next to each other.
const LETTERS_ONLY: u32 = 3;

/// How well a name fits what was typed. "Fire fly", "firefly" and `fire_fly`
/// are all the same. Otherwise, the letters only have to be in the right order,
/// so "zts" finds "Zoom to selection".
fn rank(name: &str, typed: &str) -> Option<u32> {
    let name = name.to_lowercase();
    let typed = typed.trim().to_lowercase();
    if let Some(place) = name.find(&typed) {
        return Some(match name[..place].chars().next_back() {
            None => 0,
            Some(before) if !before.is_alphanumeric() => 1,
            Some(_) => 2,
        });
    }
    let joined = |text: &str| text.replace([' ', '_', '-'], "");
    let letters = joined(&typed);
    if let Some(place) = joined(&name).find(&letters).filter(|_| !letters.is_empty()) {
        return Some(if place == 0 { 0 } else { 2 });
    }
    let mut letters = name.chars();
    let is_found = |wanted: char| letters.any(|letter| letter == wanted);
    typed.chars().filter(|letter| !letter.is_whitespace()).all(is_found).then_some(LETTERS_ONLY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_of_a_name_fits_best() {
        let ranks = ["Zoom", "Fast zoom", "Azoom", "Zero or omen"].map(|name| rank(name, "zoom "));
        assert_eq!(ranks, [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!(rank("Zoom to selection", "zts"), Some(3));
        assert_eq!(rank("Save", "sx"), None);
        assert_eq!(rank("Save", "_"), None);
        for (name, typed) in [("Fire fly", "fire_fly"), ("Add Fire fly to Box", "add firefly")] {
            assert_eq!(rank(name, typed), Some(0), "{typed}");
        }
        // A match inside a word is worse than one at the start of a word.
        assert!(rank("Fire fly", "fly") < rank("Fire fly", "refl"));
    }
}
