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

Ask the person one question: are they **joining** a project that already has a docs repo, or **starting** a new one?
- **Joining:** also ask for the docs repo's SSH URL and the project's name, and whether the project lead has given them access to its repos.
- **Starting:** the project's decisions come in §2b.

- **Done when** you know the case, and for joining, the docs repo URL.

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

6. **Personal config, only if needed.** Most people need none. Write it with `aiwf init --user` (it lands at `~/.config/aiwf/config.yaml`), keep only what applies, and delete the rest:
   - `remoteRewrites`: when they use an SSH host alias (step 2). Add one rewrite for the project's GitHub org, and one for `ssh://git@github.com/`, so `aiwf update` works.
   - `jira.email`: only when the project's tracker is Jira. **Person:** they create an API token at https://id.atlassian.com/manage-profile/security/api-tokens and add `export AIWF_JIRA_TOKEN=…` to their shell profile.
   - Other trackers need no personal config, only a token in the shell profile. **Person:** for Kan, an API key from Kan's settings as `export AIWF_KAN_TOKEN=…`; for Linear, a personal API key (Settings → Security & access) as `export AIWF_LINEAR_TOKEN=…`; for GitHub Issues, a token with access to the issues repo as `export AIWF_GITHUB_TOKEN=…` (outside the sandbox, `gh auth token` is used when it's unset).
   - `workspaces`: when they want a workspace somewhere other than the shared default.
   - **Done when** `aiwf doctor` shows no `fail` line.

## 2a. Joining a project

1. **Clone the docs repo:**
   ```sh
   git clone <docs repo URL> ~/projects/pandyt/workflow/<project>/docs
   cd ~/projects/pandyt/workflow/<project>/docs
   ```
   **Kan docs store** (the project lead says the documents are on a Kan board, and gives you its `aiwf.yaml`): there's nothing to clone. Put that file in `~/projects/pandyt/workflow/<project>/docs/aiwf.yaml` and `cd` there. **Person:** create a Kan API key (Kan's settings → API keys) and export it as `AIWF_KAN_TOKEN` in their shell profile, in their own terminal; never paste it into the chat. `aiwf sync` in step 3 pulls the documents.
2. **Run `aiwf doctor`** there; inside a docs repo it checks the project too. Fix each `fail` and rerun:
   - "this project needs aiwf X or newer": run `aiwf update`.
   - bubblewrap or socat missing (Linux, sandbox on): **Person:** `sudo apt install bubblewrap socat` (or `dnf`/`pacman`).
   - a repo it can't reach: **Person:** ask the project lead for access, or add a rewrite (§1 step 6).
   - "Kan docs: no Kan API key" or a missing docs list or label (Kan docs store): the token from step 1, or **Person:** ask the project lead to create the lists and labels it names on the board.

   Read every `warn` line to the person: they're true, and some need a decision.
   - **Done when** there are no `fail` lines.
3. **Sync:** `aiwf sync`. It clones every repo into the workspace, indexes it, and installs the skills and safety settings. It ends by printing the workspace folder.
   - **Done when** `aiwf sync` exits 0.
4. **Hand off** (below).

## 2b. Starting a new project

