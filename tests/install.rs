//! install.sh, run under Apple's `/bin/bash` (3.2) with no house lib, as a stranger's
//! `curl | bash` runs it: its answers one by one, a real install and uninstall, and the one-line
//! path from a git remote.

#![cfg(test)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use core_foundation::data::CFData;
use core_foundation::propertylist;

mod common {
    pub mod program;
    pub mod scratch;
}
use common::program::{commit, git, own_git_config, program};
use common::scratch::Scratch;

const INSTALLER: &str = include_str!("../install.sh");
const SHIPPED: &str = include_str!("../profiles/kiyo-pro.toml");

/// Sourced after `install.sh` (all but its last line, `main "$@"`): each case runs in a subshell
/// with the script's own `set -e`, its streams and its exit status in files of its name. `git`
/// and `cargo` only say they were reached.
const CASES: &str = r#"
set +e
case_() {
    local name="$1"; shift
    ( set -e; "$@" ) >"$OUT/$name.out" 2>"$OUT/$name.err"
    printf '%s' "$?" >"$OUT/$name.rc"
}
git() { echo "git was reached" >&2; exit 9; }
cargo() { echo "cargo was reached" >&2; exit 9; }
case_ this-mac main --check-platform
for machine in Darwin/arm64 Darwin/x86_64 Darwin/i386 Linux/x86_64 Linux/aarch64; do
    WEBCAM_TUNE_OS="${machine%/*}" WEBCAM_TUNE_ARCH="${machine#*/}" \
        case_ "${machine/\//-}" main --check-platform
done
OSTYPE=linux-gnu HOSTTYPE=aarch64 case_ said-by-bash main --check-platform
WEBCAM_TUNE_OS=Linux case_ clone-refused bootstrap
WEBCAM_TUNE_OS=Linux case_ build-refused build_and_install .
case_ clone-reached bootstrap
case_ build-reached build_and_install .
case_ unknown-option main --frobnicate
case_ help main --help
case_ plist main --render-plist /opt/wt/bin/webcam-tune /tmp/wt.log /tmp/wt/profiles
# launchd answers `print` for the old agent until it has stopped: here for $stops asks, then not.
asks=0
launchctl() { echo "$1"; [ "$1" = print ] || return 0; asks=$((asks + 1)); [ "$asks" -le "$stops" ]; }
launchctl_said() { unload_agent; echo "asked $asks"; }
sleep() { :; }
stops=3 case_ unload-waits launchctl_said
stops=1000 case_ unload-stuck unload_agent
"#;

