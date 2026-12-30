# aiwf reference

How aiwf works inside: every command, what `aiwf validate` enforces, how sync and the workspace sandbox behave, and how the skills are installed. To set aiwf up or use it day to day, start with the [README](../README.md).

## Commands

`DOCS_REPO` is the project's **docs repo**: the folder with `aiwf.yaml`, `ARCHITECTURE.md`, `prds/` and `specs/` (e.g. `~/projects/workflow/acme/docs`). Every command defaults it to the current folder, so from inside the docs repo you can leave it out; `aiwf doctor` checks the project only when run inside a docs repo or given one. `aiwf <command> --help` shows examples for each.

```sh
aiwf init [DOCS_REPO]                    # set up a git docs repo; run again to add what's missing and refresh the CI check
aiwf init --docs-store <STORE> [DOCS_REPO]  # set up a non-git docs store: local, kan, kan-documents, jira, confluence, linear or github
aiwf init --user                         # write the personal config template (~/.config/aiwf/config.yaml)
aiwf doctor [DOCS_REPO]                  # this machine's setup; inside or given a docs repo, also its repo access and workspace
aiwf update                              # install the newest release, then run `aiwf sync`
aiwf validate [DOCS_REPO]                # aiwf.yaml, every header and every gate; exit 1 on any error
aiwf sync [DOCS_REPO]                    # clone/fetch/fast-forward the workspace, index it, write its sandbox, skills and CLAUDE.md
aiwf hash prd <area> [BR-n…]              # requirement hashes, as the `brs:` map a spec header pins
aiwf hash spec <SPEC>                     # a spec's body hash, for its tickets' `specHash`
aiwf citations [files…]                   # every cited `repo/path[:line]` exists in the clones; warns when a mapped file changed
aiwf drift <SPEC>                         # how far the repos a spec pins have moved; which cited files changed
aiwf guard <policy>                       # Pre-tool hook for Claude Code, Gemini CLI and Antigravity, written into the workspace by sync
aiwf docs <subcommand> <policy>           # git: sync/fetch/pull/push/pr/pr-view; remote stores: sync/fetch/pull/publish; local: sync
aiwf cloud <install|start|guard>          # only in a Claude Code cloud session: its setup script and hooks run these (docs/cloud.md)
aiwf repo add [--docs DOCS_REPO] <remote> # safely add a repo to aiwf.yaml (and layers), validate, and sync
aiwf repo create [--docs DOCS_REPO] <owner/repo> # create a new GitHub repo (private by default) via gh, add to aiwf.yaml, and sync
aiwf issue show|list|comment|transition|create …  # issue tracker reads and writes for the skills (`aiwf jira` is the old name)
```

You run `doctor`, `sync`, `update`, `init` and sometimes `validate`. The skills run `hash`, `citations`, `drift`, `issue` and `docs` (`push`/`pr`, or `pull`/`publish` with a remote docs store), and Claude Code runs `guard`.

`hash`, `citations`, `drift` and `issue` take the docs repo as `--docs <DOCS_REPO>` instead. `<SPEC>` is one spec inside it: its key (`AC-12`) or its folder name under `specs/` (`AC-12-evening-boost`).

```sh
aiwf doctor                                          # this machine, and the project if you're in its docs repo
aiwf doctor ~/projects/workflow/acme/docs     # also the acme project: repo access, issue tracker, workspace
cd ~/projects/workflow/acme/docs
aiwf sync && aiwf validate                           # acme's workspace, then acme's documents
aiwf drift AC-12                                     # one spec, from inside the docs repo
aiwf drift --docs ~/projects/workflow/acme/docs AC-12   # the same, from anywhere
```

## How a change flows

The engineer picks the **size** first (the workspace CLAUDE.md asks "Which path?"):

| Tier | When (all must hold) | Artefacts |
|---|---|---|
| 0 | One repo, no contract change (API shape, schema, events, money computation, access rules), about a day or less | none; a normal code PR |
| Lite | At most two repos and two tickets, no new table, no change to how money is computed | PRD amendment + spec with `size: lite` + tickets; QA ticket optional |
| Full | Anything else | PRD amendment + spec + one ticket per repo and layer + one QA ticket |

When unsure, choose full. The rules live in `skills/_reference/documents.md`.

With a remote docs store (`kan`, `kan-documents`, `jira`, `confluence`, `linear` or `github`; see **Docs stores** below) there's no PR: every document is a remote card, issue or page, published as a draft, and a reviewer approves the PRD and the spec by applying `approvedLabel` before `/tickets` runs. With `docs.store: local`, documents stay in the local folder and are approved directly in-tree.

**One PR per change** in the docs repo: the PRD amendment, the spec and its tickets go in together and move from `draft` to `approved` in that PR. When the client or PM must sign off the business rules first, the PRD amendment gets its own PR first. Approval is a reviewed merge, which branch protection enforces (see `docs/docs-repo-setup.md`).

