//! Running git non-interactively.

use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

/// What a git command printed, and whether it succeeded.
pub struct GitOutput {
    pub ok: bool,
    pub out: String,
    pub err: String,
}

/// Whether the person configured their own SSH command (`GIT_SSH_COMMAND`, `GIT_SSH` or
/// `core.sshCommand`, e.g. for per-client keys). Then git's SSH is left exactly as they set it.
static USER_SSH: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("GIT_SSH_COMMAND").is_some()
        || std::env::var_os("GIT_SSH").is_some()
        || Command::new("git")
            .args(["config", "--get", "core.sshCommand"])
            .output()
            .is_ok_and(|output| output.status.success() && !output.stdout.trim_ascii().is_empty())
});

/// Runs git so it doesn't hang waiting for a person: no credential prompts, and, unless the
/// person configured their own SSH command, SSH in batch mode (no host-key or passphrase prompts).
pub fn git(args: &[&str], cwd: Option<&Path>) -> GitOutput {
    let mut command = Command::new("git");
    command.args(args).env("GIT_TERMINAL_PROMPT", "0");
    if !*USER_SSH {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    match command.output() {
        Ok(output) => GitOutput {
            ok: output.status.success(),
            out: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            err: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        },
        Err(error) => GitOutput { ok: false, out: String::new(), err: error.to_string() },
    }
}

/// Runs git with hooks disabled (`core.hooksPath=/dev/null`), for commands that run outside the
/// sandbox so nothing in a repo's `.git/hooks` can execute.
pub fn git_no_hooks(args: &[&str], cwd: Option<&Path>) -> GitOutput {
    let mut full = Vec::with_capacity(args.len() + 2);
    full.extend_from_slice(&["-c", "core.hooksPath=/dev/null"]);
    full.extend_from_slice(args);
    git(&full, cwd)
}

/// The first line of `text`, for one-line error summaries.
pub fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// The owner and name at the end of a git URL, in any form: SSH, HTTPS, or a proxy's.
pub fn remote_slug(url: &str) -> Option<(&str, &str)> {
    let path = url.trim_end_matches('/').trim_end_matches(".git");
    let (rest, name) = path.rsplit_once('/')?;
    let owner = rest.rsplit(['/', ':']).next()?;
    (!owner.is_empty() && !name.is_empty()).then_some((owner, name))
}
