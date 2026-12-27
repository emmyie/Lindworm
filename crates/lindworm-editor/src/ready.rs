//! Ready-made parts of interfaces, such as a button with a finished look. The first one
//! that is added makes a scene in the project, and all of them are copies of it. Whoever
//! changes that scene changes all of them.

use std::fmt::Write;

use lindworm_document::{Change, Document};
use lindworm_world::{Actions, MAIN, Part, Scene, SceneObject};

use crate::actions::part;
use crate::effects::scene_text;
use crate::outline::At;
use crate::project::FileChange;
use crate::stage::{Stage, vector};
use crate::workspace::{Screen, Workspace};

const BAR: &str = "parts/bar";
const BUTTON: &str = "parts/button";
const CHOICE: &str = "parts/choice";
const ENTRY: &str = "parts/entry";
const KEYBOARD: &str = "parts/keyboard";

/// The scenes with a finished look, by name.
const SCENES: [(&str, &str); 5] = [
    (BUTTON, include_str!("../template/parts/button.scene")),
    (CHOICE, include_str!("../template/parts/choice.scene")),
    ("parts/slider", include_str!("../template/parts/slider.scene")),
    (ENTRY, include_str!("../template/parts/entry.scene")),
    (BAR, include_str!("../template/parts/bar.scene")),
];

/// The short sounds of a menu, as an overlay names them.
const SOUNDS: [(&str, &str, &[u8]); 2] = [
    ("move_sound", "tick.wav", include_bytes!("../template/parts/tick.wav")),
    ("press_sound", "press.wav", include_bytes!("../template/parts/press.wav")),
];

/// Without them, the keyboard would do the same, but no controller.
const ACTIONS: &str = "
direction menu_move
  W A S D
  Up Left Down Right
  LeftStick
  PadUp PadLeft PadDown PadRight

button menu_press
  Enter
  Space
  PadA

button menu_back
  Escape
  PadB
";

/// The bumpers of a controller turn pages. A game with tabs gets these two.
const PAGE_ACTIONS: &str = "
button menu_next_page
  PadRightBumper

button menu_last_page
  PadLeftBumper
";

/// What can be added to an interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ready {
    Button,
    Switch,
    Choice,
    Slider,
    Entry,
    Bar,
    List,
    Panel,
    Tabs,
    Overlay,
}

impl Ready {
    pub const ALL: [Ready; 10] = [
        Ready::Button,
        Ready::Switch,
        Ready::Choice,
        Ready::Slider,
        Ready::Entry,
        Ready::Bar,
        Ready::List,
        Ready::Panel,
        Ready::Tabs,
        Ready::Overlay,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Ready::Button => "Button",
            Ready::Switch => "Switch",
            Ready::Choice => "Choice",
            Ready::Slider => "Slider",
            Ready::Entry => "Entry",
            Ready::Bar => "Bar",
            Ready::List => "List",
            Ready::Panel => "Panel",
            Ready::Tabs => "Tabs",
            Ready::Overlay => "Overlay",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Ready::Button => "to press",
            Ready::Switch => "on or off",
            Ready::Choice => "one of several",
            Ready::Slider => "a number",
            Ready::Entry => "a name to write",
            Ready::Bar => "health and so on",
            Ready::List => "puts things in line",
            Ready::Panel => "a box around things",
            Ready::Tabs => "pages with buttons",
            Ready::Overlay => "an empty menu or hud",
        }
    }

    /// The scene that it is a copy of, and what is different from there.
    fn source(self) -> Option<(&'static str, Vec<Part>)> {
        let picker = |label: &str, choices: &str| {
            vec![part("picker", &[("choices", choices), ("label", label)])]
        };
        Some(match self {
            Ready::Button => (BUTTON, Vec::new()),
            Ready::Switch => (CHOICE, picker("Switch", "Off, On")),
            Ready::Choice => (CHOICE, picker("Choice", "Easy, Normal, Hard")),
            Ready::Slider => ("parts/slider", Vec::new()),
            Ready::Entry => (ENTRY, Vec::new()),
            Ready::Bar => (BAR, Vec::new()),
            Ready::List | Ready::Panel | Ready::Tabs | Ready::Overlay => return None,
        })
    }
}

