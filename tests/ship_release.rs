//! `tools/ship_release.sh`, the release kit `goh ship` drives (.gatesrc `GOH_SHIP_RELEASE`,
//! WT.RELEASEKIT). Each case runs the kit inside a throwaway git repository (a git repository is
//! this test's subject) whose `GOH_DIR` is a stub: a plain-words `tui/lib.sh` and a
//! `tools/release-kit/release.sh` that records its arguments and exits with `STUB_RC`. Asserted per
//! case: what the kit hands goh's release kit, what it commits to Cargo.toml and Cargo.lock, and
//! that a planned or failed release leaves nothing behind (no version commit, no tag). Nothing is
//! tagged, pushed or published: the stub stands where goh's kit would.

#![cfg(test)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LIB: &str = r#"info() { printf '%s\n' "$1"; }
ok() { printf '%s\n' "$1"; }
warn() { printf 'warn: %s\n' "$1"; }
section() { printf '== %s\n' "$1"; }
err() { printf 'error: %s\n' "$1" >&2; }
die() { err "$1"; exit "${2:-1}"; }
"#;

const STUB: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$@" >"$STUB_LOG"
exit "${STUB_RC:-0}"
"#;

/// A dependency table (ahead of [package], which TOML allows) and a locked dependency, each with
/// its own `version`, so a bump or a read that took any line but the package's own shows.
const MANIFEST: &str = "[dependencies.anyhow]\nversion = \"1.0.0\"\n\n\
[package]\nname = \"webcam-tune\"\nversion = \"{v}\"\nedition = \"2024\"\n";
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n\n\
[[package]]\nname = \"webcam-tune\"\nversion = \"{v}\"\ndependencies = [\n \"anyhow\",\n]\n";

