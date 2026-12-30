# Changelog

Each release is a `vX.Y.Z` tag. `aiwf update` installs the newest one; then run `aiwf sync` in each docs repo, so its workspace gets the new skills. A **Breaking** entry says exactly what to change in a docs repo; raise its `aiwf:` line in the same PR.

## 0.11.1 (2026-12-30)

aiwf is now open source, under the MIT licence.

Changed:
- **Installing aiwf needs no SSH key or GitHub account.** The install commands, `aiwf update` and the new-release check use HTTPS. A `remoteRewrites` entry for `ssh://git@github.com/` no longer applies to them, so you can remove it.
- **The CI check changed:** it installs aiwf without the `AIWF_DEPLOY_KEY` secret.
- Examples and the config templates use a made-up project throughout.

Compatibility: the old CI check keeps working while its deploy key exists. To move off it, run `aiwf init` in each docs repo and merge the new check, then delete the secret and its deploy key.

## 0.11.0 (2026-12-30)

Added:
- **Cloud sessions:** aiwf runs in Claude Code cloud sessions, including the ones Claude Duet starts. The environment's setup script runs `aiwf cloud install`; each session then builds the workspace around its attached repos, with the guard and permission rules in the VM's own Claude Code settings. The guard refuses every command until that's done. Setup and limits: `docs/cloud.md`.
- `aiwf docs pr` and `pr-view` use GitHub's REST API in a cloud session, whose proxy refuses `gh pr`.

Changed:
- Skills never take a message that another agent wrote or passed on as the engineer's approval.
- Tracker and docs store requests trust the system's certificates instead of a built-in list, so they work behind a proxy that has its own.

Compatibility: existing projects need no change. Run `aiwf sync` after updating.

## 0.10.0 (2026-12-23)

Added:
- **Project access rules** in `aiwf.yaml`: `deny` takes `!` exceptions (`"!**/.env.example"`), `sandbox.allowedDomains` opens more hosts to the shell, and `sandbox.excludedCommands` runs exact commands outside the sandbox, each after a prompt. The last two apply only in Claude Code. See `docs/REFERENCE.md` § Project access rules.
- **Proposed access rules at setup:** `INSTALL.md` §2c has the agent scan the clones by file name, propose rules with a reason for each, and write only the ones the person picks. Existing projects can run it too.

Fixed:
- `aiwf guard` compared only the last part of a `deny` pattern, so `acme-api/secrets/**` blocked every command and `acme-api/keys/*.json` every `.json` file. It now matches the whole path.
- `aiwf repo add` and `aiwf repo create` now run outside the sandbox as documented. Their entries matched only the command with no arguments, so a real call stayed sandboxed, ran without asking and couldn't update `aiwf.yaml`.
- Tracker writes (`aiwf issue comment`, `transition` and `create`) now ask first in every permission mode, as documented. With the sandbox on, Claude Code ran them without a prompt.
- Every command that runs outside the sandbox now asks first in every permission mode, unless the guard approves it. That adds `aiwf repo add`/`create` and `aiwf docs publish`.
- A `deny` pattern without a folder (`*.pem`) now blocks files at any depth in the sandbox and Claude Code's Read tool too, not just in the guard.
- `aiwf guard` resolves a file tool's relative path from the agent's folder, not the hook's.

Changed:
- A `deny` pattern that can't work (an invalid glob, or a path outside the workspace such as `~/x`) is now an error; it used to be ignored. `config/secrets.json` matches only at the workspace root; write `**/config/secrets.json` for every repo.

Compatibility: run `aiwf sync` in each docs repo after updating; the prompt and guard fixes reach a workspace only then. Check `deny` for the two changes above. Raise the project's `aiwf:` line to `"0.10.0"` before using the new fields or `!`, since older builds reject or misread them.

## 0.9.0 (2026-12-19)