/// Adds the scene of a part, and what it needs, if the project does not have them yet.
/// Nothing if there is no such part.
pub fn making(document: &Document, name: &str) -> Option<Vec<Change>> {
    let mut wanted = vec![name];
    if name == ENTRY {
        wanted.push(KEYBOARD);
    }
    if wanted.contains(&KEYBOARD) {
        wanted.push(BUTTON);
    }
    let mut changes = Vec::new();
    for name in wanted.into_iter().rev() {
        let text = match SCENES.iter().find(|(known, _)| *known == name) {
            Some((_, text)) => (*text).to_owned(),
            None if name == KEYBOARD => keyboard(),
            None => scene_text(name)?.to_owned(),
        };
        if document.get(name).is_none() {
            let scene = Scene::parse(&text).ok()?;
            changes.push(Change::AddScene { name: name.to_owned(), scene: Box::new(scene) });
        }
    }
    if name != BAR && scene_text(name).is_none() {
        changes.extend(adding_actions(document, false));
    }
    Some(changes)
}

/// The actions of menus, and with `tabs` those that turn pages, as far as the game has
/// none of them yet and there is space for them.
fn adding_actions(document: &Document, tabs: bool) -> Option<Change> {
    let actions = &document.all().actions;
    let has_none = |names: &[&str]| names.iter().all(|it| actions.get(it).is_none());
    let mut wanted = String::new();
    if has_none(&["menu_move", "menu_press", "menu_back"]) {
        wanted.push_str(ACTIONS);
    }
    if tabs && has_none(&["menu_next_page", "menu_last_page"]) {
        wanted.push_str(PAGE_ACTIONS);
    }
    let text = format!("{}\n{wanted}", actions.write().trim_end());
    let more = Actions::parse(&text).ok().filter(|_| !wanted.is_empty())?;
    Some(Change::SetActions(more))
}

/// A keyboard on the screen, for players with a controller.
fn keyboard() -> String {
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-!?";
    let mut text = "lindworm-scene 1

object 00000001 Keyboard
  place
  overlay
    layer 5

object 00000002 Panel
  in 00000001
  place
  shape
    border 0.06
    border_color 4a5878
    color 10131df2
    corner 0.4
    order -1
  stack
    fits true
    room 0.6

object 00000003 Letters
  in 00000002
  place
    position 0 1
  stack
    columns 10
    gap 0.2

object 00000004 Last line
  in 00000002
  place
    position 0 -1
  stack
    columns 0
    gap 0.2
"
    .to_owned();
    for (place, letter) in LETTERS.chars().enumerate() {
        let (column, line) = (place % 10, place / 10);
        let _ = write!(
            text,
            "
object {:08x} {letter}
  from {BUTTON}
  in 00000003
  place
    position {column} {}
  shape
    size 1.3 1.3
  button
    does Type
    label {letter}
",
            place + 16,
            -2 * line as i32,
        );
    }
    let last =
        [("Space", "Type", "Space"), ("Delete", "Delete", "Delete"), ("Done", "Close", "Done")];
    for (place, (name, does, label)) in last.into_iter().enumerate() {
        let _ = write!(
            text,
            "
object {:08x} {name}
  from {BUTTON}
  in 00000004
  place
    position {place} 0
  shape
    size 4.8 1.3
  button
    does {does}
    label {label}
",
            place + 5,
        );
    }
    text
}

/// Where a new part goes.
struct Spot {
    parent: Option<u32>,
    position: At,
}

/// Collects everything that one step adds, and gives ids to new objects.
struct Adding {
    next: u32,
    objects: Vec<SceneObject>,
    changes: Vec<Change>,
    files: Vec<FileChange>,
}

impl Adding {
    fn add(&mut self, name: String, from: Option<&str>, spot: &Spot, parts: Vec<Part>) -> u32 {
        let id = self.next;
        self.next += 1;
        let place = part("place", &[("position", &vector(spot.position))]);
        let parts = std::iter::once(place).chain(parts).collect();
        let from = from.map(str::to_owned);
        self.objects.push(SceneObject { id, name, from, parent: spot.parent, parts });
        id
    }
}

