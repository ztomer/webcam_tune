#!/usr/bin/env bash
# Step asan-notify: the IOKit glue (src/notify.rs) under the address sanitizer.
#
# src/notify.rs is the crate's one `unsafe` file and is declared glue in tools/cov_floors.json,
# so the coverage floor does not judge it; this step is its evidence instead (goh checks that a
# gate file names the step beside -Zsanitizer=address). tests/notify_ffi.rs registers real
# notifications, drains real iterators and sleeps on the run loop; a use-after-free or an
# over-release there aborts the run. The sanitizer needs nightly, named here at the call site;
# --target keeps it off the build scripts and proc macros.
set -euo pipefail
GOH="${GOH_DIR:-${GOH:-$HOME/.local/share/goh/root}}"
# bash >= 5, never Apple's 3.2 (goh lib/bash5.sh): re-execs under one, or dies naming the fix.
# shellcheck source=/dev/null
. "$GOH/lib/bash5.sh" || exit; goh_bash5 "$@"
# shellcheck source=/dev/null
. "$GOH/tui/lib.sh"
cd "${BASH_SOURCE[0]%/*}/.."

section "asan-notify"
RUSTFLAGS="-Zsanitizer=address" RUSTDOCFLAGS="-Zsanitizer=address" \
    cargo +nightly test --quiet --target aarch64-apple-darwin --test notify_ffi \
    || die "asan-notify: tests/notify_ffi.rs failed under the address sanitizer"
ok "asan-notify: src/notify.rs clean under the address sanitizer"
