# Exporting a game

An exported game runs without the editor, and nobody needs Rust to play it.

![The export dialog with Linux, Windows and Web](../images/export.png)

Press **Ctrl E** and choose what to export for. You can go on working meanwhile. The games go to `exports` in the folder of your project:

| Export | What you get | Where it runs |
|---|---|---|
| Linux | A program | Computers with 64 bits and the same or a newer C library than yours |
| Windows | An `.exe` | Windows 10 and 11 with 64 bits |
| Web | One `index.html` with the whole game | Browsers with WebGL 2. Upload it to a site such as itch.io, or open it from your disk. |

The game contains every scene in the folder `scenes`, and all pictures with their animations. It starts with the main scene.

Next to each game is a `Licenses.txt`. It names the libraries that are part of the game. Most of their licenses ask you to include it when you share the game.

An export uses the versions of these libraries that the engine was tested with, and writes them into the `Cargo.lock` of your project. Libraries that you added yourself keep their versions. A project that was made before exports worked like this also gets the line `exported = ["lindworm/window"]` in its `Cargo.toml`.

## What it needs

- You can export for Windows and the web from every system.
- The first export for another system downloads some parts of Rust, and takes longer. For that, Rust has to be installed with [rustup](https://rustup.rs).
- If your code does not build, the export shows the first mistake.

## The name and the page

The name of the game is `name` in `Cargo.toml`. The window and the page show it with spaces and a capital letter, so `star-catcher` becomes "Star catcher".

## Without the editor window

The same export also works in a terminal, for example to build releases automatically:

```sh
lindworm-editor export path/to/game linux windows web
```

On Windows, the downloaded editor prints nothing here, because it is not a terminal program. One that you [built yourself](install.md#build-it-yourself) does.

Lindworm builds its own [releases of the arena](https://github.com/emmyie/Lindworm/releases) this way.
