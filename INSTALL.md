# Installing aiwf: a guide for agents

You're setting up `aiwf` on a person's machine. Work through the steps in order. Each step ends on a **Done when**; don't move on until it holds. Steps marked **Person** need something only they can do: tell them exactly what to do, wait for their reply, then verify it yourself.

**Ground rules**
- Run the commands yourself. Hand the person only the **Person** steps.
- A command that asks for input (a `sudo` password, a passphrase, a browser login) or opens a window is a **Person** step: give them the exact command to run **in a separate terminal window**, and wait. The `!` prefix in Claude Code can't answer prompts.
- Ask before every git write, every file deletion, and before creating anything on GitHub.
- Leave `.env*` files, keys, tokens and credential pages unread. Secrets the person sets go in their own shell profile, never in a file you write.
- `aiwf doctor` is the source of truth. A `fail` line names its own fix: apply it and run doctor again.

Paths below use the standard layout: `~/projects/pandyt/workflow/<project>/docs` for a project's **docs repo** (`aiwf.yaml`, `ARCHITECTURE.md`, `prds/`, `specs/`), and `~/projects/pandyt/workflow/<project>/workspace` for its agent workspace. This guide sits in a clone of ai-workflow at `~/.cache/aiwf-install`; the other files it names are there too.

## 0. Which case

Ask the person one question (unless they already told you in their prompt): are they **joining** a project that already has a docs repo / `aiwf.yaml`, or **starting** a new one?
- **Honor any platforms they already named.** If the person asked for a specific combination — e.g. *"Kan for docs and Jira for tickets"*, *"both on Kan"*, *"Kan Project Documents for docs"*, *"both on Jira"*, *"Confluence for docs and Jira for tickets"*, *"all GitHub"*, *"both on Linear"*, or *"all local"* — treat those choices as already made and confirm them in §2b instead of asking from scratch.
- **Joining:** also ask for the docs repo's SSH URL (or their shared `aiwf.yaml` if docs live in Kan (cards or Project Documents), Jira, Confluence, Linear, GitHub Issues or locally), the project's name, and whether the project lead has given them access to its repos.
- **Starting:** the project's decisions come in §2b.
- **Reviewing the access rules** of a project that's already set up: go straight to §2c.
- **Using aiwf from Claude Duet or a Claude Code cloud session:** go straight to §2d. Nothing is installed on the person's machine for it.

- **Done when** you know the case, and for joining, where the docs repo / `aiwf.yaml` comes from.

## 1. The machine (once per person)

1. **Build tools and git.** Check `git --version` and `cc --version`.
   - macOS: **Person:** `xcode-select --install`, then accept the dialog. It provides both.
   - Linux, **Person:** one of `sudo apt install build-essential git`, `sudo dnf install gcc git`, `sudo pacman -S base-devel git`.
   - **Done when** both print a version.

2. **SSH access to GitHub.** Run `ssh -T -o StrictHostKeyChecking=accept-new -o BatchMode=yes git@github.com`. It exits 1 even on success; read its output.
   - `Hi <name>! You've successfully authenticated`: done. Check the host key you just accepted is GitHub's: every fingerprint `ssh-keygen -lF github.com` lists must be one GitHub publishes: `SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU` (ED25519), `SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM` (ECDSA) or `SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s` (RSA). If one isn't, stop and tell the person.
   - `Permission denied (publickey)`: either they have no key on GitHub, or their key has a passphrase that no SSH agent holds. **Person:** if `~/.ssh/id_ed25519` doesn't exist, create it with `ssh-keygen -t ed25519` (they choose the passphrase), and add the contents of `~/.ssh/id_ed25519.pub` at https://github.com/settings/ssh/new. Then load it once: `ssh-add --apple-use-keychain ~/.ssh/id_ed25519` on macOS (the keychain keeps it across restarts), `ssh-add ~/.ssh/id_ed25519` on Linux. Retry.
   - If they reach GitHub through an SSH host alias (a `Host github.com-work` entry in `~/.ssh/config`), use that host instead of `github.com` in every URL in this guide, and note it for step 6.
   - **Done when** GitHub greets them by name.

