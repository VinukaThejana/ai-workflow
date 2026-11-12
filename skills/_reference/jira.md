# Jira

All Jira access goes through `aiwf jira`, acting as the engineer. It needs `jira.email` in their personal config and `$AIWF_JIRA_TOKEN`. If credentials are missing, the command says so. Tell the engineer, carry on without Jira, and list the Jira steps you skipped in the hand-off.

```sh
aiwf jira --specs "{{specs}}" show <KEY>                     # read: summary, status, description, comments
aiwf jira --specs "{{specs}}" comment <KEY> --file <md>      # write
aiwf jira --specs "{{specs}}" transition <KEY> <STATUS>      # write
aiwf jira --specs "{{specs}}" create --summary "<s>" --file <md> [--type Task|Bug] [--label <l>]...   # write; prints the key
```

## Taking in a ticket

Run `show <KEY>`, and save its text as the source input file (`documents.md`).

**No ticket yet:** draft one (summary plus a two-line description) and create it once the engineer agrees.

## Writing to Jira

Every write is visible to the client. Before each one:

1. Write the exact text to a file in `{{workspace}}/.aiwf/tmp/`.
2. Show it to the engineer in full, with the command you'll run.
3. Run it only after they say yes.

Keep comments short and plain: what the document is, where it lives (its path in the specs repo), and what you need from whom. Leave out secrets, internal code paths, and anything from `.env` files or credential pages.

## Status rules for the source ticket

- **Open questions remain at the end of a session:** comment with the list (each `Q-n` with its owner), then transition the ticket to **{{clarification_status}}**.
- **None remain:** comment that the document is ready for review, with its path. Leave the status alone; the PM moves it.

## Tickets

Pushing ticket files to Jira is **not built yet**. Create no Jira issues for tickets. In the hand-off, list the ticket files for the PM.

## Hand-off

End with the Jira steps you took, and any you skipped.
