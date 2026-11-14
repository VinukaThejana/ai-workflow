---
# The commit of each repo this map was checked against, e.g. `example-api: 3f2c1ab`. `aiwf
# citations` warns when a file the map cites has changed since, so stale entries surface.
mappedAt: {}
---
<!-- Written by `aiwf init`. Replace each note with the real content. The skills find sections
     by their `##` headings, so keep the seven below; `aiwf validate` warns if one goes missing.
     Cite every claim about the code as `repo/path:line`, and run `aiwf citations` to check them. -->

# Architecture map

The map of this project for anyone, person or agent, writing a PRD, spec or ticket. Every skill reads this file before it investigates. Keep it short: put detail in `architecture/<topic>.md`, and say in each section below when to read which detail file.

## What this project is

<!-- Two or three sentences on what the product does and for whom, then one row per repo:
     | Repo | What it is | Detail | -->

## Hard rules

<!-- Numbered rules every spec and ticket must keep (or override with a recorded Decision):
     which environment serves real customers, what may never be changed by hand, money rules,
     migration rules. A person approves each one: they know facts the code doesn't show. -->

## Money

<!-- Which component owns money, how money changes flow, and the open finance questions.
     "None: this project handles no money" is a valid answer. -->

## Data model and ownership

<!-- The main tables and their conventions (ids, money types, soft deletes), and who else
     writes each table: a job, a worker, another service. -->

## How services communicate

<!-- APIs, events, queues, change capture, webhooks: who calls whom, and with what payload. -->

## Clients

<!-- The apps and portals, where their features live, and how their tests build fixtures. -->

## Where things live

<!-- An index from a kind of requirement to its code, e.g. "a new order rule → <repo>/<path>". -->

## Known contradictions

<!-- Docs, comments or tickets that say one thing while the code does another, and which is true. -->
