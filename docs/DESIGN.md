# AI Workflow — Design

Status: revision 4, 2026-11-05: as built after the five-reviewer review (A: sandbox and git safety; B: skill fixes; C1–C6: tiers, in-tree approval with hash pins, scoped questions, architecture map split, docs-repo setup, evidence checks). Owner: Vinuka Kodituwakku.

Turns a business requirement or bug into an approved **PRD**, then a technical **spec**, then clear, independently testable **tickets** a PM can assign. It's delivered as one Rust binary, `aiwf`, that works for any Pandyt project and any coding agent (Claude Code, Gemini CLI, Antigravity, Codex, Cursor, OpenCode…). Its skills appear only inside a project's agent workspace. Ting (client Edine, GitHub `Edine-Services`) is the first project.

## Principles

- **Each stage builds only on the approved stage before it:** PRD → spec → tickets. Each stage is checked by a **fresh reviewer** that never saw the conversation.
- **Ceremony matches size.** Tier 0 changes need no artefact; Lite changes get a short spec and at most two tickets; only Full changes get the whole chain.
- **Approved means `status: approved` on the base branch.** Branch protection makes reaching the base branch a reviewed PR, so the header is trustworthy without reading git history, and squash merges are fine.
- **Specs pin what they were written from by content.** A spec pins each PRD requirement it answers by hash; tickets pin the spec by hash. A changed requirement or spec is flagged, never silently absorbed.
- **The PRD holds the business truth; the spec holds the technical truth.** The PRD is business language only. The spec cites PRD requirement ids, decides how to build them, and pins every cross-boundary shape in **contracts**.
- **An open question blocks only what it names.** A PRD question scoped with `blocks: BR-n` holds up specs that rely on BR-n, and nothing else. An unscoped question holds up the whole PRD. Approved specs have none.
- **Evidence is checked, not trusted.** Cited `repo/path[:line]` must exist in the clones; a ticket's contract must be the spec's, verbatim.
- **Gates are deterministic.** `aiwf validate` enforces them locally and in CI. Errors fail the check; warnings are always shown.
- **Agents read; people decide.** In the workspace, the OS sandbox makes code repos read-only to the agent. The engineer approves every external write.
- **Generic tooling, per-project config.** `ai-workflow` holds no client data. Projects describe themselves in their own docs repo (`aiwf.yaml`, `ARCHITECTURE.md`).

## Ownership

- **The developer owns the PRD.** Whoever meets the client writes it with the agent. There's no separate business sign-off.
- **A second developer or the tech lead approves each PR.** The author can't approve their own (branch protection plus `CODEOWNERS`; `docs/docs-repo-setup.md`). With a remote docs store, a reviewer approves there instead: an approval label on the card, issue or page, or, with Kan Project Documents, saving the document with `status: approved`. An approval made with aiwf's own account doesn't count.
- **The PM assigns tickets.**

## Size tiers

Defined once in `skills/_reference/documents.md`; the workspace CLAUDE.md asks "Which path?" first.

| Tier | When (all must hold) | Path |
|---|---|---|
| **0** | One repo; no contract change (API shape, schema, events, money computation, access rules); about a day or less | No specs artefact; a normal code PR |
| **Lite** | At most two repos and two tickets; no new table; no change to how money is computed | One PR: PRD amendment, spec (`size: lite`), tickets. QA ticket optional |
| **Full** | Anything else | One PR by default. **PRD first** (its own PR) when the client or PM must sign off the business rules before the spec |

When unsure, choose full. A bug is lite unless its fix changes a contract.

## Flow

```
Requirement (client meeting / call / ticket) → pick a tier
  ── /prd ────────────────────────────────────────────────────────────────
     restate and challenge → find the feature area → evidence of current behaviour (CodeGraph)
     → question rounds → write or amend the area PRD (BR-n; open questions scoped with blocks:)
     → citations check → fresh review → aiwf validate
  ── /spec ───────────────────────────────────────────────────────────────
     read the PRD (approved, or approved in this same PR) → investigate layer by layer
     → technical question rounds → contracts per layer, scenarios S-n (BR-tagged), repo pins
     → pin BRs (aiwf hash prd) → citations check → fresh review → aiwf validate
  ── /tickets ────────────────────────────────────────────────────────────
     spec approved → aiwf drift → agreed split → self-contained ticket files
     (one per repo per layer, contract copied verbatim, plus QA) → pin specHash
     → fresh review → aiwf validate
  ── one PR merged to main (approval) → PM assigns (tracker push: later)
```

