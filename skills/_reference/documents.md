# {{project}} documents: shared conventions

PRDs, specs, bug specs and tickets all follow these rules. `aiwf validate "{{docs}}"` checks the parts marked *(validated)*.

## Size tiers: pick one before anything else

| Tier | When (all must hold) | Path |
|---|---|---|
| **0** | One repo. No change to any contract: API shape, schema, events, money computation, access rules. About a day of work or less | **No specs artefact.** The developer works from the ticket and opens a code PR. Stop and tell the engineer so |
| **Lite** | At most two repos and two tickets. No new table. No change to how money is computed | One PR holding the PRD amendment, the spec (`size: lite`) and its tickets. The QA ticket is optional *(validated)* |
| **Full** | Anything else | One PR by default, holding the PRD amendment, the spec and its tickets. Use **PRD first** when the client or PM must sign off the business rules before the spec is written: the PRD amendment then gets its own PR first |

When unsure between lite and full, choose full. A bug is lite unless its fix changes a contract.

## The chain

**PRD → spec → tickets.** Each document builds only on the approved document before it.

- **Approved** means `status: approved` *(validated)*, merged into the docs repo's base branch (`{{base_branch}}`) through a reviewed PR. In one PR, the PRD amendment, the spec and the tickets are approved together.
- **Set `status: approved` only when these hold:**
  - **a spec:** Open questions is empty;
  - **a PRD:** every remaining open question names the requirements it blocks.
- **An approved spec needs its PRD approved too** *(validated)*.
- **A spec without any PRD** records `prdOverride: <reason>`. Reviewers see it as a warning *(validated)*.
- **Tickets need their spec approved** *(validated)*. There's no exception.

## Changing an approved spec

Once a spec is merged, it changes only through a PR of its own:
- **A technical change found while building** (a contract, scenario or rollout detail): `/amend <KEY>`. It records a Decision and carries the change into the tickets.
- **A business rule change:** `/prd` amends the BR first, then `/amend` follows it into the spec.

Code that departs from its spec's contract waits for the amendment: the code PR links the amendment PR, which merges first or together with it.

## Before you start: preflight

The engineer should stay focused on product and technical decisions — **you own the docs repo's git and PR plumbing.** Never ask the engineer to pull `{{base_branch}}`, switch branches, merge `{{base_branch}}`, run `! aiwf sync`, or open a docs PR manually unless an org-level sandbox policy blocks the command.

