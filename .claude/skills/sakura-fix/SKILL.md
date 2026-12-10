---
name: sakura-fix
description: Use when something in Sakura Nene is broken or behaves wrong (failing test, panic, "interaction failed" in Discord, button that does nothing, missing or repeated reminder), before proposing or making any fix.
argument-hint: "[what's broken]"
---

# Sakura Nene: fix a bug

Bug: $ARGUMENTS

**No fix without a root cause, and no root cause without evidence.**

## 1. Is it really a fix?
If it needs a new command, new stored data or behavior nobody specified, it's a feature: use `sakura-spec`. Otherwise create `fix/<slug>` from `origin/develop`. Only an urgent bug that can't wait for what is already in `develop` is a `hotfix/<slug>` from `origin/main` (AGENTS.md → Git).

## 2. Reproduce and gather evidence
- Exact command or button, who ran it (roles), expected vs actual, and the log.
- Usual suspects: no response within 3 seconds (missing defer), a button handler that lived only in memory and died on restart, a missing intent or bot permission, a reminder not rescheduled after restart or sent twice.
- `git log --oneline -15` and the diff of the area.

## 3. Root cause
State one hypothesis with its evidence and test it with the smallest check, one variable at a time. If wrong, form a new one; don't stack fixes.

## 4. Fix, test first
Write the test that fails **because of the bug**, watch it fail, make the minimal fix at the source, watch it pass, then run all checks.

Leave a barrier, not just a patch: if the mistake is a pattern that can be written again, add the check or helper that catches it, or say in the PR why not.

**Three fixes tried and still broken:** stop and tell the human what you learned.

## 5. Finish
Commit `Fix <what>`. The PR gets a "Causa raiz" section. Continue into `sakura-review`.
