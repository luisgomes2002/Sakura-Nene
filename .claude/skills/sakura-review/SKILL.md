---
name: sakura-review
description: Use when a Sakura Nene branch is implemented (all plan tasks complete, or a fix is done) and needs review before its pull request, or when someone asks to review a branch or PR.
argument-hint: "[branch, default: current]"
---

# Sakura Nene: review the branch (stage 4)

Branch: $ARGUMENTS (default: current)

## 1. Package the change
```bash
slug=<slug>; mkdir -p .sakura/work/$slug
git fetch -q origin
{ git log --oneline origin/develop..HEAD; echo; git diff --stat origin/develop...HEAD; echo; \
  git diff -U10 origin/develop...HEAD; } > .sakura/work/$slug/review.diff
```
In a `hotfix/<slug>`, use `origin/main` instead of `origin/develop`.

## 2. Dispatch reviewers in parallel
Give each the package path, the spec and plan paths, the Review Focus and the progress record.

| Changed | Agent |
| --- | --- |
| always | `sakura-reviewer` |
| commands or buttons with role or owner checks, user text echoed in messages, personal data, queries, intents, config or secrets, workflows | `sakura-security-reviewer` |

Small change (under ~150 lines, nothing in the second row): only `sakura-reviewer`, with `model: sonnet`.

## 3. Triage (you decide, not the labels)
Re-grade by what a user would experience. Data loss or a missing permission check is always Critical.
- **Critical / Important:** for each, write a failing test, fix, watch it pass, run all checks.
- **Not fixing** an Important one: record `Final: Ruling: <finding> — <why> — <cost if wrong>`.
- **Minor:** record `Final: minor (deferred): <line>`.
- **A problem found outside the diff** (flaky test, broken check): fix it here with a test if small, otherwise record it and name it in the PR.

Continue into `sakura-pr`.
