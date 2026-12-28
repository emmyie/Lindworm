# measure-layout

Measures what putting an interface in its place costs on the processor, step by step,
and how often each step asks for memory. It draws nothing: the pictures are plain data.
Measurement only; not a part of the engine.

```sh
cargo run --release --manifest-path tools/measure-layout/Cargo.toml -- [NAME]
```

Run from the root of the worktree. NAME selects the scenarios whose name starts with it;
without one, all of them run. Build with one job and no incremental compilation when the
machine is shared, and put the target directory on a fast disk:

```sh
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=/fast/disk/target \
  cargo run --release --manifest-path tools/measure-layout/Cargo.toml -- layout
```

## Scenarios

- `layout-control`, `layout-flat`, `layout-nested`: 10,000 plain objects against 50 stacks
  of 200 items, flat and chained inside each other with 10 pins. Each reports the first
  settlement (`finish_interface-cold`, when everything is new), a whole tick, a direct
  `finish_interface` without the rest of the tick, and the pictures, with the median,
  worst and best of the measured ticks and the memory asked per tick. The picture item
  counts differ between scenarios (10000 / 1900 / 38), so picture times are not comparable
  across scenarios.
- `eq-*`: sixteen layouts whose state is dumped as text instead of timed: per tick the
  hash of the whole world, the hash of the serialized pictures, the hash of the stacks
  with their items in order, the picture item count, and how many objects rest far away
  (with how many of them carry drawings, texts and tweens); at the first settlement and
  at the first and last tick also the full pictures, stacks and places. Run it on two
  builds of the engine and diff the outputs to check that a change puts everything in
  exactly the same place. The scenarios exercise flat and nested stacks, pins, an empty
  and a single stack, one stack of 10,000 items, 200 stacks of 50, a chain 100 deep,
  hidden items, texts with and without a shape, tweens, scrolling stacks with a thumb,
  pages, items removed mid-run, a world-space stack whose items rest far from the camera
  in a game where far things rest, and all of that together.

The other scenarios (`trails-*`, `tweens-*`, `transitions-*`, `sound-*`) measure other
effects paths and are kept here because they share the measurement machinery.