impl Workspace {
    /// Adds a part to the interface that is selected, or to a new one, and selects it.
    pub fn add_ready(&mut self, ready: Ready) {
        self.screen = if self.screen == Screen::Play { Screen::Scene } else { self.screen };
        let middle = self.view.place_for_new();
        let middle = middle.unwrap_or_else(|| self.view.middle_of_scene(self.snap));
        let source = ready.source();
        if let Some((from, _)) = &source
            && let Err(problem) = self.can_place_ready(from)
        {
            return self.complain(problem);
        }
        let scene = source.as_ref().map(|(from, _)| *from);
        let scene = scene.or((ready == Ready::Tabs).then_some(BUTTON));
        let mut changes = match scene {
            Some(scene) => making(&self.document, scene).unwrap_or_default(),
            None => adding_actions(&self.document, false).into_iter().collect(),
        };
        if ready == Ready::Tabs {
            // They also get the actions that turn their pages.
            changes.retain(|change| !matches!(change, Change::SetActions(_)));
            changes.extend(adding_actions(&self.document, true));
        }
        let next = self.document.new_id();
        let mut adding = Adding { next, objects: Vec::new(), changes, files: Vec::new() };
        let outer = self.outer_for(ready, &mut adding);
        let mut spot = self.spot_in(outer, middle);
        if ready == Ready::Tabs && !outer.is_some_and(|id| self.stage.is_stack(id)) {
            // Its pages need the space below.
            spot.position[1] += 4.0;
        }
        let name = self.document.free_name(ready.name());
        let id = match source {
            Some((from, parts)) => adding.add(name, Some(from), &spot, parts),
            None => add_group(&mut adding, ready, name, &spot),
        };
        if self.finish_adding(&format!("Add {}", ready.name()), adding) {
            self.selection = vec![id];
        }
    }

    /// The object that a new part goes into.
    fn outer_for(&self, ready: Ready, adding: &mut Adding) -> Option<u32> {
        let known = holder(&self.stage, &self.document, &self.selection);
        match ready {
            Ready::Overlay => Some(self.add_overlay(adding)),
            // A bar also works in the world, such as over an enemy.
            Ready::Bar => known.or(self.selection.first().copied()),
            _ => known.or_else(|| Some(self.add_overlay(adding))),
        }
    }

    /// Adds an overlay. The empty object that a new scene begins with becomes one, because
    /// only a scene with one outermost object can be added to a game.
    fn add_overlay(&self, adding: &mut Adding) -> u32 {
        adding.files = self.missing_sounds();
        let sounds = SOUNDS.map(|(field, file, _)| (field, file));
        let overlay = part("overlay", &sounds);
        let is_bare = |object: &&SceneObject| {
            object.from.is_none() && object.parts.iter().all(|part| part.component == "place")
        };
        let top = self.document.scene().top().filter(|_| self.document.name() != MAIN);
        if let Some(object) = top.filter(is_bare) {
            let place = object.parts.len();
            adding.changes.push(Change::AddPart { object: object.id, place, part: overlay });
            return object.id;
        }
        let spot = Spot { parent: None, position: [0.0; 2] };
        adding.add(self.document.free_name("Overlay"), None, &spot, vec![overlay])
    }

    fn finish_adding(&mut self, step: &str, adding: Adding) -> bool {
        let Adding { objects, mut changes, files, .. } = adding;
        let end = self.document.scene().objects.len();
        let objects: Vec<_> = objects.into_iter().enumerate().collect();
        let objects = objects.into_iter().map(|(at, object)| (end + at, object)).collect();
        changes.push(Change::Insert(objects));
        if files.is_empty() {
            self.document.apply(step, changes);
            return true;
        }
        let result = self.change_files(step, files, changes);
        self.check_done(result).is_some()
    }

    /// A part cannot be put into its own scene.
    pub(crate) fn can_place_ready(&self, from: &str) -> Result<(), String> {
        if self.document.get(from).is_none() {
            return Ok(());
        }
        self.document.can_place(from)
    }

