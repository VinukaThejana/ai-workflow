# ai-workflow

Pandyt's requirement-to-ticket workflow: **PRD → technical spec → contract-first tickets**, with enforced gates. It works for any project and holds no client data. Each project keeps its config, PRDs, specs and tickets in its own docs repo (e.g. `ting-docs`), which can live anywhere.

Everything ships as one Rust binary, `aiwf`, with no runtime and no plugin to install. Its Claude Code skills (`/ask`, `/prd`, `/spec`, `/bug-spec`, `/tickets`, `/workspace-sync`) and the `fresh-reviewer` agent are compiled in. `aiwf sync` installs them into the agent workspace, so they appear only when Claude Code is started there.

Design: [`docs/DESIGN.md`](docs/DESIGN.md). Setting up a project's docs repo: [`docs/docs-repo-setup.md`](docs/docs-repo-setup.md).

**Setting up with an agent?** Paste this into Claude Code (or any coding agent) on the new machine:

```text
Set up aiwf on this machine. Read the install guide with
`gh api repos/VinukaThejana/ai-workflow/contents/INSTALL.md -H 'Accept: application/vnd.github.raw'`
and follow it step by step. Ask me whenever a step needs me.
```

The guide, [`INSTALL.md`](INSTALL.md), is written for the agent: ordered steps, a check that ends each one, and the steps only a person can do marked as theirs.

## Status

| Step | | |
|---|---|---|
| 1 | Foundation: schemas and `aiwf validate` | done |
| 2 | `aiwf sync` and the workspace sandbox | done |
| 3 | Architecture map (`ARCHITECTURE.md` core + `architecture/` detail) for the first project | done |
| 4 | `/prd`, `/spec`, `/bug-spec`, templates, fresh-agent review | done |
| 5 | Gates: in-tree approval, content-hash pins, scoped open questions, coverage, size tiers; CI workflow | done |
| 6 | `/tickets`, `aiwf drift`, `aiwf citations`, contract-copy gate | done |
| 7 | First real run | next |
| — | Jira push of markdown tickets | deferred |

## Where things live

```
~/projects/pandyt/
├── ai-workflow/            this repo: the tool's source
├── workflow/ting/
│   ├── specs/              the ting-docs repo: PRDs, specs, tickets
│   └── workspace/          agent-only clones (start Claude Code here)
└── edine/                  development: your own clones, dumps, documents
```

Keep a project's docs repo and workspace under `workflow/<project>/`, apart from development work. No path is hard-coded: commands take the docs repo's path, and `workspace:` in `aiwf.yaml` places the clones.

## Install

```sh
cargo install --path cli        # puts `aiwf` on your PATH
```

Run `aiwf sync` from the installed binary, not from `target/`: the guard hook it writes points at the binary's absolute path.

## Commands

`DOCS_REPO` is the project's **docs repo**: the folder with `aiwf.yaml`, `ARCHITECTURE.md`, `prds/` and `specs/` (for Ting, `~/projects/pandyt/workflow/ting/docs`). It is not a single spec. Every command defaults it to the current folder, so from inside the docs repo you can leave it out. `aiwf <command> --help` shows examples for each.

```sh
aiwf init [DOCS_REPO]                    # start a new project: write aiwf.yaml from the built-in template
aiwf doctor [DOCS_REPO]                  # this machine's setup; given a docs repo, also its repo access and workspace
aiwf validate [DOCS_REPO]                # aiwf.yaml, every header and every gate; exit 1 on any error
aiwf sync [DOCS_REPO]                    # clone/fetch/fast-forward the workspace, index it, write its sandbox, skills and CLAUDE.md
aiwf hash prd <area> [BR-n…]              # requirement hashes, as the `brs:` map a spec header pins
aiwf hash spec <SPEC>                     # a spec's body hash, for its tickets' `specHash`
aiwf citations [files…]                   # every cited `repo/path[:line]` exists in the clones; warns when a mapped file changed
aiwf drift <SPEC>                         # how far the repos a spec pins have moved; which cited files changed
aiwf guard <policy>                       # Claude Code PreToolUse hook, written into the workspace by sync (advisory)
aiwf jira …                               # Jira reads and writes for the skills (off while `jira.enabled: false`)
```

`hash`, `citations`, `drift` and `jira` take the docs repo as `--docs <DOCS_REPO>` instead. `<SPEC>` is one spec inside it: its key (`AC-12`) or its folder name under `specs/` (`AC-12-evening-boost`).

