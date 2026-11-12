---
key: <BUG-KEY>
title: <What is broken, in one line>
status: draft
kind: bug
size: lite
prd: { area: <area-slug>, brs: { BR-<n>: <hash> } }   # printed by: aiwf hash --specs <specs> prd <area> BR-<n>
repos:
  <repo-name>: { branch: <base branch>, commit: <commit from .aiwf/state.json> }
---

# <Title>

## Symptom

<What users see, under which exact conditions, and since when. Report: <BUG-KEY>.>

## Intended behaviour

BR-<n>: <the rule, quoted from the PRD>

## Root cause

<One paragraph: where the code departs from the rule, and why.>

Evidence: [`notes/evidence.md`](notes/evidence.md) (key line: `<repo/path:line>`)

## Contracts

<!-- The fix, one section per layer, headed `### <layer id>: <name>` (workflow.yaml layer ids),
     so /tickets can copy each into its ticket. Existing contracts only: a fix that needs a
     schema, API-contract or money-computation change goes through /spec. -->

### <layer-id>: <layer name>

- **Change:** <what changes, at the cause>
- **Also affected:** <other callers or flows, from `codegraph impact`, and how each behaves after the fix>

## Regression test

- **Test:** <name and location>
- **Asserts:** <exactly what it checks>
- **Fails today because:** <the code path from the evidence note that makes it fail at the pinned commit>

## Damaged data

<None, or which records were affected, and whether they are repaired (how) or left as they are (why).>

## Scenarios

### S-1: <the reported case> (BR-<n>)

- **Given** <the exact conditions from the report>
- **When** <action>
- **Then** <the correct outcome>

## Open questions

- None

## Decisions
