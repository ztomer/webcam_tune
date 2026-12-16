#!/usr/bin/env bash
# ship_release.sh -- the release kit `goh ship` drives (.gatesrc GOH_SHIP_RELEASE, WT.RELEASEKIT).
#
#   tools/ship_release.sh 0.2.0 [--dry-run] [goh release-kit args...]
#
# goh ship pushes the hand-off, then hands its kit ONE argument, `{version}`. Releases are tags on
# `main` and Cargo.toml is the one version source (`webcam-tune --version` answers it; install.sh's
# one-line path installs the newest tag), so only this lives here: Cargo.toml's [package] version
# and Cargo.lock's own webcam-tune entry are written and committed as `chore: version X` (through
# the hooks), then goh's tools/release-kit/release.sh runs the sequencing every repo shares --
# HEAD declares the version, the gate of record (.gatesrc GOH_RELEASE_GATE; a push verdict on a
# tree that differs only in the version files is reused), annotated tag, push of main and the
# tag, GitHub release. There is no CHANGELOG.md, so the changelog step is skipped and the tag
# message is the tag name. Installing is ship's next step (.gatesrc GOH_SHIP_INSTALL).
#
#   1. a tree that still declares the newest tag's version is bumped to ship's; one that already
#      declares ship's is left alone; one declaring ANOTHER new version is refused, naming
#      `goh ship --version` (the number was decided in a commit; ship must not override it);
#   2. --dry-run plans the bump and asks goh's kit to plan the rest: nothing is committed,
#      tagged, pushed or published;
#   3. a release that fails before its tag leaves no bumped, untagged commit behind: the bump
#      commit this run made, still on top of where it started and on no remote branch, is dropped
#      (`git reset --keep`, which refuses to touch any other change).
# Pinned by tests/ship_release.rs.
set -uo pipefail

GOH="${GOH_DIR:-${GOH:-$HOME/.local/share/goh/root}}"
# bash >= 5, never Apple's 3.2 (goh lib/bash5.sh): re-execs under one, or dies naming the fix.
# shellcheck source=/dev/null
. "$GOH/lib/bash5.sh" || exit; goh_bash5 "$@"
# shellcheck source=/dev/null
. "$GOH/tui/lib.sh"
cd "${BASH_SOURCE[0]%/*}/.." || die "no checkout around ${BASH_SOURCE[0]}"

V="${1:-}"
V="${V#v}"
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: tools/ship_release.sh X.Y.Z [--dry-run] (got '${1:-}')"
shift
DRY_RUN=0
for _arg in "$@"; do [ "$_arg" = "--dry-run" ] && DRY_RUN=1; done
unset _arg
[ -z "$(GIT_OPTIONAL_LOCKS=0 git status --porcelain --untracked-files=no)" ] || die "the tree has uncommitted changes; a release names a commit"

TAG_V="$(git tag --list 'v*' --sort=-v:refname | grep -E -m 1 '^v[0-9]+\.[0-9]+\.[0-9]+$' || true)"
TAG_V="${TAG_V#v}"
# Put the first `version = "..."` after the line $2 of file $1 in OWN, and write $3 over it when
# given: a dependency's own version never counts, and `cargo update` would resolve the whole
# graph. Returns 1 when there is no such line.
own_version() {
    local i here=0 lines
    OWN=""
    mapfile -t lines <"$1"
    for i in "${!lines[@]}"; do
        if [ "${lines[i]}" = "$2" ]; then
            here=1
        elif [ "$here" = 1 ] && [[ "${lines[i]}" =~ ^version\ =\ \"(.*)\" ]]; then
            OWN="${BASH_REMATCH[1]}"
            [ -n "${3:-}" ] || return 0
            lines[i]="version = \"$3\""
            printf '%s\n' "${lines[@]}" >"$1"
            return
        fi
    done
    return 1
}
own_version Cargo.toml '[package]'
TREE_V="$OWN"
START="$(git rev-parse HEAD)"
BUMPED=0

if [ "$TREE_V" != "$V" ]; then
    [ "$TREE_V" = "$TAG_V" ] \
        || die "Cargo.toml already declares ${TREE_V:-no version} (newest tag v${TAG_V:-none}), not ship's $V: goh ship --version $TREE_V"
    if [ "$DRY_RUN" = 1 ]; then
        info "[dry-run] would write Cargo.toml and Cargo.lock $TREE_V -> $V and commit 'chore: version $V'"
    else
        section "Cargo.toml and Cargo.lock $TREE_V -> $V"
        if ! own_version Cargo.toml '[package]' "$V" || ! own_version Cargo.lock 'name = "webcam-tune"' "$V"; then
            git checkout -q -- Cargo.toml Cargo.lock
            die "Cargo.toml and Cargo.lock's webcam-tune entry were not both written to $V; nothing is committed"
        fi
        git add Cargo.toml Cargo.lock
        if ! git commit -q -m "chore: version $V" \
            -m "Written by tools/ship_release.sh from goh ship's {version}; goh's release kit checks, tags and pushes it."; then
            git reset -q -- Cargo.toml Cargo.lock
            git checkout -q -- Cargo.toml Cargo.lock
            die "the version commit was refused; Cargo.toml and Cargo.lock are back at $TREE_V"
        fi
        BUMPED=1
        ok "version commit $(git rev-parse --short HEAD)"
    fi
fi

restore() {
    [ "$BUMPED" = 1 ] || return 0
    if git rev-parse -q --verify "refs/tags/v$V" >/dev/null; then
        warn "v$V is tagged; nothing is restored"
        return 0
    fi
    local head
    head="$(git rev-parse HEAD)"
    if [ "$(git rev-parse -q --verify "$head^")" = "$START" ] \
        && [ "$(git log -1 --format=%s)" = "chore: version $V" ] \
        && [ -z "$(git branch -r --contains "$head" 2>/dev/null)" ]; then
        if git reset -q --keep "$START"; then
            ok "dropped the unpushed version commit; HEAD is back at $(git rev-parse --short HEAD)"
        else
            err "could not drop the version commit $(git rev-parse --short "$head")"
        fi
    else
        warn "HEAD $(git rev-parse --short "$head") is not this run's unpushed version commit; nothing is restored"
    fi
}

"$GOH/tools/release-kit/release.sh" --version "$V" --branch main --no-changelog-check "$@"
rc=$?
if [ "$rc" -ne 0 ]; then
    restore
    die "goh's release kit failed (exit $rc); v$V is not released"
fi
if [ "$DRY_RUN" = 1 ]; then
    ok "v$V planned (dry run: nothing committed, tagged, pushed or published)"
else
    ok "v$V released"
fi
