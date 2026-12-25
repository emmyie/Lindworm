# Making a plugin

A plugin adds something to the editor itself: a panel, entries in the menus, or something that happens whenever you save, build or play. You make it once, and have it in all of your projects.

In this tutorial you make one that finds every `TODO` in the code of your game and lists them in a panel. It is about 90 lines of Rust, and all of it is here to copy. After that comes [a list of everything else that a plugin can do](#what-else-a-plugin-can-do).

You need [the editor and Rust](install.md). Open any project before you start.

## 1. Start with one that works

1. Press **Ctrl ,** for the settings, and choose the page **Plugins**.
2. Press **New plugin**, type `To do`, and press Enter. The editor makes a folder with a small plugin in it, and opens that folder.
3. Press **Build**. The first time takes some minutes, because the whole editor is built together with your plugin. After that it takes seconds.
4. Press **Restart**. The editor starts again with your plugin in it, and opens the same project.

![The page Plugins, with a plugin that is built into the editor](../images/plugins.png)

Now try it. Press **Ctrl P**, type `how often`, and press Enter. A panel opens on the right. Press **Ctrl S** a few times, and it counts how often you saved.

That is the example that every new plugin starts with. Next, you replace it with your own.

## 2. Open its code

**Show files** next to the name of your plugin opens its folder again:

| File | What it is |
|---|---|
| `src/lib.rs` | The code of the plugin. This is the one that you change. |
| `Cargo.toml` | Its name, and the libraries that it uses |

Open `src/lib.rs` in a text editor. If yours knows Rust, such as VS Code with rust-analyzer, open the whole folder in it. Then it completes names, and shows mistakes while you type.

## 3. Show a panel of your own

Replace the content of `src/lib.rs`:

```rust
use lindworm_plugin::{Action, Host, Icon, Menu, Plugin, Rect, Style, Ui};

/// The editor calls this once, when it starts.
pub fn plugin() -> Box<dyn Plugin> {
    Box::new(Todos::default())
}

/// What the plugin remembers while the editor runs.
#[derive(Default)]
struct Todos {}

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

    fn show_panel(&mut self, ui: &mut Ui, area: Rect, _host: &mut Host) {
        let mut rest = area.inset(12.0, 12.0);
        ui.paragraph(&mut rest, "Hello from my plugin!", Style::Body, ui.theme.text);
    }
}
```

Save the file. Go back to the page **Plugins**, press **Build**, and then **Restart**. You do this after every change.

Open the menu **Code** and choose **Show what is left to do**. Your panel opens and says hello. Choose it again, and the panel closes.

What the code says:

- **`plugin()`** hands your plugin to the editor. It has to have this name.
- **`struct Todos`** is where the plugin keeps what it knows. It is still empty.
- **`name`** and **`about`** are what the page **Plugins** shows.
- **`actions`** lists what the plugin adds to the menus. This one is in the menu **Code**, and also in the search with **Ctrl P**.
- **`perform`** runs when somebody chooses an action. This one opens the panel, or closes it.
- **`show_panel`** draws the panel, again in every frame while it is open. `area` is the room that it has.
- **`host`** is the editor, as far as a plugin can reach it.

## 4. Find what is left to do

Now the plugin reads the code of the game. A plugin is ordinary Rust, so it can use files like any other program. Replace the content of `src/lib.rs` again:

```rust
use std::fs;

use lindworm_plugin::{Action, Button, Host, Icon, Id, Menu, Plugin, Rect, Style, Ui};

/// The editor calls this once, when it starts.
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
        self.look(host);
    }

    fn show_panel(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        let mut rest = area.inset(12.0, 12.0);
        if ui.button(rest.cut_top(30.0), Button::Raised, Some(Icon::Search), "Look again") {
            self.look(host);
            host.say(format!("Found {}", self.found.len()));
        }
        rest.cut_top(12.0);
        ui.scroll(Id::new("list of to do"), rest, |ui, content| {
            let mut rest = content;
            for text in &self.found {
                ui.paragraph(&mut rest, text, Style::Body, ui.theme.text);
                rest.cut_top(8.0);
            }
            // How high the list is, for the scroll bar.
            rest.top - content.top
        });
    }
}

impl Todos {
    /// Reads all files in the folder `src` of the project.
    fn look(&mut self, host: &Host) {
        self.found.clear();
        let Some(project) = host.project else { return };
        let Ok(files) = fs::read_dir(project.join("src")) else { return };
        let word = "TODO";
        for file in files.flatten() {
            let name = file.file_name().display().to_string();
            let code = fs::read_to_string(file.path()).unwrap_or_default();
            for (index, line) in code.lines().enumerate() {
                if let Some((_, what)) = line.split_once(word) {
                    let what = what.trim_matches([':', ' ']);
                    self.found.push(format!("{what} ({name}, line {})", index + 1));
                }
            }
        }
        self.found.sort();
    }
}
```

Write a comment such as `// TODO: make it jump` into the code of your game and save it, so that there is something to find. Then **Build**, **Restart**, and open the panel.

What is new:

- **`found`** is what the plugin remembers. The panel shows it, and `look` fills it.
- **`rest.cut_top(30.0)`** takes a strip off the top of the panel, and leaves the rest. This is how you lay out a panel: cut off a strip for each thing, from top to bottom. `cut_left`, `cut_right` and `cut_bottom` do the same from the other sides.
- **`ui.button`** draws a button into such a strip, and is `true` in the frame when it is clicked. So what the button does is right there in the `if`.
- **`ui.scroll`** lets the list be longer than the panel. It wants an `Id` that nothing else in the editor has.
- **`host.say`** shows a message at the bottom left of the window. `host.complain` is for what went wrong, and shows it in a box that is harder to miss.
- **`host.project`** is the folder of the project, or `None` on the start page.

## 5. Look again after every save

The editor tells every plugin when something happens. Add this function below `perform`:

```rust,ignore
    fn on(&mut self, event: &Event, host: &mut Host) {
        match event {
            Event::Opened | Event::Saved => self.look(host),
            _ => {}
        }
    }
```

Then add `Event` to the list behind `use lindworm_plugin::` at the top:

```rust,ignore
use lindworm_plugin::{
    Action, Button, Event, Host, Icon, Id, Kind, Menu, Plugin, Rect, Setting, Shortcut, Style, Ui,
};
```

`Kind`, `Setting` and `Shortcut` are for the next two steps. Until then, Rust warns that nothing uses them. That is fine.

**Build** and **Restart**. Now the list is always up to date: write another `TODO` into your game, press **Ctrl S**, and it appears.

## 6. Add a setting

Not everybody writes `TODO`. Let people choose the word. Add this function below `actions`:

```rust,ignore
    fn settings(&self) -> &'static [Setting] {
        const { &[Setting::new("Word to look for", Kind::Text("TODO"))] }
    }
```

In `look`, replace the line `let word = "TODO";` with this one:

```rust,ignore
        let word = host.settings.text("Word to look for");
```

**Build** and **Restart**. The page **Plugins** now has a field **Word to look for** below your plugin. The editor remembers what you type there.

## 7. Add a key

Replace the function `actions`:

```rust,ignore
    fn actions(&self) -> &'static [Action] {
        const {
            &[Action::new("Show what is left to do", Menu::Code)
                .with_icon(Icon::Check)
                .with_shortcut(Shortcut::command_shift('l'))]
        }
    }
```

**Build** and **Restart** once more. **Ctrl Shift L** opens and closes the panel. The key is also on the page **Keys** of the settings, where it can be changed. If something else has that key already, that keeps it.

![The finished plugin lists what is left to do](../images/plugin.png)

That is a whole plugin. If something does not work, compare yours with this:

<details>
<summary>All of <code>src/lib.rs</code></summary>

```rust
use std::fs;

use lindworm_plugin::{
    Action, Button, Event, Host, Icon, Id, Kind, Menu, Plugin, Rect, Setting, Shortcut, Style, Ui,
};

/// The editor calls this once, when it starts.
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
        const {
            &[Action::new("Show what is left to do", Menu::Code)
                .with_icon(Icon::Check)
                .with_shortcut(Shortcut::command_shift('l'))]
        }
    }

    fn settings(&self) -> &'static [Setting] {
        const { &[Setting::new("Word to look for", Kind::Text("TODO"))] }
    }

    fn perform(&mut self, _action: usize, host: &mut Host) {
        host.shows_panel = !host.shows_panel;
        self.look(host);
    }

    fn on(&mut self, event: &Event, host: &mut Host) {
        match event {
            Event::Opened | Event::Saved => self.look(host),
            _ => {}
        }
    }

    fn show_panel(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        let mut rest = area.inset(12.0, 12.0);
        if ui.button(rest.cut_top(30.0), Button::Raised, Some(Icon::Search), "Look again") {
            self.look(host);
            host.say(format!("Found {}", self.found.len()));
        }
        rest.cut_top(12.0);
        ui.scroll(Id::new("list of to do"), rest, |ui, content| {
            let mut rest = content;
            for text in &self.found {
                ui.paragraph(&mut rest, text, Style::Body, ui.theme.text);
                rest.cut_top(8.0);
            }
            // How high the list is, for the scroll bar.
            rest.top - content.top
        });
    }
}

impl Todos {
    /// Reads all files in the folder `src` of the project.
    fn look(&mut self, host: &Host) {
        self.found.clear();
        let Some(project) = host.project else { return };
        let Ok(files) = fs::read_dir(project.join("src")) else { return };
        let word = host.settings.text("Word to look for");
        for file in files.flatten() {
            let name = file.file_name().display().to_string();
            let code = fs::read_to_string(file.path()).unwrap_or_default();
            for (index, line) in code.lines().enumerate() {
                if let Some((_, what)) = line.split_once(word) {
                    let what = what.trim_matches([':', ' ']);
                    self.found.push(format!("{what} ({name}, line {})", index + 1));
                }
            }
        }
        self.found.sort();
    }
}
```

</details>

## What else a plugin can do

Only `plugin()`, `name` and `about` have to be there. All of the following is up to you.

For every function and type, run `cargo doc --open -p lindworm-plugin` in the folder of your plugin. The [theme editor](../../plugins/theme-editor/src/lib.rs) that comes with Lindworm is a plugin like yours, and a larger example to copy from.

### Places in the menus

`Menu::Project`, `Edit`, `Object`, `Code`, `View`, `Game` and `Help` are the menus at the top. `Menu::Themes` is the button with the palette, and `Menu::None` is only the search.

If a plugin has more than one action, `perform` gets the place in the list, counted from 0:

```rust
use lindworm_plugin::{Action, Host, Menu};

const ACTIONS: &[Action] =
    &[Action::new("Show the notes", Menu::View), Action::new("Say hello", Menu::Help)];

fn perform(action: usize, host: &mut Host) {
    match action {
        0 => host.shows_panel = !host.shows_panel,
        _ => host.say("Hello!"),
    }
}
```

### Events

| Event | When |
|---|---|
| `Opened`, `Closing` | A project was opened, or is about to be closed |
| `Saved` | All scenes and all code are saved |
| `Built` | The code of the game was built |
| `BuildFailed(text)` | It has a mistake. `text` is what Rust says about the first one. |
| `Started`, `Stopped` | The game runs in the editor, or does not any more |

Later versions may have more, so keep the `_ => {}` at the end of a `match`.

### Kinds of settings

| Write | To get | Read it with |
|---|---|---|
| `Kind::Switch(true)` | A switch | `host.settings.is_on("Name")` |
| `Kind::Number { first: 5.0, least: 1.0, most: 60.0 }` | A number between two limits | `host.settings.number("Name")` |
| `Kind::Choice(&["Left", "Right"])` | One of some texts, at first the first one | `host.settings.text("Name")` |
| `Kind::Text("Hello")` | A text | `host.settings.text("Name")` |
| `Kind::Color(Color::hex(0xff8800))` | A color | `host.settings.color("Name")` |

`Setting::new("Name", kind).with_about("What it does")` adds a small text below the name.

### Things to click and to fill in

Every one of these gets a place, and what it shows now. It returns what the user did, and you keep the new value:

```rust
use lindworm_plugin::{Button, Host, Icon, Id, Rect, Style, Ui};

struct Notes {
    title: String,
    is_important: bool,
    size: f32,
}

impl Notes {
    fn show(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        let mut rest = area.inset(12.0, 12.0);
        ui.text(rest.cut_top(26.0), "Notes", Style::Title, ui.theme.text);

        // Returns the new text after Enter, or after a click somewhere else.
        let field = rest.cut_top(28.0);
        if let Some(new) = ui.text_field(Id::new("notes title"), field, &self.title, "Title") {
            self.title = new;
        }
        rest.cut_top(8.0);

        // A text on the left, and a switch on the right of the same line.
        let mut line = rest.cut_top(28.0);
        let switch = line.cut_right(32.0);
        ui.text(line, "Important", Style::Body, ui.theme.muted);
        if ui.switch(Id::new("notes important"), switch, self.is_important) {
            self.is_important = !self.is_important;
        }

        // From 0 to 1.
        if let Some(new) = ui.slider(Id::new("notes size"), rest.cut_top(28.0), self.size) {
            self.size = new;
        }

        if ui.button(rest.cut_top(30.0), Button::Main, Some(Icon::Check), "Done") {
            host.shows_panel = false;
        }
    }
}
```

There are also `ui.icon_button`, `ui.number_field`, `ui.color_field` and `ui.menu`. Take colors from `ui.theme`, such as `text`, `muted` and `bad`, so that your panel fits to every theme.

### The project and the themes

`host.project` is the folder of the project. A plugin can read and write everything in it, and the editor notices when a scene, some code or a picture changes. It cannot change the open scene directly yet.

`host.themes` reads and changes the [themes](files.md#themes) of the editor.

### Libraries

Add them to the `Cargo.toml` of the plugin, or run `cargo add` in its folder. The [rules for code of a game](code.md) are not for plugins, so clocks, `f32` and threads are fine. But the editor waits while a function of your plugin runs, so give long work to a thread.

## If something goes wrong

- **It does not build.** The page **Plugins** shows the first mistake, with its file and line. For all of them, run `cargo check` in the folder of the plugin.
- **It panics.** The editor switches the plugin off until the next start, tells you, and goes on. You lose nothing.
- **The editor does not start with it.** Then it starts without your plugins, and says so. Correct the mistake, and build again.
- **You want to start without your plugins.** Run `lindworm-editor --no-plugins` in a terminal.
- **The editor was updated.** Your plugins are built into one version of the editor, so build them again. If something in `lindworm-plugin` works in another way now, the build tells you.

## Share plugins

To give a plugin to somebody, give them its folder, without the folder `target` in it. To use one, press **Show folder** on the page **Plugins**, put the folder of the plugin there, and press **Build**. To get rid of one, take its folder out again.

**A plugin can do anything that you can do on your computer**, already while it is built. Only use those that you trust. The editor never builds one by itself, and a project cannot bring one along.

| | Linux | Windows |
|---|---|---|
| Your plugins | `~/.config/lindworm/plugins` | `%APPDATA%\lindworm\plugins` |
| The editor that is built with them | `~/.cache/lindworm/plugins` | `%LOCALAPPDATA%\lindworm\plugins` |

You can delete the second folder at any time, and build again.
