# Eight Queens

Place 8 queens on an 8×8 board so that no queen attacks another — no two share a row, a column, or a diagonal. There are 92 solutions.

## Play

- Move the `[]` cursor with WASD or the arrow keys; `x` (or Space/Enter) places or removes a queen there. `h`/`hint` jumps the cursor to a safe square for a points cost. Sending two digits `rc` (row and column, each 0–7) still toggles that square directly.
- Attacked squares are shaded `x`, and a DANGER line calls out attacking pairs — or warns when the cursor square itself is attacked — before you commit. The goal line tracks queens placed (`[QQQ-----] 3/8`), solutions found, and the score at stake.
- `undo` removes the last queen placed; `restart` (or `reset`) clears the board for the current round.
- Solving shows a win banner with a grade (S for a flawless eight-move, no-hint solve; then A/B/C) and the round score: 1000 − 10/move − 50/hint in round 1, floor 100. Send `next` to bank that score and start the next round on a fresh board — each round adds 200 to the base score but charges 5 more per move and 25 more per hint, so later rounds reward cleaner solves. `next` before a solve does nothing.
- The save keeps every distinct solution you have found, so the counter tracks how many of the 92 you have found across sessions. The view's last line declares the button row (`[w] [a] [s] [d] [x] [h] [undo] [restart] [next]`) the host deck builds; every label is a command the game accepts verbatim.

## Portability

This pure solo puzzle (`id = "eight-queens"`, `name = "Eight Queens"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` at `game/Game.roc:68`, 27 inline `expect` tests in `game/Game.roc`) has no timer or network seats and targets all 8 platforms declared in [`app.toml`](app.toml) (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at web route `/eight-queens` (`[interfaces.web] mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/eight-queens-web.wasm"`. The save stores the placed queens in move order plus the found-solution keys (each key is the queen's column for rows 0–7) in the legacy `Q1<placed>:<found>` format; once `next` has banked a score, an optional `;<round>.<banked>` suffix is appended, and legacy saves without it restore as round 1 with nothing banked. Loading replays the placements and checks the exact encoding; bad data restarts with an empty board.

## Build and test

From the repository root inside the `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/eight-queens/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/eight-queens/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/eight-queens/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/eight-queens/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/eight-queens/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/eight-queens/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/eight-queens/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app eight-queens
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                                       | Verified source                                                                                                                             |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `eight-queens` / `Eight Queens` / `0.1.0`                                                                            | `app.toml:2-4`, [`game/Game.roc`](game/Game.roc)                                                                                            |
| `[app].description`                         | Place 8 queens on an 8x8 board so none attacks another, with conflict counting, undo, and a found-solutions counter. | `app.toml:5`                                                                                                                                |
| `[app].primary_genre` / `genres`            | `puzzle` / `["puzzle", "logic"]`                                                                                     | `app.toml:6-7`                                                                                                                              |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                             | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`eight-queens.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/eight-queens`                                                                                          | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                            |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`            | `app.toml:18` (8 platforms)                                                                                                                 |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                                      | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`eight-queens-stdio`)        |
| `[platforms].wasm_bundle`                   | `web/eight-queens-web.wasm`                                                                                          | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`eight-queens-web.wasm`)                                                |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                        | `app.toml:22-23`, `wants = \|_m\| "{}"` at `game/Game.roc:67-68` (`27` inline `expect` checks)                                              |

### Manifest (app.toml) Audit

- **Audit run:** `2027-01-02T03:56:22Z` / `2027-01-01T21:56:22-06:00` (`base_sha` `1d0b47d2e32e6f6cc71358217880fc37e88d284f`; model: `Gemini (executing runtime exposes only the generic model name Gemini)`)
- **Manifest (`app.toml`, parsed via `tomllib.loads`):** `id = "eight-queens"`, `name = "Eight Queens"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/eight-queens"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/eight-queens-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source & entrypoint parity (`game/Game.roc`, 446 lines):** `program` (`L39`), `layout` (`L64-65`), `wants` (`L67-68`, `wants = |_m| "{}"`), `records` (`L294-298`, `"app_id":"eight-queens"`), `snapshot` (`L307`, `Q1`), `restore` (`L331`), `27` inline `expect` checks. Platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc` with `Inspect.stdio(Game.program)`) and zero-arg Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) all match.
- **Drift status:** Zero manifest/source drift; fixed broken Markdown table pipes in `## Manifest (app.toml)`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, `game/Game.roc:29-39`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:29-39`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  (`wasm_bundle = "web/eight-queens-web.wasm"`).
- **Stdio (`stdio/main.roc:12`)**: wraps `Game.program` (`game/Game.roc:29-39`) via
  `Inspect.stdio(Game.program)` from [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)
  against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (targeting the native `x64musl`/`arm64musl` 3-callback stdio platform `roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:67-68` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`: `purity = "pure"`, `permissions = []`; 27 inline `expect` checks in `game/Game.roc`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) plus manual `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) plus manual `workflow_dispatch`.
