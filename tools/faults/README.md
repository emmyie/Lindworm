# Planted faults

This tool checks the tests of the engine. It breaks the engine on purpose, in one place at a time, and runs the test that has to notice it. If that test still passes, the tests got weaker.

[How Lindworm is tested](../../docs/TESTING.md) says what the results mean.

## Run it

```sh
# All faults. This takes a while.
cargo run --release --manifest-path tools/faults/Cargo.toml

# Only some, by name.
cargo run --release --manifest-path tools/faults/Cargo.toml -- table-hashes-only-kept-rows-not-its-length

# A quarter of the work. Four of these can run at the same time.
cargo run --release --manifest-path tools/faults/Cargo.toml -- --part 1/4
```

It needs Bash, Git, the program `timeout`, Node.js, and `rustup target add wasm32-wasip1`. It works on a copy of the last commit in `target/faults`, so it never touches your files, and it does not see changes that are not committed.

First it runs all the tests it needs without any fault, because a test that always fails would notice everything. For each fault, it then says one of these:

| Word | Meaning |
|---|---|
| `noticed` | The test failed, as it should |
| `MISSED` | The test passed although the engine is broken |
| `UNCLEAR` | The engine did not build, the test did not run, or something else complained, so it says nothing about the test |

It only succeeds if all of them are noticed.

## Add a fault

The files in `planted` hold the faults, sorted by what they break. One looks like this:

```
=== the-name-of-the-fault
What is wrong with the engine after it
test: -p lindworm-sim --lib fx::tests::printing
@ crates/lindworm-sim/src/fx.rs
<<<
the lines as they are
---
the lines with the fault
>>>
```

The third line says what has to notice it:

| Line | Runs |
|---|---|
| `test: -p PACKAGE --lib NAME` | One test, by its full name. The words before the name are for `cargo test`. |
| `program: -p lindworm --test link` | A test that is a program of its own |
| `lint: -p PACKAGE NAME` | Clippy, which has to complain about this lint |
| `script: tools/check-rules.sh` | A script that looks at the source |

- The lines have to be in the file exactly once. Take more of them if they are not.
- Name the test that is about this fault, and not one that fails with almost any fault.
- Plant what somebody could really do by accident. A fault that changes nothing that anybody can see is not one.
- When you fix a bug, plant it here too.

## If a fault does not fit the code any more

The checks of a pull request fail if the lines of a fault are gone. Write the fault anew for the code as it is now. Remove it only if the code cannot have that fault any more.
