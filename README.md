# Lindworm

[![Checks](https://github.com/emmyie/Lindworm/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/emmyie/Lindworm/actions/workflows/checks.yml)

Lindworm is an open-source 2D game engine where every bug replays exactly and every fix can be checked. It is built for developers who work with AI agents and want evidence that a change worked.

![The arena, a top-down shooter: a blue player surrounded by ten red enemies, between grey walls](docs/images/arena.png)

**Status: early.** There is one small game, the only releases are previews, and the API changes often.

## Play the arena

Download the newest version for Linux or Windows from [Releases](https://github.com/emmyie/Lindworm/releases), or build it yourself with a current stable version of [Rust](https://rustup.rs):

```sh
git clone https://github.com/emmyie/Lindworm.git
cd Lindworm
cargo run --release -p arena-app
```

Move with WASD or the arrow keys, aim with the mouse, and shoot with the left mouse button or Space. Survive every wave to win.

To play in a browser instead, build the web version and serve it:

```sh
rustup target add wasm32-unknown-unknown
tools/build-web.sh
python3 -m http.server --directory dist/arena
```

Then open <http://localhost:8000>.

## Repeat a run exactly

Each game is saved to `runs/arena-last.replay` when you close the window or start again. If the rules crash, the recording goes to `runs/arena-crash.replay`.

Print the state hash of every tick. The same recording always gives the same list:

```sh
cargo run -p arena-app -- hashes runs/arena-last.replay
```

Save what tick 600 looked like, without opening a window:

```sh
cargo run -p arena-app -- picture runs/arena-last.replay 600 tick-600.png
```

## Look inside a run

The inspector plays the arena or opens a recording. It is a tool for development, and not part of the releases.

```sh
cargo run --release -p arena-inspector
cargo run --release -p arena-inspector -- runs/arena-last.replay
```

- **Tab** freezes the game. Pressing it again lets you play on from the tick you are looking at, as a new recording.
- **Left and Right** step one tick, or ten with Shift. **Up and Down** jump between events such as hits and kills.
- **Space** plays the recording. You can also drag the timeline.
- **Click** the player, an enemy or a bullet to see its values. Yellow values changed during that tick.

## What works today

- A recorded run gives the same state on every tick on Linux, on Windows and as WebAssembly. Tests compare it with stored hashes.
- Game rules use fixed-point math, and have no access to clocks or files.
- A snapshot holds the complete state. A test goes back 8 ticks on every tick and expects the same result.
- A crash in the rules names the tick and the system.

Lindworm tests these things. It does not prove them.

## Branches

- `main` is where development happens. It passes all checks, but can change at any time.
- `stable` holds the latest full release. Until there is one, it holds the first preview.

## Find out more

- [Architecture](docs/ARCHITECTURE.md) explains how the parts fit together, and why.
- [Determinism rules](docs/DETERMINISM.md) lists what game rules may and may not do.
- [Contributing](CONTRIBUTING.md) covers setup, common changes and pull requests.
- [Issues](https://github.com/emmyie/Lindworm/issues) is the place for questions, bugs and ideas.

Lindworm uses the [MIT license](LICENSE).
