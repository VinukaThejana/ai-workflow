# Issue tracker (off for {{project}})

No issue tracker is on for this project: `{{docs}}/aiwf.yaml` has `tracker: { kind: none }`, a tracker with `enabled: false`, or neither `tracker:` nor `jira:`. Nothing reads or writes the tracker, and `aiwf issue` refuses to run. The engineer applies the tracker steps by hand, later.

## Taking in an issue

- Ask the engineer to **paste the issue**: its key, title, description and any relevant comments.
- Save it verbatim as the source input file (`documents.md`).
- **If there's no issue yet, use a draft key:** `DRAFT-<n>`, the next free number among the `DRAFT-*` keys already used in `{{docs}}`. Check `prds/*/prd.md` `sources:` and the `specs/` folder names.
  - When the real issue exists, the engineer renames the `specs/DRAFT-<n>-…` folder and updates the key in the headers. Real keys look like `{{key_example}}`.

## Status rules for the source issue

- **Open questions remain:** the to-do is a comment listing each `Q-n` with its owner, plus a move to **{{clarification_status}}**.
- **None remain:** the to-do is a "ready for review" comment, with the document's path.

## Tickets

The to-do lists each ticket file to create as an issue, with its title and labels from the header.

## Hand-off: the tracker to-do

End every session with this section, ready for the engineer to apply by hand in {{tracker}}. Write each comment short and plain, with no secrets, `.env` contents or credentials.

```markdown
## Tracker to-do

- **<KEY>:** add this comment:
  > <the exact comment text: what the document is, its path, what you need from whom>
- **<KEY>:** move to **{{clarification_status}}** (open questions remain), or leave it where it is (ready for review)
- **New issue:** create one for <DRAFT-n>, with summary "<summary>" and description "<two lines>"
- **Tickets:** create one issue per file in `specs/<KEY>-<slug>/tickets/`, using its title and labels
```
