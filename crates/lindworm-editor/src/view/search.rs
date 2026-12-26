use lindworm_ui::{Entry, Icon, Id, Key, ROW, Rect, Ui};

use super::tree::object_icon;
use super::{asset_icon, component_icon, show_file};
use crate::actions::{self, Action, Request};
use crate::assets::Asset;
use crate::names::title;
use crate::used::Place;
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
    /// A table of data and a row in it, which can be empty.
    ShowRow(String, String),
    /// Gives a component to the selected objects.
    Add(String),
    /// Selects everything in a scene that has a component.
    SelectWith(String, String),
    /// A file of the code, the line and the column.
    OpenAt(String, u32, u32),
}

/// What was typed so far, and the place in the list.
#[derive(Default)]
pub struct Search {
    text: String,
    marked: usize,
    /// What a file is called, and all that uses it. Then the list has nothing else.
    users: Option<(String, Vec<Place>)>,
}

impl Search {
    pub fn users_of(name: &str, places: Vec<Place>) -> Search {
        Search { users: Some((name.to_owned(), places)), ..Search::default() }
    }
}

/// The box that finds actions, scenes, objects and files by name. Returns the search as
/// long as it goes on, and what the window has to do.
pub fn show(
    workspace: &mut Workspace,
    ui: &mut Ui,
    search: Search,
) -> (Option<Search>, Option<Request>) {
    let Search { mut text, mut marked, users } = search;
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
        let hint = match &users {
            Some((name, _)) => format!("Search what uses {name}"),
            None => "Search actions, scenes, objects, components and files".to_owned(),
        };
        if ui.live_field(field, area.cut_top(32.0), &mut text, &hint) {
            marked = 0;
        }
        area.cut_top(6.0);
        let found = match &users {
            Some((_, places)) => find_among(workspace, places, &text),
            None => find(workspace, &text),
        };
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
    let Some(goal) = goal else { return (Some(Search { text, marked, users }), None) };
    ui.close();
    ui.finish_typing();
    (None, reach(workspace, ui, goal))
}

fn reach(workspace: &mut Workspace, ui: &mut Ui, goal: Goal) -> Option<Request> {
    match goal {
        Goal::Do(action) => return actions::perform(workspace, ui, action),
        Goal::Open(file) => workspace.show_code(&file, None),
        Goal::OpenAt(file, line, column) => workspace.show_code(&file, Some((line, column))),
        Goal::ShowFile(asset, name) => show_file(workspace, asset, &name),
        Goal::ShowRow(table, row) => super::show_row(workspace, &table, &row),
        Goal::Add(component) => {
            workspace.add_component(&component);
            workspace.view.inspector.marked = Some(component.clone());
            let name = title(&component);
            workspace.say_with_undo(format!("{name} added to {}", workspace.selection_name()));
        }
        Goal::SelectWith(scene, component) => {
            let is_other = scene != workspace.document.name();
            if is_other {
                workspace.document.open(&scene);
                workspace.update_stage();
                show_scene_view(workspace);
            }
            let objects = &workspace.document.scene().objects;
            let has = objects.iter().filter(|object| object.part(&component).is_some());
            workspace.selection = has.map(|object| object.id).collect();
            workspace.watch_selection();
            if is_other {
                workspace.view.zoom_to = Some(workspace.selection.clone());
            }
        }
        Goal::Show(scene) => workspace.show_scene(&scene),
        Goal::Select(scene, object) => select(workspace, &scene, object),
    }
    None
}

/// Shows where something is.
pub fn go_to(workspace: &mut Workspace, place: &Place) {
    match place {
        Place::Object(scene, object) => {
            select(workspace, scene, *object);
            workspace.screen = Screen::Scene;
        }
        Place::Row(table, row) => super::show_row(workspace, table, row),
        Place::Code(file, line, column) => workspace.show_code(file, Some((*line, *column))),
    }
}

fn select(workspace: &mut Workspace, scene: &str, object: u32) {
    // Going to another scene forgets the selection.
    workspace.document.open(scene);
    workspace.update_stage();
    workspace.select(Some(object));
    workspace.view.zoom_to = Some(vec![object]);
    show_scene_view(workspace);
}

fn show_scene_view(workspace: &mut Workspace) {
    if !workspace.screen.has_inspector() {
        workspace.screen = Screen::Scene;
    }
}

