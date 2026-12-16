//! The binary as a user runs it: what reaches the process and no unit test sees, which is its exit
//! status, its streams, its environment, and that each command acts on the profile it was pointed
//! at. How the line is parsed is src/cli.rs's, how a profile is picked src/profiles.rs's.

#![cfg(test)]

use std::path::Path;
use std::process::{Command, Stdio};

mod common {
    pub mod scratch;
}
use common::scratch::Scratch;

/// Run with `args`, looking for profiles in `config`'s own `webcam_tune/profiles` when they name no other
/// directory: the exit status, stdout and stderr.
fn webcam_tune(args: &[&str], config: &Path) -> (Option<i32>, String, String) {
    // spawn-ok(SP3 subject=webcam_tune): a real process's exit status and streams are the subject
    let bin = env!("CARGO_BIN_EXE_webcam-tune");
    // spawn-ok(SP1): the crate's own binary, by the absolute path cargo gives.
    let out = Command::new(bin)
        .args(args)
        .env("NO_COLOR", "1")
        .env("XDG_CONFIG_HOME", config)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

#[test]
fn help_and_version_succeed_on_stdout_and_bad_usage_exits_2_pointing_at_help() {
    let nowhere = Path::new("/nonexistent");
    let (status, help, _) = webcam_tune(&["--help"], nowhere);
    assert_eq!(status, Some(0));
    assert!(help.starts_with("webcam-tune: keep a UVC webcam"), "{help}");
    assert_eq!(
        webcam_tune(&["--version"], nowhere),
        (
            Some(0),
            format!("webcam-tune {}\n", env!("CARGO_PKG_VERSION")),
            String::new()
        )
    );
    let (status, _, stderr) = webcam_tune(&["frobnicate"], nowhere);
    assert_eq!(status, Some(2));
    assert!(stderr.contains("(webcam-tune --help)"), "{stderr}");
}

#[test]
fn every_command_refuses_a_missing_profile_directory_naming_it_and_the_way_to_make_one() {
    let root = Scratch::new("bin-missing");
    let named = root.join("named");
    let by_default = root.join("webcam_tune/profiles");
    let option = ["--profiles-dir", named.to_str().unwrap()];
    // Each command is its own arm in main(); `lock` is run with the default directory.
    for (command, options, dir) in [
        (&["apply"][..], &option[..], &named),
        (&["capture"], &option, &named),
        (&["show"], &option, &named),
        (&["watch"], &option, &named),
        (&["lock", "focus"], &[], &by_default),
    ] {
        let (status, _, stderr) = webcam_tune(&[command, options].concat(), &root);
        assert_eq!(status, Some(1), "{command:?}");
        assert!(
            stderr.contains(&format!("no profiles at {}", dir.display()))
                && stderr.contains("run ./install.sh"),
            "{command:?}: {stderr}"
        );
    }
}

#[test]
fn a_broken_profile_is_refused_naming_the_key_and_an_unknown_name_lists_the_choices() {
    let root = Scratch::new("bin-broken");
    let shipped = include_str!("../profiles/kiyo-pro.toml");
    root.write(
        "webcam_tune/profiles/kiyo-pro.toml",
        &shipped.replace("retry-ms = 250", ""),
    );
    for command in ["show", "watch"] {
        let (status, _, stderr) = webcam_tune(&[command], &root);
        assert_eq!(status, Some(1), "{command}");
        assert!(
            stderr.contains("missing agent.retry-ms"),
            "{command}: {stderr}"
        );
    }
    let (status, _, stderr) = webcam_tune(&["show", "--profile", "brio"], &root);
    assert_eq!(status, Some(1));
    assert!(stderr.contains("no profile \"brio\""), "{stderr}");
}