1. **Collect the decisions.** **Person:** confirm each one:
   - the project id (lowercase, e.g. `acme`);
   - every repo the agent may read, with its SSH remote and base branch;
   - the layers, i.e. the kinds of contract a spec defines (db, api, mobile…), and which repos each covers. Draft these from the repos' languages and roles, then confirm;
   - whether the workspace sandbox is on (`sandbox.enabled`). On Linux it needs bubblewrap and socat (**Person**, as in §2a step 2);
   - which issue tracker the project uses (`tracker.kind`: `jira`, `kan`, `linear`, `github` or `none`), and its fields: the Jira site and project key, the Kan site, board id and list names, the Linear team key and state names, or the GitHub repo and clarification label;
   - where the documents live (`docs.store`): a **git** docs repo on GitHub (the default: reviewed PRs approve), or a **Kan** board (no docs repo: a reviewer approves a card by applying a label). For git: the owner (an org such as `Edine-Services`, or their account) and the name (default `<project>-docs`). For Kan: the board's public id, the list names for the architecture map, PRDs, specs (and optionally tickets), and the approval and draft label names. **Person:** creates those lists and labels on the board.

   **Kan docs store:** skip steps 2, 5, 6 and 7 below. Instead:
   ```sh
   mkdir -p ~/projects/pandyt/workflow/<project>/docs && cd $_
   aiwf init --docs-store kan
   ```
   That writes `aiwf.yaml` (with a `docs: { store: kan, … }` block to fill in), an `ARCHITECTURE.md` skeleton and the folders, and no git, CI or CODEOWNERS. Fill `aiwf.yaml` as in step 2, check that `AIWF_KAN_TOKEN` is set (§2a step 1), and run `aiwf doctor` until no line fails. After step 4, run `aiwf docs publish <workspace>/.aiwf/guard.json` to put the map on the board, and ask a reviewer to approve its card. Keep `aiwf.yaml` somewhere the team can get it (it isn't on the board).
2. **Create the docs repo.** Ask before `git init`:
   ```sh
   mkdir -p ~/projects/pandyt/workflow/<project>/docs && cd $_
   git init -b main
   aiwf init
   ```
   `aiwf init` writes `aiwf.yaml`, an `ARCHITECTURE.md` skeleton, `prds/`, `specs/`, `architecture/`, `.github/CODEOWNERS` and the CI check, all from the templates built into `aiwf`. Fill `aiwf.yaml` with the step 1 decisions; its comments explain each field. The tracker examples stay commented out until you pick one; replace `kind: none` with the chosen block. The untouched template already passes `aiwf validate`, so validation alone doesn't prove you're done.
   - **Done when** no `example` value is left outside the commented tracker examples, `aiwf validate` reports 0 errors, and `aiwf doctor` reaches every repo.
3. **Sync,** as in §2a step 3.
4. **Write the architecture map.** Fill in the `ARCHITECTURE.md` skeleton, with detail in `architecture/<topic>.md`. Keep its seven `##` sections: the skills look them up by heading. Draft it from the code in the workspace, using CodeGraph (`codegraph explore -p <workspace>/<repo> "…"`: `-p` takes the clone's path). Cite each claim as `repo/path:line`, and record each repo's synced commit under `mappedAt:` in the header (from `<workspace>/.aiwf/state.json`).
   **Person:** they review every hard rule. They know facts the code doesn't show, such as which environment serves real customers.
   - **Done when** `aiwf citations` reports 0 errors, `aiwf validate` gives no `ARCHITECTURE.md` warning, and the person has approved the hard rules.
5. **Commit.** Ask first, then commit everything on `main`.
6. **Put it on GitHub.** Ask: "Should I create the GitHub repo `<owner>/<name>` for you, as a private repo, and push this commit?"
   - **Yes:** check `gh auth status`. If `gh` is missing, **Person:** install it (`brew install gh` on macOS; see https://cli.github.com for Linux). If it's logged out, **Person:** `gh auth login`, in their own terminal. Then follow `docs/docs-repo-setup.md` §1.
   - **No:** show them §1 of that page to do by hand, and wait until it's pushed.
7. **Finish the GitHub setup:** `docs/docs-repo-setup.md` §2 to §4: the CI deploy key, CODEOWNERS teams, then branch protection. Ask before each command. If the person isn't an admin of ai-workflow, the deploy key's public half goes to Vinuka (**Person**). If GitHub refuses branch protection because of the plan, tell the person and move on.
   - **Done when** the CI check passes on GitHub (`gh workflow run docs-check --repo <owner>/<name>`, then `gh run watch`), and protection is on or the person knows why not.
8. **Hand off** (below).

## Hand-off

End with a short report:
- the version of each tool you installed, and `aiwf --version`;
- the last `aiwf doctor` result, with any remaining `warn` lines;
- what the person still has to do: **Person** steps they haven't done, and anything you left uncommitted or unpushed;
- how to start: `cd <the workspace folder aiwf sync printed>` and start your coding agent (`claude`, `gemini`, `agy`, `codex`, etc.) in a **new** session there. The skills exist only in the workspace. Then point them to **Daily use** in the README (`~/.cache/aiwf-install/README.md`) for the first `/ask` or `/prd`.

Later, `aiwf update` installs a newer release; then `aiwf sync` in each docs repo.
