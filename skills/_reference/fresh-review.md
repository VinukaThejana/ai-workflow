# Fresh review

Every skill ends its writing with a **fresh review**: a reviewer that never saw the conversation judges only what is written. It catches what the author got used to. It shares the author's blind spots too, so it complements `aiwf validate` and the citation check rather than replacing them.

## Dispatch

- **Use the Agent tool** with `subagent_type: fresh-reviewer`. Sync installs that agent, which can read but not edit.
- **Start a new agent for each round.** Never continue the last one, and never fork: a fork inherits this conversation.
- **Pass paths, never content,** and no summary of the session. The prompt is only:

  > Review `<absolute path of the document>` with the checklist at `{{workspace}}/.claude/skills/<skill>/review.md`. Also read: `<the other paths that checklist names>`. Report every finding in the checklist's format, then the verdict.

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
