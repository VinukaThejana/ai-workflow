# aiwf

aiwf turns a business requirement into a **PRD**, then a **technical spec**, then **tickets** that developers can build and test independently. Any coding agent (Claude Code, Gemini CLI, Antigravity, Codex, Cursor, OpenCode…) does the drafting: it reads your code, asks you the questions that matter, and cites the code for every claim. aiwf's checks keep the documents honest, so nothing is approved with open questions and no ticket drifts from its spec.

## Set it up with your agent

The quickest way: paste this into your coding agent, in any folder. The agent installs everything, asks whether you're **joining** a project or **starting** one, and stops for the few steps only you can do.

```text
Set up aiwf for me by following its install guide. Get the guide with:
  GIT_SSH_COMMAND='ssh -o StrictHostKeyChecking=accept-new -o BatchMode=yes' git clone --depth 1 git@github.com:VinukaThejana/ai-workflow.git ~/.cache/aiwf-install
(if that folder already exists, run `git -C ~/.cache/aiwf-install pull` instead), then read
~/.cache/aiwf-install/INSTALL.md and follow it step by step. If git is missing on macOS, have me
run `xcode-select --install` first. If the clone fails, first help me get SSH access to GitHub:
I may need an SSH key on my GitHub account, and Vinuka has to give my account access to the repo.
Ask me whenever a step needs me.
```

