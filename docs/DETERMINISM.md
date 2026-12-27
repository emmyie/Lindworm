# Determinism rules

These rules apply to the rules of every game, and to the crates they are built on. [Architecture](ARCHITECTURE.md) explains why they exist. If you make a game, [Writing code](manual/code.md) is the better place to start.

**The promise.** The same build of the rules, given the same seed and inputs, produces the same state on every tick, on Linux, Windows and web.

**The boundary.** `next_state = step(state, inputs)`. Everything inside `step` follows these rules. Rendering, loudspeakers, input devices and files live outside it, may use floats and clocks, and may read the state but never write it.

## Numbers

- Positions, speeds and all other fractions use `Fx`: a 64-bit integer with 16 fractional bits. The range is about ±2,147,483,648 units, in steps of 1/65,536. The highest 16 bits stay free, so that a number can be moved by 16 bits without a check. One unit is one square of the grid in the editor.
- Multiplication rounds to nearest, with ties toward positive infinity. It goes through 64 bits if the product fits, and through 128 otherwise. Division rounds toward zero.
- Squared distances stay in unsigned 128-bit integers. Square roots are integer square roots, rounded down.
- Angles are 16-bit, where 65,536 is a full turn. Sine and cosine come from an integer table stored in the source, never generated at build time.
- Overflow and division by zero are bugs in the plain operators. They stop the run with the tick and system, in release builds too.
- `saturating_add` and the like round as the operators do, and stop at the ends of the range instead. Someone may write anything into a scene, so the systems that read what a game sets use them: a value too large looks strange and does not crash the run, as `no_value_is_too_large` and the tests with `Fx::MIN` and `Fx::MAX` check. `Place` also stays at the edge rather than reaching further than numbers can say. Where a value is bounded by construction, the plain operators are used, and an overflow there stops the run. Drawing and the editor, outside of the systems, use the saturating ones as well.
- No floats. Basic float math is mostly reproducible in Rust, but `sin`, `cos` and similar functions are not guaranteed to match across platforms.
- No `usize` in state. It is 32 bits on web and 64 bits on desktop.
- Physics works with numbers of its own, `Fine`: 64-bit integers with 32 fractional bits, part of which is in the state. They are the exception to the rules above. A result that does not fit becomes the closest one that does, so that a wild collision does not end the game, and dividing by zero gives zero.

## Randomness

- The generator is PCG32, written in the simulation crate and stored in the state.
- A number in a range always costs exactly one draw.
- The seed is chosen when a run starts, and is part of its recording.
- Particles never draw one. Their chances follow from the tick, the object and the number of the particle.

## Order

- Systems run one after the other, in one explicit list.
- A system may share its work between several threads, through `lindworm-crew` and in no other way. How the work is split up must not depend on the number of threads, and no two blocks of a stage may change or read what the other one changes. Results are put together in the order of the blocks, never in the order in which they are done.
- The rules of a game share their work with `world.think_together`. Its function gets a shared world, so it can change nothing, and the answers come in the order of the list.
- Which things rest far from the players follows from the state alone, never from the computer or how long anything took. Around a camera, every screen counts as 16 to 9, whatever shape the window has. Where a camera with an area is can follow from that shape, see below.
- Entities live in arrays and are visited by index. An ID is an index plus a generation number, and the list of free slots is part of the state.
- New objects are there at once. Removed ones are gone after the system that removed them: the last removed one first, then everything inside of it, then the one removed before. The order decides which slot is used again first.
- Collision pairs are handled in ID order. Any sort must have a tie-breaker.
- No `HashMap` or `HashSet`, because their iteration order varies.

## Time and input

- Every game runs at 60 ticks per second. Rules see only the tick number.
- Each player gives one input per tick, made of integers. The place of the mouse and of a stick is rounded before it reaches `step`.
- The shape of the window is a part of the input, because menus hold on to its edges, and a camera with an area stops where the window reaches the edge of that area. Nothing else about the window reaches the rules.
- An input says which actions the player does. Rules never see which key it was, not even after `ask_for_key`, because two players can have different ones.