Added:
- **Kan Project Documents docs store** (`docs.store: kan-documents`): each document is a native, versioned Kan Project Document on a board, with Kan's revision history, line-by-line diffs and restore. Fields: `board`, `site` (optional when `tracker.kind` is `kan`), optional `allowSelfApproval`. Token: `$AIWF_KAN_TOKEN`. No lists or labels. Projects using it should raise their `aiwf:` line to `"0.9.0"`.
  - **Mapping:** one document per file, found by its hidden `<!-- aiwf:path=… -->` marker (or the public id recorded at the last sync), never by slug. Slugs are derived from the path and always valid for Kan: `architecture`, `architecture-<name>`, `prd-<area>`, `spec-<folder>`, `ticket-<folder>-<file>`. Any other path, or a name the readable form would change, gets 8 hex characters of the path's SHA-256 appended. Titles are as for the other stores (`PRD · Billing`). Bodies go up whole, with no create-limit workaround.
  - **Pull** records each document's public id, Kan `version` and `contentHash` in `.aiwf/kan-documents-docs-state.json`, alongside the approved hash. It never overwrites local edits, and conflicts go to `.aiwf/remote/` as for every remote store.
  - **Publish** validates first, then sends `baseVersion` on every update: the version last pulled, so Kan refuses a save made since and aiwf reports a `conflict`; with `--force`, the version just read. It creates new documents with `POST /projects/{board}/documents`. When the tracker is Kan on the same instance, it links a spec's document to its `key:` card and a ticket's to its `issueKey` card. Linking is idempotent, and a `DRAFT-n` key or a missing card is only a note.
  - **Approval:** a reviewer edits a PRD or spec in Kan and saves it with `status: approved`. The pull walks the document's revisions back to the one that set it. Every revision in that span must be saved by someone other than the token's owner, matched by display name or email, since that's all Kan's revisions say. A deleted or unnamed saver never approves, and a self-saved approval comes down as `status: draft` with a note. `publish` always writes `status: draft`, and `aiwf validate` still rejects a hand-set `status: approved` the last pull didn't record. Architecture documents have no `status:` and need no approval.
  - `aiwf init --docs-store kan-documents` scaffolds the folder. `aiwf doctor` checks the token (`/users/me`), the board, and that the instance serves Project Documents. The sandbox reaches the Kan host, `.aiwf/` stays write-locked, and the guard approves `pull`/`fetch`/`sync` but asks before `publish`. Skills and workspace instructions describe frontmatter approval and Kan revisions, not labels.

Changed:
- The remote docs engine passes a record's revision through: `DocsBackend::create` returns the new record's id and revision, `update` takes the base version, and a store's version conflict (`docs_store::Stale`) is a `conflict` line. A new `DocsBackend::link` hook links published documents to work items. Existing stores ignore all three, and their state files are unchanged.

Compatibility: existing projects need no change. `store: kan` (one card per file, label approval) works exactly as before. Run `aiwf sync` after updating.

## 0.8.0 (2026-12-19)

Added:
- **Five new docs stores** alongside `git` and `kan`: `docs.store` in `aiwf.yaml` now supports `git` (default), `local`, `kan`, `jira`, `confluence`, `linear` and `github`. Any docs store pairs freely with any issue tracker (`jira`, `kan`, `linear`, `github`, `none`), e.g. Kan docs + Jira tickets, both on Jira, Confluence docs + Jira tickets, both on Linear, all GitHub, or all local. Projects using a new store should raise their `aiwf:` line to `"0.8.0"`.
  - **`local`**: plain local folder with no git repo, CI, CODEOWNERS or remote sync; approval is in-tree (`status: approved`).
  - **`jira`**: documents as Jira Cloud issues (`scopeLabel`, default `aiwf-doc`, keeps docs separate from sprint tickets; `site` and `project` inherit from the Jira tracker when set). Raw markdown is wrapped losslessly in an ADF `codeBlock`; self-approval is blocked via the issue changelog unless `allowSelfApproval: true`.
  - **`confluence`**: documents as Confluence Cloud pages in `space` (optional `parentPageId`; `site`, email and token inherit from Jira when set). Uses `confluence.email` / `jira.email` and `$AIWF_CONFLUENCE_TOKEN` / `$AIWF_JIRA_TOKEN`.
  - **`linear`**: documents as Linear issues (`scopeLabel`, default `aiwf-doc`; `team` inherits from the Linear tracker; tickets become sub-issues of their spec; self-approval checked via issue history).
  - **`github`**: documents as GitHub Issues (`scopeLabel`, default `aiwf-doc`; `repo` inherits from the GitHub tracker; self-approval checked via issue events).
