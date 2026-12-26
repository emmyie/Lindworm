# Lindworm

[![Checks on main](https://github.com/emmyie/Lindworm/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/emmyie/Lindworm/actions/workflows/release.yml?query=branch%3Amain)

Lindworm is an open-source game engine with its own editor, focused on making game development with AI easier. It makes 2D games today, and 3D is planned.

You draw a scene, write the rules in Rust, and play. Then you go back to any moment of the run, change something, and see that same moment again with the change.

![The editor with a frozen game: an arena with red enemies, the path of one of them, and its values over time](docs/images/editor.png)

**Status: early.** The editor can make small games. The API changes often.

## Try it

1. Install [Rust](https://rustup.rs). The editor builds your games with it.
2. Download the editor for [Linux](https://github.com/emmyie/Lindworm/releases/latest/download/lindworm-editor-linux.tar.gz) or [Windows](https://github.com/emmyie/Lindworm/releases/latest/download/lindworm-editor-windows.zip), and unpack it.
3. Start `lindworm-editor`, and make [your first game](docs/manual/first-game.md).

An example comes with it: open the folder `arena`. It is a small shooter. Move with WASD, aim with the mouse, and shoot with the left mouse button, or use a controller. Two can play it together. To play it without Rust, download it from [Releases](https://github.com/emmyie/Lindworm/releases).

[Installing](docs/manual/install.md) covers updates, and how to build the editor yourself.

## What it can do

- **Build games from parts.** Objects, shapes, pictures with animations, levels painted with tiles, text in any font, sound and music, physics with hinges and friction, and components of your own.
- **Make it look alive.** Sparks, smoke, fire, rain and light, with a preview that never stops, and ready-made ones to start from. Anything can move, grow and fade over time, and levels fade into each other.
- **Any key, any controller.** Say what the player can do, and choose the keys for it in the editor. Players can choose their own.
- **Go back in time.** Freeze a game, drag the timeline, and see how each value changed. Watch the run again in slow motion.
- **Change a running game.** Save a rule, and the editor repeats your run with it in moments.
- **Work with an AI.** It plays your game by itself, looks at any moment of your runs, and [finds out why something goes wrong](docs/manual/ai.md).
- **Export.** Programs for Linux and Windows, and web pages in a single file, all from one computer.
- **Look the way you like.** Four themes, and your own in a small text file.

## Why runs repeat exactly

Rules use whole-number math, and have no access to clocks or files. The same keys then give the same game on Linux, on Windows and in a browser. Tests play whole games and compare them with stored results on every system, and go back 8 ticks on every tick to see whether the state is complete.

Lindworm tests these things. It does not prove them.

## Find out more

- [Documentation](docs/README.md) has the manual, and explains how everything works.
- [Contributing](CONTRIBUTING.md) covers setup, common changes and pull requests.
- [Issues](https://github.com/emmyie/Lindworm/issues) is the place for questions, bugs and ideas.

Development happens on `main`, which can change at any time. Every change passes the checks on Linux before it gets there, and is tested on Windows right after. `stable` holds the latest full release.

Lindworm uses the [MIT license](LICENSE).
