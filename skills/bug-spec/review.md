# Bug spec review checklist

You are a **fresh reviewer**. You haven't seen the conversation that produced this bug spec, so judge only what is written. Severity follows `{{workspace}}/.aiwf/reference/fresh-review.md`.

Read:
- the bug spec;
- its evidence note (`notes/evidence.md`);
- the PRD it pins;
- `{{docs}}/ARCHITECTURE.md`.

Verify the trace with CodeGraph (`codegraph explore -p <repo> "…"`, `callers`, `impact`).

For every finding, report:
- **Where:** the section or line.
- **Problem:** the problem, in one sentence.
- **Severity:** **blocking** or **note**.
- **Fix:** a suggested fix, or the question to put to the engineer.

## Check every item

1. **The cause is proven.** The evidence traces from the symptom to one cause, citing `repo/path:line` at each hop. That cause explains every fact in the report.
2. **The rule is right.** The pinned BR states the intended behaviour, and the bug spec quotes it accurately.
3. **A new rule follows the PRD rules.** If the BR was added {{#git}}in this PR{{/git}}{{#remote}}in this change{{/remote}}{{#local}}in this change{{/local}}, it's in business language, has a worked-examples table with a boundary case, and has an Amendments entry.
4. **The fix is at the cause.** Each Contracts section changes the code where it departs from the rule, not where the symptom shows. Every caller `impact` reports is covered under "Also affected".
5. **Existing contracts only.** No schema, API-contract or money-computation change. If there is one, it's blocking: this belongs in `/spec`.
6. **The regression test is real.** It names a test and what it asserts, and the argument for why it fails at the pinned commit follows the code path in the evidence.
7. **Hard rules and Money.** Every ARCHITECTURE.md **Hard rule** and **Money** rule is kept.
8. **Damaged data is handled.** It's either repaired with a stated method, or left with a stated reason.
9. **Pins complete.** Every repo the fix touches is in `repos:`.
10. **Nothing assumed silently.** Gaps are Open questions with owners.

Finish with a verdict: **clean** or **blocking** (list the blocking findings first).
