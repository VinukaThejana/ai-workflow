---
title: "<surface> <Area> – <what this ticket delivers>"
layer: <layer id from workflow.yaml, or qa>
repo: <repo name>                     # omit for the qa ticket
type: task                            # bug for a bug spec
labels: [<layer jiraLabels…>, spec-<KEY>]
brs: [BR-<n>]
scenarios: [S-<n>]
blockedBy: []                         # e.g. ["01"]; the qa ticket lists every other ticket
specHash: <from aiwf hash spec <KEY>>
---

## Description

<What this ticket changes in this repo, and why, in three to five sentences. Name the spec:
`specs/<KEY>-<slug>/spec.md`.>

<!-- Drift note, only when aiwf drift reported a cited change judged harmless:
> Since the spec was written, `<repo/path>` changed (<what>). This doesn't affect the contract
> because <reason>. -->

## Contract

### What this ticket implements

<The spec's `### <layer id>` contract section, copied in full, exactly as written.>

### What it relies on

<The parts of other layers' contracts this ticket builds against, copied in full. For a client,
the example payloads it uses as fixtures. "None" if self-contained.>

## Acceptance Criteria

1. <A checkable outcome in this repo, from scenario S-n>
2. <…>

## Tests

- <Unit or integration tests to add or extend, following this repo's conventions>
- <The fixture built from the contract's example payloads, where it applies>
- For the qa ticket: <each scenario S-n, run end to end, with its Given/When/Then>
