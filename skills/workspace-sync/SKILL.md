---
name: workspace-sync
description: Refresh the {{project}} workspace's read-only repos to their base branches, and fetch every other branch. Use at the start of every /ask, /prd, /spec, /bug-spec or /tickets session, and on request.
---

# Sync the {{project}} workspace

The repos in this workspace are read-only clones used only for context. Only `aiwf sync` updates them: it fetches every branch, fast-forwards each clone to its base branch from `aiwf.yaml`, and never touches a clone that has local changes. Other branches are read as `origin/<branch>` (`{{workspace}}/.aiwf/reference/branches.md`).

## Steps

1. Check when the workspace was last synced: read `syncedAt` and `skipped` in `{{workspace}}/.aiwf/state.json`.
2. {{sync_step}}
3. Report the output in one short table: each repo's status (`cloned`, `updated`, `unchanged` or `skipped`) and its commit.
4. For every `skipped` repo, explain the reason in plain words and say what the engineer should do. A skipped clone usually has local changes or sits on the wrong branch, and only a person should decide what happens to those changes. Until then, say which commit you're reading that repo at: what you write about it is only as current as that commit.

If `aiwf` isn't found, ask the engineer to install it (the README's **Manual setup**) and stop.

If sync says a newer aiwf is out, or stops with "this project needs aiwf X or newer", tell the engineer to run `! aiwf update` and then sync again: the skills they're running come from their installed aiwf.
