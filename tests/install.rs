//! install.sh: the platform gate refuses every combination but Apple silicon macOS (both
//! directions, on one machine, through the `WEBCAM_TUNE_OS` / `WEBCAM_TUNE_ARCH` seam), and the `LaunchAgent` it
//! renders is a valid plist that runs the installed binary's `watch`.

#![cfg(test)]

use std::path::Path;
use std::process::{Command, Output, Stdio};

const SHIPPED: &str = include_str!("../profiles/kiyo-pro.toml");

fn install_sh(args: &[&str], os: &str, arch: &str) -> Output {
    Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"))
        .args(args)
        .env("WEBCAM_TUNE_OS", os)
        .env("WEBCAM_TUNE_ARCH", arch)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// The child `cargo build` as a user's shell runs it. Under the coverage gate this test process
/// carries `cargo llvm-cov`'s instrumented-build environment (its rustc wrapper and flags, its
/// target and build dirs, the profile file), and a child that inherited it built the installer's
/// release binary instrumented, into the coverage cache, serialised behind the other install
/// test's build. The push gate names its build dir in a config file, never this environment, so
/// clearing it leaves the gate's own warm build dir in force.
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
fn only_apple_silicon_macos_passes_the_platform_gate() {
    assert!(
        install_sh(&["--check-platform"], "Darwin", "arm64")
            .status
            .success()
    );
    for (os, arch) in [
        ("Darwin", "x86_64"),
        ("Linux", "x86_64"),
        ("Linux", "aarch64"),
        ("Darwin", "i386"),
    ] {
        let out = install_sh(&["--check-platform"], os, arch);
        assert!(!out.status.success(), "{os}/{arch} must be refused");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("unsupported"),
            "{os}/{arch} must say why"
        );
    }
}

/// On a machine without the house TUI lib (a stranger's `curl | bash`), the installer's own
/// helpers print plain text: no Kare mark drawn by hand (house rule 2, `goh tui-marks`), and an
/// error still says so in words, on stderr, with the reason.
#[test]
fn without_the_house_lib_the_installer_prints_plain_text() {
    let no_lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles");
    assert!(!no_lib.join("tui/lib.sh").exists());
    let run = |os: &str, arch: &str| {
        Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"))
            .arg("--check-platform")
            .env("GOH_DIR", &no_lib)
            .env("WEBCAM_TUNE_OS", os)
            .env("WEBCAM_TUNE_ARCH", arch)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let marks = ['\u{2192}', '\u{b7}', '\u{2713}', '\u{2717}', '\u{26a0}'];
    let supported = run("Darwin", "arm64");
    assert!(supported.status.success());
    assert_eq!(
        String::from_utf8_lossy(&supported.stdout),
        "supported platform\n"
    );
    let refused = run("Linux", "x86_64");
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.starts_with("error: unsupported: Linux/x86_64"),
        "{stderr}"
    );
    for out in [&supported, &refused] {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!text.contains(marks), "a hand-drawn mark: {text}");
    }
}

#[test]
fn the_rendered_launch_agent_is_valid_and_runs_watch() {
    let out = install_sh(
        &[
            "--render-plist",
            "/opt/wt/bin/webcam-tune",
            "/tmp/wt.log",
            "/tmp/wt/profiles",
        ],
        "Darwin",
        "arm64",
    );
    assert!(out.status.success());
    let plist = String::from_utf8(out.stdout).unwrap();
    assert!(plist.contains(
        "<string>/opt/wt/bin/webcam-tune</string>\n        <string>watch</string>\n        \
             <string>--profiles-dir</string>\n        <string>/tmp/wt/profiles</string>"
    ));
    assert!(plist.contains("<key>KeepAlive</key>\n    <true/>"));
    let file = std::env::temp_dir().join(format!("webcam-agent-{}.plist", std::process::id()));
    std::fs::write(&file, &plist).unwrap();
    let lint = Command::new("plutil")
        .arg("-lint")
        .arg(&file)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
}

