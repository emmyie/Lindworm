# Working on Lindworm

Read `docs/ARCHITECTURE.md` first, and `docs/DETERMINISM.md` before changing any rules. `CONTRIBUTING.md` covers common changes, comments and documentation.

## Commands

- Test: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets`
- Test as WebAssembly: `cargo test -p lindworm-sim -p lindworm-run -p arena --lib --tests --target wasm32-wasip1`
- Build for browsers: `tools/build-web.sh`
- See a tick without a window: `cargo run -p arena-app -- picture <replay> <tick> <file.png>`
- Let the bot play: `cargo run -p arena-app -- bot <seed>`

## Rules

- Never merge a pull request. The owner does that.
- Never change `version` in `Cargo.toml` unless the owner asks for a release. On `main`, that change publishes one.
- If stored hashes change and you did not mean to change the rules, find the bug. Never update them to make a test pass.
- Write plain Rust that is easy to review: small functions, few macros, no cleverness.
- Look at a picture after a visual change, because the tests cannot see it.
- Say "checked" or "tested", never "proven" or "verified".