- `aiwf init --docs-store <git|local|kan|jira|confluence|linear|github>` scaffolds `aiwf.yaml` and folders for any store.
- Skills, workspace instructions (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`), `aiwf doctor`, `aiwf sync`, `aiwf docs`, the workspace sandbox (`allowedDomains` includes both active tracker and active docs store hosts) and `aiwf guard` all generalize across every store.
- **Agent-driven mix-and-match setup docs:** updated `INSTALL.md`, `README.md`, `docs/REFERENCE.md` and `docs/DESIGN.md` with a full docs-store × issue-tracker combination matrix, per-platform credential table, and natural-language setup instructions so an agent can configure any combination on request.

Compatibility: existing `git` and `kan` docs projects need no change, and their skills render identically. Run `aiwf sync` after updating.

## 0.7.0 (2026-12-19)

Added:
- **Pluggable docs store.** `docs.store: git | kan` in `aiwf.yaml`. `git` is the default and every existing `docs: { baseBranch: … }` block keeps working unchanged. `kan` keeps the documents as cards on a Kan board, with no docs git repo, CI or CODEOWNERS. Using `store: kan` needs this aiwf, so raise the project's `aiwf:` line to `"0.7.0"`.
  - Fields: `site` (optional when `tracker.kind` is `kan`), `board`, `lists { architecture, prds, specs, tickets? }`, `approvedLabel`, optional `draftLabel` and `allowSelfApproval`. Token: `$AIWF_KAN_TOKEN`.
  - `aiwf docs pull <policy>` (also run by `aiwf sync`) writes every card into the docs folder, found by a hidden `<!-- aiwf:path=… -->` marker. It never overwrites local edits: a two-sided change is a conflict, with Kan's text in `.aiwf/remote/`. Cards with `approvedLabel` are recorded as approved in `.aiwf/kan-docs-state.json` and `.aiwf/approved/`.
  - `aiwf docs publish <policy> [--force]` (`push` is the same) validates, refuses cards edited in Kan since the last pull unless `--force`, creates or updates cards as drafts (`draftLabel`), and comments what changed. It never applies `approvedLabel`, and removes it when approved text changes. Descriptions over Kan's 10 000-character create limit are created short, then patched in full.
  - Approval without git: `aiwf validate` fails a PRD or spec marked approved whose text isn't what Kan approved, so editing `status:` approves nothing. An approval applied with aiwf's own Kan account doesn't count unless `allowSelfApproval: true`.
  - `aiwf init --docs-store kan` sets up such a folder. `aiwf doctor` checks the token, the board, every configured list and label, and names any that are missing. The sandbox reaches the Kan docs host, `<docs>/.aiwf/` is write-locked for the agent, and the guard approves `pull`/`fetch`/`sync` but asks before `publish`. The skills and the workspace `AGENTS.md`/`CLAUDE.md` describe pull, publish and approval in Kan instead of branches and PRs.
- **Kan card keys like `BET-12`.** Kan keys may be `<cardPrefix>-<cardNumber>` (any case) as well as the card's public id. `aiwf issue` resolves them through the board, and `list`, `show` and `create` print them when Kan sends the workspace prefix and card number. `aiwf validate` accepts both shapes in `sources:`, `key:` and `issueKey`.

Compatibility: git docs repos need no change, and their skills render exactly as in 0.6.0. Kan-tracker projects may keep their public-id keys. Run `aiwf sync` after updating.

## 0.6.0 (2026-12-18)

Added:
- **Pluggable issue trackers.** `aiwf.yaml` takes a `tracker:` block tagged by `kind`: `jira`, `kan` (Kan boards, REST API v1), `linear` (GraphQL API), `github` (GitHub Issues) or `none`. Every backend takes `enabled`. Tokens come from the environment: `$AIWF_JIRA_TOKEN` (plus `jira.email` in the personal config), `$AIWF_KAN_TOKEN`, `$AIWF_LINEAR_TOKEN`, or `$AIWF_GITHUB_TOKEN` (falling back to `gh auth token`). Fields per backend are in `templates/aiwf.yaml` and `docs/REFERENCE.md` § Issue trackers. Using `tracker:` needs this aiwf, so raise the project's `aiwf:` line to `"0.6.0"` in the same PR.
  - Kan: `site`, `board` (the board's public id), `defaultList`, `clarificationList`. Keys are card public ids like `u53izm228xhr`, and a card's list is its status.
  - Linear: `team`, optional `defaultState`, `clarificationState`. Keys like `ENG-123`.
  - GitHub Issues: `repo` (`owner/name`), `clarificationLabel`. Keys like `GH-123`; `open`/`closed` set the state, and any other status name is a label.
- `aiwf issue show|list|comment|transition|create` works against whichever tracker is configured. `list [--status <name>]` is new, and finds an issue's key. `create` takes `--status` (alias `--list`) to choose where the issue starts. Status, list, state and label names match ignoring case, and an unknown name fails with the names that exist.
- `aiwf validate` holds each project to its tracker's key shape: PRD `sources:`, spec `key:` (and so the `specs/<KEY>-<slug>/` folder) and ticket `issueKey`. `DRAFT-n` stays valid for documents until the issue exists.
- `aiwf doctor` runs the active tracker's own check: the token, plus the Jira project, the Kan board and both configured lists, the Linear team and its states, or the GitHub repo with issues on.
- The workspace sandbox lets the shell reach only the active tracker's API host. The guard auto-approves `aiwf issue show` and `list`, and always asks before `comment`, `transition` and `create`, whatever the backend. `aiwf repo add`/`create` refuse any edit that changes `tracker:` (or the legacy `jira:`).
- The docs repo's git and PR lifecycle is the agent's job: `aiwf docs sync|fetch|pull|push|pr|pr-view <policy>` sync the workspace and fetch the docs repo, fast-forward branches, push, create or update the docs PR with `gh` (from `<workspace>/.aiwf/pr.md`), and read its status, CI checks and review comments. Each is an exact sandbox exception; pushes refuse the base branch and never force.
- `aiwf repo add <remote>` and `aiwf repo create <owner/repo>` (private by default, through `gh`) add a repo to `aiwf.yaml` and, optionally, to existing layers. They then validate the config and sync the workspace. They change only `repos:` and the named `layers[].repos`, and the guard never auto-approves them, so the engineer confirms the exact repo.
- aiwf works with other coding agents. Sync writes the same instructions to `AGENTS.md`, `CLAUDE.md` and `GEMINI.md`, installs skills into `.agents/skills/` as well as `.claude/skills/`, and hooks `aiwf guard` into Gemini CLI (`.gemini/settings.json`) and Antigravity (`.agents/hooks.json`). `aiwf doctor` reports which agent CLIs and whether `gh` is installed and signed in.

Changed:
- `aiwf jira …` is now another name for `aiwf issue …`, so existing commands and skills keep working.
- The skills say "tracker" instead of Jira. The shared reference is `tracker.md` (offline variant: `tracker-off.md`), rendered with the configured tracker's name, keys, credentials and clarification status, list, state or label. The offline hand-off is now the **tracker to-do**.
- A layer's `jiraLabels` is now `labels`, and a ticket's `jiraKey` is now `issueKey`. The old names are still read; writing both is an error.
- The onboarding docs (README, INSTALL) cover `gh`, docs PRs, merge conflicts, `aiwf repo add/create` and the tracker tokens.

Compatibility: existing `aiwf.yaml` files need no change. A top-level `jira:` block is read as before and is still on unless it says `enabled: false`. It may stay beside `tracker:` only while switched off; two enabled trackers fail to load. Run `aiwf sync` after updating, so the workspace gets the new skills, settings and `tracker.md`.

## 0.5.0 (2026-12-08)

Changed:
- The agent's routine commands no longer ask for approval: `aiwf guard` approves the `aiwf` and CodeGraph reads, read-only git, the docs repo's branch, stage and commit, and `aiwf docs push`, with the sandbox on or off. A command is approved only when every part is one of these, with nothing piped, redirected or substituted; anything else, and every Jira write, still asks. With the sandbox on, sandboxed commands also run without a prompt (`autoAllowBashIfSandboxed`). The skills now branch, commit and push the docs repo without asking first. Run `aiwf sync` after updating.

## 0.4.0 (2026-12-08)

Added:
- The agent can branch, stage, commit and push in the docs repo, each when the engineer agrees. It pushes with `aiwf docs push <workspace>/.aiwf/guard.json`, the one call the workspace sandbox lets reach GitHub; it pushes the current branch, refuses the base branch and never forces. Code repos stay read-only. Run `aiwf sync` after updating: it writes the new sandbox exception and write-locks the docs repo's `.git/config` and `.git/hooks`.

## 0.3.0 (2026-12-02)

Added:
- `/amend` changes an approved spec when building it shows a contract must differ: it records an `Amendment:` Decision, edits only what changes, copies the change into every affected ticket (flagging built ones for reopening), and re-pins `specHash`. The code PR links the amendment PR. Run `aiwf sync` after updating to get it.

## 0.2.0 (2026-11-14)

**Breaking:** the docs repo layout was renamed. In each docs repo:
- rename `workflow.yaml` to `aiwf.yaml`, and its `specs:` key to `docs:`;
- rename `PLATFORM.md` to `ARCHITECTURE.md`, and `platform/` to `architecture/`, and update links to them;
- add `aiwf: "0.2.0"` at the top of `aiwf.yaml`;
- run `aiwf init` to add the CI check (`.github/workflows/docs-check.yml`) and anything else missing. If you copied the old `ci/docs-check.yml` there, delete it first: `aiwf init` never replaces a file without its `# Managed by aiwf.` line. The check now runs on pull requests and needs the `AIWF_DEPLOY_KEY` secret, and branch protection must require the check named `validate`, not `docs-check` (docs/docs-repo-setup.md);
- rename the local folder (`…/<project>/specs` → `…/<project>/docs`), then run `aiwf sync`.

Added:
- `aiwf update` installs the newest release; `aiwf doctor` and `aiwf sync` say when one is out.
- `aiwf.yaml` names the oldest aiwf the project works with (`aiwf:`). Older builds stop with "run `aiwf update`", and the CI check installs exactly that version.
- `aiwf init` sets up a whole docs repo: `aiwf.yaml`, an `ARCHITECTURE.md` skeleton, the `prds/`, `specs/` and `architecture/` folders, `CODEOWNERS` and the CI check. Re-running it adds what's missing and refreshes the CI check, and never touches the project's own files. `aiwf init --user` writes the personal config template.
- `/ask` answers questions about the platform on any branch, with citations, and hands over to `/prd` or `/bug-spec`.
- `aiwf sync` fetches every branch, so skills read `origin/<branch>` without checking it out; citations can name a branch.
- `aiwf validate` warns when `ARCHITECTURE.md` lacks a section the skills look up.
- `aiwf doctor` run inside a docs repo checks that project too, and warns about a missing `aiwf:` line, `ARCHITECTURE.md`, or a missing, stale or hand-made CI check.
- `aiwf sync` ends with the next step: `cd <workspace> && claude`.

Changed:
- `--specs` is now `--docs` (`DOCS_REPO` in help).
- New projects start with Jira off.
- aiwf needs Rust 1.88 or newer to build.

## 0.1.0

The first version: `validate`, `sync`, `doctor`, `citations`, `hash`, `drift`, `jira`, `guard`, and the `/prd`, `/spec`, `/bug-spec` and `/tickets` skills.
