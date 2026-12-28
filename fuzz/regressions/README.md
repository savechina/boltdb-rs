# Fuzz regression corpus

Persisted, minimized counterexamples for the ten public-API fuzz targets
(FR-052). `scripts/run-fuzz.sh` replays every file here through the shared
target entry points before each fuzz campaign, and
`fuzz/src/lib.rs:persisted_regressions_replay_deterministically` replays every
file deterministically on every `cargo test --manifest-path fuzz/Cargo.toml`
run, so a regression file pins the behavior forever.

Layout:

    fuzz/regressions/<target>/<descriptive-name>

where `<target>` is one of the ten names in `boltdb_fuzz::TARGETS`. The file
content is the raw fuzz input (structured-input byte stream for the typed
targets, candidate database image for `malformed_file_recovery`).

## Minimizing a counterexample into a regression (FR-052)

1. A failing input lands in `fuzz/artifacts/<target>/` (libFuzzer writes
   `crash-*`, `timeout-*`, or `oom-*` files there automatically).
2. Minimize it with the built-in reducer:

       scripts/run-fuzz.sh minimize <target> fuzz/artifacts/<target>/crash-<hash>

   The reducer first confirms the artifact still fails through the target's
   plain entry point (`fuzz/src/bin/replay.rs`, no libFuzzer involved), then
   greedily removes byte chunks while the input keeps failing, and finally
   writes the smallest failing input to
   `fuzz/regressions/<target>/minimized-<hash>`.
3. Fix the defect, then replay the regression file directly:

       cargo run --manifest-path fuzz/Cargo.toml --bin replay -- \
           <target> fuzz/regressions/<target>/minimized-<hash>

   The replay binary is deterministic (no libFuzzer, no coverage
   instrumentation), so the same input either fails or passes identically on
   every machine and toolchain.
4. Commit the minimized regression file with the fix. The regression tests in
   `fuzz/src/lib.rs` replay it forever after; a regression that starts passing
   because the input no longer decodes is still re-run every build, so stale
   files are visible instead of silently dropped.

Regression files must be small (they are replayed on every fuzz build); the
minimizer exists precisely to keep them that way.