/// Those of the places that fit the text, with the names of the scene and the object, in
/// their order.
fn find_among(workspace: &Workspace, places: &[Place], text: &str) -> Vec<Found> {
    let entry = |place: &Place| match place {
        Place::Object(scene, id) => {
            let object = workspace.document.get(scene)?.get(*id)?;
            let icon = Some(object_icon(workspace, Some(object)).0);
            let entry = Entry { icon, text: object.name.clone(), ..Entry::default() };
            Some((Entry { hint: scene.clone(), ..entry }, Goal::Select(scene.clone(), *id)))
        }
        Place::Row(table, row) => {
            let (text, hint) = (row.clone(), title(table));
            let entry = Entry { icon: Some(Icon::Table), text, hint, ..Entry::default() };
            Some((entry, Goal::ShowRow(table.clone(), row.clone())))
        }
        Place::Code(file, line, column) => {
            let (icon, hint) = (Some(Icon::FileCode), format!("Line {line}"));
            let entry = Entry { icon, text: file.clone(), hint, ..Entry::default() };
            Some((entry, Goal::OpenAt(file.clone(), *line, *column)))
        }
    };
    let found = places.iter().filter_map(entry).filter_map(|(entry, goal)| {
        let rank = rank(&entry.text, text).or(rank(&entry.hint, text))?;
        Some(Found { entry, goal, rank })
    });
    found.collect()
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
    let actions = workspace.commands.all().iter();
    for info in actions.filter(|info| info.action != Action::Search) {
        if actions::is_possible(workspace, info.action) {
            add(info.name, info.icon, workspace.commands.text(info.action), Goal::Do(info.action));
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
        let icon = asset_icon(asset);
        for name in workspace.assets(asset) {
            let goal = Goal::ShowFile(asset, name.clone());
            add(&name, Some(icon), title(asset.word()), goal);
        }
    }
    for table in &workspace.document.all().tables {
        let goal = |row: &str| Goal::ShowRow(table.name.clone(), row.to_owned());
        add(&title(&table.name), Some(Icon::Table), "Data".to_owned(), goal(""));
        for row in table.rows.iter().filter(|_| !is_empty) {
            add(&row.name, Some(Icon::Table), title(&table.name), goal(&row.name));
        }
    }
    let components = if is_empty { &[] } else { workspace.components() };
    let objects = &workspace.document.scene().objects;
    let others: Vec<_> = workspace.document.scenes().filter(|(name, _)| *name != open).collect();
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
            let goal = Goal::SelectWith(open.to_owned(), info.name.clone());
            add_ranked(rank_of(&shown), &shown, icon, count.to_string(), goal);
        }
        for (scene_name, scene) in others.iter().filter(|_| rank_of(&name).is_some()) {
            let has_it = scene.objects.iter().filter(|object| object.part(&info.name).is_some());
            let count = has_it.count();
            if count > 0 {
                let goal = Goal::SelectWith((*scene_name).to_owned(), info.name.clone());
                let shown = format!("{name} in {scene_name}");
                add_ranked(rank_of(&shown), &shown, icon, count.to_string(), goal);
            }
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
    use lindworm_ui::Theme;

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn components_are_found_in_all_scenes() {
        let mut bench = Bench::with_scenes("search");
        let workspace = &mut bench.workspace;
        let shown = |workspace: &Workspace, text: &str| -> Vec<String> {
            let found = find(workspace, text).into_iter();
            found.map(|found| format!("{} {}", found.entry.text, found.entry.hint)).collect()
        };
        assert_eq!(workspace.document.name(), "main");
        let found = shown(workspace, "place");
        for wanted in ["Select all with Place 2", "Place in portal 1", "Place in levels/cave 2"] {
            assert!(found.iter().any(|found| found == wanted), "{wanted} is not in {found:?}");
        }
        let goal = Goal::SelectWith("levels/cave".to_owned(), "place".to_owned());
        assert!(reach(workspace, &mut Ui::new(Theme::default()), goal).is_none());
        assert_eq!((workspace.document.name(), workspace.selection.len()), ("levels/cave", 2));
        assert!(shown(workspace, "place").contains(&"Place in main 2".to_owned()));
    }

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
