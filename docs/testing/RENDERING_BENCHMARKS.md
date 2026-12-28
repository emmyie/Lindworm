# Rendering benchmarks

What a tick and a frame of a large game cost, before and after the changes that [the architecture](../architecture/RENDERING_PIPELINE.md) describes. Measured on 2026-12-27.

## The machine

- Processor: AMD Ryzen 7 7800X3D (8 cores, 16 threads)
- Graphics card: AMD Radeon RX 9070 GRE, Mesa RADV driver
- 30 GiB of memory, Linux 7.3.10, Rust 1.101.0
- Release builds. The desktop was running, so expect a few percent of noise.

**Before** is the code as it was before these changes, with the same benchmarks added to it, built and run on the same machine within the same hour. Rules already ran on a thread of their own then.

## How to run them

| What | Command | What it measures |
|---|---|---|
| Large games | `cargo run --release --manifest-path tools/bench/Cargo.toml --target-dir target -- [NAME]` | The processor, step by step, and how often each step asks for memory. A window of 2560 × 1440 is assumed, and nothing is drawn. 10 ticks to warm up, then 60 ticks with 4 frames each. |
| The graphics card | `cargo test --release -p lindworm-app -- --ignored --nocapture bench_` | Real drawing at 2560 × 1440: time on the processor, and on the card from timestamp queries. The middle of 10 frames after 2 to warm up. |
| The editor | `cargo test --release -p lindworm-editor -- --ignored --nocapture --test-threads=1 bench_` | Dragging objects, painting a map, and the memory that takes. |

## The steps of a tick and a frame

Middle times in ms, before → after. `tick`, `picture` and `link` happen once per tick on the thread of the rules. `between` (blending two ticks) and `paint` happen in every frame.

| Scenario | tick | picture | link | between | paint |
|---|---|---|---|---|---|
| 1,000 moving sprites | 0.031 → 0.020 | 0.27 → 0.10 | 0.029 → 0.115¹ | 0.033 → 0.005 | 0.080 → 0.034 |
| 10,000 moving sprites | 0.21 → 0.12 | 2.69 → 0.88 | 0.30 → 0.27 | 0.34 → 0.06 | 0.82 → 0.34 |
| 20,000 moving sprites | 0.36 → 0.36 | 4.78 → 2.86 | 0.54 → 0.53 | 0.61 → 0.12 | 1.44 → 0.68 |
| 100,000 moving sprites | 1.98 → 1.38 | 27.2 → 9.04 | 2.75 → 2.74 | 3.39 → 1.53 | 7.21 → 3.49 |
| 10,000 texts | 0.15 → 0.14 | 1.68 → 1.38 | 0.37 → 0.37 | 0.37 → 0.06 | 5.70 → 5.70 |
| Map of 4096², close | 0.007 → 0.006 | 0.018 → 0.015 | 0.001 → 0.001 | 0.002 → 0.000 | 0.023 → 0.001 |
| Map of 4096², far out | 0.008 → 0.008 | 0.001 → 0.001 | 0.000 → 0.000 | 0.000 → 0.000 | 0.52 → 0.32 |
| The same, with a small map in a corner | 0.009 → 0.007 | 0.20 → 0.05 | 0.002 → 0.001 | 0.002 → 0.000 | 0.15 → 0.033 |
| 10,000 sprites on a map of 1024² | 0.13 → 0.13 | 2.00 → 1.62 | 0.28 → 0.27 | 0.31 → 0.06 | 1.54 → 0.35 |
| Isometric map of 4096², far out | 0.056 → 0.009 | 2.23 → 0.055 | 0.001 → 0.000 | 0.001 → 0.000 | **79.2 → 0.41** |
| The same, with a small map in a corner | 0.056 → 0.009 | 2.25 → 0.058 | 0.002 → 0.000 | 0.001 → 0.000 | **83.1 → 0.47** |
| Map of 4096², camera moving | 0.056 → 0.010 | 0.94 → 0.24 | 0.031 → 0.023 | 0.040 → 0.007 | **40.6 → 0.37** |
| Isometric map of 4096², camera moving | 0.057 → 0.010 | 2.27 → 0.048 | 0.001 → 0.000 | 0.001 → 0.000 | **78.4 → 0.74** |
| 100,000 flying bodies (ticks only) | 14.8 → 14.9 | | | | |

