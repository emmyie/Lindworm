# Making a release

Only the owner can release. A version tag builds a draft, and nothing is public until you publish that draft.

## Steps

1. Set `version` in the root `Cargo.toml`. Run `cargo check` to update `Cargo.lock`, and commit both to `main`.
2. Wait until the checks pass on `main`.
3. Tag that commit and push the tag:

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

4. Wait for the [Release workflow](https://github.com/emmyie/Lindworm/actions/workflows/release.yml). It runs all checks again, builds the game for Linux, Windows and the web, and creates a draft.
5. Open the draft under [Releases](https://github.com/emmyie/Lindworm/releases). Edit the notes, and try at least one download.
6. Publish it. The `stable` branch then moves to the release by itself.

A version with a suffix, such as `v0.2.0-beta.1`, becomes a preview and does not move `stable`.

To rehearse without a tag, start the Release workflow by hand. It builds everything and creates no draft.

## If something goes wrong

- **Before publishing:** delete the draft and the tag, fix the problem on `main`, and start again.
- **After publishing:** never reuse a version. Fix the problem on `main` and release the next patch version, such as `v0.1.1`.

## Check a download

Each release has a `SHA256SUMS` file and a signed record of the workflow that built it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify arena-linux-x86_64.tar.gz --repo emmyie/Lindworm
```
