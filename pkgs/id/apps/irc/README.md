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

`core/App.roc` emits the `wants` envelope `{"v":1,"subscribe":["players","chat.history"],"requests":[]}` and carries 12 inline `expect` checks (including challenge win/lose played to completion, hint cost, snapshot round-trip, and legacy restore). Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), and `web/` (`main.roc`, `build.sh`).

## Reference bridge core

The external-network half lives in the `id-bridge-irc` crate (#18845 slice 3). An app's `[bridge]` table declares the channels it reads from and posts to, the creation grant it needs (namespace, the `irc-message` and `irc-reply` kinds, a quota) and how long a capture is kept. The network, the nick that speaks for the app and the nick-to-principal identity mapping are the operator's configuration, never the app's. The core imports each declared-channel message as a citable object with provenance naming the network and message id, links replies to known messages, raises a visible event when the quota is spent, and builds the lines that post ID content back. A host makes the connection and stores the results; this app's `app.toml` declares `[bridge]` (`namespace = "irc/messages"`, `kinds = ["irc-message", "irc-reply"]`, `quota = 512`, `channels = ["#id"]`, `capture_ttl_seconds = 2592000`; see `crates/id-bridge-irc/src/bridge.rs`).