¹ This one is the memory allocator. The picture is half the size now, and glibc gives that memory back to the system between ticks and fetches it again. With `GLIBC_TUNABLES=glibc.malloc.trim_threshold=268435456:glibc.malloc.mmap_threshold=268435456`, it takes 0.029 ms, as before.

Worst times are within a factor of two of the middle ones, except while a camera moves: a frame in which a new strip of the map comes into view takes up to 2.6 ms.

Requests for memory in each frame, at 20,000 sprites: 20,002 → 5,000 for `between` and 60,015 → 15 for `paint`. `picture` and `link` still ask once per item in each tick.

## The graphics card

| Scene | processor, before → after | card, before → after |
|---|---|---|
| 1,000 sprites | 0.06 → 0.06 ms | 0.13 → 0.13 ms |
| 10,000 sprites | 0.24 → 0.24 ms | 0.20 → 0.20 ms |
| 100,000 sprites | 1.93 → 1.95 ms | 0.62 → 0.62 ms |
| 1,000,000 sprites | 22.6 → 22.5 ms | 5.31 → 5.28 ms |
| Two maps far out, 1.3 million places | 0.06 ms | 4.59 ms |

The tiles of a map had no path of their own before, so the last line has nothing to compare with: they were sprites, and 1.3 million of them took about 22 ms to draw, after 79 ms of painting.

Glow in a quarter of the window and in all of it at once makes no new textures in 20 frames. A pause of 20 ms on the processor does not show up in the card's time.

## The editor

| Painting a map | idle frame, ms | paint step, ms (middle, worst) | memory after 40 strokes |
|---|---|---|---|
| 1000², before → after | 0.98 → 0.13 | 1.7, 2.5 → 0.8, 1.6 | 41 → 44 MB |
| 4000², before → after | 2.07 → 0.68 | 12.5, 31.2 → 6.2, 20.2 | 325 → 350 MB |

The 25 MB more are the kept picture of the map.

Dragging 20,000 objects at once takes 22.4 → 23.0 ms a move, and one of them 0.4 → 0.4 ms. These changes do not reach that.

## A whole game

A test game that is not part of this repository: an isometric map of 4096², 11,250 objects, 25,874 things drawn, fully zoomed out in a window of 2560 × 1440. The numbers are those of the development overlay (F3).

| | before | after |
|---|---|---|
| Frames per second | 104 | 221 |
| Painting | 8.7 ms | 3.8 ms |
| Drawing | 0.84 ms | 0.76 ms |
| Graphics card | 0.60 ms | 0.61 ms |
| Picture (per tick) | 16.8 ms | 11.2 ms |
| Rules (per tick) | 37.3 ms | 37.3 ms |

**This game does not keep 60 ticks a second when fully zoomed out**, before or after: a tick and its picture take about 48 ms, so it runs at about a third of its speed. Frames are drawn at full rate between ticks. Of the rules, the walking of the units takes about 16 ms ("begin the tick"), the game's own search for targets 13 ms and physics 7 ms. These are simulation, not drawing.

## What fits in a frame

Sums of the measured steps on this machine. The processor and the card work at the same time, so the two are not added.

| Moving sprites on screen | each frame, processor | each tick, thread of the rules | 60 Hz (16.7 ms) | 144 Hz (6.9 ms) | 240 Hz (4.2 ms) |
|---|---|---|---|---|---|
| 1,000 | 0.1 ms | 0.3 ms | yes | yes | yes |
| 10,000 | 0.6 ms | 1.3 ms | yes | yes | yes |
| 20,000 | 1.3 ms | 3.8 ms | yes | yes | yes |
| 100,000 | 7.0 ms | 13.1 ms | yes | just not | no |
| 1,000,000 | over 22 ms | not measured, far over | no | no | no |

The ticks column has to stay under 16.7 ms for a game to keep its speed, whatever the screen. These are sprites that only drift. Rules, pathfinding and physics add to it, as the game above shows.

A map of 4096² costs under 1 ms a frame on the processor at any zoom (2.6 ms when a new strip comes into view), and up to 4.6 ms on the card when two of them fill the screen. So it fits 144 Hz, and only just not 240 Hz. A split screen paints each view by itself.

## Not measured

- Windows, and the web in numbers. The web export was looked at in Firefox.
- Graphics cards other than this one, and integrated ones in particular.
- A split screen of four views of a large map.
