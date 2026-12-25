#!/usr/bin/env bash
# Builds the editor for this computer, and puts it into a new folder with
# everything it needs except Rust: pack-editor.sh <folder>
set -euo pipefail
goal=$1
mkdir "$goal"
goal=$(cd "$goal" && pwd)
cd "$(dirname "$0")/.."
if ! git diff --quiet HEAD; then
  echo "Warning: the editor is built from your files, but engine and arena come from HEAD." >&2
fi

host=$(rustc -vV | sed -n 's/^host: //p')
program=lindworm-editor
if [[ "$host" == *-windows-msvc ]]; then
  program=lindworm-editor.exe
  # No console window, and no need to install Microsoft's runtime.
  export RUSTFLAGS="-Clink-arg=/SUBSYSTEM:WINDOWS -Clink-arg=/ENTRY:mainCRTStartup -Ctarget-feature=+crt-static"
fi
export CARGO_PROFILE_RELEASE_STRIP=symbols
# With --target, the flags are not used for programs that only run while building.
cargo build --release --locked -p lindworm-editor --target "$host"
folder=$(cargo metadata --no-deps --format-version 1 | sed 's/.*"target_directory":"\([^"]*\)".*/\1/; s/\\\\/\//g')
cp "$folder/$host/release/$program" "$goal/"
cp LICENSE "$goal/"

# Games are built with the source of the engine, so it has to be there.
mkdir "$goal/engine"
git archive HEAD Cargo.toml Cargo.lock LICENSE crates plugins docs/manual docs/DETERMINISM.md | tar -x -C "$goal/engine"
git archive HEAD games/arena | tar -x -C "$goal" --strip-components=1

"$goal/$program" --licenses > "$goal/Licenses.txt"