```sh
aiwf doctor                                         # this machine only
aiwf doctor ~/projects/pandyt/workflow/ting/docs   # also the Ting project: repo access, Jira, workspace
cd ~/projects/pandyt/workflow/ting/docs
aiwf sync && aiwf validate                          # Ting's workspace, then Ting's documents
aiwf drift AC-12                                    # one spec, from inside the docs repo
aiwf drift --docs ~/projects/pandyt/workflow/ting/docs AC-12   # the same, from anywhere
```

### New person setup

```sh
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --git ssh://git@github.com/VinukaThejana/ai-workflow.git aiwf
git clone <docs-repo-remote> ~/projects/pandyt/workflow/<project>/docs
cd ~/projects/pandyt/workflow/<project>/docs
aiwf doctor .                                   # says what's missing, and how to fix it
#   e.g. an SSH alias → copy templates/user-config.yaml to ~/.config/aiwf/config.yaml and edit it
aiwf sync
cd ~/projects/pandyt/workflow/<project>/workspace && claude
```

No clone of this repo is needed to use `aiwf`: the skills, agent and workspace `CLAUDE.md` are compiled in. A new project starts with `aiwf init`, which writes `aiwf.yaml` from the template built into the binary. Clone this repo only to change the tool (`cargo install --path cli`). To update, rerun the install with `--force`, then `aiwf sync`.

`aiwf doctor` checks git, Claude Code, CodeGraph and its telemetry setting, bubblewrap and socat on Linux (a failure only for a project with the sandbox on), the guard hook's binary, the personal config, Jira access when enabled, the docs repo, that every repo's base branch is reachable, and whether the workspace has been synced. Failures with the same cause are reported once.

Development: `cd cli && cargo test && cargo clippy --all-targets`.

## How a change flows

The engineer picks the **size** first (the workspace CLAUDE.md asks "Which path?"):

| Tier | When (all must hold) | Artefacts |
|---|---|---|
| 0 | One repo, no contract change (API shape, schema, events, money computation, access rules), about a day or less | none; a normal code PR |
| Lite | At most two repos and two tickets, no new table, no change to how money is computed | PRD amendment + spec with `size: lite` + tickets; QA ticket optional |
| Full | Anything else | PRD amendment + spec + one ticket per repo and layer + one QA ticket |

When unsure, choose full. The rules live in `skills/_reference/documents.md`.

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

Warnings never fail `aiwf validate`, but they're always printed. `ci/docs-check.yml` turns them into PR annotations, and errors fail the check.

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
  - from: "git@github.com:Edine-Services/"
    to: "git@github.com-pandyt:Edine-Services/"