## What `aiwf validate` checks

**Headers and structure**
- `aiwf.yaml` matches its schema; layers reference declared repos; ids are unique; `qa` is reserved. Branch names and remote URLs can't start with `-`.
- PRD, spec and ticket headers match their schemas (`cli/src/schema.rs`). Unknown fields are errors, so typos are caught.
- A PRD's `area` matches its folder; a spec's folder starts with its key; every ticket belongs to a spec, has a valid filename, targets a repo its layer allows and the spec pins. `blockedBy` points at real sibling tickets.

### Gates

Approval is **in-tree**: a document is approved when its header says `status: approved` on the base branch, and branch protection makes that a reviewed change. No git history is read, so squash merges are fine. Specs pin what they were written from by **content hash**: 12 hex characters of SHA-256 over the text, ignoring trailing spaces and surrounding blank lines (`aiwf hash`).

| Gate | If broken |
|---|---|
| Requirement and scenario ids are unique | error |
| An open question is `- **Q-n** (owner: …[, blocks: BR-n…]): …`, or the list is `- None` | error |
| An approved PRD keeps only **scoped** open questions (`blocks:` names the BRs they hold up) | error |
| An approved spec has no open questions | error |
| A spec cites a PRD (`prd: { area, brs }`) or gives `prdOverride: <reason>` | error if neither; warning showing the reason for an override |
| An approved spec's PRD is approved too | error |
| Every BR the spec pins exists in the PRD, and isn't blocked by an open question | error |
| A pinned BR's text changed since the spec pinned it | warning: check the spec, re-pin |
| Every in-scope BR is covered by a scenario | error, or a warning showing the reason when it's in `deferredBrs` |
| Every scenario cites BRs, only BRs in scope | error |
| Tickets exist only for an approved spec | error |
| Full spec: exactly one `qa` ticket covering every scenario. Lite: at most 2 other tickets, QA optional | error |
| Each ticket's `### What this ticket implements` is its layer's `### <layer>` contract from the spec, copied verbatim | error |
| The spec changed since its tickets were written (`specHash`) | warning: re-run `/tickets` |

Warnings never fail `aiwf validate`, but they're always printed. The CI check `aiwf init` writes (`.github/workflows/docs-check.yml`) turns them into PR annotations, and errors fail the check.

## Evidence: `aiwf citations` and `aiwf drift`

Specs, evidence notes and the architecture map cite code as `repo/path[:line]`. `aiwf citations` fails on a cited file that doesn't exist in the clones or a line past its end, so an invented path can't slip through review. A document with a `mappedAt: { <repo>: <commit> }` header (like `ARCHITECTURE.md`) also gets a warning for each cited file that has changed since that commit. `aiwf drift <KEY>` does the same for a spec's own repo pins, and `/tickets` runs it first.

## Workspace sync

`aiwf sync` clones each repo in `aiwf.yaml` into the agent-only workspace, or fast-forwards it to its base branch. It also fetches every other branch (pruning ones deleted on GitHub), so skills can read `origin/uat` or a feature branch without checking it out. It only ever clones, fetches or fast-forwards. If `aiwf.yaml` changes a repo's base branch, sync switches the clone to the new branch, but only when nothing can be lost: the clone is clean, its current branch has no unpushed commits, and any local copy of the new branch has no commits of its own. Otherwise it skips the clone, as it does for local changes, a different `origin`, or a clone that can't fast-forward, and leaves it untouched (sync then exits 1).

After a clone it runs `codegraph init`, after a fast-forward that moved HEAD it runs `codegraph sync`, and it retries the index of any clone that has none. It records each synced repo's commit, and each skipped repo's reason, in `<workspace>/.aiwf/state.json`; specs pin those commits. A lock stops two syncs running at once. The sandbox settings are written last, from the repos as they now are.

### Personal settings: how you reach GitHub

`aiwf.yaml` holds one canonical URL per repo, the same for everyone. If you reach GitHub differently (an SSH host alias, HTTPS, a mirror), put prefix rewrites in your **personal** config. It's never committed, and it applies to every project:

```yaml
# ~/.config/aiwf/config.yaml   (or $XDG_CONFIG_HOME/aiwf/config.yaml, or the path in $AIWF_CONFIG)
remoteRewrites:
  - from: "git@github.com:Acme-Inc/"
    to: "git@github.com-work:Acme-Inc/"
```

To keep a project's workspace somewhere other than the shared default, add `workspaces: { <project>: <path> }` to the same file. The Jira identity goes there too (`jira.email`); other trackers need only a token in the environment (see **Issue trackers**).

The longest matching `from` wins. `aiwf sync` clones from the rewritten URL, and it accepts an existing clone whose `origin` is either the rewritten or the canonical URL, so git's own `url.<…>.insteadOf` keeps working too. A starter is in `templates/user-config.yaml`.

## Issue trackers

