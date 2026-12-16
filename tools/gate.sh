#!/usr/bin/env bash
# Per-repo gate entry point. Declares which toolchains this repo contains and
# delegates; it holds no gate logic of its own.
#   --staged : pre-commit scope: the structural layer (it lints the staged Rust files too)
#   --full   : pre-push scope: the same, then the Rust gate and the address-sanitizer step
set -euo pipefail
GOH="${GOH_DIR:-${GOH:-$HOME/.local/share/goh/root}}"
# bash >= 5, never Apple's 3.2 (goh lib/bash5.sh): re-execs under one, or dies naming the fix.
# shellcheck source=/dev/null
. "$GOH/lib/bash5.sh" || exit; goh_bash5 "$@"

# Informational flags never reach the gates below.
case "${1:-}" in
  -h|--help)
    echo "usage: gate.sh [--staged | --full | --doctor [repo] | --help]"
    exit 0 ;;
  --doctor)  exec bash "$GOH/gates/doctor.sh" "${2:-$PWD}" ;;
esac

"$GOH/gates/structural.sh" "$@"

if [ "${1:-}" = "--full" ]; then
    # The machine-wide gate slot (one helper, in goh): a full gate waits its turn beside every
    # other on this machine, and reuses its push gate's slot when nested in one.
    # shellcheck source=/dev/null
    . "$GOH/tui/lib.sh"
    # shellcheck source=/dev/null
    . "$GOH/lib/gate_slot.sh"
    trap gate_slot_release EXIT
    gate_slot_acquire "${PWD##*/}"
    # fmt, pedantic clippy, cargo audit (deny list in .cargo/audit.toml), no-#[allow], and the
    # tests under the coverage floors in tools/cov_floors.json.
    "$GOH/gates/rust_gate.sh" .
    # The FFI glue's evidence (tools/cov_floors.json): src/notify.rs under the address sanitizer.
    ./tools/asan_notify.sh
fi
