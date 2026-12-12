# Putting a docs repo on GitHub

"Approved" in this workflow means `status: approved` **merged into the docs repo's base branch after review**. `aiwf validate` checks the first half; this setup enforces the second. Without it, anyone can push an "approved" document straight to the base branch.

Do this once per project, after `aiwf init` and the first commit (INSTALL.md §2b). Work through the sections in order: protection comes last, because it would block the first push. Each step shows the GitHub page to use and the `gh` command that does the same; an agent runs the commands only after asking. Replace `<owner>/<repo>` with the docs repo, e.g. `Edine-Services/ting-docs`, and `main` with `docs.baseBranch` from `aiwf.yaml` if it differs.

## 1. Create the repo and push

Create an **empty, private** repo (no README, no licence), then push the first commit:

```sh
gh repo create <owner>/<repo> --private --source . --remote origin --push
```

Without `gh`: create it on GitHub (**New repository**), then `git remote add origin git@github.com:<owner>/<repo>.git && git push -u origin main`.

## 2. Let CI install aiwf

The CI check (`.github/workflows/docs-check.yml`, written by `aiwf init`) installs the aiwf version `aiwf.yaml` names. ai-workflow is private, so CI reads it with a **deploy key**: a read-only SSH key for that one repo.

```sh
keys=$(mktemp -d)
ssh-keygen -t ed25519 -N "" -C "<owner>/<repo> CI" -f "$keys/aiwf-deploy-key"
gh secret set AIWF_DEPLOY_KEY --repo <owner>/<repo> < "$keys/aiwf-deploy-key"
cat "$keys/aiwf-deploy-key.pub"      # the public half, for the next step
```

The public half goes on ai-workflow as a **read-only** deploy key, which only its admin (Vinuka) can add:
- **You're the admin:** `gh repo deploy-key add "$keys/aiwf-deploy-key.pub" --repo VinukaThejana/ai-workflow --title "<owner>/<repo> CI"`.
- **You're not:** send Vinuka the line `cat` printed, and the docs repo's name. It's a public key, so any channel is fine.

Then delete the pair: `rm -r "$keys"`. The private half now lives only in the secret.

On GitHub instead: the docs repo → **Settings → Secrets and variables → Actions → New repository secret** named `AIWF_DEPLOY_KEY`, and ai-workflow → **Settings → Deploy keys → Add deploy key**, with write access off.

Check it: `gh workflow run docs-check --repo <owner>/<repo>`, then `gh run watch --repo <owner>/<repo>`. The check runs on pull requests and on demand, never on a push, so the first push doesn't fail it.

## 3. Route reviews with CODEOWNERS

Edit `.github/CODEOWNERS` (written by `aiwf init`) and replace the `@your-org/…` teams with real ones:

- **`prds/`** goes to whoever owns business rules (the tech lead or PM).
- **`ARCHITECTURE.md`, `architecture/` and `aiwf.yaml`** go to the tech lead: the map's hard rules, and what the agent may read and write.
- **`specs/`** goes to engineering.

Owners must have write access to the docs repo, or GitHub silently ignores them and "Require review from Code Owners" enforces nothing. A repo under a personal account has no teams: use `@username` entries.

CODEOWNERS routes by path, so it can't tell a money spec from any other. Route Finance review with a PR label (for example `money`) or a checklist item in a PR template.

## 4. Protect the base branch

On GitHub: **Settings → Branches → Add classic branch protection rule** (or a ruleset) for `main`:

| Setting | Value | Why |
|---|---|---|
| Require a pull request before merging | on | Every document is reviewed |
| Required approvals | 1 or more | The author can't approve their own change |
| Dismiss stale approvals when new commits are pushed | on | An approval covers what was reviewed, not what came after |
| Require review from Code Owners | on | Routes reviews by path (§3) |
| Require status checks to pass | `validate` | The CI check's job: `aiwf validate` must report 0 errors |
| Require branches to be up to date before merging | on | Two PRs can't both add `BR-13` to the same PRD: the second must update and is caught by validation |
| Block force pushes and deletions | on | History can't be rewritten under approved documents |

```sh
gh api -X PUT repos/<owner>/<repo>/branches/main/protection --input - <<'JSON'
{
  "required_status_checks": { "strict": true, "contexts": ["validate"] },
  "enforce_admins": false,
  "required_pull_request_reviews": { "required_approving_review_count": 1, "dismiss_stale_reviews": true, "require_code_owner_reviews": true },
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false
}
JSON
gh repo edit <owner>/<repo> --enable-squash-merge --enable-merge-commit=false --enable-rebase-merge=false
```

Squash merges keep one commit per change; pins are content hashes, so any merge method works. Branch protection on a **private** repo needs a paid GitHub plan (Team, or Pro for a personal account). If GitHub refuses, tell the repo's owner: approval then rests on the team's discipline alone.

## Working rules for engineers

- **One branch, one PR per change:** the PRD amendment, its spec and tickets together. Use **PRD first** in its own PR only when the client or PM must sign off the business rules before the spec is written.
- **Let the agent handle docs git and PRs:** the agent fetches `main`, branches, merges updates, commits, pushes and opens/updates PRs (via `gh`). Make sure `gh auth login` is done on your machine (`aiwf doctor` checks it).
- **The reviewer judges the decisions,** not the prose. The PR description should list the Decisions (and which changed the agent's recommendation), any hard-rule overrides, the contract changes per layer, and the warnings.
- **After `aiwf update`,** run `aiwf init` in the docs repo when the changelog says the CI check changed, and commit the refreshed file. Raise `aiwf:` in `aiwf.yaml` when the project needs the newer version.
