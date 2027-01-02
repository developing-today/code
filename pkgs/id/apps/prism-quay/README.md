# Prism Quay

Reopen a lighthouse chain by steering the beam from **>** to the **O** lamp and lighting all four harbors. The boards introduce corners, longer routes, beams crossing through each other and tide cables. On the final board, turning a mirror rotates every mirror in its row.

Each harbor has a **fog budget** of flips (6 / 8 / 12 / 10; par is 2 / 3 / 6 / 5, 16 total). The seed picks the tide shown in the view — standard, foggy (one flip less per harbor) or clear (two extra) — and `reset`/`next` replay under the same tide. The view counts the fog down and warns `DANGER` at two flips left; spending the last flip without lighting the lamp loses the harbor to the fog. Score is 250 per lamp plus a speed bonus for finishing under 20 flips, minus 25 per hint level bought, 10 per retry and 10 per flip past 20, so retry loops keep costing score. Finishing all four earns a grade by total flips: S at par (16, the fewest possible), A to 20, B to 28, C to 36, D to 48, E to 64, then F.

Use **w a s d** (or `up`/`left`/`down`/`right`, `arrowup` and friends, or `north`/`west`/`south`/`east`) to move the brackets and **x** (or `flip`/`turn`/`toggle`) to turn the selected mirror. Commands are case-insensitive and ignore surrounding brackets and padding, so `[X]`, `FLIP` and `ArrowUp` drive the same orders as the buttons; `help` (or `?`) lists them in the view. Follow the stars; a plus marks two passes through the same tile. The next board loads when the lamp lights. Invalid moves, empty tiles and unknown commands are answered with an `ERROR:` line in the view instead of ignored, and change nothing but that feedback. The `Buttons:` row is state-aware: it lists only the orders that work right now (no edge moves, no flip on an empty tile, no `next` mid-harbor, no play orders once a harbor has closed), and the same words drive the text box and the Quake terminal.

- `hint` (or `clue`) reveals a deeper hint for the current harbor (concept, first move, full route), 25 score per new level; asking past the deepest hint is free.
- `retry` resets the current harbor and refills the fog budget for 10 score, but keeps the flip count and paid hints as the penalty — and keeps the hint depth already bought, so it is never paid for twice. At a fresh harbor start it is refused, since there is nothing to reset.
- `next` starts a new campaign after a win, retries the harbor after a fog loss, and is refused mid-harbor.
- `reset` (or `restart`) starts the campaign over.

Saves encode a `v: 3` JSON object (`stage`, `x`, `y`, `bits`, `flips`, `base`, `note`, `hints`, `level`, `tide`, `retries`) capped at 160 UTF-8 bytes in `game/Game.roc`; legacy `v: 1` saves still restore with no hints paid and the fog attempt reconstructed from the saved orientations, and `v: 2` saves restore under the standard tide with no retries charged. The game reconstructs the beam on restore, reuses it while you move the cursor, and falls back to `init(0)` on oversized or malformed snapshots. Restore also rejects states no play can reach — a harbor entered before par through the previous lamps, orientations costing more flips (or the wrong flip parity) than the attempt claims, unpaid or over-bought hint depth, retries beyond the flip count, an unknown tide, or a feedback note that disagrees with the board — so a hand-written snapshot cannot skip harbors or claim an instant win.

## Platforms and capabilities

Declared in [`app.toml`](app.toml):

- App & program: `id = "prism-quay"`, `name = "Prism Quay"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`
- Route: `/prism-quay` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/prism-quay-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` ([`app.toml`](app.toml), `app.toml:22-23`; [`game/Game.roc`](game/Game.roc) `game/Game.roc:409-410` returns `wants = |_m| "{}"`)

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                                                              |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `prism-quay` / `Prism Quay` / `0.1.0`                                                                                 | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L445-446`, `id_raw_records` `L498`; `82` inline `expect` checks `L799-912`)                              |
| `app.primary_genre` / `genres`            | `puzzle` / `["puzzle", "logic"]`                                                                                      | Matches puzzle catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                                                                  |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L10`) exposes `Game.program` (`game/Game.roc:37-47`)                                                                               |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/prism-quay"`                                                                           | [`web/main.roc`](web/main.roc) (`L10`) exposes `Game.program`; builds `web/prism-quay-web.wasm`                                                                             |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L12`) wraps `Inspect.stdio(Game.program)`; build wrappers delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) |
| `platforms.default_surface` / `line_mode` | `text` / `true`                                                                                                       | Text-first line-oriented command interface in `game/Game.roc`                                                                                                               |
| `platforms.purity` / `permissions`        | `pure` / `[]` (`app.toml:22-23`)                                                                                      | Matches `wants = \|_m\| "{}"` in [`game/Game.roc`](game/Game.roc) (`L409-410`)                                                                                              |

## `app_result` Schema

`records(m)` ([`game/Game.roc`](game/Game.roc) L445–L446, wrapping `id_raw_records` at L498 with `Cohort.inject_fields_json`; audited on `2027-01-02T19:01:24Z` / `2027-01-02T13:01:24-06:00` at `3bd5b7108271` by `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T19:01:24Z|2027-01-02T13:01:24-0600`, `compiled_by_producer: false`) emits a top-level JSON object (`stage`, `flips`, `fog_left`, `hints`, `retries`, `tide`, `app_result`) whose nested `app_result` object contains `app_id: "prism-quay"`, `result_kind: "completion"`, `players` (`["keeper"]`), `score`, `outcome` (`"won"`/`"lost"`/`"in_progress"`), and `summary` (`"<count> of 4 lamps lit, grade <rating>"`). `snapshot`/`restore` (`game/Game.roc` L506–L507, L643–L644) encodes `v3` JSON (`v`, `stage`, `x`, `y`, `bits`, `flips`, `base`, `note`, `hints`, `level`, `tide`, `retries`) while retaining backward compatibility with `v2` and legacy `v1` saves.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` and `plaza_state_codec_version() -> 1`, and the [capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports), the [`roc-stdio` host guide](../../examples/roc-stdio/README.md) (native `x64musl` and `arm64musl` 3-callback stdio host: `roc_init`, `roc_update`, `roc_view`, driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc` ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) expose `Game.program` (`game/Game.roc:37-47`); `stdio/main.roc` ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)) wraps `Game.program` with `Inspect.stdio(Game.program)` from [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Capability declarations:** [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "pure"` and `permissions = []`, matching [`game/Game.roc`](game/Game.roc) (`game/Game.roc:409-410`, `wants = |_m| "{}"`).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Tests and builds

Run from the repository root inside the pinned `pkgs/id` Nix shell (each build script delegates to `scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-quay/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-quay/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-quay/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-quay/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-quay/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/prism-quay/game/main.roc  # 82 col-0 expect checks at L799-912 in game/Game.roc (928 lines)
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app prism-quay
nix develop ./pkgs/id --command bash pkgs/id/apps/prism-quay/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/prism-quay/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/prism-quay/stdio/build.sh
```

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
