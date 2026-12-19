---
name: prd
description: Turn a {{project}} business requirement (a ticket, meeting notes, or a conversation) into a new or amended area PRD, through question rounds with the engineer.
argument-hint: "<ticket key, or nothing>"
disable-model-invocation: true
---

# /prd: record a business requirement

You produce or amend **one area PRD** in business language: every rule testable, and every assumption either decided or recorded as an open question. The PRD is the business truth that `/spec` builds on.

Read these first and follow them throughout. They're the single source for the rules this skill uses:
- `{{workspace}}/.aiwf/reference/documents.md`: tiers, approval, files, ids, open questions, pins, preflight
- `{{workspace}}/.aiwf/reference/question-rounds.md`: how to run the conversation
- `{{workspace}}/.aiwf/reference/fresh-review.md`: how to dispatch the reviewer
- `{{workspace}}/.aiwf/reference/tracker.md`: reading the issue, and tracker writes

## Steps

1. **Prepare.**
   - Run the preflight in `documents.md`.
   - Read `{{docs}}/ARCHITECTURE.md`, at least **Hard rules** and **Where things live**.
   - *Done when* the preflight passed and you know the platform's hard rules.

2. **Take in the requirement** as `tracker.md` says: an issue, pasted notes or a document, or a new issue key if there's none. After `/ask` in this session, it can be what that conversation settled (`documents.md`, **After `/ask`**).
   - *Done when* you hold the full source text and its key.

3. **Restate and challenge.** In one short message, tell the engineer:
   - what the source literally asks;
   - what it most likely means;
   - where it is vague, contradicts itself, or collides with the code, an existing PRD rule or an `ARCHITECTURE.md` hard rule.

   Then propose the **size tier** (`documents.md`): Tier 0, Lite or Full.
   - **Tier 0:** stop here and tell the engineer the work needs no specs artefact.
   - *Done when* the engineer has confirmed or corrected the restatement and the tier.

4. **Find the area.**
   - List `{{docs}}/prds/` and pick the feature area. Prefer amending an existing area.
   - If none fits, propose a kebab-case name and confirm it.
   - Read the area PRD in full.
   - Save the source text as `prds/<area>/inputs/<YYYY-MM-DD>-<KEY>.md`.
   - For a new area, copy `template.md` from this skill folder to `prds/<area>/prd.md` now, so the question rounds can record into it.
   - *Done when* the area is agreed, the PRD file exists, and you know every existing BR.

5. **Investigate current behaviour.**
   - Start from any `/ask` findings in this session, re-checked (`documents.md`, **After `/ask`**).
   - Use CodeGraph (`codegraph explore -p <repo> "…"`, guided by **Where things live**). Find what the platform does today in the parts this requirement touches, and the existing rules it must fit with: an existing model for the same thing, a cap, a schedule, a money rule, a paused feature.
   - Write it to `prds/<area>/inputs/<YYYY-MM-DD>-<KEY>-evidence.md`, starting with the repo pins, and citing `repo/path:line` for each claim.
   - If the requirement touches money, read ARCHITECTURE.md's **Money** section. Each open finance question it depends on becomes an Open question owned by Finance, with `blocks:` naming the affected BRs.
   - *Done when* every current-behaviour statement you'll make has an evidence line, and every collision with existing behaviour is listed.

6. **Run question rounds** on the business rules:
   - what counts;
   - edge cases at every boundary (time, money, cancellation, refund, partial states);
   - conflicts with existing rules;
   - success measures;
   - scope.

   Record into the PRD as you go.
   - *Done when* the frontier is empty.

7. **Finish the PRD.**
   - Add BRs after the highest id ever used. Give each BR a worked-examples table with exact expected outcomes, including at least one boundary case.
   - Fill **Current behaviour** in business words, linking the evidence note.
   - Add an **Amendments** entry, and put the key in `sources:`.
   - Scope every open question with `blocks:` where it affects only some BRs.
   - Leave `status: draft`.
   - *Done when* every decision from step 6 sits in a BR, a Decision or Out of scope, and every unanswered point is an Open question with an owner.

8. **Check citations, then review.**
   - Run `aiwf citations --docs "{{docs}}" <the PRD> <the evidence note>`, and fix every error. A missing file or line means the evidence is wrong.
   - Then run the **fresh review** as `fresh-review.md` says, with `review.md` from this skill folder.
   - *Done when* a review is clean, or the three-round cap is reached.

9. **Validate.** Run `aiwf validate "{{docs}}"`.
   - *Done when* it reports 0 errors.

{{#git}}
10. **Commit, push and open/update the PR** following `documents.md` (**Git and PRs**):
    - Ensure you're on the feature branch (never `{{base_branch}}`), stage only the files this PRD change wrote, and commit.
    - **PRD first (ready for sign-off):** if Open questions allow `status: approved`, set `status: approved`, re-validate, commit, write `{{workspace}}/.aiwf/pr.md` (`draft: false`), and run `aiwf docs pr {{workspace}}/.aiwf/guard.json`.
    - **Default one-PR path (or open questions remain):** write `{{workspace}}/.aiwf/pr.md` (`draft: true`) and run `aiwf docs pr {{workspace}}/.aiwf/guard.json` so the draft is backed up and visible early.
{{/git}}
{{#remote}}
10. **Publish to {{docs_store}}** following `documents.md` (**{{docs_heading}}**):
    - Leave `status: draft`: only a reviewer approves, in {{docs_store}} (a reviewer {{docs_approve}}); never set it yourself.
    - Run `aiwf docs publish {{workspace}}/.aiwf/guard.json` (the engineer confirms it). It creates or updates the PRD's {{docs_record}} (and the evidence note's) as a draft, {{docs_change_note}}.
    - If Open questions would allow approval, say so: the PRD is ready for a reviewer to approve in {{docs_store}}.
{{/remote}}
{{#local}}
10. **Approve (when ready):** if Open questions allow `status: approved` and the engineer confirms the PRD is ready, set `status: approved` and re-run `aiwf validate "{{docs}}"`. Otherwise leave `status: draft`.
{{/local}}

11. **Update the tracker** following `tracker.md`'s status rules.

12. **Hand off.** Tell the engineer:
    - which files changed, and the BR ids added or changed;
{{#git}}
    - the branch, commit and **PR link**;
{{/git}}
{{#remote}}
    - the {{docs_record}}s published (keys and paths), and whether the PRD is ready for approval in {{docs_store}};
{{/remote}}
{{#local}}
    - whether `status: approved` is set or still `draft`;
{{/local}}
    - the open questions, their owners, and which BRs they block;
    - the tracker steps, per `tracker.md`.

    Then the next move:
{{#git}}
    - **By default:** continue with `/spec <KEY>` on the same branch (the PR updates in place as `/spec` and `/tickets` finish).
    - **PRD first:** send the PR link for business-rule review.
{{/git}}
{{#remote}}
    - **By default:** continue with `/spec <KEY>`; it reads this draft PRD, and both are approved in {{docs_store}} before `/tickets`.
    - **PRD first:** ask the client or PM to review the PRD's {{docs_record}} and approve it (a reviewer {{docs_approve}}), then run `aiwf docs pull` before `/spec`.
{{/remote}}
{{#local}}
    - **By default:** continue with `/spec <KEY>`.
    - **PRD first:** review the PRD locally, approve it (`status: approved`), then run `/spec`.
{{/local}}
