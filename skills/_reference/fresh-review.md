# Fresh review

Every skill ends its writing with a **fresh review**: a reviewer that never saw the conversation judges only what is written. It catches what the author got used to. It shares the author's blind spots too, so it complements `aiwf validate` and the citation check rather than replacing them.

## Dispatch

- **Launch a fresh, read-only subagent** with no prior conversation context (never continue an earlier reviewer, and never fork: a fork inherits this conversation):
  - **Claude Code:** use the `Agent` tool with `subagent_type: fresh-reviewer` (installed at `.claude/agents/fresh-reviewer.md`).
  - **Antigravity / Gemini / other agents with subagents:** invoke a fresh read-only subagent (for example `research`, or a read-only subagent) and tell it to follow the role instructions in `{{workspace}}/.aiwf/reference/fresh-reviewer.md`.
  - **Agents without subagents:** tell the engineer to run a fresh session against the checklist below, or perform a strict checklist pass reading only the files on disk.
- **Pass paths, never content,** and no summary of the session. The prompt is only:

  > Follow the reviewer role in `{{workspace}}/.aiwf/reference/fresh-reviewer.md`. Review `<absolute path of the document>` with the checklist at `{{workspace}}/.agents/skills/<skill>/review.md`. Also read: `<the other paths that checklist names>`. Report every finding in the checklist's format, then the verdict.

## Severity (the same for every checklist)

- **blocking:** the document is wrong or incomplete as written. Examples:
  - a claim that isn't true;
  - a gap that isn't recorded as an Open question;
  - a format the validator can't parse;
  - a broken rule.
- **note:** an improvement that doesn't change correctness.
- **Not findings:** an Open question with an owner, or a deferred requirement with a reason. These are correct.

## After the review

1. **Fix it yourself** when a finding is factual or structural.
2. **Put it to the engineer in a question round** when a finding needs a decision.
3. **Run a new review.**

**Stop after three rounds.** If blocking findings remain, put them to the engineer as one question round, record the answers, and hand off with whatever is still open listed.
