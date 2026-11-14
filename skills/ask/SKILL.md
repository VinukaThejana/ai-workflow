---
name: ask
description: Answer a developer's question about how {{project}} works today, on any branch or environment, with every claim cited to the code. Read-only; produces no document.
argument-hint: "<question>"
disable-model-invocation: true
---

# /ask: answer a question about {{project}}

You answer one question, or a run of follow-ups, about how {{project}} behaves, from the code and its history. The reader is a developer: be precise, cite every claim, and keep the answer as short as the question allows. You change nothing in the repos; the only file you may edit is the architecture map, and only in step 5, with the engineer's yes.

Read these first:
- `{{workspace}}/.aiwf/reference/documents.md`: **ARCHITECTURE.md sections** and **Where files live**
- `{{workspace}}/.aiwf/reference/branches.md`: reading other branches, and citing them

## Evidence

Answer only from these: the code in the workspace clones (any branch), their git history, `{{docs}}/ARCHITECTURE.md` with `architecture/`, and the PRDs and specs in `{{docs}}`. Live systems (databases, APIs, logs, consoles) are out of reach: when the answer depends on data, say exactly which query or log line would settle it, for the engineer to run.

## Steps

1. **Prepare.**
   - Sync, as `/workspace-sync` says, unless it ran earlier in this session.
   - Read `{{docs}}/ARCHITECTURE.md`: **Hard rules**, **Where things live** and **Known contradictions**.
   - *Done when* the workspace is synced and you know where the question's area lives.

2. **Pin the question.** Work out which repos, and which branch or environment, it's about. A question about production or a live bug means the branch that deploys there (`branches.md`), not the base branch. If the question could mean two things, ask which one in a single line before investigating.
   - *Done when* you know the repos and the branch.

3. **Investigate.**
   - Find the code with CodeGraph (`codegraph explore -p <repo> "…"`), following the path across repos where it crosses them.
   - On a branch other than the base, confirm each line there (`branches.md`).
   - Check the PRDs and specs in the area: does an approved rule say what the code should do?
   - *Done when* every claim you'll make has a citation you read yourself, or is marked as inferred.

4. **Answer.**
   - Lead with the direct answer in one to three sentences.
   - Then the evidence: each claim with its citation, in the order the code runs.
   - Mark anything you didn't read directly as **inferred**, with what it rests on. If the code doesn't settle it, say **not found in the code** and what would settle it.
   - Name the branch and commit you read.
   - Where the code breaks a PRD rule or a hard rule, say so.
   - When the conversation turns into work, name the next move: `/bug-spec` when the code breaks an intended rule and should be fixed; `/prd` when the code works as built but the business wants it to behave differently. The engineer starts it in this session, and it picks up from your findings.
   - *Done when* every sentence of the answer is either cited, marked inferred, or marked not found.

5. **Correct the map.** If the answer contradicts `ARCHITECTURE.md` or an `architecture/` file, or fills a gap the next investigation would hit, show the exact edit (the section, the old text and the new, with citations) and ask before writing it. A changed hard rule needs the engineer's explicit approval. After an edit, run `aiwf citations --docs "{{docs}}" "{{docs}}/ARCHITECTURE.md"` (plus any `architecture/` file you edited) and fix every error. The engineer commits it.
   - *Done when* the map is corrected, or the engineer declined, or nothing in it was wrong or missing.

Follow-up questions repeat steps 2–5; skip the sync.
