# Test Audit

This document records a comprehensive audit of the test suite, conducted with
eight parallel analysis agents reading every `#[test]` function.

## Summary

| Verdict | Count | Share |
|---|---|---|
| KEEP — genuine behavior coverage | ~1,459 | 93% |
| TRIM — redundant, needs careful refactoring | ~78 | 5% |
| DELETE — clear junk | ~27 | 2% |

The suite is unusually rigorous. It makes heavy use of differential testing
(optimized code compared against brute-force reference implementations written
inside the tests), fault injection (planted bugs that the checks must catch),
property-based testing with seeded random inputs, and cross-platform hash
verification.

## What was deleted (PR #55)

27 tests were deleted or fixed:

- **6** with zero assertions or tautologies (three physics smoke tests, two
  restating the implementation, one derive-attribute self-check)
- **4** `#[ignore]`d benchmarks or maintenance scripts with no assertions
- **4** exact duplicates (two merged into parameterized seed loops)
- **5** documentation-coverage checks (asserting markdown contains names)
- **3** repo-file drift detectors (comparing static files, not code behavior)
- **4** self-referential or test-harness tests
- **1** broken test fixed: `tiles.rs:191` computed expected distances but only
  `println!`d the comparison — it never asserted and passed regardless of
  physics correctness

## What was kept and why

Four painting tests in `view/painting.rs` caught a real regression in PR #54
(paint strokes sent zero times instead of once). These are exactly the kind of
tests worth keeping.

The determinism harness tests (`check_rollback`, `check_rebuild`,
`check_independent`) look repetitive but each exercises different state.
Hash-pin tests (`*_repeat_exactly`) are intentional cross-platform canaries as
documented in `DETERMINISM.md`.

## Remaining trim candidates

About 75 tests were flagged as TRIM by the analysis agents. Review of
representative samples shows most are **not safe for blind deletion**:

| Category | Examples | Risk |
|---|---|---|
| Distinct edge cases | no-camera background, generic Shift key mapping | High — loses edge coverage |
| Different fault types | STALE vs LOSES vs MISSES in `check_rebuild` | High — loses fault detection |
| Undo vs redo conflict paths | `filing.rs` undo/redo tests | High — loses conflict detection |
| User-facing message wording | hint text in `sheets.rs` | Medium — loses message regression detection |
| Hash-pin canaries | `*_repeat_exactly` tests | Medium — intentional per `DETERMINISM.md` |
| Single-assert unique paths | various | Medium — loses branch coverage |

These need case-by-case refactoring (parameterizing tests, merging assertions
into neighbors), not bulk deletion. Each requires reading the test and its
neighbors to verify no coverage is lost.

## Baseline measurements

Measured on Linux with `CARGO_BUILD_JOBS=1` after PR #55 was merged:

| Metric | Value |
|---|---|
| Full workspace test suite | ~656 s (11 min) |
| Editor test binary alone | ~634 s (10.5 min) |
| Arena test suite (warm) | ~23 s |
| CI Release workflow on main | ~686 s (11.5 min) |
| CI Checks (PR) average | ~400 s (6.5 min) |
| CI failure rate (30 days) | 6% (12/200 runs) |

## CI bottleneck

The real CI wall-time bottleneck is not junk tests. It is a handful of thorough
integration tests in the editor that build and run real game projects
end-to-end. Each takes 60+ seconds:

- `tests::the_first_game_of_the_manual_works`
- `tests::keys::actions_can_be_renamed_and_moved_while_a_game_runs`
- `tests::lost::a_lost_game_does_not_stop_the_editor`
- `tests::progress::a_run_starts_with_what_the_last_one_set_if_that_is_wanted`
- `mcp::tools::tests::scenes_are_placed_played_and_looked_at`
- `mcp::kept::tests::a_kept_game_answers_as_a_new_one_does`

These are slow because they create real project folders, invoke cargo builds,
and run game ticks in real time. Speeding them up requires architectural
changes — shared build caches across test project folders, reduced iteration
counts in wait loops, or splitting them into a separate slow-test job — not
test deletion. This is a separate project from test purging.

## Recommendations

1. **Do not bulk-delete TRIM candidates.** Each needs individual review.
2. **Address the slow editor tests** as a separate performance project. This
   would have far more impact on CI wall time than any test deletion.
3. **Keep the hash-pin canaries.** They serve a documented purpose in
   `DETERMINISM.md` for cross-platform determinism verification.
