# Making a plugin

A plugin adds something to the editor itself: a panel, entries in the menus, or something that happens whenever you save, build or play. You write it in Rust once, and have it in all of your projects.

You need [Rust](install.md), as for games. A plugin is for the editor and never a part of your games, so none of the [rules for rules](code.md) apply: files, clocks, `f32` and any library are fine.

## Your first plugin

1. Open the settings with **Ctrl ,** and go to the page **Plugins**.
2. Click **New plugin**, type a name such as `Save counter`, and press Enter. The editor makes a folder with a small plugin that works, and shows it to you.
3. Click **Build**. The first time takes some minutes, because the whole editor is built together with your plugin. After that it takes seconds.
4. Click **Restart**. The editor asks about unsaved work, starts again, and opens the same project.

Your plugin is now in the list at the top of the page, and **Show how often I saved** is in the menu **View** and in the search with **Ctrl P**. It opens a panel at the right side of the window.

To change it, open `src/lib.rs` of the plugin in any text editor, save it, and click **Build** and **Restart** again. **Show files** on the page opens its folder.

## How a plugin is made

This one lists every `TODO` in the code of your game:

```rust
use std::fs;

use lindworm_plugin::{Action, Event, Host, Icon, Id, Menu, Plugin, Rect, Style, Ui};

/// The editor calls the function with this name once, when it starts.
pub fn plugin() -> Box<dyn Plugin> {
    Box::new(Todos::default())
}

/// What the plugin remembers while the editor runs.
#[derive(Default)]
struct Todos {
    found: Vec<String>,
}

impl Plugin for Todos {
    fn name(&self) -> &'static str {
        "To do"
    }

    fn about(&self) -> &'static str {
        "Lists what is left to do in the code."
    }

    fn actions(&self) -> &'static [Action] {
        const { &[Action::new("Show what is left to do", Menu::Code).with_icon(Icon::Check)] }
    }

    fn perform(&mut self, _action: usize, host: &mut Host) {
        host.shows_panel = !host.shows_panel;
    }

    fn on(&mut self, event: &Event, host: &mut Host) {
        if matches!(event, Event::Opened | Event::Saved) {
            self.look(host);
        }
    }

    fn show_panel(&mut self, ui: &mut Ui, area: Rect, _host: &mut Host) {
        ui.scroll(Id::new("to do"), area.inset(12.0, 10.0), |ui, content| {
            let mut rest = content;
            for text in &self.found {
                ui.paragraph(&mut rest, text, Style::Body, ui.theme.text);
                rest.cut_top(6.0);
            }
            // How high everything is, for the scroll bar.
            rest.top - content.top
        });
    }
}

impl Todos {
    fn look(&mut self, host: &Host) {
        self.found.clear();
        let Some(project) = host.project else { return };
        let Ok(files) = fs::read_dir(project.join("src")) else { return };
        for file in files.flatten() {
            let text = fs::read_to_string(file.path()).unwrap_or_default();
            let lines = text.lines().filter_map(|line| line.split_once("TODO"));
            self.found.extend(lines.map(|(_, what)| what.trim_matches([':', ' ']).to_owned()));
        }
        self.found.sort();
    }
}
```

Only `plugin()`, `name` and `about` have to be there. Everything else is up to you.

### Actions

`actions` lists what your plugin adds. `Menu` says where: `Project`, `Edit`, `Object`, `Code`, `View`, `Game`, `Help`, `Themes` for the button with the palette, or `None` for only the search. When somebody chooses one, the editor calls `perform` with its place in the list, counted from 0.

An action can come with a key, which the user can change like all others:

```rust
use lindworm_plugin::{Action, Menu, Shortcut};

const COUNT: Action =
    Action::new("Count the objects", Menu::View).with_shortcut(Shortcut::command_shift('k'));
```

If something else has that key already, it keeps it.

### Events

The editor calls `on` when something happened:

| Event | When |
|---|---|
| `Opened`, `Closing` | A project was opened, or is about to be closed |
| `Saved` | All scenes and all code are saved |
| `Built`, `BuildFailed` | The code of the game was built. If it has a mistake, the text of the first one comes with it. |
| `Started`, `Stopped` | The game runs in the editor, or does not any more |