#[test]
fn the_installer_answers_each_option_and_refuses_every_other_machine() {
    let dir = Scratch::new("install-cases");
    let functions = INSTALLER
        .strip_suffix("\nmain \"$@\"\n")
        .expect("install.sh ends by handing every argument to main");
    let script = dir.write("install.sh", &format!("{functions}\n{CASES}"));
    let shell = program("/bin/bash")
        .arg(script)
        .env("OUT", &*dir)
        .env("GOH_DIR", dir.join("no-house-lib"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env_remove("WEBCAM_TUNE_OS")
        .env_remove("WEBCAM_TUNE_ARCH")
        .output()
        .unwrap();
    assert!(
        shell.status.success() && shell.stderr.is_empty(),
        "{}",
        said(&shell)
    );
    let case = |name: &str| {
        let read =
            |part: &str| std::fs::read_to_string(dir.join(format!("{name}.{part}"))).expect(name);
        (read("rc"), read("out"), read("err"))
    };

    // Without the house lib a line is the message in plain words: no mark drawn by hand (house
    // rule 2, `goh tui-marks`); an error says so, on stderr.
    let supported = ("0".into(), "supported platform\n".into(), String::new());
    assert_eq!(case("this-mac"), supported);
    assert_eq!(case("Darwin-arm64"), supported);
    for (name, why) in [
        ("Darwin-x86_64", "macOS on x86_64. "),
        ("Darwin-i386", "macOS on i386. "),
        ("Linux-x86_64", "Linux/x86_64. "),
        ("Linux-aarch64", "Linux/arm64. "),
        ("said-by-bash", "Linux/arm64. "),
        ("clone-refused", "Linux/arm64. "),
        ("build-refused", "Linux/arm64. "),
    ] {
        let (rc, out, err) = case(name);
        assert_eq!((&*rc, &*out), ("1", ""), "{name}");
        assert!(
            err.starts_with(&format!("error: unsupported: {why}")) && err.lines().count() == 1,
            "{name}: {err}"
        );
    }
    // The two refusals above came before a clone and a build that this machine does reach.
    assert_eq!(case("clone-reached").2, "git was reached\n");
    assert_eq!(case("build-reached").2, "cargo was reached\n");

    let (rc, _, err) = case("unknown-option");
    assert_eq!(rc, "2");
    assert!(
        err.starts_with("error: unknown option --frobnicate"),
        "{err}"
    );

    let (rc, help, _) = case("help");
    assert_eq!(rc, "0");
    assert!(
        help.starts_with("install.sh -- build webcam-tune"),
        "{help}"
    );
    assert!(help.contains("\n  ./install.sh --uninstall "), "{help}");
    assert!(!help.contains("set -euo"), "only the comment block: {help}");

    let (rc, plist, _) = case("plist");
    assert_eq!(rc, "0");
    assert!(is_a_plist(&plist), "{plist}");
    assert!(!is_a_plist(&plist.replace("</dict>", "")));
    assert!(plist.contains(
        "<string>/opt/wt/bin/webcam-tune</string>\n        <string>watch</string>\n        \
             <string>--profiles-dir</string>\n        <string>/tmp/wt/profiles</string>"
    ));
    assert!(plist.contains("<key>StandardErrorPath</key>\n    <string>/tmp/wt.log</string>"));
    assert!(plist.contains("<key>KeepAlive</key>\n    <true/>"));

    // A bootstrap issued while launchd still holds the old agent fails and leaves none loaded.
    let gone = ("0".into(), "bootout\nasked 4\n".into(), String::new());
    assert_eq!(case("unload-waits"), gone);
    let (rc, _, err) = case("unload-stuck");
    assert_eq!(rc, "1");
    assert!(
        err.starts_with("error: the old LaunchAgent is still stopping"),
        "{err}"
    );
}

/// Whether Core Foundation, which is what launchd reads a plist with, parses `text`.
fn is_a_plist(text: &str) -> bool {
    let data = CFData::from_buffer(text.as_bytes());
    propertylist::create_with_data(data, propertylist::kCFPropertyListImmutable).is_ok()
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The child `cargo install` as a user's shell runs it. Under the coverage gate this test process
/// carries `cargo llvm-cov`'s instrumented-build environment (its rustc wrapper and flags, its
/// target and build dirs, the profile file), and a child that inherited it would build the release
/// binary instrumented, into the coverage cache. The push gate names its build dir in a config
/// file, never this environment, so clearing it leaves the gate's own warm build dir in force.
fn as_a_user_builds(cmd: &mut Command) -> &mut Command {
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("CARGO_LLVM_COV")
            || name.starts_with("__CARGO_LLVM_COV")
            || matches!(
                &*name,
                "CARGO_TARGET_DIR"
                    | "CARGO_BUILD_BUILD_DIR"
                    | "RUSTC_WRAPPER"
                    | "RUSTFLAGS"
                    | "CARGO_ENCODED_RUSTFLAGS"
                    | "LLVM_PROFILE_FILE"
            )
        {
            cmd.env_remove(&key);
        }
    }
    cmd
}

#[test]
fn a_full_install_and_uninstall_lands_and_removes_every_file() {
    // The whole path, not just the seams: a shell function named like the command it calls
    // (`install` calling `install -m`) once recursed forever here with every other test green.
    let root = Scratch::new("install");
    let (prefix, agents, xdg) = (root.join("prefix"), root.join("agents"), root.join("xdg"));
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |args: &[&str]| {
        let out = as_a_user_builds(&mut program("/bin/bash"))
            .arg(here.join("install.sh"))
            .args(args)
            // Not the checkout's root: the installer names every path it reads. Inside the
            // checkout, because cargo finds the gate's build dir from here.
            .current_dir(here.join("src"))
            .env("GOH_DIR", root.join("no-house-lib"))
            .env("PREFIX", &prefix)
            .env("LAUNCHAGENTS_DIR", &agents)
            .env("XDG_CONFIG_HOME", &xdg)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        said(&out)
    };
    run(&[]);
    let bin = prefix.join("bin/webcam-tune");
    let version = program(bin.to_str().unwrap())
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("webcam-tune {}", env!("CARGO_PKG_VERSION"))
    );
    let plist = agents.join("io.github.ztomer.webcam-tune.plist");
    let agent = std::fs::read_to_string(&plist).unwrap();
    assert!(is_a_plist(&agent) && agent.contains(bin.to_str().unwrap()));
    // Every shipped profile is seeded, and a second install keeps an edited one.
    let profile = xdg.join("webcam_tune/profiles/kiyo-pro.toml");
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), SHIPPED);
    std::fs::write(&profile, "edited").unwrap();
    let again = run(&[]);
    assert!(again.contains("keeping your profile"), "{again}");
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), "edited");
    run(&["--uninstall"]);
    assert!(profile.exists(), "uninstall keeps the profiles");
    assert!(!bin.exists() && !plist.exists());
}

