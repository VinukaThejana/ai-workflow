//! `aiwf docs push`: pushes the docs repo's current branch to `origin` for the agent.
//!
//! The agent's sandbox has no network and can't read `~/.ssh`, so a plain `git push` can't work
//! there. `aiwf sync` lists this command's exact text in `sandbox.excludedCommands`, which runs
//! that one call outside the sandbox. It trusts only inputs the agent can't write: the guard
//! policy, and the docs repo's `.git/config` (the `origin` URL), both write-locked by the sandbox.
//! Hooks are off, so nothing the agent wrote runs unsandboxed.

use crate::git::git;
use crate::guard::GuardPolicy;
use anyhow::{Result, bail};

/// Pushes the docs repo's current branch to the same name on `origin` and sets it as the
/// upstream. Refuses a detached HEAD and the base branch, and never forces. Returns git's
/// report, which holds GitHub's "create a pull request" link.
pub fn push_docs(policy: &GuardPolicy) -> Result<String> {
    let docs = policy.docs.as_path();
    let head = git(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(docs));
    if !head.ok {
        bail!("the docs repo isn't on a branch: switch to one (`git switch -c <name>`) and commit there");
    }
    let branch = head.out;
    if branch == policy.docs_base_branch {
        bail!(
            "{branch} is the docs repo's base branch, which changes only through a reviewed PR: \
             move the work to a new branch (`git switch -c <name>`) and push that"
        );
    }

    let refspec = format!("HEAD:refs/heads/{branch}");
    let args = ["-c", "core.hooksPath=/dev/null", "push", "--recurse-submodules=no", "--set-upstream", "origin", &refspec];
    let pushed = git(&args, Some(docs));
    if !pushed.ok {
        bail!("git push failed: {}", pushed.err);
    }
    Ok([pushed.out, pushed.err].join("\n").trim().to_owned())
}
