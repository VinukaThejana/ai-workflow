---
name: workspace-sync
description: Refresh the {{project}} workspace's read-only code repos AND fetch the docs repo's remote branches. Use at the start of every /ask, /prd, /spec, /bug-spec, /tickets or /amend session, and on request.
---

# Sync the {{project}} workspace and docs repo

The code repos in this workspace are read-only clones used only for context. `aiwf docs sync` updates both them (fetching every branch and fast-forwarding each clean clone to its base branch) and the docs repo's remote branches (fast-forwarding local `{{base_branch}}` when safe and reporting the docs repo's branch/dirty/merged state). Other code branches are read as `origin/<branch>` (`{{workspace}}/.aiwf/reference/branches.md`).

## Steps

1. Check when the workspace was last synced: read `syncedAt` and `skipped` in `{{workspace}}/.aiwf/state.json`.
2. {{sync_step}}
3. Report the code repo output in one short table (status and commit), and note the docs repo's current branch / status if anything needs attention (dirty files, already-merged branch, behind `origin/{{base_branch}}`).
4. For every `skipped` code repo, explain the reason in plain words and say what the engineer should do. A skipped clone usually has local changes or sits on the wrong branch, and only a person should decide what happens to those changes. Until then, say which commit you're reading that repo at: what you write about it is only as current as that commit.

If `aiwf` isn't found, ask the engineer to install it (the README's **Manual setup**) and stop.

If sync says a newer aiwf is out, or stops with "this project needs aiwf X or newer", tell the engineer to run `aiwf update` (in their terminal, or `! aiwf update` in Claude Code) and then sync again: the skills they're running come from their installed aiwf.