**For Claude Duet and cloud sessions**, aiwf goes into a cloud environment instead, once. At [claude.ai/code](https://claude.ai/code), open **New environment**, select **Set up with Claude**, attach the `ai-workflow` repo if you can (it's private), and send this:

```text
Set up this cloud environment for aiwf: https://github.com/VinukaThejana/ai-workflow
Read docs/cloud.md in that repo and follow "Set it up". Install the newest vX.Y.Z release
(0.11.0 or later) in the environment's setup script, not just in this session. Ask me which
project it's for, and which hosts and tokens its issue tracker and docs store need. Never ask me
to paste a token into the chat.
```

Check the setup script on the card Claude shows and accept it, then start a **new** session in that environment with the project's repos attached. To do it by hand, or if Claude can't read the repo, see [docs/cloud.md](docs/cloud.md).

**Want a specific combination of docs store and issue tracker?** Just add one sentence to the first prompt — the agent reads `INSTALL.md` and configures it for you:
- *"Store docs on Kan and tickets in Jira."* (`docs.store: kan` + `tracker.kind: jira`)
- *"Put both docs and tickets on Kan."* (`docs.store: kan` + `tracker.kind: kan`)
- *"Keep docs as Kan Project Documents and tickets on Kan."* (`docs.store: kan-documents` + `tracker.kind: kan`)
- *"Put both docs and tickets in Jira."* (`docs.store: jira` + `tracker.kind: jira`)
- *"Store docs in Confluence and tickets in Jira."* (`docs.store: confluence` + `tracker.kind: jira`)
- *"Keep everything on GitHub."* (`docs.store: git` or `github` + `tracker.kind: github`)
- *"Keep everything local — no external tracker or remote docs."* (`docs.store: local` + `tracker.kind: none`)

You'll be asked to:
- log in to your coding agent (Claude Code, Gemini CLI, Antigravity, Codex…) and `gh`, if you haven't;
- add an SSH key to your GitHub account, if you don't have one there;
- run the commands that ask for a password or a login (and export any platform API tokens in your shell profile), in a terminal window of your own;
- ask Vinuka for access to `ai-workflow`, and your project lead for the project's repos;
- approve each git commit, remote publish, and anything the agent creates on GitHub or your tracker for you.

Prefer to do it yourself? See [Manual setup](#manual-setup).

## Pluggable docs stores & issue trackers

Documents (`docs.store`) and tickets (`tracker.kind`) are completely independent — mix and match any docs store with any issue tracker in `aiwf.yaml`:

| Layer | Supported backends | How it works |
|---|---|---|
| **Docs store** (`docs.store`) | **`git`** *(default)*, **`local`**, **`kan`**, **`kan-documents`**, **`jira`**, **`confluence`**, **`linear`**, **`github`** | `git` uses branches + reviewed PRs; `local` keeps plain markdown locally (no git/PRs); remote stores sync each file via `aiwf docs pull` / `publish`: as a card/issue/page approved by a reviewer label (`kan`, `jira`, `confluence`, `linear`, `github`), or as a versioned Kan Project Document a reviewer approves by saving `status: approved` (`kan-documents`) |
| **Issue tracker** (`tracker.kind`) | **`jira`**, **`kan`**, **`linear`**, **`github`**, **`none`** *(default)* | Skills read and update tickets through `aiwf issue` (asking before every write), or use `DRAFT-n` keys and a tracker to-do list when `none` |

Popular combinations:
- **Kan docs + Jira tickets** (`docs.store: kan` + `tracker.kind: jira`) — lightweight visual doc review on Kan while keeping Jira for engineering tickets
- **Both on Kan** (`docs.store: kan` + `tracker.kind: kan`) — single `$AIWF_KAN_TOKEN`, no docs git repo
- **Kan Project Documents + Kan tickets** (`docs.store: kan-documents` + `tracker.kind: kan`) — documents with full revision history and diffs, linked from their spec and ticket cards
- **Both on Jira** (`docs.store: jira` + `tracker.kind: jira`) — docs stored as `aiwf-doc`-labeled Jira issues alongside sprint tickets
- **Confluence docs + Jira tickets** (`docs.store: confluence` + `tracker.kind: jira`) — docs as Confluence pages, tickets in Jira, sharing one Atlassian site & token
- **Both on Linear** (`docs.store: linear` + `tracker.kind: linear`) — docs as `aiwf-doc`-labeled Linear issues, tickets in the same or another team
- **All GitHub** (`docs.store: git` + `tracker.kind: github`, or `docs.store: github` + `tracker.kind: github`) — docs via GitHub PRs or GitHub Issues, tickets in GitHub Issues
- **All local** (`docs.store: local` + `tracker.kind: none`) — zero external platforms or git ceremony; full validation, citations and drift still apply

See [docs/REFERENCE.md](docs/REFERENCE.md#docs-stores) and [docs/REFERENCE.md](docs/REFERENCE.md#issue-trackers) for every field and token.

## How it fits together

```
~/projects/pandyt/workflow/<project>/
├── docs/        the docs repo: a git repo the team shares
│                aiwf.yaml · ARCHITECTURE.md · prds/ · specs/ (specs hold their tickets)
└── workspace/   made by `aiwf sync`: read-only copies of every code repo, plus the skills
                 → you start your coding agent here
```

- **The docs folder** is where the documents live:
  - **Git (`docs.store: git`, default):** a shared git repo; the agent branches, commits, pushes and opens PRs here for you, and a reviewed merge approves a document.
  - **Remote store (`docs.store: kan | kan-documents | jira | confluence | linear | github`):** `docs/` is a plain working folder, not a git repo. Each document is a card, Kan document, issue, or page; the agent pulls and publishes them (`aiwf docs pull`, `aiwf docs publish`), and a teammate approves a document by applying `approvedLabel` (or, for Kan documents, by saving it in Kan with `status: approved`). See the [reference](docs/REFERENCE.md#docs-stores).
  - **Local folder (`docs.store: local`):** a plain folder with no git repo or remote sync; you approve documents directly in chat (`status: approved`).
- **The workspace** is for the agent. It reads the code there, but it writes only into the docs repo. Never work in it yourself; `aiwf sync` refreshes it.
- **The skills** (`/ask`, `/prd`, `/spec`, `/bug-spec`, `/tickets`, `/amend`) are installed into both `.agents/skills/` (Gemini CLI, Antigravity, Codex, Cursor, OpenCode…) and `.claude/skills/` (Claude Code), along with `AGENTS.md`, `GEMINI.md` and `CLAUDE.md`. They exist only in the workspace.

## Daily use

1. **Open your coding agent in the workspace:** the folder `aiwf sync` printed, usually `cd ~/projects/pandyt/workflow/<project>/workspace` and start `claude`, `gemini`, `agy`, `codex`, etc.
2. **Work with the skills:**

   | You want to… | Type | You get |
   |---|---|---|
   | understand how something works today, on any branch | `/ask how are rider payouts calculated?` | an answer with code references, in chat (and an automatic map-fix PR if `ARCHITECTURE.md` needs a correction) |
   | record a new requirement (paste the ticket, or just describe it) | `/prd` | a PRD in `prds/<area>/prd.md` on a fresh branch |
   | design how to build an approved PRD | `/spec AC-12` | a spec in `specs/AC-12-…/spec.md` |
   | specify a bug fix | `/bug-spec AC-15` | a bug spec with the root cause and a failing test |
   | split an approved spec into work | `/tickets AC-12` | one ticket per repo, plus a QA ticket, and a ready-for-review PR |
   | change an approved spec because the build showed it must differ | `/amend AC-12 the boost needs a cap field because…` | the spec change as a Decision, carried into every affected ticket, and an amendment PR |

   Each skill asks you questions in rounds, each with a recommended answer; reply "yes" to accept it. It ends with a fresh-eyes review and opens/updates the docs PR for you. No ticket yet? It uses a `DRAFT-1`-style key. The project's issue tracker (Jira, Kan, Linear, GitHub Issues, or none) is set in `aiwf.yaml`'s `tracker:` block; the skills read and update it with `aiwf issue`, and ask you before every write. You can also ask the agent in plain chat to *"address the PR review comments"*, *"update from main"* / *"merge with `<teammate>`'s branch"*, *"switch to `<other feature>`"*, or *"add/create repo `<owner>/<repo>`"*.
3. **Review and approve:** in a git docs repo, a teammate reviews and merges the PR that the agent opened. With a remote docs store (`kan`, `jira`, `confluence`, `linear`, `github`), a teammate reviews the cards/issues/pages and applies the approval label; with `kan-documents`, a teammate edits the document in Kan and saves `status: approved`. Either way, the agent's next `aiwf docs pull` records it. With `docs.store: local`, you approve directly in chat.

Good to know:
- **The agent handles all routine docs plumbing for you** without prompting: syncing the workspace, fetching `main`, creating/switching/cleaning up merged branches, stashing WIP when you context-switch, merging `origin/main` (including renumbering colliding `BR-n` ids), committing, pushing, opening/updating GitHub PRs (with `gh`), and reading PR review comments — or pulling remote docs in non-git stores. It never commits or pushes directly to `main`, never force-pushes, and never discards work. Code repos stay strictly read-only. Tracker writes, remote docs publishes, and anything unusual still ask.
- **Want automatic PR creation and comment reading?** Make sure GitHub CLI (`gh`) is installed and signed in (`gh auth login`; `aiwf doctor` checks this). Without `gh`, the agent still pushes and prints GitHub's create-PR link.
- **Missing or new repo during a session?** `aiwf.yaml` stays write-locked so the agent can't weaken the sandbox or deny rules, but when a needed repo isn't in `aiwf.yaml` yet (or needs to be created on GitHub), the agent proposes `aiwf repo add` or `aiwf repo create` and asks you to approve it — creating/adding the repo, validating, cloning and indexing it in one step.
- **Want to change what the agent may read, reach or run?** Start your agent in the docs folder and ask it to *"run `git -C ~/.cache/aiwf-install pull`, then review the access rules, following §2c of ~/.cache/aiwf-install/INSTALL.md"*. It scans the repos, proposes rules with a reason for each, and applies the ones you pick.
- **Away from your machine?** aiwf also runs in Claude Code cloud sessions, including the ones Claude Duet starts: see [docs/cloud.md](docs/cloud.md).
- **The build shows the spec is wrong?** Don't let the code drift from it: run `/amend <KEY>` and link the docs PR it opens from your code PR.
- **Small change?** Each skill first sizes the work. A one-repo change of a day or less needs no documents: you build it from the ticket.

## Commands

You run four commands; the skills run the rest.

```sh
aiwf doctor     # is everything set up? Inside a docs repo it checks that project too. Says how to fix each problem
aiwf sync       # refresh the workspace: pull every repo, re-index, reinstall the skills (skills usually run it for you)
aiwf update     # install the newest aiwf; afterwards, run `aiwf sync` in each docs repo
aiwf init       # set up a new project's docs repo; run it again after an update to refresh the CI check
                # (`aiwf init --docs-store local|kan|kan-documents|jira|confluence|linear|github` for non-git docs stores)
```

`doctor`, `sync` and `init` work on the docs repo you're in, or take its path: `aiwf sync ~/projects/pandyt/workflow/ting/docs`. `aiwf <command> --help` has examples. The full list is in the [reference](docs/REFERENCE.md#commands).

## Manual setup

**What you need:**
- a C compiler and git: on macOS, `xcode-select --install`; on Linux, your distro's `build-essential` or `base-devel`, and `git`;
- an SSH key on your GitHub account (`ssh -T git@github.com` greets you by name), with access to `VinukaThejana/ai-workflow` and your project's repos;
- [Rust](https://rustup.rs), a coding agent ([Claude Code](https://code.claude.com/docs/en/setup), Gemini CLI, Antigravity, Codex, Cursor, OpenCode…), [CodeGraph](https://github.com/colbymchenry/codegraph) (then run `codegraph telemetry off`) and [GitHub CLI (`gh`)](https://cli.github.com) (then run `gh auth login`, so the agent can open/read docs PRs and create repos when you approve it);
- on Linux, for a project with the sandbox on: `bubblewrap` and `socat`.

**Install aiwf** (Rust 1.88 or newer), replacing `vX.Y.Z` with the newest tag on GitHub:
```sh
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --locked --git ssh://git@github.com/VinukaThejana/ai-workflow.git --tag vX.Y.Z aiwf
aiwf doctor
```

**Joining a project:**
```sh
git clone <docs repo SSH URL> ~/projects/pandyt/workflow/<project>/docs
cd ~/projects/pandyt/workflow/<project>/docs
aiwf doctor     # fix each `fail` line it reports
aiwf sync       # prints the workspace folder to open
```

**Starting a project:** it takes decisions (which repos, which layers) and a first architecture map, so follow [INSTALL.md §2b](INSTALL.md#2b-starting-a-new-project) by hand or with your agent. It begins:
```sh
mkdir -p ~/projects/pandyt/workflow/<project>/docs && cd $_
git init -b main && aiwf init
```

**Reaching GitHub through an SSH alias** (a `Host github.com-work` entry in `~/.ssh/config`)? Use the alias host in the URLs above, then run `aiwf init --user` and add `remoteRewrites` to the file it writes.

## Updating

```sh
aiwf update     # installs the newest release
aiwf sync       # in each docs repo, so its workspace gets the new skills
```

`aiwf doctor` and `aiwf sync` tell you when a release is out. If a project needs a newer aiwf than you have, every command says so. What changed, and anything you must do, is in the [changelog](CHANGELOG.md).

## Words you'll see

| Word | Meaning |
|---|---|
| **PRD** | Product requirements document: *what* the business wants, in plain language. One per feature area (`prds/<area>/prd.md`), amended over time |
| **BR-n** | One business requirement in a PRD, with worked examples. Ids never change |
| **Spec** | *How* to build it: one contract per layer, plus scenarios that prove each BR |
| **Layer** | A kind of contract, set in `aiwf.yaml`: database, API, mobile app… Each ticket belongs to one layer |
| **Ticket** | One repo's share of a spec, with its contract copied in, so a developer needs nothing else |
| **Key** | The tracker key a document is filed under (`AC-12` in Jira or Linear, `GH-12` in GitHub Issues, a Kan card key like `BET-12` or card id like `u53izm228xhr`), or `DRAFT-n` before there is one |
| **Tier** | The size of a change: **0** (no documents), **Lite** (small spec, at most two tickets) or **Full** |
| **Architecture map** | `ARCHITECTURE.md` (+ `architecture/`): how the project fits together, with its hard rules. The skills read it first |
| **Pin** | A spec records the commits and requirement text it was written from, so aiwf can tell when either changes |
| **Approved** | `status: approved` — merged into `baseBranch` after PR review (`git`), approved via `approvedLabel` by a reviewer (`kan`/`jira`/`confluence`/`linear`/`github`), saved as `status: approved` in Kan by a reviewer (`kan-documents`), or approved in-tree (`local`) |

## More

- [docs/REFERENCE.md](docs/REFERENCE.md): every command, what `aiwf validate` checks, sync, the workspace sandbox, personal settings, releasing and developing aiwf
- [docs/cloud.md](docs/cloud.md): using aiwf from Claude Duet and Claude Code cloud sessions
- [docs/docs-repo-setup.md](docs/docs-repo-setup.md): putting a new docs repo on GitHub, with its CI check and branch protection
- [docs/DESIGN.md](docs/DESIGN.md): why it works the way it does
- [CHANGELOG.md](CHANGELOG.md)
