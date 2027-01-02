# Riichi Mahjong

Pure-Roc 8-platform **Riichi Mahjong** (`kind = "roc-world"`, route `/riichi-mahjong`) with provably fair BLAKE3 wall commitments (via `id-hash`), deterministic deals (via `id-rng`), 100,000-point table conservation, and a solvable-by-construction **Shanghai Solitaire** mode.

## Modes

1. **Riichi Mode** (`mode riichi`, default)
   - 4 seats: `East` (human), `South`, `West`, `North` (deterministic AI).
   - 136-tile wall: Man (`1m`-`9m`), Pin (`1p`-`9p`), Sou (`1s`-`9s`), Winds (`Ew`, `Sw`, `Ww`, `Nw`), Dragons (`Wh`, `Gr`, `Rd`), 4 copies each.
   - **BLAKE3 wall commitment**: emitted before the first draw (`Blake3.hash_str("${wall_salt}|${wall_tiles}")`) and revealed at round end for provable fairness (`verify`).
   - 4-meld + pair & Chiitoitsu tenpai/win checker with yaku scoring: Riichi, Menzen Tsumo, Tanyao, Yakuhai, Pinfu, Toitoi, Chiitoitsu, Honitsu, Chinitsu, Iipeiko, and Dora.
   - Exact han/fu -> points transfer conserving 100,000 total table points across all 4 seats and the riichi pot (including exhaustive draw Ryukyoku).
2. **Shanghai Solitaire Mode** (`mode shanghai`)
   - 3-layer turtle layout (36 tiles, 18 matching pairs), built by reverse-peeling free slots so every seed is solvable.
   - Free-tile rule: uncovered from above and open on the left or right side.
   - Supports `pair <id1> <id2>`, `hint`, and `undo`.

## Commands

| Command                         | Action                                                       |
| ------------------------------- | ------------------------------------------------------------ |
| `draw` / `d`                    | Draw next tile from the live wall                            |
| `discard <n\|code>`             | Discard tile by 1-based hand index or code (e.g. `1m`, `ew`) |
| `pon` / `chi [low]`             | Claim an AI discard to open a meld                           |
| `riichi`                        | Declare Riichi (-1000 pts to pot) when closed and tenpai     |
| `tsumo` / `ron`                 | Declare a winning hand (requires at least 1 yaku)            |
| `pass` / `p`                    | Pass on a claim offer and continue AI turns                  |
| `hand` / `discards`             | Inspect closed hand/waits or all 4 discard rivers            |
| `wall` / `verify`               | Inspect wall status and verify BLAKE3 wall commitment        |
| `next`                          | Next round (only after round over; R1-R4 match, then new)    |
| `mode shanghai` / `mode riichi` | Switch between Shanghai Solitaire and Riichi mode            |
| `pair <id1> <id2>`              | Remove a matching free pair in Shanghai mode                 |
| `hint` / `undo`                 | Hint (max 6/round, -25 score) or undo last removal           |
| `seed <n>` / `reset`            | New table/board (win record + hint/cpu cost are kept)        |
| `board` / `help` / `records`    | Show main table, help, or toggle JSON records (`stdio`)      |

## Persistence & Records

- **Snapshots & Restore** ([`game/Game.roc`](game/Game.roc) `snapshot` L2502–L2503 wrapping `id_raw_snapshot` L2584–L2585, `restore` L2587–L2595 via `CommandLog.write` / `CommandLog.restore`): canonical versioned format `RM1:<origin-seed>:<count>:<tape>`; the tape may contain `seed`/`reset` and replays to the exact reachable state (legacy tapes replay identically; malformed input falls back to `init(0)`). Invalid commands are loud (`! ...`), change nothing, and are not taped.
- **Records JSON** ([`game/Game.roc`](game/Game.roc) `records` L2406–L2407 wrapping `id_raw_records` with `Cohort.inject_fields_json`): emits a 22-key top-level JSON object: `app_id` (`"riichi-mahjong"`), `mode` (`"riichi"` | `"shanghai"`), `seed`, `round`, `wall_commit`, `wall_verified`, `wall_revealed`, `live_wall`, `points` (4-element signed point array), `riichi_pot`, `points_conserved`, `wins`, `score`, `shanghai_cleared`, `shanghai_remaining`, `match_rounds`, `grade`, `hints_used`, `cpu_used`, `rounds_done`, `phase`, and `app_result` (6-key nested object: `app_id`: `"riichi-mahjong"`, `result_kind`: `"completion"`, `players`: `["p1"]`, `score`, `outcome` = `m.phase`, `summary`).
- **Views**: escape-free ASCII (`0x1B`-free, <= 78 columns).

## Architecture (10-file layout)

