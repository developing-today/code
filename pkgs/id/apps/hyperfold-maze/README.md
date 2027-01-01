# Hyperfold Maze

Four-dimensional non-Euclidean spatial puzzle written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Navigate **5 chambers** through **4 parallel W-slices** (`W = 0, 1, 2, 3`) to reach each chamber's Exit Beacon (`E`) on its required target W-slice while beating par move targets:

- **Phase-Locked Walls (`0`, `1`, `2`, `3`)**: Solid only in their matching W-slice (`W == digit`) and completely passable in all other W-slices.
- **Non-Euclidean Fold Portals (`P`)**: Stepping onto `P` folds space, mirroring your horizontal coordinate (`x -> 8 - x`) and rotating you `+2` W-slices!
- **Harmonic Switches (`+`) & Gates (`=`)**: Toggling a switch opens or closes harmonic gates across all 4 W-slices simultaneously.
- **Undo Stack (`undo` / `z`)**: Step back safely from dead ends while tracking efficiency.

## Controls

| Command                                          | Effect                                                |
| ------------------------------------------------ | ----------------------------------------------------- |
| `north`/`w`, `south`/`s`, `west`/`a`, `east`/`d` | Move 1 tile on the current W-slice                    |
| `fold` / `q`                                     | Shift W-slice forward `W -> (W + 1) mod 4` (if open)  |
| `unfold` / `e`                                   | Shift W-slice backward `W -> (W + 3) mod 4` (if open) |
| `undo` / `z`                                     | Undo last move or fold in current chamber             |
| `retire`                                         | End puzzle run early (`outcome: "retired"`)           |
| `reset` / `seed <n>`                             | Restart campaign or rotate starting slice offset      |
| `records` / `help` / `back`                      | Toggle JSON telemetry, help overlay, or chamber view  |

## `app_result` Schema

`records(model)` (`game/Game.roc:597-629`) emits a top-level JSON wrapper (`app_id`, `seed`, `levels_cleared`, `moves`, `par_moves`, `score`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "hyperfold-maze"`, `result_kind: "completion"`, `players` (`["explorer"]`), `outcome` (`"completed"`/`"retired"`/`"in_progress"`), `score`, `leaderboard_eligible`, `levels_cleared`, `levels_total`, `moves`, `par_moves`, `w_flips`, `portals_used`, `undos_used`, and `summary`. `snapshot`/`restore` (`game/Game.roc:631-660`) serialize command-log replays using the `HM1:` prefix.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (715 lines, 6 col-0 `expect` checks at `L667–710`, `wants = |_st| "{}"` at `L595`, `program` at `L55–65`, `stdio_program` at `L67–72`, `records` at `L597–598`, `app_id` at `L602,618`), [`program/main.roc`](program/main.roc) (`L10`), [`web/main.roc`](web/main.roc) (`L10`), [`stdio/main.roc`](stdio/main.roc) (`L10`), and host ABI docs at `5f1febf7a4` (re-audited `2027-01-01T22:21:18Z` / `2027-01-01T16:21:18-06:00` by `Gemini`, seed `Gemini|2027-01-01T22:21:18Z`; 0 manifest/source drift; all three `build.sh` wrappers exist at `L10` and delegate to `build-midway.sh`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                            | Verified source / contract alignment                                                                                                                                                                                                                           |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "hyperfold-maze"`, `name = "Hyperfold Maze"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic", "spatial", "maze"]`                                                                 | Matches `records` `app_id = "hyperfold-maze"` (`game/Game.roc:602,618`) and directory `pkgs/id/apps/hyperfold-maze/`.                                                                                                                                          |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                            | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` to [`roc-world`](../../examples/roc-world/platform.roc) [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                            |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/hyperfold-maze"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                     |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hyperfold-maze-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `Game.stdio_program` [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 6 inline `expect` blocks (`L667, L672, L679, L685, L703, L710`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                  | `wants = \|_st\| "{}"` (`game/Game.roc:594-595`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                      |

## Living Roc Host ABI Cross-Reference

Hyperfold Maze targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `5089b6950d39`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