## Sound

- Rules say what is played, and never learn whether or how it was heard. What there is to hear follows from the state after a tick.
- The random pitch of a sound comes from the tick number, and never from the generator of the rules. The editor and the loudspeakers cannot change a run.

## State hash

- 64-bit FNV-1a over every field in declared order, little-endian, with lengths written before lists. Never over raw memory.
- A number that fits into 32 bits counts with 32. All of them did in the first versions, so their recordings still match.
- The cells of a map are taken eight bytes at a time, with a further mixing step after each, because a large map is too much to go through byte by byte.
- It detects accidental differences. It is not protection against cheating.

## How each rule is tested

| Rule | Check |
|---|---|
| No floats, hash maps, clocks or `usize` | The rules crates of the engine are `no_std`, apart from `lindworm-crew`, which only knows threads and nothing of the state. Clippy denies the rest, apart from the [gaps](#what-clippy-misses). Modules that turn places into indices may use `usize` for that, each with the reason given where it is allowed. In a new game, `cargo clippy` denies floats, hash maps and clocks. |
| No statics, no addresses as numbers, and nothing that asks for the platform | A search through the rules crates of the engine, in the checks of every pull request. |
| Math and random numbers | Exact expected values, including edge cases, plus published PCG32 reference output. |
| Same result everywhere | A bot plays the arena on Linux, on Windows and as WebAssembly. Every tick is compared with stored hashes, and a failure names the first tick and the part of the state. On Linux and Windows, it also plays a release build. |
| Objects that come and go, levels and pauses | Random storms of them on the same systems, where the hash at the end is compared with a stored one. |
| Snapshots are complete | Every tick, roll back 8 ticks, resimulate and compare hashes. |
| What only saves time changes nothing | Random changes of all kinds, where each answer of `near` is compared with a look at every collider. A run is also compared with one that starts each tick from a copy, which has no index. |
| Shortcuts can be worked out anew at any time | Go on, every so many ticks, from a copy without any shortcut, and compare every hash. The arena and the random storms do this. |
| Going back after wrong guesses changes nothing | Go ahead with inputs of other ticks, go back, repeat the right ones and compare hashes, on the arena and the storms. |
| Players who only share inputs end the same | A small test game for 2 to 4 players over a simulated bad connection. The hashes of ticks without guesses are compared between the players, and with a run that knew all inputs. |
| The number of threads changes nothing | The same heap of bodies, tiles and ropes with 1, 3 and 24 threads, where the hashes of every tick are compared. |
| No hidden global state | Two games stepped alternately in one process match two games run alone. |
| Hash covers every field | `hash_fields!` does not compile if a field is left out. |
| Rules hold under odd input | Random play that goes on from states with something new, with checks on the state after every tick. A failed run is made shorter. |
| Any value in a scene does not crash the run | `no_value_is_too_large` and the tests with `Fx::MIN` and `Fx::MAX` feed the extremes into what a game sets, and step and draw with them. |

[How Lindworm is tested](TESTING.md) says whether these checks would notice a fault, and what is not checked.

The rules crates of the engine use no libraries from others. `lindworm-derive` does, and runs only while a game is built.

## Changing the rules

An intended change to the rules can change the stored hashes. [Contributing](../CONTRIBUTING.md#if-the-stored-hashes-change) shows how to update them. If they change without an intended change to the rules, that is a bug.

## Not promised

- The same run after the rules or the engine changed.
- Identical pixels on different machines.

## What Clippy misses

Review has to catch these in the rules crates of the engine. Tested with Clippy 0.1.101.

- Comparisons between bare float literals, such as `1.5 > 1.0`.
- Arithmetic on a `usize` that is not written down, such as `items.len() * 31`. Only the name of the type is denied. A result that can be larger than 32 bits differs on the web.
- Sorting with `sort_by_key` where two entries can have the same key, if the order before it is not fixed either. `sort_unstable` and the like are denied.
