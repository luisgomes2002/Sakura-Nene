---
name: sakura-plan
description: Use when a Sakura Nene spec in docs/specs/ is approved and has no implementation plan in docs/plans/ yet, or when an approved plan must change mid-build.
argument-hint: "[docs/specs/<file>.md]"
---

# Sakura Nene: write the plan (stage 2)

Spec: $ARGUMENTS

**Refuse to start** unless the spec says `Status: approved by …`.

The plan holds the decisions an implementer can't make alone: files, names and signatures, the spec's exact values and the tests that prove each task. It is not the code.

## Write `docs/plans/YYYY-MM-DD-<slug>.md`
```markdown
# <Feature> Implementation Plan

Status: draft
Spec: docs/specs/<file>.md
Branch: feature/<slug>

**Goal:** one sentence. **Architecture:** 2-3 sentences.

## Global Constraints
## Consistency
<!-- from the spec: each dual write, its source of truth and the "Tested in Task N" for a failure in the middle.
     Or "single write" -->
## Review Focus
<!-- the 5 inputs or failures most likely to hurt a user, each with the expected behavior and "Tested in Task N" -->

### Task N: <name>
**Files:** Create / Modify / Test
**Interfaces:** Consumes / Produces (exact signatures)
- [ ] Step 1: write the failing test (names and assertions)
- [ ] Step 2: run `cargo test <filter>`. Expected: FAIL because <reason>
- [ ] Step 3: implement `<signature>` in `<file>`
- [ ] Step 4: run `cargo test <filter>`. Expected: PASS
- [ ] Step 5: commit `<scope>: <message>`
```

Rules:
- Business rules live apart from Discord code (AGENTS.md → Arquitetura) and are tested without a token or network.
- A rule that a forgetful new command or button would break (who may change what, a limit) goes in the domain, in a named method with its own test, never in the Discord handler or the database layer.
- Every restricted command or button gets a test that a blocked user changes nothing.
- Data changes follow `sakura-data`; Discord behavior follows `sakura-discord`.
- No lines that decide nothing ("handle edge cases", "TBD").
- The last task is: all checks, manual Discord tests listed, docs updated, PR.

## Builder check
Dispatch `sakura-plan-checker` with both paths. Answer what the repo already answers, decide minor points and mark them "(builder's call)", and ask the human the rest in one message.

## Gate
Show the path and one line per task and ask "Aprova o plano?". On yes, set `Status: approved by <name> on <YYYY-MM-DD>`, commit `<slug>: plan`, then continue into `sakura-build`.
