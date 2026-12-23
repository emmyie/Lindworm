#!/usr/bin/env bash
# Builds the arena for browsers into dist/arena. Serve that folder over HTTP to
# play, for example with: python3 -m http.server --directory dist/arena
set -euo pipefail
cd "$(dirname "$0")/.."

# The command-line tool must match the library version in Cargo.lock exactly.
version=$(sed -n '/^name = "wasm-bindgen"$/{n;s/version = "\(.*\)"/\1/p}' Cargo.lock)
tool=target/tools/bin/wasm-bindgen
if [ "$("$tool" --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
    cargo install wasm-bindgen-cli --version "$version" --locked --root target/tools
fi

cargo build --package arena-app --target wasm32-unknown-unknown --release
rm -rf dist/arena
"$tool" --target web --no-typescript --out-dir dist/arena \
    target/wasm32-unknown-unknown/release/arena-app.wasm
cp games/arena-app/web/index.html dist/arena/
echo "built dist/arena"
