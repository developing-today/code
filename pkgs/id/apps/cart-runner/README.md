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

`app.toml` declares `id = "cart-runner"` (`name = "Cart Runner"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cart-runner"`) and supports all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cart-runner-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]` (`app.toml:7`, `app.toml:22-23`). In `game/Game.roc:456-459`, `wants` emits `{"v":1,"subscribe":["time.tick:<tick_ms>"],"requests":[]}` (`120`–`75` ms via `135 - 15 * speed_for_ticks(model.ticks)`) while `model.phase == "playing" and !model.paused` and `"{}"` otherwise; `game/Game.roc` contains 18 inline `expect` tests.

From the repository root inside the `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/cart-runner/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cart-runner/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cart-runner/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cart-runner/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cart-runner/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/cart-runner/game/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app cart-runner
nix develop ./pkgs/id --command bash pkgs/id/apps/cart-runner/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cart-runner/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cart-runner/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/cart-runner/test-web.mjs
```

## Host ABI & Platform Contracts

- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) (and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:39-49`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` binds `Game.program` (`game/Game.roc:39-49`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
  - `stdio/main.roc:12` wraps `Game.program` (`game/Game.roc:39-49`) with `Inspect.stdio_full(Game.program, "cart-runner")` from [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Capability Wants:** `game/Game.roc:456-459` emits `{"v":1,"subscribe":["time.tick:<tick_ms>"],"requests":[]}` while `model.phase == "playing" and !model.paused`, and `"{}"` otherwise, matching `app.toml:22-23` (`purity = "impure"`, `permissions = ["time.tick"]`; 18 inline `expect` checks in `game/Game.roc`).
- **Build Scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` accept no arguments (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T00:22:40Z` (`origin/main` `68629b9228fe`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                         | Verified source / contract alignment                                                                                                                                                                                                                                                    |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "cart-runner"`, `name = "Cart Runner"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`                                                                                      | Matches `records` `app_id = "cart-runner"` (`game/Game.roc:395,407,450`) and directory `pkgs/id/apps/cart-runner/`.                                                                                                                                                                     |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                         | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:49`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                               |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/cart-runner"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                                              |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cart-runner-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio_full(Game.program, "cart-runner")` via `id-midway-kit`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 18 inline `expect` checks (`L589-812`). |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                                                                                                                  | `wants` (`game/Game.roc:456-459`) returns `{"v":1,"subscribe":["time.tick:<tick_ms>"],"requests":[]}` while `model.phase == "playing" and !model.paused` and `"{}"` otherwise, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                             |
