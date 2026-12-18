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

You'll be asked to:
- log in to your coding agent (Claude Code, Gemini CLI, Antigravity, Codex…) and `gh`, if you haven't;
- add an SSH key to your GitHub account, if you don't have one there;
- run the commands that ask for a password or a login, in a terminal window of your own;
- ask Vinuka for access to `ai-workflow`, and your project lead for the project's repos;
- approve each git commit, and anything the agent creates on GitHub for you.

Prefer to do it yourself? See [Manual setup](#manual-setup).

## How it fits together

```
~/projects/pandyt/workflow/<project>/
├── docs/        the docs repo: a git repo the team shares
│                aiwf.yaml · ARCHITECTURE.md · prds/ · specs/ (specs hold their tickets)
└── workspace/   made by `aiwf sync`: read-only copies of every code repo, plus the skills
                 → you start your coding agent here
```

- **The docs repo** is where the documents live. The agent branches, commits, pushes and opens PRs **here** for you; a document counts as approved once a teammate reviews and merges it.
  - **Or a Kan board** (`docs.store: kan`): then `docs/` is a plain folder, not a git repo. Each document is a card; the agent pulls and publishes them (`aiwf docs pull`, `aiwf docs publish`), and a teammate approves a document by applying the approval label to its card. See the [reference](docs/REFERENCE.md#docs-stores).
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
3. **Review and merge:** a teammate reviews the PR that the agent opened, and merging approves it. (With the Kan docs store: a teammate reviews the cards and applies the approval label; the agent's next `aiwf docs pull` records it.)

Good to know:
- **The agent handles all routine docs-repo git and PR work for you** without prompting: syncing the workspace, fetching `main`, creating/switching/cleaning up merged branches, stashing WIP when you context-switch, merging `origin/main` (including renumbering colliding `BR-n` ids), committing, pushing, opening/updating GitHub PRs (with `gh`), and reading PR review comments. It never commits or pushes directly to `main`, never force-pushes, and never discards work. Code repos stay strictly read-only. Jira writes and anything unusual still ask.
- **Want automatic PR creation and comment reading?** Make sure GitHub CLI (`gh`) is installed and signed in (`gh auth login`; `aiwf doctor` checks this). Without `gh`, the agent still pushes and prints GitHub's create-PR link.
- **Missing or new repo during a session?** `aiwf.yaml` stays write-locked so the agent can't weaken the sandbox or deny rules, but when a needed repo isn't in `aiwf.yaml` yet (or needs to be created on GitHub), the agent proposes `aiwf repo add` or `aiwf repo create` and asks you to approve it — creating/adding the repo, validating, cloning and indexing it in one step.
- **The build shows the spec is wrong?** Don't let the code drift from it: run `/amend <KEY>` and link the docs PR it opens from your code PR.
- **Small change?** Each skill first sizes the work. A one-repo change of a day or less needs no documents: you build it from the ticket.

## Commands

You run four commands; the skills run the rest.

```sh
aiwf doctor     # is everything set up? Inside a docs repo it checks that project too. Says how to fix each problem
aiwf sync       # refresh the workspace: pull every repo, re-index, reinstall the skills (skills usually run it for you)
aiwf update     # install the newest aiwf; afterwards, run `aiwf sync` in each docs repo
aiwf init       # set up a new project's docs repo; run it again after an update to refresh the CI check
                # (`aiwf init --docs-store kan` for documents on a Kan board: no git, CI or CODEOWNERS)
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
| **Approved** | `status: approved`, merged into the docs repo's main branch after review |

## More

- [docs/REFERENCE.md](docs/REFERENCE.md): every command, what `aiwf validate` checks, sync, the workspace sandbox, personal settings, releasing and developing aiwf
- [docs/docs-repo-setup.md](docs/docs-repo-setup.md): putting a new docs repo on GitHub, with its CI check and branch protection
- [docs/DESIGN.md](docs/DESIGN.md): why it works the way it does
- [CHANGELOG.md](CHANGELOG.md)
