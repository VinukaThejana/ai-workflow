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

1. **The docs repo must be a git repo with a `{{base_branch}}` branch.** Check with `git -C "{{docs}}" rev-parse --verify {{base_branch}}`. If that fails, stop and ask the engineer to make the first commit there.
2. **Ask the engineer to bring their branch up to date with `{{base_branch}}`** (pull or rebase). Other people's merged PRD amendments may be missing otherwise. You can't pull: the sandbox has no network.
3. **Freshness:** run `/workspace-sync` at the start of every session, before you read any code. PRDs describe current behaviour and specs pin the commits you read, so both need the latest base branches.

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
- **Outside the team:** the developer takes open questions back to the client. While questions are open, the source ticket sits in the clarification status (see `jira.md`).

## Evidence notes

An evidence note records what the code does today, citing `repo/path:line` for every claim. Find the facts with `codegraph explore -p <repo> "…"`, and start the note with the repo pins it was written against (copy them from `state.json`). Every statement about current behaviour in a PRD or spec must trace to a line in an evidence note.

### After `/ask`

When `/prd` or `/bug-spec` starts in a session that already ran `/ask`, that conversation is the starting point, not the evidence:
- **Source text:** without a ticket, write what the conversation settled (the question, the answers that matter, and what the engineer wants changed or fixed) as the source input file, under a `DRAFT-n` key (`jira.md`).
- **Findings:** reuse them to aim the investigation, then re-check each one you rely on. A sync since `/ask` may have moved the code. Copy each into the evidence note with its citation, so `aiwf citations` checks it; a finding on another branch keeps its `(origin/<branch> <commit>)` tag.
- **Facts already given** (an order id, the environment, a time) don't need asking again.

## Pins

- **`repos:`** pins each touched repo's branch and commit, copied from `{{workspace}}/.aiwf/state.json`. Only repos listed under `repos` there have pins. A repo under `skipped` must be synced before you rely on it.
- **`prd: { area, brs: { BR-n: <hash> } }`** pins the exact text of each requirement the spec answers for. Print it with `aiwf hash --docs "{{docs}}" prd <area> BR-n …`. If a pinned requirement is edited later, validation warns on the spec *(validated)*.
- **`specHash:`** in a ticket pins its spec. Print it with `aiwf hash --docs "{{docs}}" spec <KEY>`. If the spec changes later, validation warns that the tickets are stale *(validated)*.

## Git

In the code repos, git is read-only (`log`, `show`, `diff`, `grep`, `status`). To read a branch other than the base, follow `branches.md`.

In the docs repo you also branch, stage, commit and push, yourself: these run without asking the engineer. Tell them the branch and what each commit holds.
- **Branch:** before writing, `git -C "{{docs}}" switch -c <KEY>-<slug>` from an up-to-date `{{base_branch}}`. If the engineer is already on a branch for this change, stay on it. Never commit on `{{base_branch}}`.
- **Commit:** once the documents pass `aiwf validate`, `git -C "{{docs}}" add <paths>` and `git -C "{{docs}}" commit -m "<message>"`. Stage only the files this change wrote.
- **Push:** run exactly `aiwf docs push {{workspace}}/.aiwf/guard.json`, alone, with nothing chained to it. It's the only call the sandbox lets reach GitHub. It pushes the current branch, refuses `{{base_branch}}`, and never forces. `git push` is refused.
- **Not yours:** pull, fetch, merge, rebase, reset, and anything that discards work. Opening the PR is the engineer's, from the link the push prints.

## Next moves after any session

Tell the engineer:
- set `status: approved` only when the rules above hold;
- the branch you committed and pushed; they open one PR for the change (PRD amendment, spec and tickets together, unless it's PRD first) from the link the push printed;
- the PR merges after review by someone other than the author.