There may be more in later versions, so end a `match` over them with `_ => {}`.

### Settings

What `settings` lists is on the page **Plugins**, right below your plugin. The editor remembers what was chosen, and `host.settings` has it:

```rust
use lindworm_plugin::{Host, Kind, Setting};

const SETTINGS: &[Setting] = &[
    Setting::new("Show a message", Kind::Switch(true)).with_about("After every save"),
    Setting::new("How often", Kind::Number { first: 5.0, least: 1.0, most: 60.0 }),
    Setting::new("Side", Kind::Choice(&["Left", "Right"])),
    Setting::new("Greeting", Kind::Text("Hello!")),
];

fn greet(host: &mut Host) {
    if host.settings.is_on("Show a message") && host.settings.number("How often") < 10.0 {
        let greeting = host.settings.text("Greeting").to_owned();
        host.say(greeting);
    }
}
```

There is also `Kind::Color`, which `host.settings.color` reads.

### The panel

`show_panel` draws the panel, again in every frame while it is open. There are no objects for buttons or texts: you call a function that draws one, and it tells you whether it was clicked. Cut the room for each part off the area that you get:

```rust
use lindworm_plugin::{Button, Host, Icon, Rect, Style, Ui};

fn show_counter(count: &mut u32, ui: &mut Ui, area: Rect, host: &mut Host) {
    let mut rest = area.inset(12.0, 12.0);
    ui.text(rest.cut_top(24.0), &count.to_string(), Style::Title, ui.theme.text);
    if ui.button(rest.cut_top(30.0), Button::Main, Some(Icon::Plus), "One more") {
        *count += 1;
        host.say("Counted");
    }
}
```

| Draw | With |
|---|---|
| Text | `ui.text` for one line, `ui.paragraph` for more |
| Something to click | `ui.button`, `ui.icon_button`, `ui.switch`, `ui.menu` |
| Something to fill in | `ui.text_field`, `ui.number_field`, `ui.slider`, `ui.color_field` |
| More than fits | `ui.scroll` |
| Colors | `ui.theme`, such as `ui.theme.muted`, so that it fits to every theme |

What takes an `Id` needs one that nothing else in the editor has, such as `Id::new(("to do", "name"))`.

### The rest of the editor

- `host.project` is the folder of the project that is open. Read and write its files as you like. The editor notices when a scene, some code or a picture changes.
- `host.say` and `host.complain` show a message.
- `host.themes` reads and changes the [themes](files.md#themes).

A plugin cannot change the open scene directly yet.

All of it is explained in the code of the crate `lindworm-plugin`. For a page to read in the browser, run `cargo doc --open -p lindworm-plugin` in the folder of your plugin. The theme editor in [`plugins/theme-editor`](../../plugins/theme-editor/src/lib.rs) is a plugin like yours, and a larger example.

## Use a plugin of somebody else

**Show folder** on the page **Plugins** opens the folder where all of your plugins are. Put the folder of the plugin into it, and click **Build**. To get rid of one, take its folder out, and click the button that the page then shows.

**A plugin can do anything that you can do on your computer**, already while it is built. Only use those that you trust. The editor never builds one by itself, and a project cannot bring one along.

## If something goes wrong

- **It does not build.** The page shows the first mistake, with its file and line. For all of them, run `cargo check` in the folder of the plugin.
- **It panics.** The editor switches it off until the next start, tells you, and goes on. You lose nothing.
- **The editor does not start with it.** Then it starts without any plugins of yours, and says so. Correct the mistake, and build again.
- **You want to start without your plugins.** Use `lindworm-editor --no-plugins` in a terminal.
- **The editor was updated.** Your plugins belong to the editor that they were built with, so build them again. If something in `lindworm-plugin` is another way now, the build tells you.

The editor with your plugins is in `~/.cache/lindworm/plugins`, or in `%LOCALAPPDATA%\lindworm\plugins` on Windows. You can delete that folder at any time, and build again.