    /// The short sounds of menus that the project does not have.
    fn missing_sounds(&self) -> Vec<FileChange> {
        let paths = SOUNDS.iter().map(|(_, name, content)| (format!("sounds/{name}"), *content));
        let missing = paths.filter(|(path, _)| !self.folder.path(path).exists());
        missing.map(|(path, content)| FileChange::Add { path, content: content.to_vec() }).collect()
    }

    /// The place inside of an object that is closest to a point in the world, or after
    /// everything else if it is a stack.
    fn spot_in(&self, parent: Option<u32>, middle: At) -> Spot {
        let known = parent.filter(|id| self.stage.entity(*id).is_some());
        let position = match known {
            Some(id) => {
                let end = self.stage.end_of(&self.document, id);
                end.unwrap_or_else(|| self.stage.inside(id, middle))
            }
            // In a new overlay, or on nothing.
            None if parent.is_some() => [0.0; 2],
            None => middle,
        };
        Spot { parent, position }
    }
}

/// The object that a new part belongs in: the page of tabs, or the closest stack, page or
/// overlay around the selection, or else an overlay of the scene.
fn holder(stage: &Stage, document: &Document, selection: &[u32]) -> Option<u32> {
    let mut around = selection.first().copied();
    while let Some(id) = around {
        if let Some(page) = stage.page_in(id) {
            return Some(page);
        }
        if stage.holds_parts(id) {
            return Some(id);
        }
        around = document.parent(id);
    }
    let objects = document.scene().objects.iter().map(|object| object.id);
    objects.into_iter().find(|id| stage.is_overlay(*id))
}