Within the PR the documents move from `draft` to `approved` together; the gates check the approved state the PR would merge.

**Bugs:** `/bug-spec` traces the root cause with evidence, and cites the PRD rule the bug breaks. If no PRD covers that behaviour, it adds a small PRD amendment in the same PR. It writes the fix per layer and a regression test that **fails today**. A fix that needs a schema, API-contract or money-computation change goes through `/spec` instead.

**Requirement changes:** amend the PRD, then update the spec, then re-run `/tickets`, which updates the existing ticket files: it keeps numbers, adds new tickets, and lists superseded ones. The hash pins make every step visible: a changed BR warns on the spec, a changed spec warns on its tickets.

**Changes found during the build:** when building a ticket shows the contract must differ, `/amend` changes the approved spec in its own PR. It records an `Amendment:` Decision, edits only the sections that change (keeping scenario ids and the `repos:` baseline), copies the change into every ticket that implements or relies on them, flags built tickets for reopening, and re-pins `specHash`. The code PR links the amendment PR. Business-rule changes go through `/prd` first; a new layer or repo is a new `/spec`.

## Gates (`aiwf validate`)

| Gate | If broken |
|---|---|
| Schemas: `aiwf.yaml`, PRD, spec and ticket headers (unknown fields rejected; branch names and remotes can't start with `-`) | error |
| References: layers → repos, ticket layer and repo (pinned by the spec), `blockedBy`, PRD area, spec folder key | error |
| Requirement or scenario id duplicated | error |
| Open-question item malformed (not `- **Q-n** (owner: …[, blocks: BR-n…]): …`, or `- None`), or `blocks:` names an unknown BR | error |
| Approved PRD has an unscoped open question | error |
| Approved spec has any open question | error |
| Spec has neither `prd` nor `prdOverride`, or both | error |
| Spec uses `prdOverride` | warning, showing the reason |
| Approved spec, PRD not approved | error |
| `prd.brs` pins a BR the PRD doesn't define, or one an open question blocks | error |
| A pinned BR's hash no longer matches the PRD | warning: check, then re-pin |
| An in-scope BR has no scenario | error, or a warning showing the reason when in `deferredBrs` |
| A scenario cites no BR, or a BR outside `prd.brs` (with `prdOverride`: one no PRD defines) | error |
| Tickets for a spec that isn't approved | error |
| Full: not exactly one `qa` ticket, or it misses a scenario. Lite: more than 2 non-QA tickets, or more than one `qa` | error |
| A ticket cites an unknown scenario or BR | error |
| A ticket's `### What this ticket implements` isn't the spec's `### <layer>` contract, copied (whitespace-insensitive) | error |
| A ticket's `specHash` no longer matches the spec | warning: re-run `/tickets` |

Parsing fails safe: any list item under an "Open questions" heading counts, code fences and HTML comments are skipped, and an item the parser can't read is an error, never ignored.

**Hashes:** 12 hex characters of SHA-256 over the text with trailing whitespace and surrounding blank lines removed. A BR's text runs from its `###`/`####` `BR-n` heading to the next heading of level 1–3. `aiwf hash prd <area> [BR-n…]` prints the `brs:` map; `aiwf hash spec <KEY>` prints the `specHash`.

`.github/workflows/docs-check.yml`, which `aiwf init` writes, is the GitHub Actions check for a docs repo: errors fail it, and warnings become PR annotations. It needs no git history, and installs exactly the aiwf version `aiwf:` names in `aiwf.yaml`, so CI and laptops agree.

## Versions and ownership

- **Releases are `vX.Y.Z` tags.** `aiwf update` installs the newest; `aiwf doctor` and `aiwf sync` (at most daily) say when one is out, using `git ls-remote` over the person's own SSH access. `CHANGELOG.md` says what each docs repo must change for a breaking release.
- **A docs repo names the oldest aiwf it works with** (`aiwf:` in `aiwf.yaml`). It's checked before the rest of the file, so an old build says "run `aiwf update`" instead of failing on fields it doesn't know.
- **`aiwf init` files have owners.** Project files (`aiwf.yaml`, `ARCHITECTURE.md`, `CODEOWNERS`) are written once and never touched again. The CI check is aiwf's: it starts with a `# Managed by aiwf.` marker, re-running `aiwf init` refreshes it, and `aiwf doctor` warns when it's stale. Skills and the workspace CLAUDE.md work the same way, rewritten by every sync.

## Evidence checks

- **`aiwf citations [files…]`:** every `repo/path[:line]` cited in `ARCHITECTURE.md`, `architecture/*.md`, evidence notes and specs must exist in the workspace clones, with the line in range. A citation followed by `(origin/<branch> [commit])` is checked at that branch or commit instead. A document with `mappedAt: { <repo>: <commit> }` also warns on each cited file changed since that commit. `/prd`, `/spec` and `/bug-spec` run it before the fresh review.
- **`aiwf drift <KEY>`:** how far each repo a spec pins has moved, and which files the spec cites have changed. `/tickets` runs it first.
- **Contract copy gate:** above.

## Components

### `ai-workflow` (Pandyt): the binary and its skills, no client data

```
ai-workflow/
├── cli/                     Rust crate → `aiwf` (cargo install --path cli)
│   └── src/
│       ├── schema.rs        typed schemas; format newtypes (Slug, BrId, BranchName, RemoteUrl, ContentHash…)
│       ├── validate.rs      aiwf validate: structure and references
│       ├── gates.rs         the gates (table above)
│       ├── body.rs          reads BR-n, S-n (with cited BRs) and scoped Q-n from document bodies
│       ├── hashes.rs        requirement and spec content hashes
│       ├── citations.rs     aiwf citations
│       ├── cloud.rs         aiwf cloud: the workspace in a Claude Code cloud session
│       ├── drift.rs         aiwf drift
│       ├── sync.rs          aiwf sync: clone/fetch/fast-forward, follow base-branch changes, index, lock
│       ├── settings.rs      the workspace's .claude/settings.json (sandbox, deny rules, hook)
│       ├── guard.rs         aiwf guard: advisory Bash hook (the sandbox is the boundary)
│       ├── skills.rs        compiled-in skills, shared reference and agents, installed by sync
│       ├── workspace_doc.rs the generated workspace CLAUDE.md
│       ├── init.rs          aiwf init: the docs repo scaffold; project-owned vs managed files
│       ├── release.rs       versions, the newest release tag, aiwf update
│       ├── doctor.rs        aiwf doctor: setup checks for a new person
│       ├── docs_store/      pluggable docs stores (git, local, kan, kan-documents, jira, confluence, linear, github): pull/publish and approval records
│       └── tracker/         aiwf issue (alias jira): show, list, comment, transition, create via Jira, Kan, Linear or GitHub Issues
├── skills/                  skill sources, compiled into aiwf
│   ├── prd/  spec/  bug-spec/  tickets/   SKILL.md + template.md (+ review.md)
│   ├── amend/               SKILL.md + review.md: change an approved spec during the build
│   ├── ask/                 SKILL.md: cited answers, read-only
│   ├── workspace-sync/
│   ├── _reference/          documents.md, question-rounds.md, fresh-review.md, tracker.md, tracker-off.md, branches.md
│   └── _agents/             fresh-reviewer.md
├── templates/               what aiwf init writes (aiwf.yaml, ARCHITECTURE.md, CODEOWNERS, docs-check.yml),
│                            user-config.yaml, workspace-CLAUDE.md
├── INSTALL.md               the setup guide an agent follows
├── CHANGELOG.md
└── docs/                    REFERENCE.md, DESIGN.md, docs-repo-setup.md
```

**Commands:** `aiwf init [docs] | --user`, `aiwf update`, `aiwf doctor [docs]`, `aiwf validate [docs]`, `aiwf sync [docs]`, `aiwf hash prd|spec`, `aiwf citations`, `aiwf drift <KEY>`, `aiwf issue …` (alias `aiwf jira`), and `aiwf guard <policy>` (the hook).

### Folder layout

Everything one project's workflow uses sits under one folder, apart from development work:

```
~/projects/pandyt/
├── ai-workflow/            the tool's source; no project data
├── workflow/<project>/
│   ├── specs/              the project's docs repo (ting: the ting-docs repo)
│   └── workspace/          agent-only clones, written only by sync
└── <client>/               development clones, dumps, documents (e.g. edine/)
```

Nothing depends on these paths: every command takes the docs repo's path, and `workspace:` in `aiwf.yaml` (or `workspaces:` in the personal config) says where the clones go.

### Project docs repo (e.g. `~/projects/pandyt/workflow/ting/docs`, git on `main`)

| Path | Purpose |
|---|---|
| `aiwf.yaml` | Project id, workspace default, `docs.baseBranch`, repos (canonical remote, base branch, role, language), layers (repos, contract format, surface, labels), the issue tracker (`tracker:` by `kind`: jira, kan, linear, github or none; or the legacy `jira:`), access rules (`deny` patterns with `!` exceptions, and what `sandbox:` opens) |
| `ARCHITECTURE.md` | The architecture map's **core**, read every session: how to use the map, what the product is, **Hard rules**, **Money**, **Data model and ownership**, **How services communicate**, **Clients**, **Where things live**, **Known contradictions**. Skills find sections by heading. A `mappedAt` header pins the commits it was mapped at |
| `architecture/*.md` | Detail the core points to, read when a change touches that area (Ting: money, data, comms, clients, identity, infra, recipes, plus a dated release-status file). Facts cite `repo/path`; Confluence-only or inferred facts are marked; lists a repo owns are pointed to, not copied |
| `prds/<area>/prd.md` | One PRD per feature area, amended over time |
| `prds/<area>/inputs/` | Source text (tickets, notes) and evidence notes |
| `specs/<KEY>-<slug>/spec.md` | A spec or bug spec (`kind: feature` or `kind: bug`) |
| `specs/<KEY>-<slug>/notes/` | The spec's evidence notes |
| `specs/<KEY>-<slug>/tickets/NN-<slug>.md` | One ticket per file, with a YAML header |
| `.github/CODEOWNERS`, branch protection, `.github/workflows/docs-check.yml` | Approval enforcement (`docs/docs-repo-setup.md`) |

The docs repo can live anywhere. Every command takes its path.

### Agent workspace (`~/projects/pandyt/workflow/<project>/workspace/` for Ting)

- **Clean clones** of every repo in `aiwf.yaml`, used only by the agent.
- **`aiwf sync`** maintains them:
  - It only ever clones, fetches or fast-forwards, under a lock. It fetches **every** branch with `--prune`, so skills read other branches as `origin/<branch>` (`branches.md`) while the checkout, the index and the pins stay on the base branch.
  - It skips any clone with local changes, on another branch, with another origin, or that can't fast-forward, and exits 1.
  - It follows a base-branch change only when nothing can be lost.
  - It indexes with CodeGraph: `init` on first clone, `sync` when HEAD moved, and a retry for any clone with no index. `/.codegraph/` is appended to each clone's `.git/info/exclude`.
  - It records synced repos (branch, commit) and skipped repos (reason) in `.aiwf/state.json`.
- **Sync also rewrites these files** on every run, after the repos:
  - **`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`:** tier routing, read-only rules, docs repo git/PR ownership, missing-repo handling, `codegraph explore -p <repo>` usage, and the repo and layer tables.
  - **`.claude/settings.json`, `.gemini/settings.json`, `.agents/hooks.json`:** Claude Code gets the OS-enforced **sandbox** (bubblewrap and socat on Linux, Seatbelt on macOS), and all three get the multi-agent `aiwf guard` pre-tool hook (covering shell commands, plus file read/write path checks in Gemini CLI and Antigravity):
    - writes are allowed in the workspace and docs repo, but not to any code repo entry except `.codegraph/`, and not to anything sync owns (`.aiwf/`, `.claude/`, `CLAUDE.md`, `aiwf.yaml`);
    - reads are denied for secret files found in the clones, and for `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh` and `~/.config/aiwf`;
    - network is allowed only to the active issue tracker's API host;
    - there's no unsandboxed fallback and no bypass mode, except the six exact `aiwf docs <sync|fetch|pull|push|pr|pr-view> <policy>` commands (which trust only write-locked config/policy and run git with hooks off).

    Permission deny rules repeat these limits for Claude's Read and Edit tools (and keep `.codegraph/` writable, since Claude Code adds Edit denials to the sandbox's). The `aiwf guard` hook is **advisory only** and auto-approves the workflow's own commands, including safe local docs git (`switch`, `branch -d`, `add`, `commit`, `merge`, non-destructive `stash`) and the six `aiwf docs` calls. Skills run `/workspace-sync` (`aiwf docs sync <policy>`) directly at the start of every session, syncing both code clones and the docs repo's remote branches.
  - **`.agents/skills/`**, **`.claude/skills/`**, and **`.claude/agents/`:** the skills (portable cross-agent copy + Claude Code copy) and the `fresh-reviewer` agent (also in `.aiwf/reference/fresh-reviewer.md`). Sync removes skills it installed earlier that are no longer shipped, and never touches hand-added ones.
  - **`.aiwf/reference/`:** the shared reference. `tracker.md` is rendered for the project's tracker; with none on, it's the offline variant.