/// The git environment a hook exports (the push gate runs this test from one) would point every
/// command below at the real repository.
fn clean(cmd: &mut Command) -> &mut Command {
    cmd.env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = clean(Command::new("git").arg("-C").arg(dir).args(args))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

struct Case {
    root: PathBuf,
    repo: PathBuf,
    log: PathBuf,
    start: String,
}

struct Run {
    ok: bool,
    out: String,
}

impl Case {
    /// A repo tagged v0.1.0 whose tree declares `declared` (a commit above the tag when it is not
    /// 0.1.0), holding this checkout's kit.
    fn new(name: &str, declared: &str) -> Self {
        let root = std::env::temp_dir().join(format!("webcam-ship-{}-{name}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        let stub = root.join("goh");
        std::fs::create_dir_all(stub.join("tui")).unwrap();
        std::fs::create_dir_all(stub.join("tools/release-kit")).unwrap();
        std::fs::write(stub.join("tui/lib.sh"), LIB).unwrap();
        let release = stub.join("tools/release-kit/release.sh");
        std::fs::write(&release, STUB).unwrap();
        std::fs::set_permissions(&release, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = root.join("r");
        std::fs::create_dir_all(repo.join("tools")).unwrap();
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/ship_release.sh");
        if kit.exists() {
            std::fs::copy(kit, repo.join("tools/ship_release.sh")).unwrap();
        }
        let write = |v: &str| {
            std::fs::write(repo.join("Cargo.toml"), MANIFEST.replace("{v}", v)).unwrap();
            std::fs::write(repo.join("Cargo.lock"), LOCK.replace("{v}", v)).unwrap();
        };
        write("0.1.0");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.name", "t"]);
        git(&repo, &["config", "user.email", "t@t"]);
        git(&repo, &["config", "core.hooksPath", "/dev/null"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        git(&repo, &["tag", "-a", "v0.1.0", "-m", "v0.1.0"]);
        if declared != "0.1.0" {
            write(declared);
            git(&repo, &["commit", "-q", "-am", &format!("bump {declared}")]);
        }
        let start = git(&repo, &["rev-parse", "HEAD"]);
        let log = root.join("log");
        Self {
            root,
            repo,
            log,
            start,
        }
    }

    fn run(&self, stub_rc: i32, args: &[&str]) -> Run {
        std::fs::write(&self.log, "").unwrap();
        let out = clean(
            Command::new("bash")
                .arg(self.repo.join("tools/ship_release.sh"))
                .args(args)
                .current_dir(&self.repo)
                .env("GOH_DIR", self.root.join("goh"))
                .env("STUB_LOG", &self.log)
                .env("STUB_RC", stub_rc.to_string())
                .env("NO_COLOR", "1"),
        )
        .output()
        .unwrap();
        Run {
            ok: out.status.success(),
            out: format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        }
    }

    /// The arguments goh's kit was handed, one per line; empty when it never ran.
    fn handed(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn head(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD"])
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.repo.join(file)).unwrap()
    }

    fn declares(&self, v: &str) -> bool {
        self.read("Cargo.toml") == MANIFEST.replace("{v}", v)
            && self.read("Cargo.lock") == LOCK.replace("{v}", v)
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.root));
    }
}

/// `flag VALUE` appears in the handed arguments as two adjacent lines.
fn passes(handed: &[String], flag: &str, value: &str) -> bool {
    handed.windows(2).any(|w| w[0] == flag && w[1] == value)
}

#[test]
fn a_dry_run_plans_the_bump_and_asks_goh_to_plan_the_rest() {
    let case = Case::new("dry", "0.1.0");
    let run = case.run(0, &["0.2.0", "--dry-run"]);
    assert!(run.ok, "{}", run.out);
    assert_eq!(case.head(), case.start, "a plan commits nothing");
    assert!(case.declares("0.1.0"), "a plan writes nothing");
    assert!(
        run.out
            .contains("would write Cargo.toml and Cargo.lock 0.1.0 -> 0.2.0"),
        "{}",
        run.out
    );
    let handed = case.handed();
    assert!(handed.iter().any(|a| a == "--dry-run"), "{handed:?}");
    assert!(passes(&handed, "--version", "0.2.0"), "{handed:?}");
    assert!(run.out.contains("v0.2.0 planned"), "{}", run.out);
    assert!(!run.out.contains("v0.2.0 released"), "{}", run.out);
    assert_eq!(git(&case.repo, &["tag", "--list", "v0.2.0"]), "");
}

#[test]
fn a_release_bumps_cargo_in_one_commit_then_goh_tags_main() {
    let case = Case::new("release", "0.1.0");
    let run = case.run(0, &["v0.2.0"]);
    assert!(run.ok, "{}", run.out);
    assert!(
        case.declares("0.2.0"),
        "only the package's own lines move:\n{}\n{}",
        case.read("Cargo.toml"),
        case.read("Cargo.lock")
    );
    assert_eq!(
        git(&case.repo, &["log", "-1", "--format=%s"]),
        "chore: version 0.2.0"
    );
    assert_eq!(git(&case.repo, &["rev-parse", "HEAD^"]), case.start);
    assert_eq!(
        git(&case.repo, &["show", "--name-only", "--format=", "HEAD"]),
        "Cargo.lock\nCargo.toml"
    );
    let handed = case.handed();
    assert!(passes(&handed, "--version", "0.2.0"), "{handed:?}");
    assert!(passes(&handed, "--branch", "main"), "{handed:?}");
    assert!(
        handed.iter().any(|a| a == "--no-changelog-check"),
        "{handed:?}"
    );
    assert!(!handed.iter().any(|a| a == "--dry-run"), "{handed:?}");
    assert!(run.out.contains("v0.2.0 released"), "{}", run.out);
}

#[test]
fn a_tree_that_already_declares_ships_version_is_not_bumped_again() {
    let case = Case::new("declared", "0.2.0");
    let run = case.run(0, &["0.2.0"]);
    assert!(run.ok, "{}", run.out);
    assert_eq!(case.head(), case.start, "no second version commit");
    assert!(passes(&case.handed(), "--version", "0.2.0"));
}

#[test]
fn a_tree_declaring_another_new_version_is_refused() {
    let case = Case::new("other", "0.3.0");
    let run = case.run(0, &["0.2.0"]);
    assert!(!run.ok, "{}", run.out);
    assert!(run.out.contains("goh ship --version 0.3.0"), "{}", run.out);
    assert_eq!(case.handed(), Vec::<String>::new(), "goh's kit never ran");
    assert_eq!(case.head(), case.start);
}

#[test]
fn a_failed_release_drops_its_unpushed_version_commit() {
    let case = Case::new("failed", "0.1.0");
    let run = case.run(1, &["0.2.0"]);
    assert!(!run.ok, "{}", run.out);
    assert_eq!(case.head(), case.start, "{}", run.out);
    assert!(case.declares("0.1.0"), "Cargo.toml and Cargo.lock are back");
    assert!(!run.out.contains("v0.2.0 released"), "{}", run.out);
}

#[test]
fn a_non_version_and_a_dirty_tree_are_refused_before_anything_runs() {
    let case = Case::new("refused", "0.1.0");
    let run = case.run(0, &["next"]);
    assert!(!run.ok, "{}", run.out);
    assert_eq!(case.handed(), Vec::<String>::new(), "goh's kit never ran");
    std::fs::write(
        case.repo.join("Cargo.toml"),
        MANIFEST.replace("{v}", "0.1.0") + "# edit\n",
    )
    .unwrap();
    let run = case.run(0, &["0.2.0"]);
    assert!(!run.ok, "{}", run.out);
    assert!(run.out.contains("uncommitted"), "{}", run.out);
    assert_eq!(case.handed(), Vec::<String>::new(), "goh's kit never ran");
    assert_eq!(case.head(), case.start);
}

/// The keys goh ship reads, as .gatesrc sets them when sourced.
fn gatesrc(key: &str) -> String {
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!(
            ". ./.gatesrc >/dev/null 2>&1; printf %s \"${{{key}-}}\""
        ))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn gatesrc_names_the_kit_its_gate_and_the_install_step() {
    assert_eq!(
        gatesrc("GOH_SHIP_RELEASE"),
        "tools/ship_release.sh {version}"
    );
    assert_eq!(gatesrc("GOH_RELEASE_GATE"), "tools/gate.sh --full");
    assert_eq!(gatesrc("GOH_SHIP_INSTALL"), "./install.sh");
}