1. **Sync workspace and fetch docs:** run `/workspace-sync` at the start of every session (which runs `aiwf docs sync {{workspace}}/.aiwf/guard.json` — refreshing every code clone AND fetching the docs repo's remote branches, fast-forwarding local `{{base_branch}}`, and printing the docs repo's status). If you already synced earlier in this session and only need fresh docs state, run `aiwf docs fetch {{workspace}}/.aiwf/guard.json`.
2. **Verify the docs repo has a `{{base_branch}}` branch.** If `aiwf docs fetch` reports no git repo or missing `{{base_branch}}`, stop and ask the engineer to make the first commit there.
3. **Prepare the right docs branch automatically** from the status report:
   - **Starting new work** (new feature, bug fix, amendment, or architecture map fix):
     - If the working tree has uncommitted changes for *another* task, stash them safely first (`git -C "{{docs}}" stash push -u -m "wip: <current-branch>"`) and tell the engineer you stashed them so they can resume later.
     - If currently on an already-merged branch (`already merged into origin/{{base_branch}}`), switch off it and clean it up safely with `git -C "{{docs}}" branch -d <old-branch>`.
     - Create the new branch straight from fresh `origin/{{base_branch}}`: `git -C "{{docs}}" switch -c <KEY>-<slug> --no-track origin/{{base_branch}}`. (If the key isn't known until step 2, create the branch as soon as you have it, before writing any files.)
   - **Continuing existing work** (`/spec` or `/tickets` after `/prd`, resuming a multi-day draft, or addressing PR review comments):
     - Stay on that change's branch if already there; otherwise stash any unrelated WIP and switch to it (`git -C "{{docs}}" switch <branch>` — works for both local branches and remote `origin/<branch>`).
     - If the branch is behind `origin/<branch>` (e.g., a teammate pushed or clicked "Apply suggestion" on GitHub), run `aiwf docs pull {{workspace}}/.aiwf/guard.json`. If diverged, merge `origin/<branch>` locally.
     - If the branch is behind `origin/{{base_branch}}`, catch up by merging `origin/{{base_branch}}`: `git -C "{{docs}}" merge --no-edit origin/{{base_branch}}` (see **Merging and conflicts** below).

## ARCHITECTURE.md sections the skills rely on

Every project's `ARCHITECTURE.md` has sections whose headings contain these names. When a section points to a file (for example `architecture/money.md`), read that file too.

| Section | What the skills take from it |
|---|---|
| **Hard rules** | Rules every spec and ticket must keep, or override with a recorded Decision |
| **Money** | Which component owns money, how money changes flow, and the **open finance questions** |
| **Data model and ownership** | Tables, conventions such as money types, and **who else writes each table** |
| **How services communicate** | APIs, events and change-capture payloads |
| **Clients** | Apps and portals, where their features live, and **how tests build fixtures** |
| **Where things live** | An index from a kind of requirement to its code |
| **Known contradictions** | Stale docs, and what's actually true |

## Where files live (relative to `{{docs}}`)

| File | What |
|---|---|
| `ARCHITECTURE.md` (+ `architecture/`) | The architecture map. Read it before investigating |
| `prds/<area>/prd.md` | **One PRD per feature area**, amended over time. `area` is kebab-case and matches the folder *(validated)* |
| `prds/<area>/inputs/<YYYY-MM-DD>-<KEY>.md` | Source text: the ticket, meeting notes, client documents |
| `prds/<area>/inputs/<YYYY-MM-DD>-<KEY>-evidence.md` | What the code does today, with citations |
| `specs/<KEY>-<slug>/spec.md` | A spec or bug spec. The folder starts with its key *(validated)* |
| `specs/<KEY>-<slug>/notes/evidence.md` | The spec's evidence |
| `specs/<KEY>-<slug>/tickets/NN-<short-name>.md` | Its tickets, numbered `01`, `02`… *(validated)* |

## Language

- **PRD: business language.** Describe what users and the business experience. Name no database table, endpoint, class, file or service. Markdown tables of worked examples are required. Evidence notes hold the code references.
- **Spec: technical.** It cites PRD requirements by id rather than restating them, and it cites code as `repo/path:line`. The one exception: a bug spec quotes the requirement the bug breaks.

## Ids

| Id | Meaning | Rule |
|---|---|---|
| `BR-n` | PRD requirement, as a `### BR-n: name` heading | Continue from the highest id ever used in the area PRD. Ids are permanent. If a change alters an existing BR, edit it in place, and add a Decision and an Amendments entry |
| `S-n` | Spec scenario, as a `### S-n: name (BR-x, BR-y)` heading | The BRs it proves go in the trailing parentheses *(validated)* |
| `Q-n` | Open question | Continue from the highest id ever used in the document. Answered ids aren't reused |
| `D-n` | Decision | Same: ids continue, and are never reused |

## Open questions and decisions

These formats are parsed, so keep them exact. Every list item under Open questions counts as open, and an item without a `Q-n` id is an error *(validated)*.

```markdown
## Open questions

- **Q-3** (owner: <person or role>): <the question, answerable in one reply>
- **Q-4** (owner: Finance, blocks: BR-14, BR-15): <a question that holds up only those requirements>

## Decisions

- **D-2** (2026-11-05, <who decided, or the source>): <the decision>. Resolves Q-3.
```

- **No questions at all:** write `- None` under the heading.
- **Scope PRD questions when you can.** In a PRD, give `blocks:` whenever a question affects only some requirements. Other specs in the same area can then go ahead. A spec that relies on a blocked BR is held up *(validated)*.
- **Nothing is assumed silently.** Every assumption is either a Decision with a source or an Open question with an owner.
- **When a question is answered, move it:** delete it from Open questions and record the answer as a Decision.
- **Outside the team:** the developer takes open questions back to the client. While questions are open, the source issue sits in the tracker's clarification status (see `tracker.md`).

## Evidence notes

An evidence note records what the code does today, citing `repo/path:line` for every claim. Find the facts with `codegraph explore -p <repo> "…"`, and start the note with the repo pins it was written against (copy them from `state.json`). Every statement about current behaviour in a PRD or spec must trace to a line in an evidence note.

### After `/ask`

When `/prd` or `/bug-spec` starts in a session that already ran `/ask`, that conversation is the starting point, not the evidence:
- **Source text:** without a ticket, write what the conversation settled (the question, the answers that matter, and what the engineer wants changed or fixed) as the source input file, under a `DRAFT-n` key (`tracker.md`).
- **Findings:** reuse them to aim the investigation, then re-check each one you rely on. A sync since `/ask` may have moved the code. Copy each into the evidence note with its citation, so `aiwf citations` checks it; a finding on another branch keeps its `(origin/<branch> <commit>)` tag.
- **Facts already given** (an order id, the environment, a time) don't need asking again.

## Pins

- **`repos:`** pins each touched repo's branch and commit, copied from `{{workspace}}/.aiwf/state.json`. Only repos listed under `repos` there have pins. A repo under `skipped` must be synced before you rely on it.
- **`prd: { area, brs: { BR-n: <hash> } }`** pins the exact text of each requirement the spec answers for. Print it with `aiwf hash --docs "{{docs}}" prd <area> BR-n …`. If a pinned requirement is edited later, validation warns on the spec *(validated)*.
- **`specHash:`** in a ticket pins its spec. Print it with `aiwf hash --docs "{{docs}}" spec <KEY>`. If the spec changes later, validation warns that the tickets are stale *(validated)*.

## Git and PRs (docs repo)

In the code repos, git is strictly read-only (`log`, `show`, `diff`, `grep`, `status`). To read a branch other than the base, follow `branches.md`.

In the docs repo, **you handle all routine git and PR operations yourself without asking the engineer** (they are auto-approved by the guard and run cleanly through `aiwf docs`). Always tell the engineer which branch, commits and PR link you created or updated.

- **Sync & fetch:**
  - `aiwf docs sync {{workspace}}/.aiwf/guard.json` — syncs all workspace code clones AND fetches the docs repo (`origin`, `--prune`, fast-forwards local `{{base_branch}}`, prints status).
  - `aiwf docs fetch {{workspace}}/.aiwf/guard.json` — fetches only the docs repo and prints its full status (branch, dirty files, stashes, ahead/behind, whether merged, remote branches).
  - `aiwf docs pull {{workspace}}/.aiwf/guard.json` — fetches and fast-forwards the current docs branch from `origin/<branch>`.
- **Branch, switch & context-switch:**
  - New branch from fresh base: `git -C "{{docs}}" switch -c <branch> --no-track origin/{{base_branch}}`. Never commit directly on `{{base_branch}}`.
  - Switch to an existing local or remote branch: `git -C "{{docs}}" switch <branch>`.
  - Context-switch with uncommitted WIP: `git -C "{{docs}}" stash push -u -m "wip: <current-branch>"` before switching; `git -C "{{docs}}" stash pop` when resuming. Never drop or clear stashes.
  - Clean up an already-merged local branch: `git -C "{{docs}}" branch -d <old-branch>` (safe merged-only delete; `-D` is blocked).
- **Merging and conflicts (including concurrent PRD/spec work):**
  - Catch up with `{{base_branch}}` or combine with a teammate's branch via merge (never rebase, so pushing never needs `--force`): `git -C "{{docs}}" merge --no-edit origin/{{base_branch}}` (or `origin/<teammate-branch>`).
  - If a merge conflicts: resolve mechanical markdown conflicts cleanly keeping both changes. If two branches added the same `BR-n`, `S-n`, `Q-n` or `D-n` id in the same document, renumber **this branch's** new id(s) to the next free number across the PRD, spec (`prd.brs`, PRD coverage, scenario tags) and tickets (`brs:`), re-pin hashes with `aiwf hash`, verify `aiwf validate "{{docs}}"` passes with 0 errors, then `git add` and `git commit`. If two changes genuinely contradict each other on a business rule or contract design, show both sides clearly and ask the engineer which rule wins before resolving.
- **Commit:** once documents pass `aiwf validate "{{docs}}"`, stage only the files this change wrote (`git -C "{{docs}}" add <paths>`) and commit (`git -C "{{docs}}" commit -m "<message>"`).
- **Push and open/update PR:**
  - Write `{{workspace}}/.aiwf/pr.md` with YAML frontmatter and a concise reviewer-focused body:
    ```markdown
    ---
    title: "<KEY>: <short summary>"
    draft: false
    ---
    ## Summary
    - ...

    ## Decisions
    - ... (flag any that overrode the recommendation or a hard rule)

    ## Contract changes
    - ... (per layer, if any)

    ## Warnings / Open items
    - None (or list every `aiwf validate` warning and open question)
    ```
    Set `draft: true` when the PR is still a work in progress (e.g., `/prd` or `/spec` finished on the one-PR path before `/tickets`, or open questions remain); set `draft: false` when ready for review (which also marks an existing draft PR ready).
  - Run `aiwf docs pr {{workspace}}/.aiwf/guard.json` **alone, with nothing chained to it**. It pushes the current branch (refusing `{{base_branch}}` and never forcing) and creates or updates the GitHub PR automatically, printing the PR URL. If `aiwf docs pr` reports that `gh` isn't installed or logged in, give the engineer both the immediate GitHub create-PR link from the push output **and** the one-time setup step (`gh auth login`, run in their own terminal window) so future PRs open automatically.
  - To push an incremental commit without updating the PR description, run `aiwf docs push {{workspace}}/.aiwf/guard.json` alone.
- **Read PR status and review comments:**
  - Run `aiwf docs pr-view {{workspace}}/.aiwf/guard.json` alone to read the current branch's PR URL, merge state, CI checks, reviews, inline review comments and conversation comments (or list open docs PRs when on `{{base_branch}}`). Use this whenever the engineer asks to address PR feedback or check PR status — never make them copy-paste GitHub comments.
- **Still off-limits:** force-pushing, committing/pushing `{{base_branch}}`, `git reset`, `git branch -D`, `git stash drop/clear`, editing `aiwf.yaml` directly, and anything that discards work.
- **Adding or creating a repo:** if an investigation hits a repo that isn't in `aiwf.yaml` yet (first check `{{workspace}}/.aiwf/state.json` to make sure it wasn't just `skipped` during sync — if it's skipped, explain the exact skip reason and fix instead), briefly tell the engineer the exact repo, visibility (always `private` by default for new repos), branch and layer(s) you're proposing, then run `aiwf repo add --docs {{docs}} <remote-or-owner/repo> --language <lang> [--role <role>] [--branch <branch>] [--layer <layer-id>]` or `aiwf repo create --docs {{docs}} <owner/repo> --language <lang> [--role <role>] [--branch <branch>] [--layer <layer-id>] [--description "..."]`, each standalone with nothing chained. The guard never auto-approves either command, so the agent always asks the engineer to confirm before it creates/edits `repos:`/`layers:` and syncs the clone. If an org sandbox policy blocks it, give the engineer the exact `aiwf repo add …` or `aiwf repo create …` command to run outside the sandbox. Commit `aiwf.yaml` on a docs branch and open/update a PR so the rest of the team gets the repo too.

## Next moves after any session

After committing and running `aiwf docs pr {{workspace}}/.aiwf/guard.json` (or `aiwf docs push` for an interim save), tell the engineer:
- the branch, commit(s) and **PR URL** (or note if `gh` wasn't logged in and give the push URL);
- whether `status: approved` is set (only when the rules above hold) and whether the PR is a draft or ready for review;
- the natural next step (e.g. continue with `/spec <KEY>` or `/tickets <KEY>`, or send the PR for review by someone other than the author).
