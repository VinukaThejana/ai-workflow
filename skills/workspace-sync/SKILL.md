---
name: workspace-sync
description: Refresh the {{project}} workspace's read-only code repos{{#git}} AND fetch the docs repo's remote branches{{/git}}{{#remote}} AND pull the documents from {{docs_store}}{{/remote}}. Use at the start of every /ask, /prd, /spec, /bug-spec, /tickets or /amend session, and on request.
---

{{#git}}
# Sync the {{project}} workspace and docs repo

The code repos in this workspace are read-only clones used only for context. `aiwf docs sync` updates both them (fetching every branch and fast-forwarding each clean clone to its base branch) and the docs repo's remote branches (fast-forwarding local `{{base_branch}}` when safe and reporting the docs repo's branch/dirty/merged state). Other code branches are read as `origin/<branch>` (`{{workspace}}/.aiwf/reference/branches.md`).
{{/git}}
{{#remote}}
# Sync the {{project}} workspace and docs

The code repos in this workspace are read-only clones used only for context. `aiwf docs sync` updates both them (fetching every branch and fast-forwarding each clean clone to its base branch) and the documents in `{{docs}}` (pulling every {{docs_record}} from {{docs_store}} and recording which are approved; local edits are never overwritten). Other code branches are read as `origin/<branch>` (`{{workspace}}/.aiwf/reference/branches.md`).
{{/remote}}
{{#local}}
# Sync the {{project}} workspace

The code repos in this workspace are read-only clones used only for context. `aiwf docs sync` refreshes them (fetching every branch and fast-forwarding each clean clone to its base branch). Documents live locally in `{{docs}}`. Other code branches are read as `origin/<branch>` (`{{workspace}}/.aiwf/reference/branches.md`).
{{/local}}

## Steps

1. Check when the workspace was last synced: read `syncedAt` and `skipped` in `{{workspace}}/.aiwf/state.json`.
2. {{sync_step}}
{{#git}}
3. Report the code repo output in one short table (status and commit), and note the docs repo's current branch / status if anything needs attention (dirty files, already-merged branch, behind `origin/{{base_branch}}`).
{{/git}}
{{#remote}}
3. Report the code repo output in one short table (status and commit), and the docs pull's report if anything needs attention (`conflict`, `kept`, `gone`, `skipped` or `refused` lines; `documents.md` § **{{docs_heading}}** says what each means).
{{/remote}}
{{#local}}
3. Report the code repo output in one short table (status and commit).
{{/local}}
4. For every `skipped` code repo, explain the reason in plain words and say what the engineer should do. A skipped clone usually has local changes or sits on the wrong branch, and only a person should decide what happens to those changes. Until then, say which commit you're reading that repo at: what you write about it is only as current as that commit.

If `aiwf` isn't found, ask the engineer to install it (the README's **Manual setup**) and stop.

If sync says a newer aiwf is out, or stops with "this project needs aiwf X or newer", tell the engineer to run `aiwf update` (in their terminal, or `! aiwf update` in Claude Code) and then sync again: the skills they're running come from their installed aiwf.
