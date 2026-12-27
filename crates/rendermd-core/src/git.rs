//! The one place `git` is launched from, with RenderMD's fixed settings.

use std::process::{Command, Stdio};

/// Flags for `git log` and `git show`, placed directly after the subcommand.
pub(crate) const LOG_SHOW_FLAGS: [&str; 3] =
    ["--no-show-signature", "--no-ext-diff", "--no-textconv"];

// The value for every signature program setting. It contains a slash, so git
// does not search `PATH` for it, and it cannot exist because its parent is not
// a directory.
const NO_PROGRAM: &str = "/dev/null/none";

/// A `git` command with RenderMD's fixed settings. The caller adds the
/// subcommand, its arguments and the directory.
pub(crate) fn git_command() -> Command {
    let mut cmd = Command::new("git");
    // Read only local objects and never prompt. The empty protocol list allows
    // no transport, including on git versions without `GIT_NO_LAZY_FETCH`.
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .stdin(Stdio::null());
    for setting in [
        "log.showSignature=false",
        "core.fsmonitor=false",
        "core.pager=cat",
    ] {
        cmd.args(["-c", setting]);
    }
    // `gpg.program` also covers `gpg.openpgp.program`.
    for key in ["gpg.program", "gpg.ssh.program", "gpg.x509.program"] {
        cmd.arg("-c").arg(format!("{key}={NO_PROGRAM}"));
    }
    // CREATE_NO_WINDOW: keeps a console window from flashing up for each call
    // when the app runs outside a console.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
