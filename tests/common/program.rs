//! Programs a test starts, by absolute path, and the git repositories it builds.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `path` (looked up on PATH when it is a bare name) with nothing on stdin, and without the git
/// environment a hook exports: the push gate runs these tests from one, and it would point every
/// git below at the real repository.
pub fn program(path: &str) -> Command {
    let found = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(path))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from(path));
    // spawn-ok(SP1): `found` is absolute; this is the one start the script tests share.
    let mut command = Command::new(found);
    command
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null());
    command
}

/// Only the repository's own git configuration: no user's hooks, signing or identity, and no
/// sample hooks copied into each new repository.
pub fn own_git_config(command: &mut Command) -> &mut Command {
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TEMPLATE_DIR", "")
}

/// `git` in `dir`, with `input` on its stdin: its trimmed stdout, or a panic saying what it said.
pub fn git(dir: &Path, args: &[&str], input: &str) -> String {
    let mut child = own_git_config(&mut program("git"))
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let fed = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success() && fed.is_ok(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// One `git fast-import` commit holding `files`, on the ref `on`, with no parent.
pub fn commit(on: &str, files: &[(&str, &str)]) -> String {
    let file = |(path, text): &(&str, &str)| {
        format!("M 100644 inline {path}\ndata {}\n{text}\n", text.len())
    };
    let files: Vec<_> = files.iter().map(file).collect();
    format!(
        "commit {on}\ncommitter t <t@t> 0 +0000\ndata 4\ninit\n{}",
        files.concat()
    )
}
