# Working on Lindworm

Read `docs/ARCHITECTURE.md` first, and `docs/DETERMINISM.md` before changing any rules. `CONTRIBUTING.md` covers common changes, comments and documentation.

## Commands

- Test: `cargo test --workspace`, and the same in `games/arena`
- Lint: `cargo clippy --workspace --all-targets`
- Test as WebAssembly: `cargo test -p lindworm-sim -p lindworm-world -p lindworm-run --lib --tests --target wasm32-wasip1`
- Start the editor: `cargo run --release -p lindworm-editor -- games/arena`
- Export without a window: `cargo run --release -p lindworm-editor -- export games/arena linux windows web`

## Rules

- Never merge a pull request. The owner does that.
- Never change `version` in `Cargo.toml` unless the owner asks for a release. On `main`, that change publishes one.
- If stored hashes change and you did not mean to change the rules, find the bug. Never update them to make a test pass.
- Write plain Rust that is easy to review: small functions, few macros, no cleverness.
- Look at a picture after a visual change, because the tests cannot see it.
- When the editor or a component changes, change `docs/manual` with it.
- Say "checked" or "tested", never "proven" or "verified".