- Personal notes go in `CLAUDE.local.md`, which sync never touches.

**Git safety:** values from config are typed (`BranchName`, `RemoteUrl` reject a leading `-`) and passed after `--`/`--end-of-options`. SSH runs in batch mode unless the person configured their own SSH command.

### Personal config (`~/.config/aiwf/config.yaml`, never committed)

- `remoteRewrites`: prefix rewrites for SSH aliases or HTTPS; the longest match wins.
- `workspaces: { <project>: <path> }`: where this person keeps a workspace.
- `jira.email`: the Jira login. Tokens go in the environment (`$AIWF_JIRA_TOKEN`, `$AIWF_KAN_TOKEN`, `$AIWF_LINEAR_TOKEN`, `$AIWF_GITHUB_TOKEN`), never in this file.

## Skills

All five authoring skills (`/prd`, `/spec`, `/bug-spec`, `/tickets`, `/amend`) are started by the engineer (`disable-model-invocation`), so they cost no always-loaded context. They share `documents.md` (tiers, conventions, chain, ids, pins), `question-rounds.md`, `fresh-review.md` and `tracker.md`.

| Skill | Output | Ends with |
|---|---|---|
| `/prd` | A new or amended area PRD, plus source and evidence inputs | Citations clean; fresh review clean; `aiwf validate` 0 errors; tracker update or to-do |
| `/spec` | `specs/<KEY>-<slug>/spec.md` with contracts per touched layer, BR-tagged scenarios, repo pins and BR hash pins, plus an evidence note | Same |
| `/bug-spec` | A bug spec: symptom, evidenced root cause, intended BR, fix per layer, a regression test failing today, damaged data | Same |
| `/tickets` | Ticket files: one per repo per layer (contract copied verbatim), plus the QA ticket; or an update of existing ones | Drift checked; agreed split; `specHash` pinned; fresh review clean; 0 errors |
| `/amend` | An approved spec changed during the build: an `Amendment:` Decision, the changed sections, and every affected ticket updated | Citations clean; fresh review clean; 0 errors and no stale pins; built tickets named for reopening |
| `/workspace-sync` | A request to the engineer to run `! aiwf sync` | A status table, with skipped repos explained |
| `/ask` | A cited answer in chat, on the base branch or any other (`branches.md`); no document | Every claim cited, marked inferred, or marked not found; an `ARCHITECTURE.md` correction offered when the answer shows one is needed; `/prd` or `/bug-spec` named as the next move when the conversation turns into work |