#[test]
fn an_unknown_option_is_bad_usage() {
    let out = install_sh(&["--frobnicate"], "Darwin", "arm64");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_full_install_and_uninstall_lands_and_removes_every_file() {
    // The whole path, not just the seams: a shell function named like the command it calls
    // (`install` calling `install -m`) once recursed forever here with every other test green.
    let root = std::env::temp_dir().join(format!("webcam-install-{}", std::process::id()));
    let (prefix, agents, xdg) = (root.join("prefix"), root.join("agents"), root.join("xdg"));
    let run = |args: &[&str]| {
        as_a_user_builds(&mut Command::new("bash"))
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"))
            .args(args)
            .env("PREFIX", &prefix)
            .env("LAUNCHAGENTS_DIR", &agents)
            .env("XDG_CONFIG_HOME", &xdg)
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let installed = run(&[]);
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    let bin = prefix.join("bin/webcam-tune");
    let version = Command::new(&bin)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("webcam-tune {}", env!("CARGO_PKG_VERSION"))
    );
    let plist = agents.join("io.github.ztomer.webcam-tune.plist");
    assert!(
        std::fs::read_to_string(&plist)
            .unwrap()
            .contains(&bin.display().to_string())
    );
    // Every shipped profile is seeded, and a second install keeps an edited one.
    let profile = xdg.join("webcam_tune/profiles/kiyo-pro.toml");
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), SHIPPED);
    std::fs::write(&profile, "edited").unwrap();
    assert!(run(&[]).status.success());
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), "edited");
    assert!(run(&["--uninstall"]).status.success());
    assert!(profile.exists(), "uninstall keeps the profiles");
    assert!(!bin.exists() && !plist.exists());
    std::fs::remove_dir_all(&root).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn the_one_line_installer_clones_the_newest_release_and_installs_from_it() {
    // `curl ... | bash`: the script arrives on stdin with no checkout beside it. The "remote" is
    // a repository made from this working tree, tagged v9.9.9 above an older v1.0.0.
    let root = std::env::temp_dir().join(format!("webcam-oneline-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&root));
    let remote = root.join("remote");
    std::fs::create_dir_all(&remote).unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let listed = Command::new("git")
        .arg("-C")
        .arg(here)
        // Tracked paths only: `--others` lists an untracked nested repository (CI checks
        // gates_of_heck out at `goh/`) as a directory, which `fs::copy` refuses.
        .args(["ls-files", "--cached"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    for file in String::from_utf8(listed.stdout).unwrap().lines() {
        let source = here.join(file);
        // A tracked path deleted in the working tree, or a submodule, is not a regular file.
        if !source.symlink_metadata().is_ok_and(|m| m.is_file()) {
            continue;
        }
        let target = remote.join(file);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(source, target).unwrap();
    }
    git(&remote, &["init", "-q", "-b", "main"]);
    git(&remote, &["add", "-A"]);
    git(&remote, &["commit", "-q", "-m", "old"]);
    git(&remote, &["tag", "v1.0.0"]);
    std::fs::write(remote.join("NEWEST"), "").unwrap();
    git(&remote, &["add", "-A"]);
    git(&remote, &["commit", "-q", "-m", "new"]);
    git(&remote, &["tag", "v9.9.9"]);

    let script = std::fs::read(here.join("install.sh")).unwrap();
    // Its own target and build dirs, inside the root, and the release profile without LTO: the
    // subject here is the bootstrap (newest tag, cloned, its installer run); the shipped profile's
    // whole-program link is built by the full install above, and here it cost 4 of 7 s.
    let mut child = as_a_user_builds(&mut Command::new("bash"))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", root.join("cargo-target"))
        .env("CARGO_BUILD_BUILD_DIR", root.join("cargo-build"))
        .env("CARGO_PROFILE_RELEASE_LTO", "false")
        .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16")
        .env("WEBCAM_TUNE_REPO", &remote)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("PREFIX", root.join("prefix"))
        .env("LAUNCHAGENTS_DIR", root.join("agents"))
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), &script).unwrap();
    let out = child.wait_with_output().unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{log}");
    assert!(log.contains("using release v9.9.9"), "{log}");
    assert!(
        root.join("data/webcam_tune/src/NEWEST").exists(),
        "checked out the newest tag"
    );
    assert!(root.join("prefix/bin/webcam-tune").exists());
    assert!(
        root.join("config/webcam_tune/profiles/kiyo-pro.toml")
            .exists()
    );
    // The clone's build stays in the test's own root and goes with it: its workspace path is new
    // every run, so a build dir keyed on that path (~/.cargo/build/<hash>) is a cold 56 MB left
    // behind per run.
    assert!(
        root.join("cargo-build/release").is_dir(),
        "the clone built inside the test root"
    );
    std::fs::remove_dir_all(&root).unwrap();
}