A project names its tracker in `aiwf.yaml`'s `tracker:` block, tagged by `kind`. Every backend also takes `enabled` (default `true`), so a filled-in block can be switched off. Leave the block out, or write `kind: none`, for no tracker.

| `kind` | Fields | Keys | Status means | Credentials (environment) |
|---|---|---|---|---|
| `jira` | `site`, `project`, `intakeProjects`, `issueTypes {epic, task, bug}`, `links {blocks, defect}`, `clarificationStatus` | `AC-12` | the workflow status | `$AIWF_JIRA_TOKEN`, plus `jira.email` in the personal config |
| `kan` | `site` (e.g. `https://kan.example.com`), `board` (public id), `defaultList`, `clarificationList` | `<cardPrefix>-<cardNumber>`, e.g. `BET-12` (any case), or the card's public id, e.g. `u53izm228xhr` | the list the card is in | `$AIWF_KAN_TOKEN` (sent as `Authorization: Bearer`) |
| `linear` | `team` (key, e.g. `ENG`), optional `defaultState`, `clarificationState` | `ENG-123` | the workflow state | `$AIWF_LINEAR_TOKEN` |
| `github` | `repo` (`owner/name`), `clarificationLabel` | `GH-123` | `open`/`closed`; any other name is a label | `$AIWF_GITHUB_TOKEN`, else `gh auth token` (outside the sandbox only, which can't read `~/.config/gh`) |
| `none` | | `PROJ-123` or `DRAFT-n` | | |

```yaml
tracker:
  kind: kan
  site: https://kan.example.com
  board: u53izm228xhr
  defaultList: Backlog
  clarificationList: Clarification
```

**Older configs keep working.** A top-level `jira:` block (without `kind`) is read as before, and it's still on unless it says `enabled: false`. It can stay beside `tracker:` only while switched off: two enabled trackers fail to load. A layer's `jiraLabels` is now `labels`, and a ticket's `jiraKey` is now `issueKey`; the old names are still read (writing both is an error).

**Keys are strict per project.** `aiwf validate` checks every PRD `sources:` entry, spec `key:` (and so its `specs/<KEY>-<slug>/` folder) and ticket `issueKey` against the configured tracker's key shape, even when it's switched off, since the documents were written against it. Documents may use `DRAFT-n` until the issue exists; a ticket's `issueKey` must be real. `aiwf issue` refuses any key of another shape before making a request.

**Commands,** all from inside the docs repo or with `--docs <DOCS_REPO>`:

```sh
aiwf issue show <KEY>                       # title, type, status, labels, description, the last 10 comments
aiwf issue list [--status <NAME>]           # key, title, status and labels of the project's issues (`--list` works too)
aiwf issue comment <KEY> --file <md>        # write
aiwf issue transition <KEY> <NAME>          # write: Jira transition, Kan list, Linear state, GitHub open/closed or a label
aiwf issue create --summary "<s>" --file <md> [--label <l>]... [--status <NAME>] [--type <name>]   # write; prints the key
```

Names (statuses, lists, states, labels) match ignoring case, and an unknown one fails with the names that exist. Kan resolves `BET-12` through the board: its workspace's `cardPrefix` and each card's `cardNumber`; `list`, `show` and `create` print that key whenever Kan sends both (`show` adds the public id), and the public id otherwise. Kan and Linear labels must already exist on the board or team; `--type` is Jira-only. `aiwf doctor` runs the active tracker's own check: the token, plus the Jira project, the Kan board and both configured lists, the Linear team and its states, or the GitHub repo with issues on.

**Adding a tracker:** a config struct and a `Tracker` variant in `schema.rs`, an `impl TrackerBackend` for the struct (name, key style, sandbox hosts, the skills' wording, `connect`) and an `impl IssueTracker` for its client, both in a new `cli/src/tracker/<name>.rs`, plus one arm in `tracker::configured`. Validation, the sandbox, the guard, doctor and the skills pick it up from the traits.

## Docs stores

`docs.store` says where the project's PRDs, specs, tickets and architecture map live. It is completely independent of `tracker.kind` — any docs store pairs with any issue tracker (e.g. Kan docs + Jira tickets, both on Jira, Confluence docs + Jira tickets, all GitHub, or all local).

| `store` | Where documents live | Required fields | Optional / inherited fields | Credentials |
|---|---|---|---|---|
| `git` *(default)* | Git repo (branches + reviewed PRs) | `baseBranch` | — | SSH key (+ `gh` for PRs) |
| `local` | Plain local folder (no git, no remote sync; in-tree approval) | *(none)* | — | *(none)* |
| `kan` | Cards on a Kan board | `board`, `lists { architecture, prds, specs, tickets? }`, `approvedLabel` | `site` (inherited if `tracker.kind: kan`), `draftLabel`, `allowSelfApproval` | `$AIWF_KAN_TOKEN` |
| `kan-documents` | Kan Project Documents on a board (versioned markdown with revisions) | `board` | `site` (inherited if `tracker.kind: kan`), `allowSelfApproval` | `$AIWF_KAN_TOKEN` |
| `jira` | Issues in a Jira Cloud project | `approvedLabel` | `site` & `project` (inherited if tracker is Jira), `issueType` (default `Task`), `scopeLabel` (default `aiwf-doc`), `draftLabel`, `allowSelfApproval` | `$AIWF_JIRA_TOKEN` + `jira.email` |
| `confluence` | Pages in a Confluence Cloud space | `space`, `approvedLabel` | `site` (inherited if tracker is Jira), `parentPageId`, `draftLabel`, `allowSelfApproval` | `$AIWF_CONFLUENCE_TOKEN` (or `$AIWF_JIRA_TOKEN`) + `confluence.email` (or `jira.email`) |
| `linear` | Issues in a Linear team | `approvedLabel` | `team` (inherited if `tracker.kind: linear`), `state`, `scopeLabel` (default `aiwf-doc`), `draftLabel`, `allowSelfApproval` | `$AIWF_LINEAR_TOKEN` |
| `github` | GitHub Issues in a repo | `approvedLabel` | `repo` (inherited if `tracker.kind: github`), `scopeLabel` (default `aiwf-doc`), `draftLabel`, `allowSelfApproval` | `$AIWF_GITHUB_TOKEN` (or `gh auth token`) |

Example remote store blocks (each also generated by `aiwf init --docs-store <store>`):

```yaml
# Kan docs board (can pair with Jira, Kan, Linear, GitHub or no tracker)
docs:
  store: kan
  site: https://kan.example.com   # optional when tracker.kind is kan
  board: u53izm228xhr
  lists: { architecture: Architecture, prds: PRDs, specs: Specs, tickets: Tickets }
  approvedLabel: Approved
  draftLabel: Draft

# Kan Project Documents (no lists or labels: approval is `status: approved`, see below)
docs:
  store: kan-documents
  site: https://kan.example.com   # optional when tracker.kind is kan
  board: u53izm228xhr                     # the board (project) holding the documents

# Jira Cloud docs (omit site & project when tracker is also Jira)
docs:
  store: jira
  site: acme.atlassian.net
  project: DOCS
  scopeLabel: aiwf-doc                    # default: keeps docs separate from sprint tickets
  approvedLabel: aiwf-approved
  draftLabel: aiwf-draft

# Confluence Cloud docs (omit site when tracker is Jira)
docs:
  store: confluence
  site: acme.atlassian.net
  space: DOCS
  approvedLabel: aiwf-approved
  draftLabel: aiwf-draft

# Linear docs (omit team when tracker is also Linear)
docs:
  store: linear
  team: ENG
  scopeLabel: aiwf-doc
  approvedLabel: aiwf-approved
  draftLabel: aiwf-draft

# GitHub Issues docs (omit repo when tracker is also GitHub)
docs:
  store: github
  repo: acme/docs
  scopeLabel: aiwf-doc
  approvedLabel: aiwf-approved
  draftLabel: aiwf-draft

# Local plain folder (no git, no remote sync)
docs:
  store: local
```

**The docs folder (remote stores)** holds `aiwf.yaml` and the local working copy of the documents, plus `.aiwf/` (written only by `aiwf docs`): `<store>-docs-state.json` maps each path to its remote record with the text's hash at the last sync, its approved hash and, for `kan-documents`, the document's Kan `version` and `contentHash`; `approved/<path>` keeps the text approved remotely; `remote/<path>` holds a remote record's text when a pull found it changed on both sides. `aiwf.yaml` isn't stored remotely: share it with the team another way (e.g. a shared drive), since it's what the sandbox and the guard are built from.

**Records.** One remote record (card, issue or page) per managed file (`ARCHITECTURE.md`, `architecture/**/*.md`, `prds/**/*.md`, `specs/**/*.md`). Its title is readable (`PRD · Billing`, `Spec · BET-3 · Boost`, `Ticket · BET-3-boost #01 · API`), its body carries the file's markdown plus a hidden `<!-- aiwf:path=prds/billing/prd.md -->` marker. Jira and Confluence wrap the raw markdown inside an ADF `codeBlock` (`language: "markdown"`) so YAML frontmatter, tables, code fences and the path marker round-trip losslessly; Kan, Linear and GitHub store native Markdown. Kan cards, Confluence and Linear link tickets under their parent spec record; Jira, Linear and GitHub tag doc issues with `scopeLabel` (default `aiwf-doc`) so docs can share a project, team or repo with sprint tickets cleanly.

**Kan Project Documents (`kan-documents`).** One document per file in the board's Project Documents, with the same title and marker. Its slug is derived from the path and always matches Kan's `^[a-z0-9]+(?:-[a-z0-9]+)*$` (at most 100 characters): `architecture`, `architecture-<name>`, `prd-<area>`, `spec-<folder>` (e.g. `spec-bet-3-boost`) and `ticket-<folder>-<file>`; any other path (e.g. an evidence note under `prds/<area>/inputs/`), a name the readable form would change (e.g. `money_flows`), or a slug over 100 characters gets the first 8 hex characters of the path's SHA-256 appended. The slug only names the document in Kan: pull finds a document by its marker (or the public id recorded at the last sync), never by slug, and aiwf never changes a slug after creating the document. Bodies go up whole (Kan documents have no create limit). There are no comments: each publish is a new Kan revision, whose line-by-line diff and saver Kan shows. When the tracker is Kan on the same instance, publishing a spec links its document to the card its `key:` names, and a ticket to its `issueKey` card (`POST /cards/{card}/documents`; an existing link is left alone, and a `DRAFT-n` key, a missing card or a failed link is only a note in the report). `aiwf doctor` checks the token (`GET /users/me`), the board, and that the instance serves Project Documents (`GET /projects/{board}/documents`; a 404 says to upgrade Kan or use `store: kan`).

**`aiwf docs pull <policy>`** (also run by `aiwf sync` and `aiwf docs sync`) reads every managed remote record and writes the files. It never overwrites a local edit: an edit made only here is `kept`; an edit made on both sides is a `conflict`, with the remote text saved to `.aiwf/remote/<path>` to merge. It refuses a record whose marker isn't a managed path, two records claiming one path, and symlinks or hard links in the folder; a record edited into HTML is skipped. A record with `approvedLabel` (for `kan-documents`: a document saved with `status: approved`, see **Approval without git**) is approved: the pull writes `status: approved` into the PRD or spec, and records its hash and a copy under `.aiwf/approved/`. A record without it is written back as `status: draft`. `aiwf docs fetch <policy>` shows what a pull would do, and which files would publish, without writing.

**`aiwf docs publish <policy> [--force]`** (`push` is the same) runs `aiwf validate` first, except the remote approval check, and stops on any error. Then, for every new or edited file: it refuses a record changed remotely since the last pull (a `conflict`, unless `--force`), creates or updates the record, puts `draftLabel` on it, and comments what changed. A PRD or spec always goes up as `status: draft` (and the local file follows), and an approved record whose text changed loses `approvedLabel`, so a person approves the new text. Kan card descriptions over Kan's 10 000-character create cap are created short and patched in full. With `kan-documents`, every update also sends `baseVersion`: the version recorded at the last pull, so Kan itself refuses a save made since (reported as a `conflict`, even a rename that left the text alone); with `--force`, the version just read, so the update overwrites.

**Approval without git.** For any remote store, `aiwf validate` fails a PRD or spec marked `status: approved` whose text isn't the exact text approved at the last pull, so editing the header approves nothing, and the gates (an approved spec needs its PRD approved; tickets need their spec approved) hold as in git. An approval label applied with the same account aiwf uses (checked via Kan activities, Jira changelog, Linear issue history, GitHub issue events, or Confluence label owner when provided) doesn't count unless `allowSelfApproval: true`.

With `kan-documents` there's no label: a reviewer approves a PRD or spec by editing it in Kan, changing `status: draft` to `status: approved`, and saving. The pull then walks the document's revisions (`GET /documents/{id}/revisions`) from the newest back to the one that set `status: approved`, and every one of them must be saved by someone other than the token's owner (`GET /users/me`), so the agent can neither approve nor edit approved text and keep the approval. Kan's revisions name the saver only by display name, so aiwf compares it with the token owner's name and email (ignoring case); a revision saved by a deleted account or one without a display name never approves, and a reviewer whose display name is the token owner's can't approve until one of them is renamed. An approval that fails the check is reported (`approval ignored: …`) and the file comes down as `status: draft`. `aiwf docs publish` never writes `status: approved`. Architecture documents have no `status:` and sync with no approval step. `<docs>/.aiwf/` is write-locked for the agent in the sandbox and the guard. For `docs.store: local`, approval is in-tree (`status: approved` set once the engineer confirms in chat).

**The sandbox and the guard.** For remote stores, `aiwf docs sync|fetch|pull|push|publish <policy>` are sandbox exceptions and the remote docs API host (for `kan` and `kan-documents`, the Kan site's host) is added to `network.allowedDomains` alongside the active tracker's host. The guard approves `sync`, `fetch` and `pull` without a prompt; the engineer confirms each `publish`. For `docs.store: local`, only `aiwf docs sync <policy>` is needed (auto-approved). `pr` and `pr-view` apply only to `store: git`.

**Adding a store:** a variant in `DocsStoreKind` and `DocsConfig` (`schema.rs`), an `impl DocsBackend` (list, fetch, create, update, mark_draft, comment, approval_problem, doctor, and optionally link) in `cli/src/docs_store/<name>.rs`, its template in `templates/docs-store-<name>.yaml`, and its arms in `docs_store/mod.rs`, `init.rs` and `skills.rs` (headings, and any approval wording that differs). Pull, publish, conflicts, doctor, settings, guard, skills and the approval gate pick it up automatically.

## Workspace safety (multi-agent)

Each sync writes safety configuration for all supported agents from `aiwf.yaml`:
- **`.claude/settings.json`** (Claude Code): OS-enforced **sandbox** (bubblewrap and socat on Linux, Seatbelt on macOS) + `permissions.deny` + `PreToolUse` hook (`aiwf guard`).
- **`.gemini/settings.json`** (Gemini CLI): `BeforeTool` hook (`aiwf guard`) covering shell commands (`run_shell_command`) and file reads/writes (`read_file`, `write_file`, `replace`).
- **`.agents/hooks.json`** (Antigravity): `PreToolUse` hook (`aiwf guard`) covering shell commands (`run_command`) and file reads/writes (`read_file`, `write_file`, `edit_file`).
- **`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`** (all agents): read-only rules, docs repo ownership, and CodeGraph usage.

Inside Claude Code's OS sandbox:

- **Writes:** only the workspace and the docs repo. Within them, nothing in a code repo except its `.codegraph/` index (CodeGraph writes even to answer a query), and nothing sync owns: `.aiwf/` state and policy, `.claude/`, `CLAUDE.md`, `aiwf.yaml`. Each repo's entries are listed one by one and refreshed on every sync, and the Edit permission rules use the same list: Claude Code adds Edit denials to the sandbox's, so one rule over a whole repo would make the index read-only too. The cost is that a *new* top-level file in a repo isn't covered until the next sync. Existing files always stay read-only.
- **Reads:** not the secret files sync finds in the clones (the `deny` patterns, expanded into real paths), and not `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh` or `~/.config/aiwf`.
- **Network:** the active issue tracker's API host and (when using a remote docs store) the active docs store's API host: the Jira/Confluence site, the Kan site, `api.linear.app` or `api.github.com`. None when both are local/off. The project's `sandbox.allowedDomains` are added. A host outside the list isn't always refused: Claude Code's permission mode decides, and Manual asks. To refuse them all, a person sets `sandbox.network.strictAllowlist: true` in their own `~/.claude/settings.json`; a project can't, and Claude Code then ignores the project's list too, so they must also allow the tracker's and docs store's hosts there.
- **No way around it:** `allowUnsandboxedCommands: false`, `failIfUnavailable: true` and `disableBypassPermissionsMode: "disable"`.
- **Docs-repo and sync exceptions:** `excludedCommands` holds the six exact commands `aiwf docs <sync|fetch|pull|push|pr|pr-view> <workspace>/.aiwf/guard.json` plus `aiwf repo add --docs <docs> *` and `aiwf repo create --docs <docs> *`, so only those standalone calls run outside the sandbox with your SSH keys, `gh` auth and network. Claude Code keeps a call sandboxed when anything is chained to it. Every git call runs with hooks off (`core.hooksPath=/dev/null`), refuses the base branch on push/PR and never forces. What they trust is write-locked: the policy file, `aiwf.yaml`, and the docs repo's `.git/config` and `.git/hooks`. `aiwf repo add` and `aiwf repo create` touch only `repos:` and requested `layers[].repos` (verifying `sandbox`, `deny`, `workspace`, `tracker`, the legacy `jira` and `docs` are unchanged) and are **never** auto-approved by the guard. Every excluded command the guard doesn't approve gets an `ask` rule, so in every permission mode the engineer confirms the exact repo before it runs (`aiwf repo create` defaults to `--visibility private`). `aiwf docs pr` reads its title and body from `<workspace>/.aiwf/pr.md` (writable inside the workspace, never committed) and cleans it up after creating or updating the PR; if `gh` isn't installed or logged in, the push still succeeds and prints GitHub's create-PR link. An organization that enforces the sandbox through managed settings ignores a workspace's `excludedCommands`; then `/workspace-sync` falls back to asking the engineer to run `! aiwf sync`.
- **Git:** the guard allows branching (including safe merged-only `branch -d`), staging, committing, merging and non-destructive stashing (`push`/`pop`/`apply`/`list`/`show`, never `drop`/`clear`) in the docs repo only; in the code repos git stays read-only, and the sandbox write-locks their `.git` too.
- **No prompts inside the sandbox:** `autoAllowBashIfSandboxed: true`, since the sandbox is what keeps those commands in bounds. Tracker writes are the exception: the sandbox reaches the tracker, so each has an `ask` rule, which prompts in every permission mode.

**Approvals.** The guard also approves the workflow's own commands, so they run without a prompt with the sandbox on or off: `aiwf validate`, `hash`, `citations`, `drift`, `sync`, `issue … show`, `issue … list` (and the same under the old name `jira`) and the six exact `aiwf docs <sync|fetch|pull|push|pr|pr-view> <policy>` calls; `codegraph explore`, `node`, `callers` and `impact`; and any git call the guard allows (read-only git, and the docs repo's safe local git). It approves only when every part is one of these, joined by `&&`, with no `-c` or other git global option but `-C`, no `--output`, `-O`, `--ext-diff` or `--textconv`, no leading `VAR=value`, and nothing outside quotes that pipes, redirects, substitutes or chains (`|`, `;`, `&`, `>`, `<`, `$`, backticks, parentheses, backslashes). Anything else gets Claude Code's normal prompt; tracker writes (`comment`, `transition`, `create`) have `ask` rules, whatever the backend, because the client sees them. Claude Code's deny and ask rules apply over an approval.

Permission deny rules repeat the read and edit limits for Claude's own Read and Edit tools, which the sandbox doesn't cover. `aiwf guard` auto-detects Claude Code (`PreToolUse`), Gemini CLI (`BeforeTool`) and Antigravity (`PreToolUse` camelCase) payloads on stdin: in Gemini CLI and Antigravity it enforces the same secret-read and code-repo/protected-file write blocks on file tools too, while remaining advisory string-parsing for shell commands (Claude Code's OS sandbox is the OS-level boundary).

**Project access rules.** `aiwf.yaml` adds to these defaults, and can't lift the fixed ones above:

| Field | Effect | Applies to |
|---|---|---|
| `deny` | Files no agent may read. Works like `.gitignore` lines from the workspace folder: a pattern without a folder matches at any depth, a folder covers its contents, and the last match wins | every agent |
| `deny` with `!` | An exception to the patterns before it, e.g. `"!**/.env.example"`. Claude Code can't except a file from an absolute rule, so sync replaces the affected `Read` rule with the files it still blocks | every agent |
| `sandbox.allowedDomains` | More hosts for the shell: `example.com` or `*.example.com`, with an optional `:port` | Claude Code |
| `sandbox.excludedCommands` | Exact commands that run outside the sandbox. Each gets an `ask` rule, which prompts even in auto mode | Claude Code |

`aiwf validate` refuses wildcards, pipes and redirects in a command, a domain as broad as `*.com`, an unusable pattern, and an exception with no pattern before it. Run `aiwf sync` after a change.

**Switching it off:** `sandbox: { enabled: false }` in a project's `aiwf.yaml` makes sync write `"sandbox": { "enabled": false }`. The permission rules and the guard hook stay, and `aiwf doctor` warns. A personal `.claude/settings.local.json` in the workspace overrides what sync writes, so check it when the sandbox isn't in the state you expect.

**In a cloud session** the sandbox stays off, because the VM is the boundary, and each sync also adds the permission rules to the VM's `~/.claude/settings.json`: a session with several repos reads no other settings file. See [cloud.md](cloud.md).

`/workspace-sync` runs `aiwf docs sync <policy>` directly in both sandboxed and unsandboxed workspaces, refreshing the read-only code clones and fetching the docs repo in one call.

Git calls pass `--`/`--end-of-options` before any value from config, and SSH runs in batch mode unless you have your own `GIT_SSH_COMMAND` or `core.sshCommand`.

## Workspace skills and agent

| Skill | Does |
|---|---|
| `/ask` | A developer's question about how the platform works, on any branch or environment → a cited answer in chat; offers an `ARCHITECTURE.md` correction when the answer shows the map is wrong or missing something, and names `/prd` or `/bug-spec` when the conversation turns into work; started in the same session, they pick up from its findings. Writes nothing else |
| `/prd` | Requirement (tracker issue, notes, conversation) → a new or amended **area PRD**, in business language, through question rounds, then a fresh review |
| `/spec` | Approved PRD requirements → a **contract-first spec**: one contract per layer, scenarios tied to requirements, repo pins, hash pins, citations check, fresh review |
| `/bug-spec` | Bug report → evidenced root cause, the PRD rule it breaks (or a small amendment), the fix per layer, and a regression test that fails today |
| `/tickets` | Approved spec → one self-contained markdown ticket per repo and layer (contract copied in, acceptance criteria from scenarios), plus the QA ticket; runs drift first; updates existing tickets when the spec changed |
| `/amend` | A technical change found while building an approved spec → a Decision, the changed spec sections, and the change copied into every ticket that implements or relies on them (built tickets flagged for reopening), with `specHash` re-pinned; business-rule changes go to `/prd` first |
| `/workspace-sync` | Asks the engineer to refresh the read-only repos |

**Fresh review:** each authoring skill ends by handing the finished document's path to the `fresh-reviewer` agent (`.claude/agents/fresh-reviewer.md`, read-only tools). It starts with no conversation context, so it reviews what's written, not what was meant. Each round uses a new agent, at most 3 rounds, and an open question with an owner isn't a finding.

Shared reference the skills follow (document conventions and size tiers, question rounds, fresh review, tracker rules, reading other branches) is written to `<workspace>/.aiwf/reference/`, from `skills/_reference/`. Skills refer to ARCHITECTURE.md sections **by heading** (`documents.md` lists them), so the skills hold no project-specific detail.

**The tracker reference** (`tracker.md`) is rendered for the project's tracker: its name, key shape, credentials, what it calls a status (Kan: list; Linear and GitHub: state) and its clarification status, list, state or label. With no tracker on, sync installs the offline `tracker.md` instead: the skills take pasted ticket text, use `DRAFT-n` keys when there's no ticket, write tickets as markdown in the spec folder, and end each session with a **tracker to-do** list for the engineer, and `aiwf issue` refuses to run. With one on, every tracker write goes through `aiwf issue`, acting as the engineer, and the skills show each write's exact text first.

Skill sources live in `skills/<name>/` and are compiled into `aiwf` (`cli/src/skills.rs` lists them). Each sync writes them to both `<workspace>/.agents/skills/` (cross-agent standard for Gemini CLI, Antigravity, Codex, Cursor, OpenCode…, with Claude-only `disable-model-invocation:` stripped) and `<workspace>/.claude/skills/` (Claude Code), fills in the placeholders `cli/src/skills.rs` lists (`PLACEHOLDERS`: the project, paths, base branch, sync step, and the tracker's words), and removes skills a previous sync installed that this binary no longer ships (recorded in `.aiwf/skills.json`). Hand-added skills in either folder are never touched. The `fresh-reviewer` prompt is written to both `<workspace>/.aiwf/reference/fresh-reviewer.md` (for any agent) and `<workspace>/.claude/agents/fresh-reviewer.md` (for Claude Code). To change a skill, edit `skills/`, rebuild, and sync.

## Workspace instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`)

Each sync writes identical instructions to `<workspace>/AGENTS.md`, `<workspace>/CLAUDE.md` and `<workspace>/GEMINI.md`, rendered from `templates/workspace-CLAUDE.md`. They tell the agent:

- which path (tier) a change takes;
- the repos are read-only context, and the docs repo is the only place it writes;
- how to read code with the per-repo CodeGraph indexes (`codegraph explore -p <repo> "…"`);
- every repo's role, base branch, synced commit and whether it's indexed;
- the layers and how each layer's contracts are written.

It's regenerated on every sync. Personal notes go in `CLAUDE.local.md`, which sync never touches. Sync also appends `/.codegraph/` to each clone's `.git/info/exclude`, so the index never looks like a local change.

## Layout

```
skills/                skill sources, the shared reference and the fresh-reviewer agent; compiled into aiwf
cli/                   the `aiwf` Rust crate
  src/schema.rs        typed schemas
  src/validate.rs      aiwf validate: headers and structure
  src/gates.rs         the gates
  src/body.rs          parsing document bodies: open questions, scenarios, requirement ids
  src/hashes.rs        content hashes (aiwf hash, prd.brs, specHash)
  src/citations.rs     aiwf citations
  src/drift.rs         aiwf drift
  src/sync.rs          aiwf sync
  src/deny.rs          the `deny` patterns and their `!` exceptions
  src/settings.rs      the workspace sandbox, permission rules and guard policy
  src/skills.rs        compiled-in skills and their installer
  src/workspace_doc.rs the generated workspace CLAUDE.md
  src/init.rs          aiwf init: the docs repo scaffold, and which files the project or aiwf owns
  src/release.rs       versions, the newest release, aiwf update
  src/doctor.rs        aiwf doctor
  src/guard.rs         aiwf guard
  src/docs_store/      pluggable docs stores: the DocsBackend trait and sync/approval engine (mod.rs),
                       safe local file I/O (local.rs), and backends: kan, kan_documents, jira, confluence, linear, github
  src/tracker/         aiwf issue: the TrackerBackend and IssueTracker traits (mod.rs), the shared
                       HTTP client, and one module per backend: jira, kan, linear, github
  tests/               focused tests, with fixtures for a made-up "acme" project
templates/             what aiwf init writes (aiwf.yaml, ARCHITECTURE.md, CODEOWNERS, the docs-check.yml CI
                       check), user-config.yaml for `aiwf init --user`, and the workspace CLAUDE.md
docs/                  REFERENCE.md (this file), DESIGN.md, docs-repo-setup.md
```

## Releasing

A release is a `vX.Y.Z` tag; `aiwf update`, `aiwf doctor` and the CI check all read the tags.

1. Bump `version` in `cli/Cargo.toml`, and add the release to `CHANGELOG.md`. A breaking change says exactly what each docs repo must change.
2. `cd cli && cargo test && cargo clippy --all-targets`, then open a PR and merge it: `main` takes no direct pushes.
3. Tag the merge commit on `main`: `git tag vX.Y.Z origin/main && git push origin vX.Y.Z`.

For a breaking change, each docs repo raises its `aiwf:` line in the same PR that applies the change, so the whole team updates together.

## Developing aiwf

Clone this repo, change it, then `cd cli && cargo test && cargo clippy --all-targets`. `cargo install --path cli` installs your build; run `aiwf sync` from the installed binary, not from `target/`, because the guard hook it writes points at the binary's absolute path.
