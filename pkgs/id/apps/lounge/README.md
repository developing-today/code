# Lounge

Platform-agnostic presence & capabilities lounge app extracted from `pkgs/id/examples/lounge/`.
Subscribes to `players` and `time.tick:5000`, greets arrivals via `chat.say` (preserving full UTF-8 names via `Line.sanitize`), and polls `time.now` on ticks with identical records and views across `roc-world`, `roc-web-wasm`, and `roc-stdio`.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `lounge` / Lounge / `0.1.0`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/lounge"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/lounge-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players", "time.tick:5000", "chat.say", "time.now"]` (`core/App.roc` `wants` subscribes to `players` and `time.tick:5000` and emits `RocCap.requests(model.cap)` for `chat.say` / `time.now`)

## Events, commands, and schemas

`core/App.roc` handles both JSON capability events and single-line text commands (max 512 UTF-8 bytes):

- **JSON host events:** `players` (`event: "joined"`, sanitizing `participant.name` and issuing `chat.say`), `time.tick` (issuing `time.now`), and `result` (`id`, `ok`, and `value.now` for `time.now`, incrementing `denied` when `chat.say` fails).
- **Text & workspace commands:** `help`, `status`, `reset`, `example` (replays a sample join + `r0` ok + `time.tick` + `r1` `time.now` ok), `preset save|load|del <name>`, `preset defaults` (loads `quiet-room`, `busy-hour`, and `evening-shift`), `presets`, `history`, `history clear`, `pin a|b [seq]`, `pin clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.
- **`records()` JSON:** `{ "joins", "denied", "last_now" }` (numeric fields).
- **Snapshot / restore:** `snapshot()` emits `id.lounge-snapshot/v1` JSON (`schema`, `joins`, `denied`, `counter`, `last_now`, `requests`, `presets`, `slot_a`, `slot_b`); invalid JSON in `restore()` falls back to `init(0)`.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lounge/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/stdio/build.sh
```

`core/App.roc` includes 17 inline `expect` checks covering presence/capability behavior.

## Host-the-shift game

`play` starts a shift: 10 guests arrive one at a time, each clued to want
one of `[greet]`, `[serve]`, `[music]`, or `[quiet]`. Matching the want
pays 100 + streak bonus; a miss costs patience (3 misses end the shift
early). `hint` (-25) names the want. Score 600+ wins the shift
(S/A/B/C/D grade); `next` after a shift is a busier 12-guest shift.
Unknown commands now report an error instead of silently doing nothing.
Game state is in records/snapshot (legacy snapshots restore with it off).
