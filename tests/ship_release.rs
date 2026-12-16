//! `tools/ship_release.sh`, the release kit `goh ship` drives (.gatesrc `GOH_SHIP_RELEASE`,
//! WT.RELEASEKIT), in one throwaway git repository (a git repository is this test's subject)
//! whose `GOH_DIR` is a stub: a plain-words `tui/lib.sh` and a `tools/release-kit/release.sh`
//! that records its arguments. One sequence takes the repository through every answer the kit
//! gives; each step asserts what the kit hands goh's release kit, what it commits to Cargo.toml
//! and Cargo.lock, and that a planned or failed release leaves nothing behind. Nothing is pushed
//! or published: the stub stands where goh's kit would.

#![cfg(test)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

mod common {
    pub mod program;
    pub mod scratch;
}
use common::program::{commit, git, own_git_config, program};
use common::scratch::Scratch;

const LIB: &str = r#"info() { printf '%s\n' "$1"; }
ok() { printf '%s\n' "$1"; }
warn() { printf 'warn: %s\n' "$1"; }
section() { printf '== %s\n' "$1"; }
err() { printf 'error: %s\n' "$1" >&2; }
die() { err "$1"; exit "${2:-1}"; }
"#;

/// goh's kit: records its arguments, sets the tag `STUB_TAG` names (a release that got that
/// far), and exits with `STUB_RC`.
const STUB: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$@" >"$STUB_LOG"
[ -z "$STUB_TAG" ] || printf '%s\n' "$(<.git/refs/heads/main)" >".git/refs/tags/$STUB_TAG"
exit "$STUB_RC"
"#;

/// A dependency table (ahead of [package], which TOML allows) and a locked dependency, each with
/// its own `version`, so a bump or a read that took any line but the package's own shows.
const MANIFEST: &str = "[dependencies.anyhow]\nversion = \"1.0.0\"\n\n\
[package]\nname = \"webcam-tune\"\nversion = \"{v}\"\nedition = \"2024\"\n";
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n\n\
[[package]]\nname = \"webcam-tune\"\nversion = \"{v}\"\ndependencies = [\n \"anyhow\",\n]\n";
const KIT: &str = include_str!("../tools/ship_release.sh");

struct Run {
    ok: bool,
    out: String,
    /// The arguments goh's kit was handed, one per line; empty when it never ran.
    handed: String,
}

impl Run {
    /// `arguments` appear in what goh's kit was handed, side by side.
    fn hands(&self, arguments: &str) -> bool {
        format!("\n{}", self.handed).contains(&format!("\n{}\n", arguments.replace(' ', "\n")))
    }
}

struct Kit(Scratch);

