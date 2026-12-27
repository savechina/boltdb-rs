#!/usr/bin/env bash
# Cargo Gamma instruments both the manifest and Rust sources. Check the
# unmodified checkout before letting the instrumented binaries judge mutants.
set -euo pipefail
cd "$(dirname "$0")/.."
unset CARGO_GAMMA
cargo nextest run --no-tests fail --test verification_contract --test release_contract \
  --test api_contract --test documentation_contract

# These six tests inspect exact source positions, package contents or copies
# of the release tree. Their assertions run above, before instrumentation.
checkout_tests=(
  crate_manifest_metadata_and_package_include_are_complete
  memory_safety_inventory_and_allowlist_are_pinned
  release_bump_commit_tag_notes_and_errors
  release_finish_requires_release_commit_and_annotated_tag
  release_finish_resumes_from_failed_push_without_rebumping
  release_finish_skips_push_when_remote_tag_already_exists
)
args=()
for test in "${checkout_tests[@]}"; do
  args+=("--cargo-test-arg=--skip=$test")
done
exec cargo gamma run "${args[@]}" "$@"
