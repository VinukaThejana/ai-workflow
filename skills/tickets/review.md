# Ticket review checklist

You are a **fresh reviewer**. You haven't seen the conversation that produced these tickets. Severity follows `{{workspace}}/.aiwf/reference/fresh-review.md`.

Read:
- the spec;
- every ticket in its `tickets/` folder;
- `{{docs}}/aiwf.yaml`;
- `{{docs}}/ARCHITECTURE.md`.

For every finding, report:
- **Where:** the ticket file.
- **Problem:** the problem, in one sentence.
- **Severity:** **blocking** or **note**.
- **Fix:** a suggested fix.

## Check every item

1. **Self-contained.** A developer who reads only this ticket can build and test it. The contract it implements, and the parts it relies on, are copied in full.
2. **Faithful.** The "What it relies on" copies match the spec exactly. Validation already checks "What this ticket implements".
3. **One repo, one PR.** Each ticket targets one repo and one layer, and its work fits one PR of about two days or less.
4. **Coverage.**
   - Every contract section in the spec is implemented by some ticket.
   - A `full` spec has a QA ticket whose `scenarios` lists every scenario, and whose Tests run each one end to end.
   - A `lite` spec has at most two other tickets.
5. **Acceptance criteria are checkable,** each traceable to one of the ticket's scenarios, and stated for this repo.
6. **Dependencies are right.** `blockedBy` follows the contracts (data → API → clients), with no cycles. Nothing is blocked on work it could build against example payloads instead.
7. **Conventions.**
   - Titles use the layer's `surface`; the QA ticket is `[QA] <Area> – Integration`.
   - Labels are the layer's `jiraLabels` plus `spec-<KEY>`.
   - `type` is `bug` for a bug spec.
   - Tests follow the repo's conventions, as ARCHITECTURE.md's **Clients** describes for fixtures.
8. **Updates are safe.** When tickets already existed, numbers are kept for tickets that still apply, and superseded tickets are listed.

Finish with a verdict: **clean** or **blocking** (list the blocking findings first).