**Question rounds:** every question carries a recommended answer worded so "yes" accepts it. The agent finds facts itself and puts decisions to the engineer. It treats the source ticket as a claim to test, not a specification. The rounds are done when the decision tree's frontier is empty.

**Fresh review:** the skill hands the document's **path** (never a summary) to a new `fresh-reviewer` agent with read-only tools. Findings use shared severity rules; the author fixes and a new agent reviews again, at most 3 rounds. An open question with an owner isn't a finding.

## Templates

**PRD** (business language only):
1. Problem and goal
2. Who is affected
3. Current behaviour, linking the evidence note
4. Requirements (`### BR-n`, each with a worked-examples table)
5. Edge cases and conflicts
6. Success metrics
7. Out of scope
8. Open questions (`- **Q-n** (owner: …, blocks: BR-n): …`, or `- None`)
9. Decisions (`- **D-n** (date, who)`)
10. Amendments

**Spec:**
- **Header:** `key`, `status`, `kind`, `size` (`lite` | `full`), `prd: { area, brs: { BR-n: <hash> } }` or `prdOverride`, `deferredBrs`, and `repos: { <repo>: { branch, commit } }`.
- **Body:** Summary, PRD coverage, Out of scope, Contracts (`### <layer-id>` per layer, in that layer's `contract` format), Rollout, Scenarios (`### S-n: name (BR-x)`), Open questions, Decisions.

**Ticket:**
- **Header:** `title` (`<surface> <Area> – <what>`), `layer`, `repo`, `type`, `labels`, `brs`, `scenarios`, `blockedBy`, `specHash`, `issueKey` (formerly `jiraKey`, still read).
- **Body:** Description; Contract (`### What this ticket implements`, copied verbatim from the spec's layer section, and what it relies on); Acceptance Criteria; Tests.

## Issue tracker

Chosen by `tracker:` in `aiwf.yaml` (`kind: jira | kan | linear | github | none`, each with `enabled`), or the legacy `jira:` block. Two traits keep the rest of aiwf backend-blind: `TrackerBackend` (config only: name, key style, sandbox hosts, the skills' wording) and `IssueTracker` (the connected client). See `docs/REFERENCE.md` § Issue trackers.

- **On:** `aiwf issue` reads issues and posts comments, transitions (the project's clarification status, list, state or label) and creates as the engineer. Each write's exact text is shown and agreed first, and the guard never auto-approves a write.
- **Off** (Ting, for now):
  - nothing touches a tracker, and `aiwf issue` refuses to run;
  - the skills take pasted ticket text, and use `DRAFT-n` keys when there's no ticket;
  - each session ends with a **tracker to-do** list for the engineer;
  - tickets stay markdown files.
- **Deferred:** pushing ticket files to the tracker (Epic, Tasks, "Blocks" links, writing `issueKey` back).

## Docs store

Chosen by `docs.store` in `aiwf.yaml`: `git` (the default: the docs repo, approval by a reviewed merge), `local` (plain local folder, no git or remote sync, in-tree approval), or a remote store — `kan`, `kan-documents`, `jira`, `confluence`, `linear` or `github` (each document a card, Kan document, issue or page; approval by a reviewer's label, or, for Kan documents, a reviewer saving `status: approved`, checked against the document's revisions). One trait, `DocsBackend` (list, fetch, create, update, mark_draft, comment, approval_problem, doctor, link), keeps pull, publish, conflict detection and the approval gate in `docs_store/mod.rs` backend-blind. The local folder stays the working copy every other command reads, so validation, hashes, citations and drift need no git; `.aiwf/<store>-docs-state.json` and `.aiwf/approved/` record what the remote store approved, and `aiwf validate` compares approved documents against them. A store that versions its records (Kan documents) also gets the version last pulled as the base of each update, so its own optimistic concurrency refuses a stale write. Any docs store pairs freely with any issue tracker. See `docs/REFERENCE.md` § Docs stores.

## Build status

| Step | Status |
|---|---|
| 0. Prerequisites: docs repo as git on `main`, first commit | done; **no remote or branch protection yet** |
| 1. Foundation: schemas, `aiwf validate` | done |
| 2. Workspace: sync, sandbox, CodeGraph, personal config, doctor | done |
| 3. Architecture map for Ting: `ARCHITECTURE.md` core + `architecture/` detail, `mappedAt` pinned, citations clean | done (awaiting review) |
| 4. `/prd`, `/spec`, `/bug-spec`, templates, reviews, shared reference, fresh-reviewer agent | done |
| 5. Gates (tiers, in-tree approval, hash pins, scoped questions) and the CI check | done |
| 6. `/tickets`, `aiwf drift`, `aiwf citations`, contract-copy gate | done |
| 7. First real run: "Boost driver earnings after 6:00 PM" through `/prd` → `/spec` → `/tickets`, then a review | **next** |
| 8. Later: tracker push, prebuilt binaries, Slack entry point, second project | planned |

## Open checks

- **One cross-repo index:** can CodeGraph index the whole workspace as one graph across TypeScript, Dart and Go? Today each repo has its own index.
