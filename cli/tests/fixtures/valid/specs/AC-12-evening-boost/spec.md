---
key: AC-12
title: Evening earnings boost
status: approved
prd: { area: driver-earnings, brs: { BR-1: f3297fcb90c4, BR-2: 0e23202a71b7 } }
repos: { acme-api: { branch: main, commit: abc1234 }, acme-entities: { branch: main, commit: def5678 } }
---
# Evening earnings boost

## Contracts

### db: Database

- **Change:** new table `evening_boost_rule` (`id uuid`, `startsAt time`, `percent numeric(5,2)`).

### api: API

| Method | Path | Response |
|---|---|---|
| GET | api/v1/driver/earnings | `{ "boosted": true }` |

## Scenarios

### S-1: Order delivered at 18:10 is boosted (BR-1)

### S-2: Driver sees the boosted amount (BR-2)

## Open questions

## Decisions

- **D-1** (2026-11-05, PM): boost starts at 18:00 local time.