impl Kit {
    /// A repository whose one commit, tagged v0.1.0, declares 0.1.0.
    fn new() -> Self {
        let root = Scratch::new("ship");
        root.write("goh/lib/bash5.sh", "goh_bash5() { return 0; }\n");
        root.write("goh/tui/lib.sh", LIB);
        let release = root.write("goh/tools/release-kit/release.sh", STUB);
        std::fs::set_permissions(release, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (manifest, lock) = (
            MANIFEST.replace("{v}", "0.1.0"),
            LOCK.replace("{v}", "0.1.0"),
        );
        let files = [
            ("Cargo.toml", &*manifest),
            ("Cargo.lock", &*lock),
            ("tools/ship_release.sh", KIT),
        ];
        for (path, text) in files {
            root.write(&format!("r/{path}"), text);
        }
        let repo = root.join("r");
        git(&repo, &["init", "-q", "-b", "main"], "");
        let import =
            commit("refs/heads/main", &files) + "reset refs/tags/v0.1.0\nfrom refs/heads/main\n\n";
        git(&repo, &["fast-import", "--quiet"], &import);
        git(&repo, &["add", "-A"], "");
        Self(root)
    }

    /// Run the kit; goh's own kit then exits with `rc`, after setting `tag` when one is named.
    fn run(&self, args: &[&str], rc: &str, tag: &str) -> Run {
        let log = self.0.write("log", "");
        let out = own_git_config(&mut program("bash"))
            .arg("tools/ship_release.sh")
            .args(args)
            .current_dir(self.0.join("r"))
            .env("GOH_DIR", self.0.join("goh"))
            .env("STUB_LOG", &log)
            .env("STUB_RC", rc)
            .env("STUB_TAG", tag)
            .envs([("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t")])
            .envs([("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t")])
            .output()
            .unwrap();
        Run {
            ok: out.status.success(),
            out: format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            handed: std::fs::read_to_string(log).unwrap(),
        }
    }

    /// The commit `main` (the branch checked out) is at.
    fn head(&self) -> String {
        let head = std::fs::read_to_string(self.0.join("r/.git/HEAD")).unwrap();
        assert_eq!(head, "ref: refs/heads/main\n");
        let sha = std::fs::read_to_string(self.0.join("r/.git/refs/heads/main")).unwrap();
        assert_eq!(sha.trim().len(), 40, "{sha}");
        sha.trim().to_owned()
    }

    fn declares(&self, v: &str) -> bool {
        let read = |file: &str| std::fs::read_to_string(self.0.join("r").join(file)).unwrap();
        read("Cargo.toml") == MANIFEST.replace("{v}", v)
            && read("Cargo.lock") == LOCK.replace("{v}", v)
    }
}

#[test]
fn the_kit_plans_refuses_undoes_and_releases() {
    let kit = Kit::new();
    let start = kit.head();

    let run = kit.run(&["next"], "0", "");
    assert!(
        !run.ok && run.out.contains("usage:"),
        "no version: {}",
        run.out
    );
    assert_eq!(run.handed, "", "goh's kit never ran");

    let run = kit.run(&["0.2.0", "--dry-run"], "0", "");
    assert!(run.ok, "dry run: {}", run.out);
    for said in [
        "would write Cargo.toml and Cargo.lock 0.1.0 -> 0.2.0",
        "v0.2.0 planned",
    ] {
        assert!(run.out.contains(said), "dry run: {}", run.out);
    }
    assert!(!run.out.contains("v0.2.0 released"), "dry run: {}", run.out);
    assert!(
        run.hands("--version 0.2.0") && run.hands("--dry-run"),
        "{}",
        run.handed
    );
    assert!(
        kit.head() == start && kit.declares("0.1.0"),
        "a plan writes nothing"
    );

    kit.0.write(
        "r/Cargo.toml",
        &(MANIFEST.replace("{v}", "0.1.0") + "# edit\n"),
    );
    let run = kit.run(&["0.2.0"], "0", "");
    assert!(
        !run.ok && run.out.contains("uncommitted"),
        "dirty tree: {}",
        run.out
    );
    assert_eq!(run.handed, "", "goh's kit never ran");
    assert_eq!(kit.head(), start);
    kit.0
        .write("r/Cargo.toml", &MANIFEST.replace("{v}", "0.1.0"));

    let run = kit.run(&["0.2.0"], "1", "");
    assert!(
        !run.ok && run.hands("--version 0.2.0"),
        "failed release: {}",
        run.out
    );
    assert!(
        !run.out.contains("v0.2.0 released"),
        "failed release: {}",
        run.out
    );
    assert_eq!(kit.head(), start, "its commit is dropped: {}", run.out);
    assert!(kit.declares("0.1.0"), "Cargo.toml and Cargo.lock are back");

    let run = kit.run(&["v0.2.0"], "0", "");
    assert!(
        run.ok && run.out.contains("v0.2.0 released"),
        "release: {}",
        run.out
    );
    assert!(kit.declares("0.2.0"), "only the package's own lines move");
    assert_eq!(
        git(
            &kit.0.join("r"),
            &["log", "-1", "--format=%s%n%P", "--name-only"],
            ""
        ),
        format!("chore: version 0.2.0\n{start}\n\nCargo.lock\nCargo.toml")
    );
    for arguments in ["--version 0.2.0", "--branch main", "--no-changelog-check"] {
        assert!(run.hands(arguments), "{arguments}: {}", run.handed);
    }
    assert!(!run.hands("--dry-run"), "{}", run.handed);

    let bumped = kit.head();
    let run = kit.run(&["0.2.0"], "0", "");
    assert!(
        run.ok && run.hands("--version 0.2.0"),
        "already declared: {}",
        run.out
    );
    assert_eq!(kit.head(), bumped, "no second version commit");

    let run = kit.run(&["0.3.0"], "0", "");
    assert!(!run.ok, "another version is declared: {}", run.out);
    assert!(run.out.contains("goh ship --version 0.2.0"), "{}", run.out);
    assert_eq!(run.handed, "", "goh's kit never ran");
    assert_eq!(kit.head(), bumped);

    kit.0
        .write("r/.git/refs/tags/v0.2.0", &format!("{bumped}\n"));
    let run = kit.run(&["0.3.0"], "1", "v0.3.0");
    assert!(!run.ok, "failed after its tag: {}", run.out);
    assert!(
        run.out.contains("v0.3.0 is tagged; nothing is restored"),
        "{}",
        run.out
    );
    assert!(
        kit.head() != bumped && kit.declares("0.3.0"),
        "the tagged commit stays"
    );
}

#[test]
fn gatesrc_names_the_kit_its_gate_and_the_install_step() {
    // Sourced, as goh reads it: a value that lost its quotes is not the value goh gets.
    let out = program("bash")
        .arg("-c")
        .arg(". ./.gatesrc && printf '%s\\n' \"$GOH_SHIP_RELEASE\" \"$GOH_RELEASE_GATE\" \"$GOH_SHIP_INSTALL\"")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "tools/ship_release.sh {version}\ntools/gate.sh --full\n./install.sh\n"
    );
}
