---
area: <area-slug>
title: <Feature area name>
status: draft
sources: [<KEY>]
---

# <Feature area name>

<!-- One PRD per feature area, amended over time. Business language: name no database table,
     endpoint, class, file or service; tables of worked examples are required. Code evidence
     lives in inputs/ and is linked from Current behaviour. -->

## Problem and goal

<Why this exists, in business terms. What changes for the business when it ships.>

## Who is affected

<Each kind of user and team this touches, and how.>

## Current behaviour

<Only what the requirements below change, in a few lines of business language.>

Evidence: [`inputs/<YYYY-MM-DD>-<KEY>-evidence.md`](inputs/<YYYY-MM-DD>-<KEY>-evidence.md)

## Requirements

### BR-1: <short rule name>

<The rule, stated so a tester can check it.>

| Situation | Expected |
|---|---|
| <a concrete case, with times, amounts and states> | <exact outcome> |
| <a boundary case> | <exact outcome> |

## Edge cases and conflicts with existing rules

- <Case>: <what happens, and which BR or decision governs it>

## Success metrics

- <How we'll know it worked: measurable, with the time window>

## Out of scope

- <What this explicitly does not do>

## Open questions

- None

## Decisions

## Amendments

- <YYYY-MM-DD>, <KEY>: <what changed, e.g. added BR-4 to BR-6>