```

To keep a project's workspace somewhere other than the shared default, add `workspaces: { <project>: <path> }` to the same file. The Jira identity goes there too (`jira.email`).

The longest matching `from` wins. `aiwf sync` clones from the rewritten URL, and it accepts an existing clone whose `origin` is either the rewritten or the canonical URL, so git's own `url.<…>.insteadOf` keeps working too. A starter is in `templates/user-config.yaml`.

## Workspace safety

Each sync rewrites `<workspace>/.claude/settings.json` from `aiwf.yaml`. The boundary is **Claude Code's sandbox**, which the OS enforces for Bash and every process it starts. It's bubblewrap and socat on Linux, and Seatbelt on macOS.

- **Writes:** only the workspace and the docs repo. Within them, nothing in a code repo except its `.codegraph/` index (CodeGraph writes even to answer a query), and nothing sync owns: `.aiwf/` state and policy, `.claude/`, `CLAUDE.md`, `aiwf.yaml`. Each repo's entries are listed one by one and refreshed on every sync, and the Edit permission rules use the same list: Claude Code adds Edit denials to the sandbox's, so one rule over a whole repo would make the index read-only too. The cost is that a *new* top-level file in a repo isn't covered until the next sync. Existing files always stay read-only.
- **Reads:** not the secret files sync finds in the clones (the `deny` patterns, expanded into real paths), and not `~/.ssh`, `~/.aws`, `~/.gnupg` or `~/.config/aiwf`.
- **Network:** only the Jira host, and only when Jira is enabled.
- **No way around it:** `allowUnsandboxedCommands: false`, `failIfUnavailable: true` and `disableBypassPermissionsMode: "disable"`.

Permission deny rules repeat the read and edit limits for Claude's own Read and Edit tools, which the sandbox doesn't cover. `aiwf guard`, the Bash hook, is **advisory**: it explains common refusals early, but it's string parsing, not a boundary.

**Switching it off:** `sandbox: { enabled: false }` in a project's `aiwf.yaml` makes sync write `"sandbox": { "enabled": false }`. The permission rules and the guard hook stay, the skills run `aiwf sync` themselves at the start of every session, and `aiwf doctor` warns. A personal `.claude/settings.local.json` in the workspace overrides what sync writes, so check it when the sandbox isn't in the state you expect.

With the sandbox on, the clones are read-only to it, so the agent can't sync them. `/workspace-sync` asks the engineer to run `! aiwf sync <docs>`, which runs outside it.

Git calls pass `--`/`--end-of-options` before any value from config, and SSH runs in batch mode unless you have your own `GIT_SSH_COMMAND` or `core.sshCommand`.

## Workspace skills and agent

| Skill | Does |
|---|---|
| `/ask` | A developer's question about how the platform works, on any branch or environment → a cited answer in chat; offers an `ARCHITECTURE.md` correction when the answer shows the map is wrong or missing something, and names `/prd` or `/bug-spec` when the conversation turns into work; started in the same session, they pick up from its findings. Writes nothing else |
| `/prd` | Requirement (Jira ticket, notes, conversation) → a new or amended **area PRD**, in business language, through question rounds, then a fresh review |
| `/spec` | Approved PRD requirements → a **contract-first spec**: one contract per layer, scenarios tied to requirements, repo pins, hash pins, citations check, fresh review |
| `/bug-spec` | Bug report → evidenced root cause, the PRD rule it breaks (or a small amendment), the fix per layer, and a regression test that fails today |
| `/tickets` | Approved spec → one self-contained markdown ticket per repo and layer (contract copied in, acceptance criteria from scenarios), plus the QA ticket; runs drift first; updates existing tickets when the spec changed |
| `/workspace-sync` | Asks the engineer to refresh the read-only repos |

**Fresh review:** each authoring skill ends by handing the finished document's path to the `fresh-reviewer` agent (`.claude/agents/fresh-reviewer.md`, read-only tools). It starts with no conversation context, so it reviews what's written, not what was meant. Each round uses a new agent, at most 3 rounds, and an open question with an owner isn't a finding.

Shared reference the skills follow (document conventions and size tiers, question rounds, fresh review, Jira rules, reading other branches) is written to `<workspace>/.aiwf/reference/`, from `skills/_reference/`. Skills refer to ARCHITECTURE.md sections **by heading** (`documents.md` lists them), so the skills hold no project-specific detail.

**Jira** is off for Ting (`jira.enabled: false`): sync installs a Jira-off `jira.md`, so the skills take pasted ticket text, use `DRAFT-n` keys when there's no ticket, write tickets as markdown in the spec folder, and end each session with a **Jira to-do** list for the engineer. `aiwf jira` refuses to run. When enabled, every Jira write goes through `aiwf jira`, acting as the engineer (`jira.email` plus `$AIWF_JIRA_TOKEN`), and the skills show each write's exact text first.

Skill sources live in `skills/<name>/` and are compiled into `aiwf` (`cli/src/skills.rs` lists them). Each sync writes them to `<workspace>/.claude/skills/`, fills in `{{project}}`, `{{docs}}`, `{{workspace}}`, `{{base_branch}}` and `{{clarification_status}}`, and removes skills a previous sync installed that this binary no longer ships (recorded in `.aiwf/skills.json`). Skills someone added by hand are never touched. To change a skill, edit `skills/`, rebuild, and sync.

## Workspace CLAUDE.md

Each sync also writes `<workspace>/CLAUDE.md`, rendered from `templates/workspace-CLAUDE.md`. It tells the agent:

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
  src/settings.rs      the workspace sandbox, permission rules and guard policy
  src/skills.rs        compiled-in skills and their installer
  src/workspace_doc.rs the generated workspace CLAUDE.md
  src/init.rs          aiwf init
  src/doctor.rs        aiwf doctor
  src/guard.rs         aiwf guard
  src/jira.rs          aiwf jira
  tests/               focused tests, with fixtures for a made-up "acme" project
ci/docs-check.yml     GitHub Actions check for a project's docs repo
templates/             starter aiwf.yaml, user-config.yaml, CODEOWNERS and the workspace CLAUDE.md
docs/                  DESIGN.md, docs-repo-setup.md
```
