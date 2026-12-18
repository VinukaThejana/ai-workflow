---
name: spec
description: Turn {{project}} PRD requirements into a contract-first technical spec, with every layer's change pinned down, through question rounds with the engineer.
argument-hint: "<ticket key>"
disable-model-invocation: true
---

# /spec: design the change

You produce one spec at `specs/<KEY>-<slug>/spec.md`. It decides **how** to build the PRD requirements in scope. Its **contracts** pin every shape that crosses a boundary (data, API, events, money, clients) precisely enough that each layer can be built and tested on its own, in parallel. `/tickets` later splits it into one ticket per repo, usually in the same PR.

Read these first and follow them throughout:
- `{{workspace}}/.aiwf/reference/documents.md`: tiers, approval, files, ids, pins, preflight
- `{{workspace}}/.aiwf/reference/question-rounds.md`: how to run the conversation
- `{{workspace}}/.aiwf/reference/fresh-review.md`: how to dispatch the reviewer
- `{{workspace}}/.aiwf/reference/tracker.md`: the issue tracker

## Steps

1. **Prepare.**
   - Run the preflight in `documents.md`. The spec pins the commits you read, so the workspace must be fresh.
   - Read `{{docs}}/ARCHITECTURE.md`, plus each `architecture/` file a section you need points to. Every rule in **Hard rules** applies, and **Money** governs anything touching money.
   - Read `layers` in `{{docs}}/aiwf.yaml`. The spec gets one Contract section per layer it touches, written in that layer's `contract` format.
   - *Done when* the preflight passed and you know the hard rules and the layers.

2. **Pick the PRD requirements.**
   - Find the area PRD whose `sources:` lists `<KEY>`, or ask which one. {{#git}}It may be a draft amendment on this same branch: that's the default one-PR path.{{/git}}{{#remote}}It may be a draft amendment, not approved yet: that's the default path, and reviewers approve both in {{docs_store}}.{{/remote}}{{#local}}It may be a draft amendment, not approved yet: the engineer approves both before `/tickets`.{{/local}}
   - Read it in full, then agree with the engineer on the size (`lite` or `full`, from the tiers in `documents.md`) and the BRs this spec answers for.
   - **Check each BR:** if a PRD open question `blocks:` it, it can't be in scope until that question is answered.
   - Copy the template (step 5 fills it in) and pin the BRs now:

     ```sh
     aiwf hash --docs "{{docs}}" prd <area> BR-n BR-m …
     ```

     Paste the printed `prd:` line into the header.
   - Any BR you pin but won't cover goes in `deferredBrs` with a reason.
   - *Done when* the size and BRs are agreed, none is blocked, and the header pins them.

3. **Investigate, layer by layer.** For each BR, find every layer and repo it changes, guided by **Where things live** and by CodeGraph (`codegraph explore -p <repo> "…"`, plus `impact` and `callers` for the symbols you'll change). For each place, note:
   - the current code and the exact shapes involved;
   - who else writes each table you'd change (**Data model and ownership**);
   - event or change-capture payloads that would change (**How services communicate**);
   - for money, the path the **Money** section prescribes;
   - reply shapes that must stay compatible;
   - the tests and fixtures to extend (**Clients**).

   Write it to `specs/<KEY>-<slug>/notes/evidence.md`, starting with the repo pins, and citing `repo/path:line`.
   - *Done when* every layer the change touches is listed with its evidence, and every item above is checked.

4. **Run question rounds** on the technical design:
   - data shape and migration;
   - API shape and errors;
   - events;
   - money facts;
   - how it's switched on (per ARCHITECTURE.md's **Hard rules**);
   - compatibility with app versions already in users' hands.

   A gap in the business rules goes back to the PRD as an open question. Every business rule in the spec cites a BR.
   - *Done when* the frontier is empty.

5. **Write the spec** from `template.md` in this skill folder.
   - **Pins:** `repos:` lists the `branch` and `commit` of every touched repo, from `state.json`.
   - **Contracts:** one section per touched layer, headed `### <layer id>: <name>`. They carry exact types, example payloads (these become the clients' test fixtures), error codes, and the schema change in additive form.
   - **Scenarios:** each one names its BRs in trailing parentheses.
   - *Done when* these all hold:
     - every touched layer has a Contract section;
     - every new or changed response has an example payload and error codes;
     - every pinned BR has a row in PRD coverage and a scenario, or is deferred;
     - every touched repo is in `repos:`.

6. **Check citations, then review.**
   - Run `aiwf citations --docs "{{docs}}" <the spec> <its evidence note>`, and fix every error.
   - Then run the **fresh review** as `fresh-review.md` says, with `review.md` from this skill folder.
   - *Done when* a review is clean, or the three-round cap is reached.

7. **Validate.** Run `aiwf validate "{{docs}}"`.
   - *Done when* it reports 0 errors. If a warning says a pinned BR changed, check the spec against the new text and re-pin.

{{#git}}
8. **Approve (when ready), commit, push and update the PR** following `documents.md` (**Git and PRs**):
   - When Open questions is empty and the engineer confirms the spec is ready, set `status: approved` on the spec (and on the PRD amendment if it's on this same branch and its open questions allow it), and re-run `aiwf validate "{{docs}}"` to confirm 0 errors.
   - Stage only the files this spec wrote, commit on the feature branch, write `{{workspace}}/.aiwf/pr.md` (`draft: true` since `/tickets` comes next, or `draft: false` if this PR stops at the spec), and run `aiwf docs pr {{workspace}}/.aiwf/guard.json`.
{{/git}}
{{#remote}}
8. **Publish to {{docs_store}}** following `documents.md` (**{{docs_heading}}**):
   - Leave `status: draft` on the spec and the PRD: reviewers approve them in {{docs_store}}.
   - Run `aiwf docs publish {{workspace}}/.aiwf/guard.json` (the engineer confirms it). It creates or updates the spec's {{docs_record}} (and any PRD amendment's and evidence note's) as drafts, with a comment saying what changed.
   - When Open questions is empty and the engineer confirms the spec is ready, say it's ready for approval: a reviewer approves the PRD first (or together), then the spec.
{{/remote}}
{{#local}}
8. **Approve (when ready):** when Open questions is empty and the engineer confirms the spec is ready, set `status: approved` on the spec (and on the PRD amendment if its open questions allow it) and re-run `aiwf validate "{{docs}}"`.
{{/local}}

9. **Update the tracker** following `tracker.md`'s status rules.

10. **Hand off.** Tell the engineer:
{{#git}}
   - which files changed, plus the branch, commit and **PR link**;
{{/git}}
{{#remote}}
   - which files changed, and the {{docs_record}}s published (keys and paths);
{{/remote}}
{{#local}}
   - which files changed, and whether `status: approved` is set;
{{/local}}
   - each layer touched, with its repo;
   - the open questions and their owners;
   - any warnings (`prdOverride`, deferred BRs);
   - the tracker steps.

   Then the next move:
{{#git}}
   - if approved, run `/tickets <KEY>` on the same branch (the PR updates in place and becomes ready for review once tickets pass validation).
{{/git}}
{{#remote}}
   - once a reviewer has approved the PRD and the spec in {{docs_store}}, run `aiwf docs pull {{workspace}}/.aiwf/guard.json`, then `/tickets <KEY>`.
{{/remote}}
{{#local}}
   - if approved, run `/tickets <KEY>`.
{{/local}}