- [`app.toml`](app.toml) — manifest (`id = "riichi-mahjong"`, `name = "Riichi Mahjong"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "tabletop", "multiplayer"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/riichi-mahjong`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/riichi-mahjong-web.wasm"`, `purity = "pure"`, `permissions = []`) declaring all 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- `game/main.roc` — pure package declaring `id-hash` and `id-rng`
- `game/Game.roc` — game state, Riichi rules, BLAKE3 wall commit, AI, Shanghai mode, views, JSON records, `wants = |_m| "{}"` (`game/Game.roc:2363-2364`), `RM1` snapshots, and 50 `expect` tests (`L2642-3339`)
- `program/main.roc` & `program/build.sh` — `roc-world` entrypoint and build script
- `web/main.roc` & `web/build.sh` — `roc-web-wasm` entrypoint and build script
- `stdio/main.roc` & `stdio/build.sh` — `roc-stdio` entrypoint (with `"records"` JSON toggle) and build script
- `README.md` — this guide

## Verification

From the repository root inside the pinned `pkgs/id` Nix shell:

```bash
nix develop ./pkgs/id --command roc check pkgs/id/apps/riichi-mahjong/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/riichi-mahjong/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/riichi-mahjong/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/riichi-mahjong/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/riichi-mahjong/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/riichi-mahjong/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/riichi-mahjong/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/riichi-mahjong/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/riichi-mahjong/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app riichi-mahjong
```

## Solo play (2026-12-24)

`cpu` plays East (own hand + public info only), `hint` advises East privately; both are capped at 6 per round/board and cost score (hint -25, cpu -50), so cpu cannot auto-solve Shanghai. A match is 4 rounds: goal is to lead on points after round 4 (grade S/A/B/C/D); AI declares riichi when tenpai, rons East's discard when in riichi (any AI from round 3), and the danger line names riichi seats and genbutsu-safe tiles. `next`/`rematch` only works after round over (no mid-round redeal farming); after round 4 it starts a new match with points reset and the win record kept. `reset`/`seed` likewise keep the record and tape. Every view declares a verbatim `Buttons:` row whose labels are exactly typed commands (e.g. `Buttons: discard 14 | riichi | hint | cpu | hand | help`), driving the default-controls deck, text box, and Quake terminal alike.

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                            | Verified source                                                                                                                                               |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `riichi-mahjong` / `Riichi Mahjong` / `0.1.0`                                                             | `app.toml:2-4`, [`game/Game.roc`](game/Game.roc) (`records` `L2406-2407` wrapping `id_raw_records` `app_id`)                                                  |
| `[app].description`                         | 4-player Riichi Mahjong with BLAKE3 wall commitment and Shanghai solitaire mode.                          | `app.toml:5`                                                                                                                                                  |
| `[app].primary_genre` / `genres`            | `board` / `["board", "tabletop", "multiplayer"]`                                                          | `app.toml:6-7`                                                                                                                                                |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`riichi-mahjong.wasm`)                 |
| `[interfaces.web].mode` / `route`           | `adapter` / `/riichi-mahjong`                                                                             | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                              |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `app.toml:18` (8 platforms)                                                                                                                                   |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Game.stdio_program`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`riichi-mahjong-stdio`) |
| `[platforms].wasm_bundle`                   | `web/riichi-mahjong-web.wasm`                                                                             | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`riichi-mahjong-web.wasm`)                                                                |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `app.toml:22-23`, `wants = \|_m\| "{}"` at `game/Game.roc:2363-2364` (`50` inline `expect` checks `L2642-3339`)                                               |

### Manifest (app.toml) Audit

- **Audit run:** `2027-01-02T18:11:05Z` / `2027-01-02T12:11:05-06:00` (`base_sha` `07d249ffe1dccf2e5bb9a079d09acb9185debee8`; model: `Gemini (executing runtime exposes only the generic model name Gemini)`; seed: `Gemini|2027-01-02T18:11:05Z|2027-01-02T12:11:05-0600`; `compiled_by_producer: false`)
- **Manifest (`app.toml`, parsed via `tomllib.loads`):** `id = "riichi-mahjong"`, `name = "Riichi Mahjong"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "tabletop", "multiplayer"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/riichi-mahjong"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/riichi-mahjong-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source & entrypoint parity (`game/Game.roc`, 3,355 lines):** `program` (`L117-127`), `stdio_program` (`L129-134`), `layout` (`L2360-2361`), `wants` (`L2363-2364`, `wants = |_m| "{}"`), `records` (`L2406-2407`, wrapping `id_raw_records` with `Cohort.inject_fields_json`), `snapshot` (`L2502-2503` / `id_raw_snapshot` `L2584-2585`, `RM1`), `restore` (`L2587-2595`), `50` inline `expect` checks (`L2642-3339`). Platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc` binding `Game.stdio_program`) and zero-arg Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) all match.
- **Drift status:** Zero manifest/source drift.

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, 8-field record at [`game/Game.roc`](game/Game.roc) `game/Game.roc:117-127`) targeting the Wasm32 8-callback Plaza guest ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, `wasm_bundle = "web/riichi-mahjong-web.wasm"`) targeting the browser Wasm32 ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program` at `game/Game.roc:129-134`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (built as `x64musl` by `stdio/build.sh` via `../../scripts/build-midway.sh`) (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Build wrappers**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each enforce a zero-argument `exit 2` guard and delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh).
- **Manifest & capability parity ([`app.toml`](app.toml) `app.toml:22-23` vs [`game/Game.roc`](game/Game.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:2363-2364`) returns `"{}"` unconditionally (`wants = |_m| "{}"`), matching `purity = "pure"` and `permissions = []` with zero live subscriptions or requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Roc game CI workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (scheduled daily at `17 7 * * *` UTC + `workflow_dispatch`)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (scheduled daily at `41 8 * * *` UTC + `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
