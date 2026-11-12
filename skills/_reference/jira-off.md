# Jira (off for {{project}})

Jira is **off** for this project (`jira.enabled: false` in `{{specs}}/workflow.yaml`). Nothing reads or writes Jira, and `aiwf jira` refuses to run. The engineer does any Jira work by hand, later.

## Taking in a ticket

- Ask the engineer to **paste the ticket**: its key, summary, description and any relevant comments.
- Save it verbatim as the source input file (`documents.md`).
- **If there's no ticket yet, use a draft key:** `DRAFT-<n>`, the next free number among the `DRAFT-*` keys already used in `{{specs}}`. Check `prds/*/prd.md` `sources:` and the `specs/` folder names.
  - When the real ticket exists, the engineer renames the `specs/DRAFT-<n>-…` folder and updates the key in the headers.

## Status rules for the source ticket

- **Open questions remain:** the to-do is a comment listing each `Q-n` with its owner, plus a move to **{{clarification_status}}**.
- **None remain:** the to-do is a "ready for review" comment, with the document's path.

## Tickets

The to-do lists each ticket file to create in Jira, with its title and labels from the header.

## Hand-off: the Jira to-do

End every session with this section, ready for the engineer to apply by hand. Write each comment short and plain, with no secrets, `.env` contents or credentials.

```markdown
## Jira to-do

- **<KEY>:** add this comment:
  > <the exact comment text: what the document is, its path, what you need from whom>
- **<KEY>:** move to **{{clarification_status}}** (open questions remain), or leave the status as it is (ready for review)
- **New ticket:** create one for <DRAFT-n>, with summary "<summary>" and description "<two lines>"
- **Tickets:** create one Jira issue per file in `specs/<KEY>-<slug>/tickets/`, using its title and labels
```
