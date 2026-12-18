---
name: amend
description: Change an approved {{project}} spec when building it shows a contract must differ, and carry the change into its tickets, so the spec and tickets keep matching what is built.
argument-hint: "<ticket key> <what had to change, and why>"
disable-model-invocation: true
---

# /amend: change an approved spec during the build

A developer building a ticket finds that the spec's contract can't hold as written: a field needs another type, an error case was missed, an endpoint needs another shape. Without an amendment the code moves on and the spec stops being true. You record the change in the spec as a Decision, edit only what it changes, and carry it into every ticket that copies or relies on that text. The result is {{#git}}one small docs PR that the developer's code PR links to{{/git}}{{#remote}}an amended spec, approved again in {{docs_store}}, whose {{docs_record}} the developer's code PR links to{{/remote}}{{#local}}an amended spec and updated tickets in `{{docs}}`{{/local}}.

`/amend` is for **technical** changes inside the spec's existing layers and repos. The business rules (the PRD's BRs) stay as they are.

Read these first and follow them throughout:
- `{{workspace}}/.aiwf/reference/documents.md`: approval, ids, pins, preflight, changing an approved spec
- `{{workspace}}/.aiwf/reference/question-rounds.md`: how to run the conversation
- `{{workspace}}/.aiwf/reference/fresh-review.md`: how to dispatch the reviewer
- `{{workspace}}/.aiwf/reference/tracker.md`: the issue tracker
- `{{workspace}}/.aiwf/reference/branches.md`: reading the developer's branch, and citing it

## Steps

1. **Prepare.**
{{#git}}
   - Run the preflight in `documents.md` (`aiwf docs sync` fetches both code branches — including the developer's unmerged feature branch — and the docs repo's `origin/{{base_branch}}`).
   - Find the spec (`specs/<KEY>-*/spec.md`). It must be approved on `origin/{{base_branch}}`: check with `git -C "{{docs}}" show origin/{{base_branch}}:specs/<folder>/spec.md`.
     - If it isn't merged yet, there's nothing to amend: switch to that spec's open branch instead and update it with `/spec` and `/tickets` in the PR it's already in. Tell the engineer and stop.
   - Prepare the amendment branch **yourself** (never ask the engineer to switch branches): stash any unrelated WIP if needed, and create `amend-<KEY>-<short-slug>` from fresh `origin/{{base_branch}}` (`git -C "{{docs}}" switch -c amend-<KEY>-<short-slug> --no-track origin/{{base_branch}}`) — unless already on an amendment branch for this change.
   - Read the spec, its `notes/evidence.md`, every file in its `tickets/` folder, and `{{docs}}/ARCHITECTURE.md`'s **Hard rules** (and **Money** if the spec touches money).
   - *Done when* the preflight passed, you're on the amendment branch, and you've read the approved spec and its tickets.
{{/git}}
{{#remote}}
   - Run the preflight in `documents.md` (`aiwf docs sync` fetches the code branches — including the developer's unmerged feature branch — and pulls the documents from {{docs_store}}).
   - Find the spec (`specs/<KEY>-*/spec.md`). It must be approved in {{docs_store}}: `{{docs}}/.aiwf/approved/specs/<folder>/spec.md` exists and matches it.
     - If it isn't approved yet, there's nothing to amend: update the draft with `/spec` and `/tickets` instead. Tell the engineer and stop.
   - Read the spec, its `notes/evidence.md`, every file in its `tickets/` folder, and `{{docs}}/ARCHITECTURE.md`'s **Hard rules** (and **Money** if the spec touches money).
   - *Done when* the preflight passed and you've read the approved spec and its tickets.
{{/remote}}
{{#local}}
   - Run the preflight in `documents.md` (`aiwf docs sync` fetches the code branches, including the developer's unmerged feature branch).
   - Find the spec (`specs/<KEY>-*/spec.md`). It must have `status: approved`.
     - If it isn't approved yet, there's nothing to amend: update the draft with `/spec` and `/tickets` instead. Tell the engineer and stop.
   - Read the spec, its `notes/evidence.md`, every file in its `tickets/` folder, and `{{docs}}/ARCHITECTURE.md`'s **Hard rules** (and **Money** if the spec touches money).
   - *Done when* the preflight passed and you've read the approved spec and its tickets.
{{/local}}

2. **Take in the change.** The engineer describes what had to change, in the argument or in reply. Find out, asking only for what's missing:
   - which ticket they were building;
   - where the code is: the repo and branch (it's often an unmerged feature branch).

   Read that code as `branches.md` says, and state the change in three parts, each cited:
   - **The spec says:** the contract text, quoted with its section (`### <layer id>`, `S-n`, Rollout).
   - **It needs to be:** the new shape or behaviour, citing the code (`repo/path:line (origin/<branch> <commit>)`) when it's already written.
   - **Because:** the reason, citing the code or fact that forces it.

   An `aiwf validate` warning that a pinned BR changed is also a trigger: the PRD was amended, and the spec must follow. Then "it needs to be" is the new BR text.
   - *Done when* the engineer agrees with your three-part statement.

3. **Decide whether it's an amendment.** Put this to the engineer as one question with your recommended answer:
   - **The code is wrong; the spec stands.** No amendment. The developer changes the code to match the contract. If wrong code has already reached `{{base_branch}}`, that's `/bug-spec`. Stop.
   - **A business rule changes.** A BR's worked examples no longer hold, or users would see something the PRD doesn't say. That's a PRD change: {{#git}}run `/prd` on this branch to amend the BR{{/git}}{{#remote}}run `/prd` to amend the BR{{/remote}}{{#local}}run `/prd` to amend the BR{{/local}} (the client may need to agree), then run `/amend` again. Stop.
   - **Too big for an amendment.** It adds a layer or a repo the spec doesn't pin, needs a new table or a change to how money is computed in a `lite` spec, or reworks most of the contracts. Stop and tell the engineer it needs a new design through `/spec`.
   - **A technical change, and the business rules hold.** Amend. Go on.
   - *Done when* the engineer has chosen. Continue only for the last answer.

4. **Map the impact.** List:
   - every spec section the change touches: Contract sections, Scenarios, PRD coverage, Rollout;
   - every ticket whose `### What this ticket implements` or `### What it relies on` copies a touched contract section, or whose `scenarios` lists a touched scenario. The QA ticket lists every scenario.

   Ask the engineer where each affected ticket stands: **not started**, **in progress** or **built** (its PR merged). A built ticket is updated in place like the others, but its work must be reopened, so the hand-off names it.

   Show the impact as a table (section or ticket, what changes, status) and get the engineer's agreement.
   - *Done when* the engineer has agreed the table.

5. **Run question rounds** on the new contract details, as `question-rounds.md` says:
   - exact types, example payloads and error codes for every new or changed shape;
   - compatibility: code already built against the old contract (a built ticket, an app version already in users' hands), and how it keeps working or is changed;
   - deploy order, if the change alters it.

   **The amendment can't leave an open question.** An approved spec has none. If one can't be answered now, stop: list it with its owner in the hand-off, and amend once it's answered.
   - *Done when* the frontier is empty.

6. **Write the amendment.**
   - **Decision:** add the next `D-n` under Decisions:

     ```markdown
     - **D-<n>** (<YYYY-MM-DD>, <who decided>): Amendment: <what changed> because <why>. Found while building ticket <NN> (`<repo>`, `origin/<branch>`). Changes <the sections, e.g. "### api, S-3">.
     ```

   - **Spec:** edit only the sections in the agreed table, to the standard `/spec` sets: exact types, example payloads, error codes, additive schema changes. Keep `status: approved` and `- None` under Open questions.
     - **Scenarios** keep their ids. Edit one in place; a new scenario takes the next id. Each still names the BRs it proves.
     - **A changed BR** (step 2's PRD trigger): re-pin it with `aiwf hash --docs "{{docs}}" prd <area> <every pinned BR>`, and paste the printed `prd:` line.
     - **Leave `repos:` alone.** The pins are the baseline the spec was written from, and `aiwf drift` compares against them. Code on the developer's branch is cited with its `(origin/<branch> <commit>)` tag instead.
   - **Evidence:** append a `## Amendment D-<n>` section to `notes/evidence.md`, citing the code behind step 2's statement.
   - **Tickets:** for each ticket in the table:
     - replace `### What this ticket implements` with the spec's new `### <layer id>` section, copied in full, exactly as written; validation checks the copy;
     - replace each changed copy under `### What it relies on`;
     - update the Acceptance Criteria and Tests that come from a changed scenario, the QA ticket's included;
     - add this note at the top of Description:

       ```markdown
       > **Amended (D-<n>, <YYYY-MM-DD>):** <what changed for this ticket, in one or two sentences>.
       ```

   - **`specHash`:** the hash covers the whole spec, so every ticket is now stale. Confirm each ticket outside the table really is unaffected, then set `specHash` in **every** ticket from `aiwf hash --docs "{{docs}}" spec <KEY>`.
   - *Done when* every row of the table is written, the Decision names every changed section, and every ticket carries the new `specHash`.

7. **Check citations, then review.**
   - Run `aiwf citations --docs "{{docs}}" <the spec> <its evidence note>`, and fix every error.
   - Then run the **fresh review** as `fresh-review.md` says, with `review.md` from this skill folder. Name the spec as the document. Also name its PRD, its evidence note, its `tickets/` folder and `{{docs}}/ARCHITECTURE.md`.
   - *Done when* a review is clean, or the three-round cap is reached.

8. **Validate.** Run `aiwf validate "{{docs}}"`.
   - *Done when* it reports 0 errors, and no warning that a ticket's `specHash` or a pinned BR is stale.

9. **Tracker.** Leave statuses alone; the PM moves tickets. For each affected ticket that has a tracker issue (`issueKey`), write a short comment as `tracker.md` says: the contract changed, the spec path and `D-<n>`, and, for a built ticket, that its work must be reopened.

{{#git}}
10. **Commit, push and open/update the PR** following `documents.md` (**Git and PRs**):
    - Stage only the amended spec, evidence note and ticket files, and commit.
    - Write `{{workspace}}/.aiwf/pr.md` (`title: "Amend <KEY>: <what changed>"`, `draft: false`) listing Decision `D-<n>`, which spec sections changed, affected tickets (flagging built tickets to reopen), and the code branch that triggered it.
    - Run `aiwf docs pr {{workspace}}/.aiwf/guard.json`.
{{/git}}
{{#remote}}
10. **Publish to {{docs_store}}** following `documents.md` (**{{docs_heading}}**):
    - Leave the spec's `status:` as it is. Run `aiwf docs publish {{workspace}}/.aiwf/guard.json` (the engineer confirms it): the spec goes back to draft with its approval withdrawn, and the amended tickets are updated, each {{docs_record}} commented with what changed.
    - In the hand-off, list Decision `D-<n>`, which spec sections changed, affected tickets (flagging built tickets to reopen), and the code branch that triggered it, for the reviewer who re-approves the spec.
{{/remote}}
{{#local}}
10. **Confirm approval:** confirm the engineer approves the amended spec and tickets in `{{docs}}`.
{{/local}}

11. **Hand off.** Tell the engineer:
    - the Decision, in one line;
    - which spec sections changed;
    - the ticket table: number, repo, status, what changed, and **reopen** on each built ticket;
{{#git}}
    - the branch, commit and **PR link**;
{{/git}}
{{#remote}}
    - the {{docs_record}}s published (keys and paths), and that the spec waits for re-approval in {{docs_store}};
{{/remote}}
{{#local}}
    - the files amended in `{{docs}}`;
{{/local}}
    - any warnings;
    - the tracker steps.

    Then the next move:
{{#git}}
    - link that docs PR from the code PR that needed it. The docs PR merges first, or together with the code PR, never after it.
{{/git}}
{{#remote}}
    - link the spec's {{docs_record}} from the code PR that needed it. The code PR merges only once the amended spec is approved again in {{docs_store}}.
{{/remote}}
{{#local}}
    - note Decision `D-<n>` in the code PR that needed it.
{{/local}}
