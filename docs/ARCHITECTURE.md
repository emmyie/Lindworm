# Architecture

Lindworm has two sides. **The rules** decide what happens in a game. **The outside** shows the game, records it and feeds it input. The outside may read the state, but only the rules change it.

```
           inputs                       state
outside  ─────────▶  step(state, inputs)  ─────────▶  outside
(keyboard, bot,      (integers only, no              (window, browser,
 recording)           clock, no files)                hashes, pictures)
```

## Why it is split this way

If the rules depend on nothing but the state and the inputs, then a seed and a list of inputs describe a whole run. That makes several things cheap:

- A bug report can be a recording that repeats the bug exactly.
- A copy of the state is a complete snapshot, so going back in time is simple.
- Any run works without a window, which suits tests, servers and AI agents.
- Two runs can be compared with one number per tick.

The price is that rules need their own math and random numbers. The [determinism rules](DETERMINISM.md) list the details.

## Crates

| Crate | Side | Job |
|---|---|---|
| `lindworm-sim` | rules | Math, random numbers, entity storage and state hashing |
| `lindworm-run` | outside | Recordings, crash reports and determinism checks, without a window |
| `lindworm-app` | outside | Window or browser, timing, controls and drawing |
| `lindworm-inspector` | outside | Development tool that pauses, rewinds and inspects a game |
| `arena` | rules | The rules of the first game |
| `arena-app` | outside | Drawing and controls for the arena, plus its command line |
| `arena-inspector` | outside | The inspector for the arena. Not part of releases |

Rules crates depend on nothing but `lindworm-sim`.

## The main types

- **`Game`** holds the whole state of a game. It names its input type and lists its systems in the order they run.
- **`System`** is one named rule: a function that gets the state and the current tick.
- **`Input`** is what one player does in one tick.
- **`Sim`** is a running game. `step` advances it by a tick, `clone` takes a snapshot, and `hash` sums up the state.
- **`Pool`** stores entities of one kind. Spawns and removals wait until `apply_changes`, so nothing changes in the middle of a loop.
- **`Replay`** is a seed and every input of one run.
- **`History`** is a run that can be looked at on any tick, and continued from there. It stores a snapshot every 60 ticks and repeats the inputs in between.
- **`View`** connects a game to the window: controls in, shapes out.
- **`Inspect`** tells the inspector what can be clicked in a game, and what counts as an event.

## What happens in one frame

1. The app measures how much time has passed since the last frame.
2. For each tick that is due, it asks the view for inputs, records them and calls `step`.
3. The view draws a blend of the last two ticks. Motion then looks smooth at any refresh rate.

Sparks and screen shake live in the view. It compares the state before and after each tick, so the rules never need to know about effects.
