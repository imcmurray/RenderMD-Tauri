//! The settings carried by the shared `git_command()` helper. The module is
//! private to the crate, so its source file is compiled into this test binary.

#[path = "../src/git.rs"]
mod git;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

#[test]
fn helper_sets_the_environment() {
    let cmd = git::git_command();
    assert_eq!(cmd.get_program(), "git");
    let envs: BTreeMap<_, _> = cmd.get_envs().collect();
    for (key, value) in [
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ALLOW_PROTOCOL", ""),
    ] {
        assert_eq!(
            envs.get(OsStr::new(key)),
            Some(&Some(OsStr::new(value))),
            "{key}"
        );
    }
    assert_eq!(envs.len(), 4);
}

#[test]
fn helper_passes_only_the_fixed_config_pairs() {
    let cmd = git::git_command();
    let args: Vec<&str> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(args.len(), 12, "{args:?}");
    let mut settings: Vec<&str> = args
        .chunks(2)
        .map(|pair| {
            assert_eq!(pair[0], "-c", "{args:?}");
            pair[1]
        })
        .collect();
    settings.sort_unstable();
    assert_eq!(
        settings,
        [
            "core.fsmonitor=false",
            "core.pager=cat",
            "gpg.program=/dev/null/none",
            "gpg.ssh.program=/dev/null/none",
            "gpg.x509.program=/dev/null/none",
            "log.showSignature=false",
        ]
    );
    assert_eq!(cmd.get_current_dir(), None);
}

#[test]
fn log_and_show_flags() {
    assert_eq!(
        git::LOG_SHOW_FLAGS,
        ["--no-show-signature", "--no-ext-diff", "--no-textconv"]
    );
}

#[test]
fn git_is_launched_from_one_place() {
    fn scan(dir: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path, found);
            } else if path.extension() == Some(OsStr::new("rs")) {
                let text = fs::read_to_string(&path).unwrap();
                for _ in text.matches("Command::new") {
                    found.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
    }
    let mut found = Vec::new();
    scan(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert_eq!(found, ["git.rs"]);
}
