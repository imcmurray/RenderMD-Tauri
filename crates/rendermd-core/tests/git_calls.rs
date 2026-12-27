//! The crate's git calls against real temporary repositories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use rendermd_core::fsroot::allowed_root;
use rendermd_core::history::{
    fetch_git_history, fetch_parent_sha, fetch_revision_text, is_commit_sha, remote_web_url,
    repo_relative, Commit,
};

static LOCK: Mutex<()> = Mutex::new(());
static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// An isolated git environment in its own temporary directory. Holding it
/// keeps the other tests in this binary waiting.
struct Sandbox {
    root: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn sandbox() -> Sandbox {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!(
        "rendermd-git-calls-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("home")).unwrap();
    #[cfg(unix)]
    let root = root.canonicalize().unwrap();
    fs::write(root.join("gitconfig"), "").unwrap();

    let inherited: Vec<_> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.to_string_lossy().starts_with("GIT_"))
        .collect();
    for key in inherited {
        std::env::remove_var(key);
    }
    std::env::set_var("HOME", root.join("home"));
    std::env::set_var("XDG_CONFIG_HOME", root.join("home"));
    std::env::set_var("GIT_CONFIG_GLOBAL", root.join("gitconfig"));
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::set_var("GIT_CEILING_DIRECTORIES", root.parent().unwrap());
    for who in ["AUTHOR", "COMMITTER"] {
        std::env::set_var(format!("GIT_{who}_NAME"), "Test Person");
        std::env::set_var(format!("GIT_{who}_EMAIL"), "test@example.invalid");
    }

    Sandbox {
        root,
        _guard: guard,
    }
}

fn git_output(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_output(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn init_repo(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.root.join("repo");
    fs::create_dir_all(repo.join("sub")).unwrap();
    git(&repo, &["init", "-q"]);
    repo
}

/// Writes `text` to `rel`, commits it and returns the full commit id.
fn commit(repo: &Path, rel: &str, text: &str, subject: &str) -> String {
    fs::write(repo.join(rel), text).unwrap();
    git(repo, &["add", "--", rel]);
    git(repo, &["commit", "-q", "-m", subject]);
    git(repo, &["rev-parse", "HEAD"])
}

fn counts(c: &Commit) -> (&str, u32, u32) {
    (c.subject.as_str(), c.additions, c.deletions)
}

const V1: &str = "# Title\n\none\n";
const V2: &str = "# Title\n\ntwo\nthree\n";

/// Two commits to `rel`, checked through history, revision text and parent.
fn check_two_commits(rel: &str) {
    let sb = sandbox();
    let repo = init_repo(&sb);
    let first = commit(&repo, rel, V1, "add document");
    let second = commit(&repo, rel, V2, "edit document");
    let doc = repo.join(rel);

    let history = fetch_git_history(&doc).expect("history");
    assert_eq!(history.len(), 2, "{rel}");
    assert_eq!(history[0].sha, second);
    assert_eq!(history[1].sha, first);
    assert_eq!(counts(&history[0]), ("edit document", 2, 1));
    assert_eq!(counts(&history[1]), ("add document", 3, 0));
    for c in &history {
        assert!(is_commit_sha(&c.sha));
        assert!(is_commit_sha(&c.short_sha));
        assert!(c.sha.starts_with(&c.short_sha));
    }

    assert_eq!(fetch_revision_text(&doc, &first).as_deref(), Some(V1));
    assert_eq!(fetch_revision_text(&doc, &second).as_deref(), Some(V2));
    assert_eq!(
        fetch_revision_text(&doc, &history[1].short_sha).as_deref(),
        Some(V1)
    );
    assert_eq!(fetch_parent_sha(&doc, &second), Some(first.clone()));
    assert_eq!(
        fetch_parent_sha(&doc, &history[0].short_sha),
        Some(first.clone())
    );
    assert_eq!(fetch_parent_sha(&doc, &first), None);

    let (top, found) = repo_relative(&doc).expect("repo_relative");
    assert_eq!(top.canonicalize().unwrap(), repo.canonicalize().unwrap());
    assert_eq!(found, rel);
    assert_eq!(
        allowed_root(&doc).unwrap().canonicalize().unwrap(),
        repo.canonicalize().unwrap()
    );
}

#[test]
fn history_and_revisions_in_a_normal_repository() {
    check_two_commits("sub/doc.md");
}

#[test]
fn file_names_with_spaces_and_leading_dash() {
    check_two_commits("my notes file.md");
    check_two_commits("-notes.md");
    check_two_commits("sub/-my notes.md");
}

#[test]
fn only_hex_object_ids_select_a_revision() {
    let sb = sandbox();
    let repo = init_repo(&sb);
    let first = commit(&repo, "doc.md", V1, "add document");
    let second = commit(&repo, "doc.md", V2, "edit document");
    git(&repo, &["branch", "topic"]);
    git(&repo, &["tag", "v1"]);
    let doc = repo.join("doc.md");

    let caret = format!("{second}^");
    let spaced = format!(" {second}");
    let trailing = format!("{second}\n");
    for name in [
        "HEAD", "HEAD~1", "topic", "v1", "@", "", &caret, &spaced, &trailing,
    ] {
        assert_eq!(fetch_revision_text(&doc, name), None, "text for {name:?}");
        assert_eq!(fetch_parent_sha(&doc, name), None, "parent of {name:?}");
    }

    let upper = second.to_ascii_uppercase();
    assert_eq!(fetch_revision_text(&doc, &upper).as_deref(), Some(V2));
    assert_eq!(fetch_revision_text(&doc, &second[..7]).as_deref(), Some(V2));
    assert_eq!(fetch_parent_sha(&doc, &second[..7]), Some(first));

    let absent = "0".repeat(40);
    assert_eq!(fetch_revision_text(&doc, &absent), None);
    assert_eq!(fetch_parent_sha(&doc, &absent), None);
}

#[test]
fn commit_sha_shape() {
    for n in [4, 7, 40, 64] {
        assert!(is_commit_sha(&"a".repeat(n)), "{n} digits");
        assert!(is_commit_sha(&"F".repeat(n)), "{n} digits, upper case");
    }
    assert!(is_commit_sha("09aFbC"));
    for n in [1, 3, 65, 128] {
        assert!(!is_commit_sha(&"a".repeat(n)), "{n} digits");
    }
    for text in [
        "",
        "-abc1",
        "HEAD",
        "abcd:x",
        "abcd^",
        "ab..cd",
        " abcd",
        "abcd ",
        "abcd\n",
        "ab cd",
        "abcd~1",
        "ghij",
        "abcé",
        "ａｂｃｄ",
        "١٢٣٤",
    ] {
        assert!(!is_commit_sha(text), "{text:?}");
    }
}

#[test]
fn history_follows_renames() {
    let sb = sandbox();
    let repo = init_repo(&sb);
    let added = commit(&repo, "old.md", V1, "add document");
    let edited = commit(&repo, "old.md", V2, "edit document");
    git(&repo, &["mv", "old.md", "new.md"]);
    git(&repo, &["commit", "-q", "-m", "rename document"]);
    let renamed = git(&repo, &["rev-parse", "HEAD"]);
    let doc = repo.join("new.md");

    let history = fetch_git_history(&doc).expect("history");
    let shas: Vec<&str> = history.iter().map(|c| c.sha.as_str()).collect();
    assert_eq!(shas, [renamed.as_str(), edited.as_str(), added.as_str()]);

    assert_eq!(fetch_revision_text(&doc, &renamed).as_deref(), Some(V2));
    assert_eq!(fetch_revision_text(&doc, &edited), None);
    assert_eq!(fetch_revision_text(&doc, &added), None);
}

#[test]
fn remote_link_forms() {
    let sb = sandbox();
    let repo = init_repo(&sb);
    commit(&repo, "doc.md", V1, "add document");
    let doc = repo.join("doc.md");
    assert_eq!(remote_web_url(&doc), None);

    git(&repo, &["remote", "add", "origin", "https://host/x/y.git"]);
    for url in [
        "https://host/owner/repo.git",
        "git@host:owner/repo.git",
        "ssh://git@host/owner/repo.git",
    ] {
        git(&repo, &["remote", "set-url", "origin", url]);
        assert_eq!(
            remote_web_url(&doc).as_deref(),
            Some("https://host/owner/repo"),
            "{url}"
        );
    }
}

#[test]
fn untracked_file_in_a_repository() {
    let sb = sandbox();
    let repo = init_repo(&sb);
    let head = commit(&repo, "doc.md", V1, "add document");
    let other = repo.join("untracked.md");
    fs::write(&other, V1).unwrap();

    assert!(fetch_git_history(&other).is_none());
    assert_eq!(fetch_revision_text(&other, &head), None);
}

#[test]
fn outside_a_repository() {
    let sb = sandbox();
    let dir = sb.root.join("plain");
    fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("doc.md");
    fs::write(&doc, V1).unwrap();

    assert!(fetch_git_history(&doc).is_none());
    assert!(repo_relative(&doc).is_none());
    assert_eq!(fetch_revision_text(&doc, "abcd1234"), None);
    assert_eq!(fetch_parent_sha(&doc, "abcd1234"), None);
    assert_eq!(remote_web_url(&doc), None);
    assert_eq!(allowed_root(&doc), Some(dir.canonicalize().unwrap()));
}

/// Writes an executable script that creates `marker` and exits 1.
#[cfg(unix)]
fn marker_script(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let script = sandbox.root.join("script.sh");
    let marker = sandbox.root.join("marker");
    for path in [&script, &marker] {
        let text = path.to_str().expect("UTF-8 fixture path");
        assert!(
            !text.contains([' ', '%', '\'']),
            "fixture path must be plain: {text}"
        );
    }
    fs::write(
        &script,
        format!("#!/bin/sh\necho ran > '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script, marker)
}

#[cfg(unix)]
#[test]
fn signature_settings_do_not_affect_history() {
    use std::io::Write;
    use std::process::Stdio;

    let sb = sandbox();
    let repo = init_repo(&sb);
    let (script, marker) = marker_script(&sb);
    let first = commit(&repo, "doc.md", V1, "add document");
    commit(&repo, "doc.md", V2, "edit document");

    let raw = git_output(&repo, &["cat-file", "commit", "HEAD"]);
    assert!(raw.status.success());
    let raw = String::from_utf8(raw.stdout).unwrap();
    let (headers, message) = raw.split_once("\n\n").unwrap();
    assert!(headers.lines().last().unwrap().starts_with("committer "));
    let signed = format!(
        "{headers}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n c2lnbmF0dXJl\n -----END PGP SIGNATURE-----\n\n{message}"
    );
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["hash-object", "-t", "commit", "-w", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(signed.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let head = String::from_utf8(out.stdout).unwrap().trim().to_string();
    git(&repo, &["update-ref", "HEAD", &head]);

    git(&repo, &["config", "log.showSignature", "true"]);
    git(&repo, &["config", "gpg.program", script.to_str().unwrap()]);

    git_output(&repo, &["log", "-1"]);
    assert!(marker.exists(), "control: plain git runs the script");
    fs::remove_file(&marker).unwrap();

    let doc = repo.join("doc.md");
    let history = fetch_git_history(&doc);
    let found = repo_relative(&doc);
    let text = fetch_revision_text(&doc, &head);
    let parent = fetch_parent_sha(&doc, &head);
    let url = remote_web_url(&doc);
    let root = allowed_root(&doc);
    assert!(!marker.exists(), "the script stays unused");

    let history = history.expect("history");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].sha, head);
    assert_eq!(history[1].sha, first);
    assert_eq!(counts(&history[0]), ("edit document", 2, 1));
    assert_eq!(counts(&history[1]), ("add document", 3, 0));
    assert_eq!(found.expect("repo_relative").1, "doc.md");
    assert_eq!(text.as_deref(), Some(V2));
    assert_eq!(parent, Some(first));
    assert_eq!(url, None);
    assert_eq!(root, Some(repo.clone()));
}

#[cfg(unix)]
#[test]
fn history_uses_local_objects_only() {
    let sb = sandbox();
    let repo = init_repo(&sb);
    let (script, marker) = marker_script(&sb);
    let first = commit(&repo, "doc.md", V1, "add document");
    let second = commit(&repo, "doc.md", V2, "edit document");

    let blob = git(&repo, &["rev-parse", "HEAD:doc.md"]);
    fs::remove_file(repo.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();

    let url = format!("ext::sh {}", script.display());
    for (key, value) in [
        ("core.repositoryFormatVersion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("protocol.ext.allow", "always"),
        ("remote.origin.url", url.as_str()),
    ] {
        git(&repo, &["config", key, value]);
    }

    let control = git_output(&repo, &["show", "HEAD:doc.md"]);
    assert!(!control.status.success());
    assert!(marker.exists(), "control: plain git runs the script");
    fs::remove_file(&marker).unwrap();

    let doc = repo.join("doc.md");
    let _history = fetch_git_history(&doc);
    let found = repo_relative(&doc);
    let missing = fetch_revision_text(&doc, &second);
    let present = fetch_revision_text(&doc, &first);
    let parent = fetch_parent_sha(&doc, &second);
    let _url = remote_web_url(&doc);
    let root = allowed_root(&doc);
    assert!(!marker.exists(), "the script stays unused");

    assert_eq!(missing, None);
    assert_eq!(present.as_deref(), Some(V1));
    assert_eq!(found.expect("repo_relative").1, "doc.md");
    assert_eq!(parent, Some(first));
    assert_eq!(root, Some(repo.clone()));
}
