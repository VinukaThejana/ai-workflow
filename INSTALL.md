# Installing aiwf: a guide for agents

You're setting up `aiwf` on a person's machine. Work through the steps in order. Each step ends on a **Done when**; don't move on until it holds. Steps marked **Person** need something only they can do: ask, wait for their reply, then verify it yourself.

**Ground rules**
- Run the commands yourself. Hand the person only the **Person** steps.
- Ask before every git write, every file deletion, and before creating any remote repo.
- Leave `.env*` files, keys, tokens and credential pages unread. Secrets the person sets go in their own shell profile, never in a file you write.
- `aiwf doctor` is the source of truth. A `fail` line names its own fix: apply it and run doctor again.

Paths below use the standard layout: `~/projects/pandyt/workflow/<project>/specs` for a project's specs repo, and `~/projects/pandyt/workflow/<project>/workspace` for its agent workspace. **`SPECS_REPO`** in any `aiwf` command means that specs repo folder (the one with `workflow.yaml`), never a single spec.

## 1. The machine (every person, once)

1. **Install the tools.** Check each with `command -v`, and install only what's missing:
   - git, from the system package manager.
   - Claude Code: see https://code.claude.com/docs/en/setup. **Person:** run `claude` once and log in.
   - Rust, through rustup: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y`.
   - CodeGraph: `curl -fsSL https://raw.githubusercontent.com/colbymchenry/codegraph/main/install.sh | sh`. Then run `codegraph telemetry off`, because it will index client code.
   - Linux only, and only for a project with the sandbox on: `bubblewrap` and `socat` (`pacman -S bubblewrap socat`, `apt install bubblewrap socat`, or `dnf install bubblewrap socat`). macOS needs nothing extra.

   Installers add to `PATH` for new shells only. Run later commands with the full path, or source the profile the installer names.
   - **Done when** `git --version`, `claude --version`, `cargo --version` and `codegraph --version` all print a version.

2. **Check GitHub access.** **Person:** they need read access to `VinukaThejana/ai-workflow` (ask Vinuka to add them as a collaborator) and to every repo of the project. Verify:
   ```sh
   git ls-remote git@github.com:VinukaThejana/ai-workflow.git HEAD
   ```
   If the person reaches work repos through an SSH host alias (a `Host github.com-work` entry in `~/.ssh/config`), note it for step 4.
   - **Done when** `git ls-remote` prints a commit.

3. **Install aiwf:**
   ```sh
   CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --git ssh://git@github.com/VinukaThejana/ai-workflow.git aiwf
   ```
   `CARGO_NET_GIT_FETCH_WITH_CLI` makes cargo fetch with the person's own git and SSH key, which a private repo needs. If `aiwf` isn't found afterwards, cargo's bin folder (`$CARGO_HOME/bin`, by default `~/.cargo/bin`) isn't on `PATH`.
   - **Done when** `aiwf --version` prints a version.

4. **Write the personal config, only if needed.** Check `aiwf doctor` (no argument) first. The config lives at `~/.config/aiwf/config.yaml` and is never committed. Start from the template:
   ```sh
   mkdir -p ~/.config/aiwf
   gh api repos/VinukaThejana/ai-workflow/contents/templates/user-config.yaml -H 'Accept: application/vnd.github.raw' > ~/.config/aiwf/config.yaml
   ```
   Then keep only the parts that apply, and delete the rest:
   - `remoteRewrites`: when the repo URLs in a project's `workflow.yaml` only work through the SSH alias from step 2.
   - `jira.email`: when the project has Jira on. **Person:** they create an API token at id.atlassian.com and add `export AIWF_JIRA_TOKEN=…` to their shell profile.
   - `workspaces`: when they want a workspace somewhere other than the shared default.
   - **Done when** `aiwf doctor` shows no `fail` line.

## 2. The project

Ask the person which case applies: **joining** a project that already has a specs repo, or **starting** a new one.

### 2a. Joining an existing project

1. **Clone the specs repo.** **Person:** they give its remote URL.
   ```sh
   git clone <specs-remote> ~/projects/pandyt/workflow/<project>/specs
   cd ~/projects/pandyt/workflow/<project>/specs
   ```
2. **Run doctor on the project:** `aiwf doctor .`. Fix each `fail` and rerun. Read every `warn` line to the person: they're true, and some need a decision.
   - **Done when** there are no `fail` lines.
3. **Sync:** `aiwf sync`. This clones every repo into the workspace, indexes it, and installs the skills and safety settings. A skipped repo means an access problem: go back to step 1.2 or 1.4.
   - **Done when** `aiwf sync` exits 0.
4. **Open the workspace.** **Person:** `cd ~/projects/pandyt/workflow/<project>/workspace && claude`, and trust the folder when asked. The skills (`/ask`, `/prd`, `/spec`, `/bug-spec`, `/tickets`) appear only in that folder.
   - **Done when** typing `/prd` there offers the skill.

### 2b. Starting a new project

1. **Collect the decisions.** **Person:** confirm each one:
   - the project id (lowercase, e.g. `acme`);
   - every repo the agent may read, with its SSH remote and base branch;
   - the layers, i.e. the kinds of contract a spec defines (db, api, mobile…), and which repos each covers. Draft these from the repos' languages and roles, then confirm;
   - whether the workspace sandbox is on (`sandbox.enabled`);
   - whether Jira is on, and if so its site and project key.
2. **Create the specs repo.** Ask before `git init`:
   ```sh
   mkdir -p ~/projects/pandyt/workflow/<project>/specs && cd $_
   git init -b main
   aiwf init
   ```
   `aiwf init` writes `workflow.yaml` from the template built into the installed `aiwf`. Replace every example value (`example`, `example-org`, `example-api`…) with the step 1 decisions. The comments explain each field. The untouched template already passes `aiwf validate`, so validation alone doesn't prove you're done.
   - **Done when** no example value is left, `aiwf validate` reports 0 errors, and `aiwf doctor .` reaches every repo.
3. **Sync,** as in 2a step 3.
4. **Write the platform map.** This is `PLATFORM.md` at the root of the specs repo, plus `platform/*.md` for detail. The skills read it before every investigation. It needs these `##` sections:
   - **Hard rules**
   - **Money**
   - **Data model and ownership**
   - **How services communicate**
   - **Clients**
   - **Where things live**
   - **Known contradictions**

   Draft it from the code in the workspace, using CodeGraph (`codegraph explore -p <repo> "…"`). Cite each claim as `repo/path:line`, and record each repo's commit under `mappedAt:` in the header.
   **Person:** they review every hard rule. They know facts the code doesn't show, such as which environment serves real customers.
   - **Done when** `aiwf citations` reports 0 errors, and the person has approved the hard rules.
5. **Commit.** Ask first, then commit `workflow.yaml`, `PLATFORM.md` and `platform/`. Hosting the specs repo is the person's decision. Ask; never create a remote repo on your own.
6. **Open the workspace,** as in 2a step 4.

## Hand-off

End with a short report:
- the version of each tool you installed;
- the last `aiwf doctor` result, with any remaining `warn` lines;
- what the person still has to do: the **Person** steps they haven't done yet, and committing or hosting anything you left uncommitted.

To update later: rerun the step 1.3 install command with `--force`, then run `aiwf sync` in each specs repo.
