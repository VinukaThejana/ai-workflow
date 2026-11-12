# Question rounds

How `/prd`, `/spec` and `/bug-spec` reach a shared understanding with the engineer. **Grill**: relentless, but in rounds, each question carrying your recommendation.

## The design tree

Every decision branches into the decisions that hang off it. The **frontier** is every decision whose prerequisites are already settled: the questions you can ask *now* without guessing at answers you haven't heard. Ask the whole frontier in one round, then wait. A question whose answer depends on another question still open in the same round belongs to a later round.

## Facts are yours; decisions are theirs

- **Look up every fact yourself before asking:** what the code does, what the PRD says, what the ticket says.
- **Put every decision to the engineer:** business rules, trade-offs, scope.
- **The source ticket is a claim to test.** The skill's restate-and-challenge step comes before the first round.

## Format

```
❓ **Q1 - <short title>**: <the question, the options it really has, and the fact you looked up that makes it a question>

➡️ <your recommended answer>

---

❓ **Q2 - …**
```

- Word each question so that **"yes" accepts your recommendation**.
- Give options only when several really exist.
- Ground each question in evidence. For example: "the code caps this at X (`<repo>/…:42`). Should the new rule keep that cap?"

## Recording answers

- **The document exists from the first round.** The skill copies its template into place before it, so you can record into it from the start.
- **After each round:**
  - Record each answer at once as a **Decision**. Mark whether the engineer accepted your recommendation or changed it, for example `D-4 (2026-11-05, engineer; changed the recommendation)`.
  - Recompute the frontier. Settled decisions push it outward.
  - If the engineer doesn't know an answer, record it as an **Open question** with an owner (for example "Finance", or "the client PM") and, in a PRD, the requirements it `blocks:`. Then move on.

## Done when

The frontier is **empty**. Every branch of the tree is either decided or recorded as an open question with an owner, and nothing is silently assumed.
