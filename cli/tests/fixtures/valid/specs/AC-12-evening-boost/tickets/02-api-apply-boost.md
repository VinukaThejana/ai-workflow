---
title: "[Backend] Earnings – apply boost after 18:00"
layer: api
repo: acme-api
type: task
labels: [backend]
brs: [BR-1]
scenarios: [S-1, S-2]
blockedBy: ["01"]
specHash: 4a8403ccfc94
jiraKey: AC-31
---
## Description

Applies the boost.

## Contract

### What this ticket implements

| Method | Path | Response |
|---|---|---|
| GET | api/v1/driver/earnings | `{ "boosted": true }` |