/// What the remote holds as install.sh: it records which commit it came from, the path it was
/// started by and how many arguments it got. What the real one does from here is the full
/// install's test.
fn recorder(commit: &str) -> String {
    format!("printf '%s\\n' '{commit}' \"${{BASH_SOURCE[0]}}\" \"$#\" >\"$RECORD\"\n")
}

#[test]
fn the_one_line_installer_runs_the_newest_releases_installer_from_its_clone() {
    // `curl ... | bash`: the script arrives on stdin with no checkout beside it.
    let root = Scratch::new("oneline");
    let remote = root.join("remote");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "-b", "main"], "");
    // The newest release by version is neither the last commit made nor the last tag by text.
    let commits = ["refs/kept/v10.0.0", "refs/kept/v9.9.0", "refs/heads/main"]
        .map(|on| commit(on, &[("install.sh", &recorder(on))]));
    git(&remote, &["fast-import", "--quiet"], &commits.concat());

    let install = || {
        let mut child = own_git_config(&mut program("/bin/bash"))
            .current_dir(&*root)
            .env("GOH_DIR", root.join("no-house-lib"))
            .env("RECORD", root.join("record"))
            .env("WEBCAM_TUNE_REPO", &remote)
            .env("XDG_DATA_HOME", root.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let sent = child.stdin.take().unwrap().write_all(INSTALLER.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert!(sent.is_ok() && out.status.success(), "{}", said(&out));
        let record = std::fs::read_to_string(root.join("record")).unwrap();
        (said(&out), record)
    };
    let clone = root.join("data/webcam_tune/src/install.sh");
    let ran = |from: &str| format!("{from}\n{}\n0\n", clone.display());

    let (log, record) = install();
    assert!(log.contains("no release tag yet"), "{log}");
    assert_eq!(record, ran("refs/heads/main"));

    // Two releases later the same line updates the clone it made.
    for tag in ["v10.0.0", "v9.9.0"] {
        let refs = remote.join(".git/refs");
        std::fs::rename(refs.join("kept").join(tag), refs.join("tags").join(tag)).unwrap();
    }
    let (log, record) = install();
    assert!(
        log.contains("updating") && log.contains("using release v10.0.0"),
        "{log}"
    );
    assert_eq!(record, ran("refs/kept/v10.0.0"));
}
