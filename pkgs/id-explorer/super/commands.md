# Super · Commands, tiers and aliases

24 December 2026 · Lane QT · [#31048](https://github.com/developing-today/code/issues/31048)

Mods and super-users control settings and trigger commands in a game, in the
super world, or across the graph. [`commands.mjs`](commands.mjs) is the one
bus every entry point hands a raw line to — game chat, the auto text box,
the pop-out Quake terminal, and on-screen buttons all call
`bus.run(line, { user, scope, target })`. Plain chat (no leading `/` or `@`)
returns `{ chat: true }` and is delivered as a message, never a command.

## Tiers and scopes

Three tiers — `user` < `mod` < `super` — granted per scope:
`game` (one cabinet, named by `target`) < `super` (the super world) <
`graph` (everywhere). A grant is `{ user, tier, scope, target? }`.

- A game mod (`mod`/`game`/`rain-driver`) can mute and block in that
  cabinet only. The same command in another cabinet, at super scope, or a
  graph command such as `/grant` resolves their tier to plain `user` and
  is denied. Scope is checked by resolving the caller's tier **at the
  command's own scope**, so a super-user can run a graph command from
  inside a game while a game mod cannot escalate.
- Drewry's user is wired as a super-user by the host:
  `createCommandBus({ superUsers: ['<drewry user id>'], … })`.
- `/grant <user> <mod|super> <game|super|graph> [cabinet]` and
  `/revoke <user> <scope> [cabinet]` are super-only.
- Never trust a client-supplied tier. Resolve tiers server-side from the
  grant store, the same rule [roles](roles.md) applies to host roles.

## BusyBox-style conveniences

| Command                             | Tier  | Does                                           |
| ----------------------------------- | ----- | ---------------------------------------------- |
| `/help`                             | user  | Lists only commands the caller may run here    |
| `/whoami`                           | user  | Identity, tier and scope in this context       |
| `/alias list\|set\|unset`           | user  | Manage your aliases (below)                    |
| `/set <key> <value>` / `/get <key>` | user  | Your settings (e.g. `chat-position bottom`)    |
| `/set @<cabinet> <key> <value>`     | mod   | Cabinet settings, in a cabinet you moderate    |
| `/mute <user>`                      | mod   | Forwards to the moderation hook for this scope |
| `/block <message-id>`               | mod   | Forwards to the moderation hook for this scope |
| `/grant`, `/revoke`                 | super | Manage grants                                  |

`/mute` and `/block` only gate and forward; the moderation effects and
chat-log sync are Lane QN's hooks, injected as `moderation: { mute, block }`.
Settings go through an injected `settings: { get, set }` store. Hosts and
games add commands with `bus.register(name, { tier, scope, help, run })`.

Both `/name` and `@name` trigger a command.

## Aliases carry with the user

`/alias set hi /whoami`, then `/hi` or `@hi` works in every cabinet and in
the super world. Aliases are keyed by user, not cabinet, in an injected
`{ get, set }` storage (localStorage on the client, the account record on
the server), so they persist across sessions and travel with the user.
Chains expand (`dark` → `theme dark` → `set theme dark`) with a depth guard
(`depth > 8`), extra typed args append, and cycles terminate as unknown
commands instead of looping. Alias names match `/^[a-z][a-z0-9_-]{0,31}$/`
and are stored under `super:aliases:${user}`. Aliases never grant
permission: an alias to `/mute` still needs mod tier.

## Exported API (`commands.mjs`)

- `TIERS` (`['user', 'mod', 'super']`) and `SCOPES` (`['game', 'super', 'graph']`)
- `createTierStore(grants = [])` — `tierOf(user, scope, target)`, `grant(grant)`, `revoke(user, scope, target)`, `list()`
- `createAliasStore(storage)` — per-user `list(user)`, `set(user, name, expansion)`, `unset(user, name)` backed by `super:aliases:${user}`
- `parseCommand(line)` and `expandAlias(parsed, aliases, depth = 0)`
- `createCommandBus({ tiers, aliases, settings, moderation, superUsers = [] } = {})`

## Verification

From `pkgs/id-explorer`: `node --test super/commands.test.mjs` (9 tests) — trigger
parsing, permission denial, game-mod scope confinement, super-user graph
commands from inside a game, alias persistence across cabinets and fresh
buses, alias chains/cycles, settings gating, help filtering, malformed
grants.

## Host wiring (Lane QV, #31086)

[`command-host.mjs`](command-host.mjs) is the host side, wired in
`main.mjs`: the chat composer routes every typed line through
`api.commands.route(line, {user, scope, target})` — cabinet channel
means game scope for the current cabinet, otherwise super scope. Plain
chat and channel prefixes (`/g /r /s /y /w /c`) stay chat; command
output is shown locally, never broadcast. The auto text box, pop-out
Quake terminal and on-screen buttons call the same `route()`.

Adapters: aliases persist in localStorage keyed by user (carry across
cabinets/sessions); `/set` writes live controls preferences through
`controls.options()` validation (`/set chat-position top` moves the
chat button) and cabinet settings into the profile store; `/mute`
sets the `mute.<id>` flag the people list honours and `/block` records
the blocked message, both forwarding to the safety/QN moderation hook
when present (excluded from chat-log view/Cloudflare sync there).

Super-users and seed grants live in
[`command-config.mjs`](command-config.mjs). Drewry supplied his account
id on 2026-12-31; it is listed in `SUPER_USERS` there and as the
server-side `SUPER_MOD_ACTORS` bootstrap in `wrangler.launchpad.jsonc`.
