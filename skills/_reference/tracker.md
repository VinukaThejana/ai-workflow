# Issue tracker: {{tracker}}

All {{tracker}} access goes through `aiwf issue`, acting as the engineer. {{tracker_setup}} If credentials are missing, the command says so. Tell the engineer, carry on without the tracker, and list the tracker steps you skipped in the hand-off.

```sh
aiwf issue --docs "{{docs}}" show <KEY>                          # read: title, {{status_word}}, labels, description, comments
aiwf issue --docs "{{docs}}" list [--status <NAME>]              # read: find an issue's key
aiwf issue --docs "{{docs}}" comment <KEY> --file <md>           # write
aiwf issue --docs "{{docs}}" transition <KEY> <NAME>             # write: move it to that {{status_word}}
aiwf issue --docs "{{docs}}" create --summary "<s>" --file <md> [--label <l>]... [--status <NAME>]   # write; prints the key
```

Keys look like `{{key_example}}`.

{{tracker_notes}}

## Taking in an issue

Run `show <KEY>`, and save its text as the source input file (`documents.md`). If the engineer names an issue by title, find its key with `list`.

**No issue yet:** draft one (summary plus a two-line description) and create it once the engineer agrees. Until it exists, use a `DRAFT-<n>` key, as `documents.md` says.

## Writing to {{tracker}}

Every write is visible to the client. Before each one:

1. Write the exact text to a file in `{{workspace}}/.aiwf/tmp/`.
2. Show it to the engineer in full, with the command you'll run.
3. Run it only after they say yes.

Keep comments short and plain: what the document is, where it lives (its path in the docs repo), and what you need from whom. Leave out secrets, internal code paths, and anything from `.env` files or credential pages.

## Status rules for the source issue

- **Open questions remain at the end of a session:** comment with the list (each `Q-n` with its owner), then transition the issue to **{{clarification_status}}**.
- **None remain:** comment that the document is ready for review, with its path. Leave the {{status_word}} alone; the PM moves it.

## Tickets

Pushing ticket files to {{tracker}} is **not built yet**. Create no issues for tickets. In the hand-off, list the ticket files for the PM.

## Hand-off

End with the tracker steps you took, and any you skipped.
