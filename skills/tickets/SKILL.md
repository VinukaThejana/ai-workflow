---
name: tickets
description: Split an approved {{project}} spec into one self-contained markdown ticket per repo (plus a QA integration ticket for full-size specs), or update the existing tickets after the spec changed.
argument-hint: "<ticket key>"
disable-model-invocation: true
---

# /tickets: split a spec into tickets

You turn one **approved** spec into ticket files at `specs/<KEY>-<slug>/tickets/NN-<short-name>.md`:
- **one ticket per repo per layer**, each a single PR that can be built and tested on its own against the spec's contracts;
- for a `full` spec, **one QA integration ticket** (`layer: qa`) covering every scenario. For a `lite` spec it's optional, and there are at most two other tickets.

{{#git}}They usually go in the same PR as the spec.{{/git}}{{#remote}}They're written once the spec is approved in {{docs_store}}, and published as {{docs_record}}s alongside it.{{/remote}}{{#local}}They're written once the spec is approved.{{/local}} A PM assigns them, and a developer reads **only their ticket**, so each one carries everything they need.

Read these first and follow them throughout:
- `{{workspace}}/.aiwf/reference/documents.md`: approval, ids, pins, preflight
- `{{workspace}}/.aiwf/reference/fresh-review.md`: how to dispatch the reviewer
- `{{workspace}}/.aiwf/reference/tracker.md`: § Tickets and the hand-off

## Steps

{{#git}}
1. **Check the gate.** Find the spec (`specs/<KEY>-*/spec.md`). It must have `status: approved` and an empty Open questions. On the same branch, that's the state it will merge in.
{{/git}}
{{#remote}}
1. **Check the gate.** Run `aiwf docs pull {{workspace}}/.aiwf/guard.json`, then find the spec (`specs/<KEY>-*/spec.md`). It must have `status: approved` (set by the pull once a reviewer approved its {{docs_record}} in {{docs_store}}), an empty Open questions, and no approval error from `aiwf validate "{{docs}}"`.
{{/remote}}
{{#local}}
1. **Check the gate.** Find the spec (`specs/<KEY>-*/spec.md`). It must have `status: approved` and an empty Open questions.
{{/local}}
   - If it isn't approved, stop and tell the engineer.
   - Record `specHash` from `aiwf hash --docs "{{docs}}" spec <KEY>`.
   - *Done when* you have the `specHash` of an approved spec.

2. **Check drift.**
   1. Run `/workspace-sync`.
   2. Run `aiwf drift --docs "{{docs}}" <KEY>`.
   3. Act on what it reports:
      - **"CITED FILES CHANGED":** read what changed.
        - If a contract no longer matches the code, stop: the spec needs updating through `/spec`.
        - If it's harmless, say why. Each affected ticket gets a drift note under Description.
      - **A clone on another branch, behind or diverged from its pin, or missing the pinned commit:** stop and tell the engineer. The comparison can't be trusted.
   - *Done when* every repo reports unchanged, or moved with no cited file changed, or each cited change is explained as harmless.

3. **Plan the split.** From the spec's Contracts and Scenarios, list one ticket per (layer, repo) that has work, using the layers and repos in `{{docs}}/aiwf.yaml`. For each ticket, record:
   - number, title and repo;
   - layer;
   - the BRs and scenarios it serves;
   - the tickets it's `blockedBy`.

   Rules for the split:
   - Dependencies follow the contracts: data → API → clients. A client ticket isn't blocked by the API ticket when it can build against the contract's example payloads.
   - A ticket over about **two days** of work splits along a natural seam, such as one endpoint or one screen. A `lite` spec that needs more than two tickets becomes `full`: tell the engineer.
   - For a `full` spec, add the QA ticket: blocked by every other ticket, `scenarios` listing every scenario, and `brs` listing every BR the scenarios cite.

   Show the plan as a table and get the engineer's agreement.
   - **If tickets already exist, this is an update:**
     - keep the numbers and files of tickets that still apply;
     - add new ones after the highest number;
     - list the ones that no longer apply.
     - Ask what to do with each one that no longer applies: delete it, or keep it with a "Superseded" note.
   - *Done when* the engineer has agreed the table.

4. **Write the tickets** from `template.md` in this skill folder, one file each:
   - **Title:** the layer's `surface` from `aiwf.yaml`: `<surface> <Area> – <what>`. The QA ticket is `[QA] <Area> – Integration`.
   - **Labels:** the layer's `labels` plus `spec-<KEY>`. The QA ticket uses `[qa, spec-<KEY>]`.
   - **`type`:** `bug` for a bug spec, otherwise `task`.
   - **`specHash`:** from step 1.
   - **What this ticket implements:** the spec's `### <layer id>` contract section, copied in full, exactly as written. Validation checks the copy.
   - **What it relies on:** the parts of other layers' contracts this ticket builds against, copied in full. For example, the example payloads a client uses.
   - **Acceptance criteria:** the ticket's scenarios, restated as numbered, checkable items for this repo.
   - **Tests:** follow the repo's conventions (ARCHITECTURE.md's **Clients**, and the tests cited in the spec's evidence).
   - *Done when* every agreed row has a file, and every contract is copied in full.

5. **Fresh review** as `fresh-review.md` says, with `review.md` from this skill folder.
   - *Done when* a review is clean, or the three-round cap is reached.

6. **Validate.** Run `aiwf validate "{{docs}}"`.
   - *Done when* it reports 0 errors. Explain any warning in the hand-off.

{{#git}}
7. **Commit, push and open/update the PR** following `documents.md` (**Git and PRs**):
   - Stage only the ticket files (and any superseded deletions) on the spec's branch and commit.
   - Write `{{workspace}}/.aiwf/pr.md` (`draft: false`) summarizing the PRD/spec Decisions, hard-rule overrides, contract changes per layer, ticket split, and any `aiwf validate` warnings or drift notes.
   - Run `aiwf docs pr {{workspace}}/.aiwf/guard.json` so the PR is created (or updated and marked ready for review) automatically.
{{/git}}
{{#remote}}
7. **Publish to {{docs_store}}** following `documents.md` (**{{docs_heading}}**):
   - Run `aiwf docs publish {{workspace}}/.aiwf/guard.json` (the engineer confirms it). Each ticket file becomes a {{docs_record}} in {{docs_store}}. A superseded ticket's {{docs_record}} stays: ask the engineer to archive or close it in {{docs_store}}.
   - Summarize for the reviewers, in the hand-off: the PRD/spec Decisions, hard-rule overrides, contract changes per layer, ticket split, and any `aiwf validate` warnings or drift notes.
{{/remote}}
{{#local}}
7. **Summarize** for the engineer: the PRD/spec Decisions, hard-rule overrides, contract changes per layer, ticket split, and any `aiwf validate` warnings or drift notes.
{{/local}}

8. **Hand off.** Tell the engineer:
   - the ticket table, with numbers, titles, repos and dependencies;
   - for an update, which tickets changed, were added, or were superseded;
   - any drift notes;
{{#git}}
   - the branch, commit and **PR link** (ready for review);
{{/git}}
{{#remote}}
   - the ticket {{docs_record}}s published (keys and paths);
{{/remote}}
{{#local}}
   - the ticket files written in `{{docs}}`;
{{/local}}
   - the tracker steps, per `tracker.md`.
