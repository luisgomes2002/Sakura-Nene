---
name: sakura-data
description: Use when a Sakura Nene change adds or alters database tables, columns, indexes, migrations or stored data, or when a database error shows up.
---

# Sakura Nene: data changes (SQLite)

The database holds the team's real requests, notices and meetings. Stay compatible with what is already stored.

## Schema
- Every change is a new migration file. Never edit one that already ran.
- Prefer additive changes. Renaming, removing or retyping a column needs a data migration and a backup step written in the PR.
- Discord ids (user, channel, message, role, guild) are stored as 64-bit integers; keep `guild_id` on every row.
- Times are stored in UTC.

## State changes
- A transition ("peguei", "feito", "li") is one atomic statement with the expected state in its `WHERE`, so two simultaneous clicks can't both win.
- Repeating a click is harmless: unique constraint on (item, user) for "li" and presence.

- Writes that must agree (two tables) share one transaction. A "one per X" rule is a unique constraint, not only an existence check.
- Whatever follows from a change (a message, a notification) happens only if the write really changed something.

## Database and Discord (dual write)
The database is the source of truth. Commit first, then send or edit the Discord message. Never call Discord inside a transaction: SQLite has a single writer and everything else waits. Say what happens if the message fails after the commit.

## Queries
Always bind parameters. Never build SQL by formatting user input. Never query inside a loop. Lists are paginated with a unique tie-breaker in `ORDER BY`. Enable foreign keys explicitly and set a busy timeout.

## Personal data
Store only what a feature needs. The spec says who can read it and when it is deleted.

## Tests
A claim about simultaneous clicks needs a test that runs them in parallel and checks there is a single winner. Use a temporary SQLite database with the real migrations. Never point a test at the real database file.
