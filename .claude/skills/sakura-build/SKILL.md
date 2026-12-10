---
name: sakura-build
description: Use when a Sakura Nene plan in docs/plans/ is approved and its tasks need implementing, or when resuming a build that stopped midway.
argument-hint: "[docs/plans/<file>.md]"
---

# Sakura Nene: build the plan (stage 3)

Plan: $ARGUMENTS

**Refuse to start** unless the plan says `Status: approved by …`.

## Setup
1. Read the plan and spec. Global Constraints and Review Focus apply to every task.
2. Switch to the plan's branch. Never work on `develop` or `main`.
3. Progress record: `.sakura/work/<slug>/progress.md`, first line `# plan: <path>`. If it exists, resume at the first task without `Task N: complete`, and trust `git log` over memory.

## Per task, in order
1. Re-read the task text.
2. Load `sakura-data` or `sakura-discord` when the task calls for it.
3. Write the test, run it and **watch it fail for the stated reason**.
4. Implement the minimum to pass and compare with the `Expected:` line.
   - Keep functions simple: about 10 decision points and 3 levels of nesting at most. Prefer early returns, `?`, small functions named for their rule, and `enum` + `match` over `if` chains.
   - Code wrong: find the root cause first (`sakura-fix`).
   - Plan wrong: smallest change that satisfies the spec, and append `Task N: Ruling: <what> — <why> — <cost if wrong>`.
5. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
6. Commit with the plan's message. Push only if asked.
7. Append `Task N: complete (<first-sha>..<last-sha>, <command> → <result>)`.

A big task with clear interfaces can go to `sakura-implementer`. Re-run the tests yourself before marking it complete.

## Only these stop the build
- something destructive or irreversible (deleting stored data);
- anything touching the real Discord server, production or secrets;
- a security choice the plan doesn't settle;
- a plan so wrong that every way forward is a guess.

Otherwise decide, record a Ruling and keep going. When all tasks are complete, continue into `sakura-review`.
