# Making a release

A release is made when `main` has a version number that is not released yet. Only the owner can merge to `main`, so only the owner can release.

## Steps

1. Update everything, because outdated versions can have security problems. Run `rustup update`, and write the version of Rust into `rust-version` in the root `Cargo.toml` and into [Installing](manual/install.md). Run `cargo update`, and again in `games/arena`. `cargo update --dry-run --verbose` then shows what is still held back, such as `wasm-bindgen`, whose version is fixed in two files.
2. Open the arena of the last release with the new editor, and check that it builds. `git archive v0.1.0 games/arena | tar -x -C <folder>` makes a copy of it. Do this after the updates, because a project keeps the versions of its libraries in its own `Cargo.lock`.
3. Set `version` in the root `Cargo.toml`, for example to `0.1.0`. Write the same version into `[package.metadata.lindworm]` in `games/arena/Cargo.toml`.
4. Run `cargo check`, and again in `games/arena`. This updates both `Cargo.lock` files.
5. Commit the four files to `main` with the message `Release 0.1.0`.

The [Release workflow](https://github.com/emmyie/Lindworm/actions/workflows/release.yml) does the rest:

1. It runs all checks. If one fails, nothing is released. If the checks of the pull request passed and nothing else was merged in between, that was the same code, and only the tests on Windows run. No pull request waits for those.
2. At the same time, it [plants faults in the engine](TESTING.md#planted-faults), one at a time, on eight computers. If the tests miss one, nothing is released. This is also left out if the pull request passed it with the same code, which happens when it changed the faults.
3. It also packs the editor for Linux and Windows. Each packed editor then exports the arena, for its own system, and on Linux for the web too. `tools/pack-editor.sh <folder>` packs the editor on your computer.
4. When all of that is done, it tags the commit and publishes the release. The notes list every commit since the last release, so write commit messages that readers understand.
5. It moves the `stable` branch to the release.

Do not push changes to `.github/workflows` until the release is out. GitHub would then refuse to let the workflow tag the older commit.

## Which version number?

| Version | What happens |
|---|---|
| `0.1.0` | A full release |
| `0.2.0-beta.1` | A preview. `stable` does not move. |
| `0.2.0-dev` | Nothing. Use it for work that is not ready. |

Before 1.0, raise the middle number when games have to change their code, or when a release brings so many new things that it is a large step. Raise the last number otherwise.

## Rehearse

Start the Release workflow by hand on any branch. It builds everything, plants all faults unless they passed for the same code, and publishes nothing. The files stay on the workflow page for 7 days.

## If something goes wrong

- **The workflow failed before publishing:** push a fix to `main`. As long as the version is not released, every push to `main` tries again.
- **The release is broken:** never reuse a version. Fix the problem on `main` and release the next one, such as `0.1.1`.

## Check a download

Each release has a `SHA256SUMS` file and a signed record of the workflow that built it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify arena-linux.tar.gz --repo emmyie/Lindworm
```
