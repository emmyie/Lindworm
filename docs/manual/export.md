# Exporting a game

An exported game runs without the editor, and nobody needs Rust to play it.

![The export dialog with Linux, Windows and Web](../images/export.png)

Press **Ctrl E** and choose what to export for. You can go on working meanwhile. The games go to `exports` in the folder of your project:

| Export | What you get | Where it runs |
|---|---|---|
| Linux | A program | Computers with 64 bits and the same or a newer C library than yours |
| Windows | An `.exe` | Windows 10 and 11 with 64 bits |
| Web | One `index.html` with the whole game | Browsers with WebGL 2. Upload it to a site such as itch.io, or open it from your disk. |

The game contains every scene in the folder `scenes`, all pictures with their animations, all sounds and all fonts. It starts with the main scene.

A game with [levels in regions](objects.md#large-levels-in-regions) also gets `NAME.land` beside the Linux or Windows program, which has to stay with it. A web export has it inside of the page.

Next to each game is a `Licenses.txt`. It names the libraries and the two fonts of the engine that are part of the game. Most of their licenses ask you to include it when you share the game. If you use pictures, sounds or fonts of other people, look into their licenses before you share the game. Save the license as a text file next to them, such as `fonts/title-license.txt`, and it becomes a part of `Licenses.txt` too.

An export uses the versions of these libraries that the engine was tested with, and writes them into the `Cargo.lock` of your project. Libraries that you added yourself keep their versions. A project that was made before exports worked like this also gets the line `exported = ["lindworm/window"]` in its `Cargo.toml`.

## See how long your game takes

A **development export** is for you, not for players. Switch on **For development** in the export window, or add `--dev` in a terminal:

```sh
lindworm-editor export path/to/game --dev linux
```

It goes to `exports/dev`, apart from what you hand out. In it, **F3** shows and hides what the editor shows in its [statistics](playing.md#see-how-fast-it-runs): how long a frame takes, a tick of your rules, making its picture, painting it and drawing it, what the graphics card took, how long the window waited for the rules and for the screen, the five slowest rules, and how many objects and particles there are. Each time is the average of the last second and the worst of the last two, in milliseconds. A normal export has none of this.

## What it remembers

An exported game remembers the [settings](code.md#let-the-player-choose-settings), the volumes and the keys that the player chose. On Linux they are in `~/.local/share/`, on Windows in `%APPDATA%`, both in a folder with the name of the game. A game on the web keeps them in the browser.

**F11** and **Alt Enter** switch the full screen in every game, also if it has no menu for it. The game remembers that like any other setting. Only in a browser does it always start in the page, because browsers want a click or a key first.

## What it needs

- You can export for Windows and the web from every system.
- The first export for another system downloads some parts of Rust, and takes longer. For that, Rust has to be installed with [rustup](https://rustup.rs).
- If your code does not build, the export shows the first mistake.

## The name and the page

Choose the title, the version and the icon of your game in the [settings of the project](editor.md#settings). The window and the web page show the title and the icon. A Windows program also has the icon in the file manager, and the title and version in its details. On Linux, some systems only show the icon of programs that are installed.

Without a title, the window and the page use `name` in `Cargo.toml` with spaces and a capital letter, so `star-catcher` becomes "Star catcher". The file of the program always has this name.

## Without the editor window

The same export also works in a terminal, for example to build releases automatically:

```sh
lindworm-editor export path/to/game linux windows web
```

On Windows, the downloaded editor prints nothing here, because it is not a terminal program. One that you [built yourself](install.md#build-it-yourself) does.
