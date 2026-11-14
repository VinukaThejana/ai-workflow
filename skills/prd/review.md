# PRD review checklist

You are a **fresh reviewer**. You haven't seen the conversation that produced this PRD, so judge only what is written. Severity follows `{{workspace}}/.aiwf/reference/fresh-review.md`: an Open question with an owner is correct, not a finding.

Read:
- the PRD;
- the evidence notes it links (`prds/<area>/inputs/`);
- `{{docs}}/ARCHITECTURE.md`, plus any `architecture/` file a relevant section points to.

Verify current-behaviour claims against the code with `codegraph explore -p <repo> "…"`.

For every finding, report:
- **Where:** the BR, section or line.
- **Problem:** the problem, in one sentence.
- **Severity:** **blocking** or **note**.
- **Fix:** a suggested fix, or the question the author must put to the engineer.

## Check every item

1. **Testable rules.** Every BR states one checkable rule, and has a worked-examples table with exact expected outcomes, including at least one boundary case.
2. **Boundaries covered.** Check each that applies to a BR: time edges (timezones, a cutoff time itself, actions that span it), money rounding, cancellation, refund, partial and failed states, repeated actions. One that applies and isn't answered, or recorded as an Open question, is blocking.
3. **Business language.** No database table, endpoint, class, file or service names appear. Tables of examples are expected.
4. **Current behaviour is true.** Each statement matches the code, and traces to a line in an evidence note.
5. **Conflicts surfaced.** Collisions with existing BRs here, other area PRDs, ARCHITECTURE.md's **Hard rules** or existing behaviour (including paused or disabled features) are each listed. Each is resolved by a Decision or recorded as an Open question.
6. **Money questions owned.** Anything touching payments, refunds, payouts, credits, incentives or tax that ARCHITECTURE.md's **Money** section lists as open, or that Finance must decide, is an Open question owned by Finance, with `blocks:` naming the BRs it holds up.
7. **Amendments are safe.** A changed existing BR carries a Decision and an Amendments entry. New ids continue past the highest ever used.
8. **Nothing assumed silently.** Every assumption is a Decision with a source, or an Open question with an owner that can be answered in one reply.
9. **Scope is explicit.** Out of scope names the nearby things this doesn't do.
10. **Metrics are measurable,** each with a time window.

Finish with a verdict: **clean** (no blocking findings) or **blocking** (list them first).
