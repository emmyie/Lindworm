# Contributing

Contributions are welcome. Lindworm is young and its API still changes a lot, so open an issue before you build anything larger than a small fix.

## Set up

1. Install a current stable version of [Rust](https://rustup.rs).
2. Fork and clone the repository, and create a branch from `main`.
3. Run `cargo test --workspace`. It should pass before you change anything.

## Make a change

| To add | Do this |
|---|---|
| State | Add the field, then add it to `hash_fields!`. Forgetting the second step does not compile. |
| A rule | Write a system and add it to the `SYSTEMS` list. Its place in the list decides when it runs. |
| An effect, such as sparks or sound | Put it in the view. The rules must not know about it. |
| Something to click or an event in the inspector | Add it to `things` or `events` in `games/arena-inspector`. |
| A new rules crate | Copy `clippy.toml` from `games/arena`, and add the crate to the last step of the lint job in `checks.yml`. |

The repository holds four small games at most, each showing a large new concept. Please keep other games in repositories of their own.

Changes to game rules must follow the [determinism rules](docs/DETERMINISM.md).

### If the stored hashes change

If you did not mean to change the rules, you have found a bug in your change. If you did, update the hashes in a commit of their own that says why:

```sh
runs=games/arena/tests/runs
for run in bot-won bot-lost; do
  cargo run -p arena-app -- hashes $runs/$run.replay > $runs/$run.hashes
done
```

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
3. Wait for the owner to approve the automated checks. They also test your change on Windows and as WebAssembly.
4. The owner reviews every pull request and is the only one who merges. Nothing merges by itself, even when all checks pass.

You may use AI tools. You are responsible for the result, so read it before you send it.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
