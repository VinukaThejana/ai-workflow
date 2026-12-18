---
name: bug-spec
description: Turn a {{project}} bug report into a short bug spec (symptom, evidenced root cause, fix per layer, and a regression test that fails before the fix), tied to the PRD rule the bug breaks.
argument-hint: "<ticket key>"
disable-model-invocation: true
---

# /bug-spec: specify a fix

You produce one bug spec at `specs/<KEY>-<slug>/spec.md`, with `kind: bug` and usually `size: lite`. A bug is the code breaking an intended rule, so a bug spec always pins that rule: a PRD `BR-n`. If no PRD records the rule yet, you add it as an amendment in the same PR. The fix's tickets come from `/tickets`, on the same branch.

Read these first and follow them throughout:
- `{{workspace}}/.aiwf/reference/documents.md`: tiers, approval, files, ids, pins, preflight
- `{{workspace}}/.aiwf/reference/question-rounds.md`: how to run the conversation
- `{{workspace}}/.aiwf/reference/fresh-review.md`: how to dispatch the reviewer
- `{{workspace}}/.aiwf/reference/tracker.md`: reading the report, and tracker writes
- `{{workspace}}/.aiwf/reference/branches.md`: reading the branch an environment runs, and citing it

## Steps

1. **Prepare.**
   - Run the preflight in `documents.md`. The root cause must be found in current code.
   - Read `{{docs}}/ARCHITECTURE.md`: **Hard rules**, **Where things live** and **Known contradictions**.
   - *Done when* the preflight passed.

2. **Take in the report** as `tracker.md` says. With Jira, the bug can come from any intake project in `aiwf.yaml`.
   - Pull out the facts it gives: steps, expected vs actual, ids, times, app versions and environment. After `/ask` in this session, the report can be that conversation (`documents.md`, **After `/ask`**).
   - If a fact you need is missing (an order id, a time, the environment), ask for exactly that fact.
   - *Done when* you can state the symptom precisely, with the conditions it appears under.

3. **Find the root cause in the code.** Trace the path from the symptom to the cause with CodeGraph (`codegraph explore -p <repo> "…"`, `callers`, `impact`), across repos where the path crosses them.
   - Start from any `/ask` findings in this session, re-checked (`documents.md`, **After `/ask`**).
   - The bug happens on the branch its environment runs, which may differ from the base branch. Read that branch as `branches.md` says, and check whether the base branch already differs there (a fix that's merged but not yet deployed, or the reverse).
   - Write the trace to `specs/<KEY>-<slug>/notes/evidence.md`, starting with the repo pins, and citing `repo/path:line` at each hop.
   - If the code alone doesn't settle the cause, list the competing hypotheses and the one piece of data that would tell them apart (a log line, a row, a request), and ask for it.
   - *Done when* one cause is supported by evidence and explains every reported fact.

4. **Check the size before writing anything else.** Does the fix need a schema change, a new or changed API contract, or a change to how money is computed?
   - **Yes:** it isn't a bug fix. Stop, and tell the engineer to run `/spec <KEY>`.
   - **Otherwise:** pick `lite`, or `full` if it spans more than two repos.
   - *Done when* the size is agreed, or you've handed it to `/spec`.

5. **Find the rule the bug breaks.** Search the area PRDs in `{{docs}}/prds/` for the BR that states the intended behaviour.
   - **No PRD records it:** add it as a new BR in the right area PRD, following `../prd/template.md` and its language rules (one requirement, with its examples table, and an Amendments entry). Agree it with the engineer. It goes in the same PR.
   - Copy `template.md` from this skill folder and pin the BR:

     ```sh
     aiwf hash --docs "{{docs}}" prd <area> BR-n
     ```
   - *Done when* the intended behaviour is a pinned BR that both of you agree on.

6. **Run question rounds** on the fix:
   - where to fix it (at the cause);
   - what else the cause affects (`impact`);
   - damaged data: repair it, or leave it.
   - *Done when* the frontier is empty.

7. **Write the bug spec.**
   - Pin every touched repo's `branch` and `commit` from `state.json`.
   - Name the regression test, state exactly what it asserts, and **argue from the code path in the evidence note** why it fails at the pinned commit.
   - *Done when* every template section is filled in, or reads "None".

8. **Check citations, then review.**
   - Run `aiwf citations --docs "{{docs}}" <the bug spec> <its evidence note>`, and fix every error.
   - Then run the **fresh review** as `fresh-review.md` says, with `review.md` from this skill folder.
   - *Done when* a review is clean, or the three-round cap is reached.

{{#git}}
9. **Validate, commit, push and update the PR.**
   - Run `aiwf validate "{{docs}}"`, reaching 0 errors.
   - When Open questions is empty and the engineer agrees, set `status: approved` on the bug spec (and on the PRD amendment, if one was added) and re-validate.
   - Commit on the bug branch (created during preflight from fresh `origin/{{base_branch}}`), write `{{workspace}}/.aiwf/pr.md` (`draft: true` until `/tickets` finishes), and run `aiwf docs pr {{workspace}}/.aiwf/guard.json`.
   - Update the tracker following `tracker.md`'s status rules.
{{/git}}
{{#remote}}
9. **Validate and publish to {{docs_store}}** following `documents.md` (**{{docs_heading}}**).
   - Run `aiwf validate "{{docs}}"`, reaching 0 errors. Leave `status: draft`: reviewers approve in {{docs_store}}.
   - Run `aiwf docs publish {{workspace}}/.aiwf/guard.json` (the engineer confirms it). It creates or updates the bug spec's {{docs_record}} (and any PRD amendment's and evidence note's) as drafts.
   - When Open questions is empty and the engineer agrees, say the bug spec is ready for a reviewer to approve in {{docs_store}}.
   - Update the tracker following `tracker.md`'s status rules.
{{/remote}}
{{#local}}
9. **Validate and approve (when ready).**
   - Run `aiwf validate "{{docs}}"`, reaching 0 errors.
   - When Open questions is empty and the engineer agrees, set `status: approved` on the bug spec (and on the PRD amendment, if one was added) and re-validate.
   - Update the tracker following `tracker.md`'s status rules.
{{/local}}

10. **Hand off.** Tell the engineer:
    - the root cause, in one sentence with its location;
{{#git}}
    - which files changed, plus the branch, commit and **PR link**;
{{/git}}
{{#remote}}
    - which files changed, and the {{docs_record}}s published (keys and paths);
{{/remote}}
{{#local}}
    - which files changed, and whether `status: approved` is set;
{{/local}}
    - any PRD amendment;
    - the open questions;
    - the tracker steps.

{{#git}}
    Then the next move: run `/tickets <KEY>` on the same branch (the PR updates in place and becomes ready for review once tickets pass validation).
{{/git}}
{{#remote}}
    Then the next move: once a reviewer approves the bug spec in {{docs_store}}, run `aiwf docs pull {{workspace}}/.aiwf/guard.json`, then `/tickets <KEY>`.
{{/remote}}
{{#local}}
    Then the next move: if approved, run `/tickets <KEY>`.
{{/local}}
