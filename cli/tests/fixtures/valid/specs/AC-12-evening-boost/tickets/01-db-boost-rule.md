---
title: "[Backend] Entities – evening boost rule"
layer: db
repo: acme-entities
type: task
labels: [backend]
brs: [BR-1]
scenarios: [S-1]
specHash: 4a8403ccfc94
---
## Description

Adds the boost rule table.

## Contract

### What this ticket implements

- **Change:** new table `evening_boost_rule` (`id uuid`, `startsAt time`, `percent numeric(5,2)`).

### What it relies on

None.
