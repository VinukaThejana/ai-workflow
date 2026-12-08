# Changelog

Each release is a `vX.Y.Z` tag. `aiwf update` installs the newest one; then run `aiwf sync` in each docs repo, so its workspace gets the new skills. A **Breaking** entry says exactly what to change in a docs repo; raise its `aiwf:` line in the same PR.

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
