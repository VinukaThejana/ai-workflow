# aiwf in the cloud: Claude Duet, claude.ai/code and `claude --cloud`

Claude Duet doesn't run aiwf itself: it starts a Claude Code **cloud session**, and aiwf runs in that. The same setup serves sessions you start from claude.ai/code, the Claude app or `claude --cloud`.

A cloud session is a throwaway VM with the attached repos already cloned side by side. aiwf turns that folder into the project's workspace: it syncs the clones, installs the skills, and puts its guard and permission rules in the VM's own `~/.claude/settings.json`. Until that's done, the guard refuses every shell command.

## Set it up (once per project)

1. **Create a cloud environment** at [claude.ai/code](https://claude.ai/code), only for aiwf projects: in a session without a docs repo the guard blocks every command.
   - **Setup script:**

     ```bash
     #!/bin/bash
     set -euo pipefail
     export CLAUDE_CODE_REMOTE=true
     CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --locked --root /usr/local \
       --git https://github.com/VinukaThejana/ai-workflow.git --tag vX.Y.Z aiwf
     aiwf cloud install
     ```

     Replace `vX.Y.Z` with the newest release (0.11.0 or later). Keep `set -e`: a session must not start without the guard.
   - **Network access:** allow the tracker's and docs store's hosts, e.g. your Kan or Jira site.
   - **Environment variables:** the tokens the project needs, e.g. `AIWF_KAN_TOKEN`. Anyone who can use the environment can read them, so keep it personal and the tokens narrow. For Jira or Confluence, also have the setup script write `~/.config/aiwf/config.yaml` with `jira.email`.
2. **Attach the repos** when you start a session: the project's docs repo, plus every code repo the work needs. A repo you leave out is listed as `skipped`. A clone's folder must have the repo's `name` from `aiwf.yaml`.
3. **Docs in a remote store** (`kan`, `jira`…)? No repo holds `aiwf.yaml` then. Have the setup script write it to a folder, e.g. `/opt/aiwf/docs/aiwf.yaml`, and set `AIWF_DOCS=/opt/aiwf/docs`.
4. **Protect the code repos' branches on GitHub** (see below).

Then ask for the work as usual, e.g. "`/ask` how are payouts calculated?".

## What's different from your machine

| | Your machine | Cloud session |
|---|---|---|
| Boundary | Claude Code's OS sandbox | The VM. The sandbox is off, whatever `aiwf.yaml` says |
| Code repos read-only | Enforced by the OS | Edit rules and the guard, which only parses commands. The VM can push to any attached repo, so rely on branch protection |
| GitHub | Your SSH key and `gh` | The session's GitHub proxy, over HTTPS |
| `aiwf docs pr`, `pr-view` | `gh pr` | GitHub's REST API. It can't mark a draft PR ready: do that on GitHub |
| `aiwf repo create` | Works | Doesn't: create the repo yourself and attach it |
| `docs.store: local` | Works | Refused: the files would be deleted with the VM |

Commit or publish before you leave a session: anything that's only in the VM is lost with it.

**Projects** on claude.ai aren't covered. Their threads load fewer settings and skills than a normal cloud session.

## Approvals

Tracker writes, remote publishes and `aiwf repo add` keep their `ask` rules, so each one waits for an answer in the session.

A message that Duet sends into a session isn't the engineer's approval of a document. Approve documents where the project does that: by merging the docs PR, or in the remote store.

## When something's wrong

- **"aiwf couldn't set up this workspace: …"** at the start of a session: fix the reason it gives, then start a new session.
- **The session doesn't start:** the setup script failed; its log says where.
- **`can't reach …`** from `aiwf issue` or `aiwf docs`: the environment's network access doesn't allow that host.
