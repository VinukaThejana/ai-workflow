---
key: <KEY>
title: <What this delivers, in one line>
status: draft
kind: feature
size: full                      # or lite: at most two tickets, QA ticket optional
prd: { area: <area-slug>, brs: { BR-<n>: <hash> } }   # printed by: aiwf hash --docs <specs> prd <area> BR-<n> …
# prdOverride: <why there's no PRD at all>   # only instead of `prd`; reviewers see it
deferredBrs: []
# deferredBrs: [{ id: BR-<n>, reason: <why it's left out> }]
repos:
  <repo-name>: { branch: <base branch>, commit: <commit from .aiwf/state.json> }
---

# <Title>

## Summary

<Three to five sentences: what changes, in which layers, and the key design choice.>

## PRD coverage

| BR | Covered by |
|---|---|
| BR-<n> | <contract sections and scenarios, e.g. "db, api; S-1, S-2"> |

## Out of scope

- <Technical work this deliberately doesn't do, and nearby code it doesn't touch>

## Contracts

<!-- One section per layer this change touches, headed `### <layer id>: <name>` with ids from
     aiwf.yaml `layers`. Write each in that layer's `contract` format, keeping ARCHITECTURE.md's
     conventions. Each section stands alone: a developer reading only it and the scenarios can
     build and test their part, and /tickets copies it into the ticket verbatim. The four shapes
     below cover most layers; keep the ones that apply and rename them to your layer ids. -->

### <data-layer-id>: <layer name>

- **Change:** <entity diff: new table or column, exact type (numeric precision for money), nullability, default, index>
- **Migration:** <what it does, in additive form only, in the repo that owns the schema>
- **Other writers of this table:** <from ARCHITECTURE.md's Data model and ownership, and how each is affected>
- **Event / change-capture impact:** <none, or which payload changes>

### <api-layer-id>: <layer name>

| Method | Path | Access | Request | Response | Errors |
|---|---|---|---|---|---|
| <GET> | <path> | <who may call it, and how that's enforced> | <type> | <type> | <status + code> |

Example response:

```json
{}
```

- **Existing replies:** <unchanged, or the fields added only>

### <money-layer-id>: <layer name>

- **Facts / inputs:** <what the money component receives. Amounts are computed only where ARCHITECTURE.md's Money section says>
- **Postings:** <accounts and grouping, or the open question with Finance>

### <client-layer-id>: <layer name>

- **Screens and behaviour:** <what the user sees, every state including loading, empty and error>
- **Built against:** <the example payloads above, as fixtures in this client's test convention>

## Rollout

- **Order:** <schema migration → backend → clients>
- **Switching it on:** <how the feature is enabled, following ARCHITECTURE.md's Hard rules (e.g. a setting), or "live on deploy">
- **Compatibility:** <how app versions already in users' hands behave against the new backend>
- **Data backfill:** <none, or what and how>

## Scenarios

### S-1: <name> (BR-<n>)

- **Given** <state, with exact times, amounts and statuses>
- **When** <action>
- **Then** <observable outcome in each affected layer>

## Open questions

- None

## Decisions
