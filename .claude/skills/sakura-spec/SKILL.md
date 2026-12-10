---
name: sakura-spec
description: Use when someone asks for a new Sakura Nene feature, command or change in a rule and there is no approved spec for it in docs/specs/ yet, including "quick" requests and requests phrased as "just build it".
argument-hint: "[what you want built]"
---

# Sakura Nene: write the spec (stage 1)

Request: $ARGUMENTS

Output: an approved spec in `docs/specs/`. **No code or plan until a human approves it.**

## 1. Check what exists
- Read `AGENTS.md` and any spec about the same area.
- `git fetch -q` and look at unmerged branches: if someone is already building it, say so and wait.
- Create `feature/<slug>` from `origin/develop` before writing. Don't touch changes that aren't yours.

## 2. Interview
One question per message, in plain Portuguese, anchored in a real moment ("conta a última vez que..."). Cover: the problem and who has it (technical and non-technical people), what success looks like, what is out, who may do it, who sees it, and how long the data is kept. When they say "you decide", propose something concrete and mark it as your call.

## 3. Write `docs/specs/YYYY-MM-DD-<slug>.md`
```markdown
# <Feature name>

Status: draft
Branch: feature/<slug>

## Why
## Goals
## Non-goals
## Decisions (from <name>)
## Builder's calls (agent decided; the human can override)
## Behavior
<!-- rules, states and transitions, limits, error messages the user sees -->
## Commands and buttons
<!-- name, options, who sees the reply (public or ephemeral), what each button does -->
## Access
<!-- which roles may run each command and click each button -->
## Data
<!-- tables and fields, personal data and retention, or "no data change" -->
## Discord requirements
<!-- intents, bot permissions, privileged intents to enable in the Developer Portal -->
## Consistency
<!-- every place the feature writes two things (two tables, or the database and a Discord message, role or reminder):
     which is the source of truth, what runs only after commit, and what a crash between them leaves behind and who
     repairs it. Or "single write" -->
## Open questions
<!-- must be empty before approval -->
```

## 4. Gate
Show the path and a 5-line summary and ask "Aprova a spec?". On yes, set `Status: approved by <name> on <YYYY-MM-DD>`, commit `<slug>: spec`, then continue into `sakura-plan`. Only a human approves.
