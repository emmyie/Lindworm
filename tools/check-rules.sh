#!/usr/bin/env bash
# Looks for things in the source of the rules that no compiler refuses.
# docs/DETERMINISM.md says why they are not allowed.
set -euo pipefail
cd "$(dirname "$0")/.."
status=0

fail() {
  echo "$1" >&2
  status=1
}

for crate in sim world; do
  grep -qx '#!\[no_std\]' "crates/lindworm-$crate/src/lib.rs" ||
    fail "lindworm-$crate has to be without the standard library: #![no_std] is missing."
done

cmp crates/lindworm-sim/clippy.toml crates/lindworm-world/clippy.toml ||
  fail "Every rules crate has to ban the same types."
cmp crates/lindworm-editor/template/clippy.toml games/arena/clippy.toml ||
  fail "The arena has to ban the same types as a new game."

unwanted='^\s*(pub(\([a-z]+\))? )?static |thread_local!|cfg!?\(.*(target_|windows|unix)|\.addr\(\)'
if grep -rnE "$unwanted" crates/lindworm-sim/src crates/lindworm-world/src; then
  fail "No rules crate may have a static, an address as a number, or a question for the platform."
fi
exit "$status"
