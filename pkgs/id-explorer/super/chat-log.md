# Chat logs, permanent Cloudflare archive, moderation

Drewry, 2026-12-24: "there's no easy way to view the chat logs which
should all be permanently synced into cloudflare unless a mod like my
user blocks a message or mutes a user".

## Where the logs live

Super already runs on Cloudflare: a Worker fronts a SQLite-backed
Durable Object (`SUPER_WORLD`, see `sync.md`). Chat used to be recorded
only in that object's rolling `events` window, trimmed to the newest
65536 events of every kind, and each client kept its last 40 bubbles.
Nothing was permanent and there was no log view.

`chat-log.mjs` adds the archive in the same Durable Object database:

- `chat_log(seq, at, actor, alias, channel, cabinet, room, text,
blocked, blocked_by)` — one row per accepted chat message, **never
  trimmed**. On first open it backfills whatever chat the events window
  still holds.
- `chat_mutes(actor, muted_by, at, expires)` — mod mutes.

Each entry is scoped by chat level (`global`/`room`/`say`/`yell`/
`whisper`/`cabinet`, defined by `CHAT_LOG_LEVELS`) and cabinet (the
game id the speaker was playing, validated as
`/^[a-z0-9][a-z0-9_-]{0,79}$/` lowercased via `normalizeCabinet`, or
`super` for the arcade itself), so every cabinet and every level has
its own readable log. Whispers are archived but readable only by their
author and by mods.

## Viewing

Menu → **Chat logs**: filter by level and/or cabinet, page backwards
with **Older messages**. Wire (rate cost `5`): `{type:'chat-log',
request, op:'page', channel?, cabinet?, before?, limit?}` →
`{entries, next, mod, actor}`, newest first; `before` is an exclusive
seq cursor, and `limit` is clamped to `1..100` (default `50` via
`clampChatLogLimit`).

## Moderation

A mod is a signed-in user whose role carries `canModerate`
(`receptionist`/`curator` in `themes/roles.mjs`, assigned in
`role_assignments`). Mods see **Block message** and **Mute author** on
each log entry:

- `op:'block-message', seq` — scrubs the text from the permanent
  archive (tombstone row keeps seq cursors stable), scrubs the rolling
  events copy, and broadcasts `chat-blocked` so live clients drop it.
- `op:'mute', peer, minutes?` — the muted user's chat is neither
  broadcast nor archived; they get a notice. Positive `minutes` is
  capped at 30 days (`43200` minutes), self-mutes are rejected, and
  omitting `minutes` mutes until unmuted (`op:'unmute'` returns
  `{unmuted, wasMuted}`; `op:'mutes'` lists up to `100` active mutes).

Personal blocks/reports in `safety.mjs` are unchanged and stay private.

## Deploy note

No new binding is needed: the archive tables are created by the
Durable Object on first construction after the Worker deploy that
carries this code, and backfill runs then. Until that deploy lands,
production keeps the old rolling window only.

## Deploy + becoming a mod (#31089)

Production is the `id-launchpad` Worker, deployed by
`.github/workflows/id-explorer-deploy.yml` (push to main touching
`pkgs/id-explorer/**`, or manual `workflow_dispatch` — dispatch gets
its own concurrency group, so it is not cancelled by push churn).
Verify live with `GET /version` on
`https://id-launchpad.developing-today.workers.dev/version`: it must
report a commit at or after the chat-log merge. Archive tables and
backfill happen on first Durable Object construction after deploy;
no new binding is needed.

Nobody is a mod by default and no client packet can grant a role.
The owner bootstrap is the deploy-time var `SUPER_MOD_ACTORS`
(comma-separated signed-in actor ids, `u-…`) in
`wrangler.launchpad.jsonc`: listed actors resolve to `curator`
(`canModerate`) in `getRole`. To find your actor id, sign in, open
Menu → Chat logs — the `chat-log` page response carries your own
`actor` id — then set the var to it and redeploy. Further mods are
granted server-side via `setRoleAssignment` (`role_assignments`).
