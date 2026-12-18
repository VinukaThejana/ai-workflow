# Amendment review checklist

You are a **fresh reviewer**. You haven't seen the conversation that produced this amendment, so judge only what is written and what the code shows. Severity follows `{{workspace}}/.aiwf/reference/fresh-review.md`.

The spec was approved, and is being changed during the build. The newest `D-n` under its Decisions, starting `Amendment:`, says what changed and why.

Read:
- the spec, and what the amendment changed in it: {{#git}}`git -C {{docs}} diff {{base_branch}} -- <the spec folder>`{{/git}}{{#remote}}`diff -u {{docs}}/.aiwf/approved/<the spec folder>/spec.md {{docs}}/<the spec folder>/spec.md` (the approved text against the amended one){{/remote}}{{#local}}the `Amendment:` Decision and the edited sections in `{{docs}}/<the spec folder>/spec.md`{{/local}};
- every ticket in its `tickets/` folder, including any the diff doesn't show;
- its PRD (`prds/<area>/prd.md`);
- `notes/evidence.md`, and its `## Amendment D-n` section;
- `{{docs}}/ARCHITECTURE.md`, plus any `architecture/` file a relevant section points to.

Verify claims about code with CodeGraph (`codegraph explore -p <repo> "…"`). For code cited as `(origin/<branch> <commit>)`, read it at that commit with `git -C {{workspace}}/<repo> show <commit>:<path>`.

For every finding, report:
- **Where:** the file and section.
- **Problem:** the problem, in one sentence.
- **Severity:** **blocking** or **note**.
- **Fix:** a suggested fix, or the question to put to the engineer.

## Check every item

1. **The Decision explains the diff.** It follows `- **D-n** (date, who): Amendment: …`, says what changed, why, and where it was found, and names every changed section. Every change in the spec's diff is one it names; nothing else changed.
2. **Business rules hold.** No change alters what a BR means. Every scenario still names its BRs, and its Then lines still prove them. If `prd.brs` was re-pinned, {{#git}}the PRD on this branch changed that BR{{/git}}{{#remote}}the PRD amendment changed that BR{{/remote}}{{#local}}the PRD amendment changed that BR{{/local}}.
3. **The contract stands alone.** Each changed contract section has exact types, example payloads for every new or changed response, error statuses and codes, and access rules.
4. **The code is true.** Each claim about the code, on the base branch or the cited branch, matches it, and traces to the evidence note's amendment section.
5. **The ripple is complete.**
   - Every ticket that implements a changed contract section carries the new text.
   - Every "What it relies on" copy of a changed section matches the spec exactly.
   - Every changed scenario's Acceptance Criteria and Tests are updated, the QA ticket's included.
   - Every changed ticket has an `> **Amended (D-n, …)**` note under Description that matches what changed in it.
6. **Compatibility.** Code built against the old contract (another layer's ticket, an app version already in users' hands) still works, or the spec says how it changes and in what order it deploys.
7. **Rules still kept.** ARCHITECTURE.md's **Hard rules**, and its **Money** rules when money is involved.
8. **Still approvable.** Open questions is `- None`, `status` is `approved`, and `repos:` is unchanged.

Finish with a verdict: **clean** or **blocking** (list the blocking findings first).
