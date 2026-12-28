# Cart Runner

A deterministic, pure integer fixed-tick fantasy-console runner built on `id-rng`, `RocJson`, `Screen`, `id-midway-kit` (`HistorySave`), and `id-graph` (`RunGraph` + `Backup` `id.backup/v2`).

## Controls

Uppercase W, UP, S and R work, as do the displayed buttons `[JUMP]`, `[SLIDE]`, `[RESET]`, `[HELP]`, `[RESUME]` and `[RST]`.

- `jump` (`j` / `w` / `x` / `up` / `space`) — leap over low (`#`) and double obstacles.
- `slide` (`s` / `down`) — duck under high obstacles (or slam back to the ground from mid-air into a 4-tick slide).
- `pause` / `resume` (`p` / `P` toggle) — freeze ticks and movement while `model.phase == "playing"` and drop the `time.tick` subscription.
- `help` (`?`) — toggle the controls help overlay without mutating run state (clears on next action).
- `tick` (or `{"cap":"time.tick"}`) — advance one deterministic tick. The clock asks for one every 120 ms at speed level 1, and 15 ms sooner at each level up to 75 ms.
- `reset` (`r` / `restart` / `next`) — start a fresh run while preserving `best_score` (advancing to `seed + 1` after a crash).

## Features

- 4-color fantasy-console palette HUD showing score, coins (`*`), speed level (`1–4`), boost shield (`+`), and high score.
- Low, high, and double obstacles with collision shielding when a boost is active.
- Replay-hash-verified JSON snapshots (`v:1` with `h`, plus `"paused":true` when paused, rejecting malformed or paused-after-lost saves), `HistorySave` compatibility, and `RunGraph`/`id.backup/v2` records.

## Hosts and checks

`app.toml` declares `id = "cart-runner"` (`name = "Cart Runner"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "indie"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cart-runner"`) and supports all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cart-runner-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]`. In `game/Game.roc`, `wants` emits `{"v":1,"subscribe":["time.tick:<tick_ms>"],"requests":[]}` (`120`–`75` ms via `135 - 15 * speed_for_ticks(model.ticks)`) while `model.phase == "playing" and !model.paused` and `"{}"` otherwise; `game/Game.roc` contains 17 inline `expect` tests.

From `pkgs/id/apps/cart-runner`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Host ABI & Platform Contracts

- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:**
  - `program/main.roc` binds `Game.program` against `../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` against `../../examples/roc-web-wasm/platform.roc`.
  - `stdio/main.roc` wraps `Game.program` with `Inspect.stdio_full(Game.program, "cart-runner")` from `../../packages/id-midway-kit/package.roc` against `../../examples/roc-stdio/platform.roc`.
- **Capability Wants:** `game/Game.roc` (lines 444–447) emits `{"v":1,"subscribe":["time.tick:<tick_ms>"],"requests":[]}` while `model.phase == "playing" and !model.paused`, and `"{}"` otherwise, matching `permissions = ["time.tick"]` in `app.toml`.
- **Build Scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` accept no arguments (exiting with status `2` on unexpected arguments) and delegate to `../../scripts/build-midway.sh`.
