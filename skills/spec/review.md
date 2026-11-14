# Spec review checklist

You are a **fresh reviewer**. You haven't seen the conversation that produced this spec, so judge only what is written. Severity follows `{{workspace}}/.aiwf/reference/fresh-review.md`: an Open question with an owner, or a deferred BR with a reason, is correct, not a finding.

Read:
- the spec;
- its PRD (`prds/<area>/prd.md`);
- `specs/<KEY>-<slug>/notes/evidence.md`;
- `{{docs}}/ARCHITECTURE.md`, plus any `architecture/` file a relevant section points to.

Verify claims about current code with CodeGraph: `codegraph explore -p <repo> "…"`, plus `impact` and `callers`.

For every finding, report:
- **Where:** the section or line.
- **Problem:** the problem, in one sentence.
- **Severity:** **blocking** or **note**.
- **Fix:** a suggested fix, or the question to put to the engineer.

## Check every item

1. **Coverage.** Every pinned BR is covered by at least one contract and one scenario, or is deferred with a reason. Every scenario names its BRs, and its Then lines prove them.
2. **Contracts stand alone.** Each contract section has exact types, example payloads for every new or changed response, error statuses and codes, and access rules. A developer reading only that section and the scenarios could build and test it.
3. **Hard rules.** Every rule in ARCHITECTURE.md's **Hard rules** section is kept, or overridden by a recorded Decision.
4. **Money is safe** (ARCHITECTURE.md's **Money** section):
   - amounts are computed only where that section says;
   - every **Money** rule is kept;
   - new money columns use an exact numeric type;
   - every open finance question the change depends on is an Open question owned by Finance.
5. **Data impact checked:**
   - who else writes every changed table (**Data model and ownership**);
   - event and change-capture payloads (**How services communicate**);
   - the migration runs before the code that needs it.
6. **Current code is true.** Each claim matches the code at the pinned commit, and traces to the evidence note.
7. **Pins complete.** Every repo the contracts touch is in `repos:`.
8. **Rollout is real:**
   - the deploy order is stated;
   - app versions already in users' hands still work against the new backend;
   - how it's switched on follows the Hard rules;
   - a backfill is stated when data must exist for the feature to work.
9. **Splittable, at the stated size.** The work divides into one ticket per repo, with dependencies following the contracts (data → API → clients). A `lite` spec fits in two tickets.
10. **Nothing invented.** Every business rule in the spec cites a BR. Gaps are Open questions.

Finish with a verdict: **clean** or **blocking** (list the blocking findings first).