/// Parts that are made of objects, and not a copy of a scene. Returns the outermost one.
fn add_group(adding: &mut Adding, ready: Ready, name: String, spot: &Spot) -> u32 {
    let inside = |parent: u32, x: f64, y: f64| Spot { parent: Some(parent), position: [x, y] };
    match ready {
        Ready::List => adding.add(name, None, spot, vec![part("stack", &[])]),
        Ready::Panel => {
            let shape = [
                ("border", "0.06"),
                ("border_color", "4a5878"),
                ("color", "10131de6"),
                ("corner", "0.4"),
                ("order", "-1"),
                ("size", "9 6"),
            ];
            let stack = [("fits", "true"), ("room", "0.6")];
            adding.add(name, None, spot, vec![part("shape", &shape), part("stack", &stack)])
        }
        Ready::Tabs => {
            // It holds on to its top, so that the buttons stay where they are when another
            // page is larger.
            let all = part("stack", &[("holds", "Top")]);
            let tabs = adding.add(name, None, spot, vec![all]);
            let line = part("stack", &[("columns", "0"), ("gap", "0.2")]);
            let line = adding.add("Buttons".to_owned(), None, &inside(tabs, 0.0, 0.0), vec![line]);
            let pages = part("pages", &[]);
            let pages = adding.add("Pages".to_owned(), None, &inside(tabs, 0.0, -5.0), vec![pages]);
            for (place, name) in [(0.0, "First"), (1.0, "Second")] {
                let stack = part("stack", &[("holds", "Top")]);
                let page = format!("{name} page");
                let page = adding.add(page, None, &inside(pages, 0.0, 0.0), vec![stack]);
                let page = format!("{page:08x}");
                let button = [("does", "ShowPage"), ("label", name), ("page", &page)];
                let parts = vec![part("shape", &[("size", "5 1.1")]), part("button", &button)];
                let button = format!("{name} button");
                adding.add(button, Some(BUTTON), &inside(line, place, 0.0), parts);
            }
            tabs
        }
        // The overlay itself was added already.
        _ => spot.parent.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::Bench;

    /// What a part shows on the stage.
    fn drawn(workspace: &Workspace) -> usize {
        workspace.stage.scenery.items.len()
    }

    #[test]
    fn every_part_works_in_an_empty_scene_and_is_undone_at_once() {
        for ready in Ready::ALL {
            let name = ready.name();
            let mut bench = Bench::empty(&format!("ready-{}", name.to_lowercase()), "Ready");
            let workspace = &mut bench.workspace;
            workspace.update_stage();
            let before = workspace.document.all().clone();
            workspace.add_ready(ready);
            workspace.update_stage();
            let &[id] = workspace.selection.as_slice() else { panic!("{name}") };
            let object = workspace.document.scene().get(id).unwrap();
            assert_eq!(object.name, name);
            let has_overlay = workspace.stage.has_overlay();
            assert_eq!(has_overlay, ready != Ready::Bar, "{name}");
            let is_shown = !matches!(ready, Ready::List | Ready::Overlay);
            assert_eq!(drawn(workspace) > 0, is_shown, "{name}");
            let issues = lindworm_world::check::<crate::stage::World>(workspace.document.all());
            assert_eq!(issues, [], "{name}");

            workspace.undo().unwrap();
            assert_eq!(*workspace.document.all(), before, "{name}");
        }
    }

    #[test]
    fn tabs_bring_the_actions_that_turn_their_pages() {
        let mut bench = Bench::empty("ready-tabs", "Ready");
        let workspace = &mut bench.workspace;
        // A game that has the actions of menus, but not these.
        workspace.update_stage();
        workspace.add_ready(Ready::Button);
        let has =
            |workspace: &Workspace, name| workspace.document.all().actions.get(name).is_some();
        assert!(has(workspace, "menu_press") && !has(workspace, "menu_next_page"));
        workspace.update_stage();
        workspace.add_ready(Ready::Tabs);
        assert!(has(workspace, "menu_next_page") && has(workspace, "menu_last_page"));
    }

    #[test]
    fn parts_go_into_what_is_selected_and_share_their_scene() {
        let mut bench = Bench::empty("ready-list", "Ready");
        let workspace = &mut bench.workspace;
        let mut add = |ready| {
            workspace.update_stage();
            workspace.add_ready(ready);
            workspace.selection[0]
        };
        let list = add(Ready::List);
        let buttons = [add(Ready::Button), add(Ready::Slider), add(Ready::Button)];
        workspace.update_stage();
        let document = &workspace.document;
        assert!(buttons.iter().all(|id| document.parent(*id) == Some(list)));
        let heights = buttons.map(|id| workspace.stage.position(id)[1]);
        assert!(heights[0] > heights[1] && heights[1] > heights[2], "{heights:?}");
        // Without places of their own, only their order in the file would keep them apart.
        let place = |id: u32| {
            let object = document.scene().get(id).unwrap();
            object.part("place").unwrap().field("position").unwrap().to_owned()
        };
        assert_eq!(buttons.map(place), ["0 0", "0 -5", "0 -10"]);
        let scenes: Vec<&str> =
            document.all().others.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(scenes, [BUTTON, "parts/slider"]);
        assert!(document.all().actions.get("menu_press").is_some());
        assert!(bench.exists("sounds/tick.wav"));
    }

    #[test]
    fn a_new_scene_becomes_an_interface_that_can_be_added_to_a_game() {
        let mut bench = Bench::empty("ready-scene", "Ready");
        let workspace = &mut bench.workspace;
        workspace.new_scene("menu", "scenes").unwrap();
        workspace.add_ready(Ready::Button);
        let top = workspace.document.scene().top().expect("one outermost object");
        assert!(top.part("overlay").is_some());
        assert_eq!(workspace.document.parent(workspace.selection[0]), Some(top.id));
        workspace.show_scene(MAIN);
        assert_eq!(workspace.document.can_place("menu"), Ok(()));
    }

    #[test]
    fn the_keyboard_fits_on_the_screen() {
        let mut bench = Bench::empty("ready-keyboard", "Ready");
        let workspace = &mut bench.workspace;
        workspace.add_ready(Ready::Entry);
        workspace.show_scene(KEYBOARD);
        workspace.update_stage();
        let panel = workspace.document.scene().objects.iter().find(|it| it.name == "Panel");
        let bounds = workspace.stage.bounds(panel.unwrap().id);
        let screen = workspace.stage.screen().unwrap();
        assert!((0..2).all(|axis| bounds.half[axis] < screen.half[axis]), "{bounds:?}");
    }
}
