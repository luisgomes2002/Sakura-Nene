---
name: sakura-pr
description: Use when a Sakura Nene branch has been reviewed and is ready for a pull request, or when someone asks to open, update or describe a PR for this repo.
argument-hint: "[branch, default: current]"
---

# Sakura Nene: open the pull request (stage 5)

## 1. Prove it on the committed tree
`git status --short` must be empty or the leftovers explained. Run, via `sakura-test-runner`:
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
All tests run on this machine. Anything red stops here. Never claim a check you didn't run; if a suite can't run, say which and why.

Update `AGENTS.md` and `README.md` when the change calls for it.

## 2. Push and open
Only when the developer asked to ship. `git push -u origin <branch>`, then `gh pr create --base develop` with (a `hotfix/<slug>` uses `--base main`; agents never open the `develop → main` release PR):
- **Resumo:** what changed for the user, links to spec and plan.
- **Versão:** a PR to `develop` says "não muda" (it goes up in the `chore/release-…` PR). A hotfix or release PR says from which to which and why (AGENTS.md → Versão).
- **Configuração:** new environment variables, intents, bot permissions, database migrations.
- **Testes:** commands and pass/fail counts.
- **Testes manuais pendentes:** what a human must try in a test Discord server, step by step.
- **Decisões e pendências:** every Ruling and deferred minor.

## 3. Hand over
Agents never merge. Report the PR URL, the results and what the human still has to do. After the merge, delete `.sakura/work/<slug>/`.
