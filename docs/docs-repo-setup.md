# Setting up a project's docs repo

"Approved" in this workflow means `status: approved` **merged into the docs repo's base branch after review**. The gates in `aiwf validate` check the first half. This setup enforces the second half. Without it, anyone can push an "approved" document straight to the base branch.

Do this once per project, when the docs repo gets its remote.

## 1. Protect the base branch

On GitHub: **Settings → Branches → Add branch ruleset** (or a classic protection rule) for `main`, or whatever `specs.baseBranch` is in `aiwf.yaml`.

| Setting | Value | Why |
|---|---|---|
| Require a pull request before merging | on | Every document is reviewed |
| Required approvals | 1 or more | The author can't approve their own change |
| Dismiss stale approvals when new commits are pushed | on | An approval covers what was reviewed, not what came after |
| Require review from Code Owners | on | Routes reviews by path (see §2) |
| Require status checks to pass | `docs-check` | `aiwf validate` must report 0 errors |
| Require branches to be up to date before merging | on | Two PRs can't both add `BR-13` to the same PRD: the second must rebase and is caught by validation. A merge queue does the same |
| Block force pushes and deletions | on | History can't be rewritten under approved documents |
| Allowed merge methods | squash | One commit per change. Pins are content hashes, so any method works, but squash keeps history readable |

## 2. Route reviews with CODEOWNERS

Copy `templates/CODEOWNERS` to `.github/CODEOWNERS` in the docs repo, and replace the team names.

- **`prds/**`** goes to whoever owns business rules (the tech lead or PM).
- **`ARCHITECTURE.md` and `architecture/**`** go to the tech lead.
- **`aiwf.yaml`** goes to the tech lead. It decides what the agent can read and where it can write.

CODEOWNERS routes by path. It can't tell a money spec from any other, so route Finance review with a PR label (for example `money`) or a checklist item in the PR template. That covers the projects whose architecture map has a Finance-review rule.

## 3. Add the check

Copy `ci/docs-check.yml` to `.github/workflows/docs-check.yml`, and set where `aiwf` comes from (see the comment in the file). Errors fail the check, and warnings become PR annotations.

## 4. First commit

Commit `aiwf.yaml` and `ARCHITECTURE.md` (with `architecture/`) on the base branch, and push.

## Working rules for engineers

- **One branch, one PR per change:** the PRD amendment, its spec and tickets together. Use **PRD first** in its own PR only when the client or PM must sign off the business rules before the spec is written.
- **Bring the branch up to date with the base branch before running `/spec` or `/tickets`.** The agent can't pull.
- **The reviewer judges the decisions,** not the prose. The PR description should list the Decisions (and which changed the agent's recommendation), any hard-rule overrides, the contract changes per layer, and the warnings.
