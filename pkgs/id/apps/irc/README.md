# IRC Chat

Multi-platform Roc IRC / ID Chat app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Multi-channel chat (`/join`, `/msg`, `/say`, `/nick`, `/me`, `/topic`, `/list`, `/hist`, `/reply`, `/quit`).
- D3 links (`reply`, `quote`, `attach`) with explicit refusal of `supersede`.
- Topic management and per-channel unread tracking.
- Composable `id-layout` sidebar + chat pane layout with responsive Semantic JSON v1 rendering.
- Escape-free `roc-stdio` line protocol preserving multi-segment UTF-8.
- Opt-in challenge mode (`challenge`, `answer <n>` or bare `1`–`4`, `hint` −25 once/round, `next`, `challenge off`/`quit`): 6 escalating IRC protocol rounds derived from the app's own logic (default port 6667, `/join` unread clearing, `/msg` vs `/say`, `/nick` + `/me` action, `supersede` refusal, reply-target checks), 3 lives, streak scoring, win at ≥4/6 with an S/A/B/C grade, DANGER on the last life, and `next` banking the score into a harder run (fewer lives, rotated choices, scaled points). HUD plus `[Challenge] [Answer 1]…[Answer 4] [Hint] [Next] [Help]` buttons/actions in the view; chat behaviour is untouched while the game is off, and legacy snapshots restore with the game off.

## Manifest & Adapters

`app.toml` declares app ID `irc` (`name = "Chat"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/irc` (`mode = "adapter"`, `wasm_bundle = "web/irc-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["chat.say", "chat.history", "players", "layout.self"]`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

`core/App.roc:753-759` emits `{"v":1,"subscribe":[],"requests":[]}` when `model.local_only` is true and `{"v":1,"subscribe":["players","chat.history"],"requests":[]}` otherwise, and carries 14 inline `expect` checks (per the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), `"players"` parses as `Subscription::Players`, whereas `"chat.history"` is defined as a Request capability and parses as `Subscription::Unknown("chat.history")` in `subscribe`; `"chat.say"` and `"layout.self"` are declared in `app.toml` `permissions` but not currently emitted in `wants`). Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), and `web/` (`main.roc`, `build.sh`).

## Build & Test

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/irc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/irc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/irc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/irc/stdio/build.sh
```

## Reference bridge core

The external-network half lives in the `id-bridge-irc` crate (#18845 slice 3). An app's `[bridge]` table declares the channels it reads from and posts to, the creation grant it needs (namespace, the `irc-message` and `irc-reply` kinds, a quota) and how long a capture is kept. The network, the nick that speaks for the app and the nick-to-principal identity mapping are the operator's configuration, never the app's. The core imports each declared-channel message as a citable object with provenance naming the network and message id, links replies to known messages, raises a visible event when the quota is spent, and builds the lines that post ID content back. A host makes the connection and stores the results; this app's `app.toml` declares `[bridge]` (`namespace = "irc/messages"`, `kinds = ["irc-message", "irc-reply"]`, `quota = 512`, `channels = ["#id"]`, `capture_ttl_seconds = 2592000`; see `crates/id-bridge-irc/src/bridge.rs`).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `/say hello` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`crates/id-bridge-irc/src/bridge.rs`](../../crates/id-bridge-irc/src/bridge.rs), and platform entrypoints:

| Manifest Field                              | Declared Value                                                                                                                             | Source / Build Verification                                                                                                                                                                                                                                                                                                                                              | Status                   |
| :------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------- |
| `[app].id` / `name` / `version`             | `"irc"` / `"Chat"` / `"0.1.0"`                                                                                                             | Matches `"app_id":"irc"` in `records` (`core/App.roc:765`)                                                                                                                                                                                                                                                                                                               | Aligned                  |
| `[app].primary_genre` / `genres`            | `"social"` / `["social", "collaboration"]`                                                                                                 | Matches multi-channel chat scope in `core/App.roc`                                                                                                                                                                                                                                                                                                                       | Aligned                  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                                               | `program/main.roc:2,10` binds `roc-world` platform to `App.program` (`core/App.roc:68`)                                                                                                                                                                                                                                                                                  | Aligned                  |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/irc"`                                                                                                       | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                                                                                                                                                                                                                                                                                        | Aligned                  |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)                                                                                                     | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:75`) all present                                                                                                                                                                                                                                                           | Aligned                  |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                                                                                                                      | `layout` emits Semantic JSON v1 (`core/App.roc:748`); line commands supported across hosts                                                                                                                                                                                                                                                                               | Aligned                  |
| `[platforms].wasm_bundle`                   | `"web/irc-web.wasm"`                                                                                                                       | Matches `--output=irc-web.wasm` in `web/build.sh:9`                                                                                                                                                                                                                                                                                                                      | Aligned                  |
| `[platforms].purity` / `permissions`        | `"impure"` / `["chat.say", "chat.history", "players", "layout.self"]`                                                                      | `core/App.roc:753-759` emits `subscribe: ["players", "chat.history"]`, `requests: []` (14 inline `expect` checks; `L1036` asserts this payload). Per `WANTS_PROTOCOL.md:272`, `chat.history` is a Request capability (not a Subscription), so it parses as `Subscription::Unknown("chat.history")`; `chat.say` and `layout.self` are declared but not emitted in `wants` | Code discrepancy flagged |
| `[bridge]`                                  | `namespace = "irc/messages"`, `kinds = ["irc-message", "irc-reply"]`, `quota = 512`, `channels = ["#id"]`, `capture_ttl_seconds = 2592000` | Matches `BridgeDeclaration` contract (`MESSAGE_KIND`, `REPLY_KIND`, quota, TTL) in `crates/id-bridge-irc/src/bridge.rs:7-37`                                                                                                                                                                                                                                             | Aligned                  |