3. **Access to the repos.** Run `git ls-remote git@github.com:VinukaThejana/ai-workflow.git HEAD`, and for joining, `git ls-remote <docs repo URL> HEAD`.
   - "Repository not found" means no access. **Person:** ask Vinuka for ai-workflow (a collaborator invite, accepted at https://github.com/notifications), or the project lead for the docs repo.
   - **Done when** each prints a commit.

4. **Tools.** Check each with `command -v`, and install only what's missing:
   - Rust 1.88 or newer. If `cargo --version` is older (a distro package often is), or missing, install rustup: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y`, then `. "$HOME/.cargo/env"`. With rustup already there, `rustup update stable`.
   - A coding agent (Claude Code, Gemini CLI, Antigravity, Codex, OpenCode…): you're probably running in one already. Make sure the person is logged in to their preferred agent.
   - CodeGraph: `curl -fsSL https://raw.githubusercontent.com/colbymchenry/codegraph/main/install.sh | sh`, then `codegraph telemetry off`, because it will index client code. It installs into `~/.local/bin`, which isn't on `PATH` everywhere (macOS especially).
   - GitHub CLI (`gh`), so the agent can open/update docs PRs, read PR review comments, and create new repos when you approve it: on macOS, `brew install gh`; on Linux, see https://cli.github.com. Then check `gh auth status`; if logged out, **Person:** run `gh auth login` in their own terminal window.

   New tools must be on `PATH` in the person's own shells, not just yours: check with `$SHELL -ilc 'command -v cargo codegraph gh'`. If one is missing there, ask, then add the folder (`~/.cargo/bin` or `~/.local/bin`) to their shell profile (`~/.zshrc` or `~/.bashrc`) with `export PATH="$HOME/.local/bin:$PATH"`.
   - **Done when** `$SHELL -ilc 'cargo --version && codegraph --version'` prints both, cargo is 1.88 or newer, and `gh auth status` succeeds (or the person chose to skip `gh` and open PRs from push links).

5. **Install aiwf**, at the newest release:
   ```sh
   git ls-remote --tags --refs ssh://git@github.com/VinukaThejana/ai-workflow.git | sed 's|.*refs/tags/||' | sort -V | tail -1
   CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --locked --git ssh://git@github.com/VinukaThejana/ai-workflow.git --tag <that tag> aiwf
   ```
   If the first command prints nothing, no release is tagged yet: leave out `--tag <that tag>` to install the latest `main`, and tell the person. The build takes a few minutes. `CARGO_NET_GIT_FETCH_WITH_CLI` makes cargo use the person's own git and SSH key, which a private repo needs.
   - **Done when** `$SHELL -ilc 'aiwf --version'` prints a version.

6. **Personal config and credentials, only for the platforms this project uses.** Most people need only what matches their `docs.store` and `tracker.kind`. Mixed setups (e.g. Kan docs + Jira tickets) need the credentials for **both** platforms. Never write secrets into any file you create: **Person** exports tokens in their shell profile (`~/.zshrc` or `~/.bashrc`), in their own terminal window.

   | Platform (as docs store, tracker, or both) | Personal config (`~/.config/aiwf/config.yaml`, via `aiwf init --user`) | Environment variable (**Person** adds to shell profile) |
   |---|---|---|
   | **Jira** | `jira: { email: you@company.com }` | `export AIWF_JIRA_TOKEN=…` (from https://id.atlassian.com/manage-profile/security/api-tokens) |
   | **Confluence** (docs store) | `confluence: { email: … }` (optional if `jira.email` is already set) | `export AIWF_CONFLUENCE_TOKEN=…` (optional if `$AIWF_JIRA_TOKEN` is already set) |
   | **Kan** | none | `export AIWF_KAN_TOKEN=…` (Kan → Settings → API keys) |
   | **Linear** | none | `export AIWF_LINEAR_TOKEN=…` (Linear → Settings → Security & access → API keys) |
   | **GitHub Issues** | none | `export AIWF_GITHUB_TOKEN=…` (outside the sandbox, `gh auth token` is used when unset) |
   | **Git** (docs store) | `remoteRewrites` only if using an SSH host alias (step 2) | none (uses SSH key; `gh auth login` for automatic PRs) |
   | **Local** (docs store) / **none** (tracker) | none | none |

   Also add `workspaces:` to `~/.config/aiwf/config.yaml` only if they want a project's workspace somewhere other than the shared default.
   - **Done when** `aiwf doctor` shows no `fail` line.

## 2a. Joining a project

1. **Get the docs folder**, depending on the project's `docs.store`:
   - **Git docs repo (`store: git`, the default):**
     ```sh
     git clone <docs repo URL> ~/projects/pandyt/workflow/<project>/docs
     cd ~/projects/pandyt/workflow/<project>/docs
     ```
   - **Remote docs store (`store: kan | kan-documents | jira | confluence | linear | github`):** there's nothing to git-clone. Put the team's shared `aiwf.yaml` at `~/projects/pandyt/workflow/<project>/docs/aiwf.yaml` and `cd` there. Make sure the **Person** has set the store's (and tracker's) credentials from §1 step 6 in their own terminal; never paste tokens into chat. `aiwf sync` in step 3 pulls all documents automatically.
   - **Local docs folder (`store: local`):** place the project's docs folder (containing `aiwf.yaml`) at `~/projects/pandyt/workflow/<project>/docs` and `cd` there.
2. **Run `aiwf doctor`** there; inside a docs folder it checks the project too. Fix each `fail` and rerun:
   - "this project needs aiwf X or newer": run `aiwf update`.
   - bubblewrap or socat missing (Linux, sandbox on): **Person:** `sudo apt install bubblewrap socat` (or `dnf`/`pacman`).
   - a repo it can't reach: **Person:** ask the project lead for access, or add a rewrite (§1 step 6).
   - missing token, missing email, or a missing board/list/label/project/space/team/repo for the docs store or tracker: fix the credential (§1 step 6) or **Person:** create the named lists/labels/space/project (or ask the project lead).

   Read every `warn` line to the person: they're true, and some need a decision.
   - **Done when** there are no `fail` lines.
3. **Sync:** `aiwf sync`. It clones every repo into the workspace, indexes it, pulls remote docs if `docs.store` is remote, and installs the skills and safety settings. It ends by printing the workspace folder.
   - **Done when** `aiwf sync` exits 0.
4. **Hand off** (below).

## 2b. Starting a new project

Any **docs store** (`git`, `local`, `kan`, `kan-documents`, `jira`, `confluence`, `linear`, `github`) pairs with any **issue tracker** (`jira`, `kan`, `linear`, `github`, `none`).

### Quick combination guide

Match what the person asked for (or help them pick one):

| What the person wants | `aiwf init` command | `docs:` block | `tracker:` block | Credentials needed |
|---|---|---|---|---|
| **Kan docs + Jira tickets** | `aiwf init --docs-store kan` | `store: kan`, `site` (required), `board`, `lists`, `approvedLabel` | `kind: jira`, `site`, `project`, … | `$AIWF_KAN_TOKEN` + `jira.email` + `$AIWF_JIRA_TOKEN` |
| **Both on Kan** | `aiwf init --docs-store kan` | `store: kan`, `board`, `lists`, `approvedLabel` (`site` inherited from tracker) | `kind: kan`, `site`, `board`, `defaultList`, `clarificationList` | `$AIWF_KAN_TOKEN` |
| **Kan Project Documents + Kan tickets** | `aiwf init --docs-store kan-documents` | `store: kan-documents`, `board` (`site` inherited from tracker; no lists or labels) | `kind: kan`, `site`, `board`, `defaultList`, `clarificationList` | `$AIWF_KAN_TOKEN` |
| **Both on Jira** | `aiwf init --docs-store jira` | `store: jira`, `approvedLabel` (`site` & `project` inherited from tracker; `scopeLabel: aiwf-doc` separates docs from sprint tickets) | `kind: jira`, `site`, `project`, … | `jira.email` + `$AIWF_JIRA_TOKEN` |
| **Confluence docs + Jira tickets** | `aiwf init --docs-store confluence` | `store: confluence`, `space`, `approvedLabel` (`site` inherited from tracker) | `kind: jira`, `site`, `project`, … | `jira.email` + `$AIWF_JIRA_TOKEN` (reused for Confluence) |
| **Both on Linear** | `aiwf init --docs-store linear` | `store: linear`, `approvedLabel` (`team` inherited from tracker) | `kind: linear`, `team`, `clarificationState` | `$AIWF_LINEAR_TOKEN` |
| **All GitHub (Git PRs + GitHub Issues)** | `git init -b main && aiwf init` | `baseBranch: main` (GitHub repo + PRs) | `kind: github`, `repo`, `clarificationLabel` | GitHub SSH + `gh auth login` + `$AIWF_GITHUB_TOKEN` |
| **All GitHub Issues (no docs git repo)** | `aiwf init --docs-store github` | `store: github`, `approvedLabel` (`repo` inherited from tracker) | `kind: github`, `repo`, `clarificationLabel` | `$AIWF_GITHUB_TOKEN` (or `gh auth login`) |
| **All local (no external tools)** | `aiwf init --docs-store local` | `store: local` | `kind: none` | none (only SSH for code repos) |
| **Local git + no tracker** | `git init -b main && aiwf init` (skip steps 6–7) | `baseBranch: main` | `kind: none` | none (only SSH for code repos) |
| **Any other mix** | `aiwf init --docs-store <store>` | fill that store's template block | fill that tracker's block | combine both rows from §1 step 6 |

### Steps

1. **Collect the decisions.** **Person:** confirm each one (skip asking again for any choice they already gave you):
   - the project id (lowercase, e.g. `acme`);
   - every repo the agent may read, with its SSH remote and base branch;
   - the layers, i.e. the kinds of contract a spec defines (db, api, mobile…), and which repos each covers. Draft these from the repos' languages and roles, then confirm;
   - whether the workspace sandbox is on (`sandbox.enabled`). On Linux it needs bubblewrap and socat (**Person**, as in §2a step 2);
   - **issue tracker** (`tracker.kind`: `jira`, `kan`, `linear`, `github` or `none`) and its fields:
     - `jira`: `site`, `project`, `intakeProjects`, `issueTypes { epic, task, bug }`, `links { blocks, defect }`, `clarificationStatus`
     - `kan`: `site`, `board` (public id from `/boards/<id>`), `defaultList`, `clarificationList`
     - `linear`: `team` (key, e.g. `ENG`), optional `defaultState`, `clarificationState`
     - `github`: `repo` (`owner/name`), `clarificationLabel`
     - `none`: no extra fields
   - **docs store** (`docs.store`: `git`, `local`, `kan`, `kan-documents`, `jira`, `confluence`, `linear` or `github`) and its fields:
     - `git` (default): `baseBranch` (usually `main`), plus whether to push to GitHub (owner & repo name, default `<project>-docs`) or keep it local-only.
     - `local`: no extra fields (plain folder, no git, approval is `status: approved` directly in the file).
     - `kan`: `site` (optional if `tracker.kind: kan`), `board`, `lists { architecture, prds, specs, tickets? }`, `approvedLabel`, optional `draftLabel`, optional `allowSelfApproval` (for solo projects). **Person:** creates those lists and labels on the Kan board.
     - `kan-documents`: `site` (optional if `tracker.kind: kan`), `board` (the board whose Project Documents hold the files), optional `allowSelfApproval` (for solo projects). No lists or labels: a reviewer approves a PRD or spec by saving it in Kan with `status: approved`. The Kan instance must serve Project Documents (`aiwf doctor` checks).
     - `jira`: `site` & `project` (both optional if tracker is Jira), optional `issueType` (default `Task`), optional `scopeLabel` (default `aiwf-doc`), `approvedLabel` (e.g. `aiwf-approved`), optional `draftLabel`, optional `allowSelfApproval`.
     - `confluence`: `site` (optional if tracker is Jira), `space` (space key), optional `parentPageId`, `approvedLabel` (e.g. `aiwf-approved`), optional `draftLabel`, optional `allowSelfApproval`.
     - `linear`: `team` (optional if `tracker.kind: linear`), optional `state`, optional `scopeLabel` (default `aiwf-doc`), `approvedLabel`, optional `draftLabel`, optional `allowSelfApproval`. **Person:** creates `scopeLabel`, `approvedLabel` and (if set) `draftLabel` in Linear.
     - `github`: `repo` (optional if `tracker.kind: github`), optional `scopeLabel` (default `aiwf-doc`), `approvedLabel`, optional `draftLabel`, optional `allowSelfApproval`.

2. **Initialize the docs folder.**
   - **If `docs.store: git`** (ask before `git init`):
     ```sh
     mkdir -p ~/projects/pandyt/workflow/<project>/docs && cd $_
     git init -b main
     aiwf init
     ```
   - **If `docs.store` is `local`, `kan`, `kan-documents`, `jira`, `confluence`, `linear` or `github`** (no `git init`, no `.github/` CI or CODEOWNERS):
     ```sh
     mkdir -p ~/projects/pandyt/workflow/<project>/docs && cd $_
     aiwf init --docs-store <local|kan|kan-documents|jira|confluence|linear|github>
     ```
   Fill `aiwf.yaml` with the step 1 decisions; its comments explain every field. Replace `tracker: { kind: none }` with the chosen tracker block (or keep `kind: none`). Make sure the **Person** has set any required tokens/email (§1 step 6) in their own shell profile. The untouched template already passes `aiwf validate`, so validation alone doesn't prove you're done.
   - **Done when** no `example` value is left outside commented examples, `aiwf validate` reports 0 errors, and `aiwf doctor` reports 0 `fail` lines (reaches every repo, the tracker, and the docs store).
3. **Sync,** as in §2a step 3 (`aiwf sync`), then **propose the access rules** (§2c): what the agent may read, reach and run depends on what's in the clones.
4. **Write the architecture map.** Fill in the `ARCHITECTURE.md` skeleton, with detail in `architecture/<topic>.md`. Keep its seven `##` sections: the skills look them up by heading. Draft it from the code in the workspace, using CodeGraph (`codegraph explore -p <workspace>/<repo> "…"`: `-p` takes the clone's path). Cite each claim as `repo/path:line`, and record each repo's synced commit under `mappedAt:` in the header (from `<workspace>/.aiwf/state.json`).
   **Person:** they review every hard rule. They know facts the code doesn't show, such as which environment serves real customers.
   - **Done when** `aiwf citations` reports 0 errors, `aiwf validate` gives no `ARCHITECTURE.md` warning, and the person has approved the hard rules.
5. **Publish or commit, depending on `docs.store`:**
   - **If `docs.store: local`:** done — skip steps 6 and 7 and go straight to **Hand-off**.
   - **If `docs.store` is remote (`kan`, `kan-documents`, `jira`, `confluence`, `linear`, `github`):** ask the person to confirm, then run `aiwf docs publish <workspace>/.aiwf/guard.json` to push `ARCHITECTURE.md` (and any `architecture/*.md`) to the remote store. Remind them that later PRDs and specs need a reviewer's approval there (`approvedLabel`, or for `kan-documents` saving `status: approved` in Kan; or `allowSelfApproval: true` for solo work) and to share `aiwf.yaml` with teammates (it isn't stored remotely). Skip steps 6 and 7 and go to **Hand-off**.
   - **If `docs.store: git`:** ask first, then commit everything on `main`. If the person wants a **local-only git** docs repo, skip steps 6 and 7 and go to **Hand-off**; otherwise continue to step 6.
6. **Put it on GitHub (`docs.store: git` only).** Ask: "Should I create the GitHub repo `<owner>/<name>` for you, as a private repo, and push this commit?"
   - **Yes:** check `gh auth status`. If `gh` is missing, **Person:** install it (`brew install gh` on macOS; see https://cli.github.com for Linux). If it's logged out, **Person:** `gh auth login`, in their own terminal. Then follow `docs/docs-repo-setup.md` §1.
   - **No:** show them §1 of that page to do by hand, and wait until it's pushed.
7. **Finish the GitHub setup (`docs.store: git` only):** `docs/docs-repo-setup.md` §2 to §4: the CI deploy key, CODEOWNERS teams, then branch protection. Ask before each command. If the person isn't an admin of ai-workflow, the deploy key's public half goes to Vinuka (**Person**). If GitHub refuses branch protection because of the plan, tell the person and move on.
   - **Done when** the CI check passes on GitHub (`gh workflow run docs-check --repo <owner>/<name>`, then `gh run watch`), and protection is on or the person knows why not.
8. **Hand off** (below).

## 2c. Proposing the access rules

You scan the clones and propose rules; the person chooses. The rules live in `aiwf.yaml`, so they apply to the whole team. Its comments and `docs/REFERENCE.md` § Project access rules explain the fields. Work from the docs folder: in the workspace, `aiwf.yaml` is write-locked.

1. **Scan by name.** List every clone's tracked files with `git -C <workspace>/<repo> ls-files`. Open only READMEs, package manifests and CI workflows. Judge every other file by its name, including the ones you'll propose as exceptions. Look for:
   - **Block:** secrets and customer data that `deny` misses, e.g. private keys and keystores, credential JSON, Terraform state and `.tfvars`, database dumps, data exports.
   - **Exception:** harmless files that `deny` blocks and specs need, e.g. `.env.example`, or the committed SQL migrations that `**/*.sql` catches.
   - **Opening** (only with `sandbox.enabled: true`): a host whose docs the agent needs while writing specs (`allowedDomains`), or a read-only command that needs the person's login (`excludedCommands`), e.g. `gh run list --repo <owner>/<repo>`.
   - **Done when** every repo in `aiwf.yaml` is scanned, or named to the person as skipped by sync.
2. **Propose.** Show one numbered table: the rule, its kind, the file that prompted it (`repo/path`), and your recommendation. Every rule needs such a file. Recommend blocks and exceptions; mark every opening "off unless you need it", and say what it exposes: a host can be sent anything the agent can read, and a command runs with the person's credentials.
   **Person:** accepts, edits or drops each rule. "Yes" accepts only the recommended ones. For each exception, they confirm the file holds no real secrets or customer data.
   - **Done when** every row has an answer.
3. **Apply.** Write only the accepted rules to `aiwf.yaml`, each with its reason as a comment, and exceptions after the pattern they reopen. Set `aiwf:` to your `aiwf --version`, since older builds misread these rules. Run `aiwf validate`, then `aiwf sync`. In a project that's already set up, share the change the way its `docs.store` does: a PR for `git`, otherwise the person sends teammates the new `aiwf.yaml`.
   - **Done when** validate reports 0 errors, and in `<workspace>/.claude/settings.json` the `Read` rules under `permissions.deny` cover every file you blocked and none you excepted.

## 2d. Cloud sessions and Claude Duet

aiwf must be in the cloud environment's **setup script**, which runs before Claude Code starts. Installing it from inside a session is too late: the guard and skills wouldn't load, and the VM is thrown away.

- **You're on the person's machine:** you can't create the environment. **Person:** at claude.ai/code, open **New environment**, select **Set up with Claude**, attach the `ai-workflow` repo if they can (it's private), and send:

  ```text
  Set up this cloud environment for aiwf: https://github.com/VinukaThejana/ai-workflow
  Read docs/cloud.md in that repo and follow "Set it up". Install the newest vX.Y.Z release
  (0.11.0 or later) in the environment's setup script, not just in this session. Ask me which
  project it's for, and which hosts and tokens its issue tracker and docs store need. Never ask me
  to paste a token into the chat.
  ```

- **You're setting up a cloud environment:** follow `docs/cloud.md` § Set it up, and propose the environment's setup script, network access and `AIWF_DOCS`, if it needs one. Name the token variables the person has to add, and leave the values to them. If you can't read the repo, say so instead of writing the script from memory.
- **Done when** the person starts a **new** session in that environment with the project's repos attached, and `/ask` answers with code references.

## Hand-off

End with a short report:
- the version of each tool you installed, and `aiwf --version`;
- the last `aiwf doctor` result, with any remaining `warn` lines;
- what the person still has to do: **Person** steps they haven't done, and anything you left uncommitted or unpushed;
- how to start: `cd <the workspace folder aiwf sync printed>` and start your coding agent (`claude`, `gemini`, `agy`, `codex`, etc.) in a **new** session there. The skills exist only in the workspace. Then point them to **Daily use** in the README (`~/.cache/aiwf-install/README.md`) for the first `/ask` or `/prd`.

Later, `aiwf update` installs a newer release; then `aiwf sync` in each docs repo.
