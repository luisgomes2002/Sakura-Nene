---
name: sakura-discord
description: Use when a Sakura Nene change adds or alters slash commands, buttons, modals, permissions, intents, mentions or scheduled reminders, or when Discord shows "interaction failed".
---

# Sakura Nene: Discord rules (poise and serenity)

## Interactions
- Respond within 3 seconds. Anything slower defers first (`ctx.defer()` or `ctx.defer_ephemeral()`).
- Buttons must work after a restart: encode the action and item in `custom_id` (`pedido:claim:<id>`, at most 100 characters), handle it in the global event handler and read state from the database. Don't rely on in-memory collectors for long-lived messages.
- Limits: 2000 characters per message, 5 action rows, 5 buttons per row.

## Access
- Anyone who sees a message can click its buttons: check role or ownership in the handler, every time, not only on the command.
- Errors and personal answers are ephemeral.

## Mentions
Text typed by users must not ping `@everyone`, `@here` or roles. Set allowed mentions explicitly on every message that echoes it.

## Intents
Start with `GatewayIntents::non_privileged()`. Listing the members of a role (needed to know who has **not** read a notice) requires the privileged Server Members intent, enabled in the Developer Portal. Record it in the spec.

## Reminders
Persist them, reload on startup, and mark as sent so a restart neither loses nor repeats one. Show times with Discord timestamps (`<t:UNIX:F>`) so each person sees their own time zone.

## Testing
Rules are tested without Discord. Register commands in a test server while developing. What needs a real server goes in the PR as a pending manual test.
