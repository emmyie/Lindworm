# Contributing

Contributions are welcome. Lindworm is young and its API still changes a lot, so open an issue before you build anything larger than a small fix.

## Set up

1. Install a current stable version of [Rust](https://rustup.rs).
2. Fork and clone the repository, and create a branch from `main`.
3. Run `cargo test --workspace`. It should pass before you change anything. The first run takes a few minutes.

[Architecture](docs/ARCHITECTURE.md) explains what is where.

## Make a change

| To add | Do this |
|---|---|
| A built-in component | Add the struct to `lindworm-world/src/blocks.rs`, or to `src/interface` if it is for menus, its table to `project!`, and its name to `TAKEN` in `lindworm-editor/src/names.rs`. Explain it in [the manual](docs/manual/objects.md). |
| A key that players can choose | Add it to the list in `lindworm-world/src/actions.rs`, and say in `lindworm-player/src/input.rs` where it is found. The list of `Button` in `keys.rs` is full: an input has 32 bits for keys that rules ask for directly. |
| Something to do in the editor | Add it to `ACTIONS` in `lindworm-editor/src/actions.rs`. Menus, search and shortcuts follow from there. Add it to [the manual](docs/manual/editor.md#all-actions) too. |
| Another name for something that games use, or its removal | Add it to `RENAMES` or `GONE` in `lindworm-editor/src/upgrade.rs`, so that old projects can follow. |
| State to a rules crate | Add the field, then add it to `hash_fields!`. Forgetting the second step does not compile. |

A test fails if the manual misses a built-in field or an action, or if its examples do not build.

`games/arena` is a project of the editor with a workspace of its own. Open it in the editor, or run its tests in its folder. The repository holds four small games at most, each showing a large new concept. Please keep other games in repositories of their own.

Changes to game rules must follow the [determinism rules](docs/DETERMINISM.md).

### Look at the controls

The buttons, fields, menus and icons of the editor are in `lindworm-ui`. Its gallery shows them in a window of their own, without a project. After you change a control or a theme, look at it there, in each theme:

```sh
cargo run -p lindworm-ui --example gallery Ember
```

The themes are Graphite, Viper, Ember and Paper. Without a name, it is Graphite.

### If the stored hashes change

If you did not mean to change the rules, you have found a bug in your change. If you did, store the new results in a commit of their own that says why:

```sh
cd games/arena
cargo test -- --ignored
```

The tests in `lindworm-world/tests/physics.rs` and `tests/tiles.rs` have one more hash each. Their messages show the new ones.

### If a planted fault does not fit

Before each release, a program [breaks the engine on purpose](docs/TESTING.md#planted-faults) to see whether the tests notice. The faults name lines of the code, and the check **Lint** fails if you changed one of those lines. Write the fault anew for your code, as [its instructions](tools/faults/README.md#if-a-fault-does-not-fit-the-code-any-more) say, and plant it by name to see that a test still notices it.

## Write comments and documentation

- Comment on what the code cannot show: why it is like this, a unit or limit, or where a number comes from.
- Leave out comments that repeat the code. If code needs explaining, first try to make it simpler.
- Start a doc comment with one short sentence. Add `# Errors` and `# Panics` where they apply.
- Describe what exists today. Wrong documentation is worse than none.
- State a fact in one place, and link to it from elsewhere.

## Send a pull request

1. Run the checks:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets
   cargo test --workspace
   ```

2. Open a pull request against `main`. Keep it small and about one thing. A bug fix needs a test that fails without it. Leave the version number alone, because changing it makes a release.
3. Wait for the owner to approve the automated checks. They run on Linux, also as WebAssembly, and build the arena for every platform. The tests on Windows run after the merge. Run them before it if your change may behave differently there: push the branch to your fork as `ci/<name>`, or start the workflow Windows by hand.
4. The owner reviews every pull request and is the only one who merges.

You may use AI tools. You are responsible for the result, so read it before you send it.

To make AIs work better with Lindworm, start the skill [`improve-for-ai`](.agents/skills/improve-for-ai/SKILL.md) by its name in your AI app. If your app has no skills, tell it to follow that file. It looks for what changed, lets you choose, and measures whether an improvement helps.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
