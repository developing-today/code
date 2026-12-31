# Tents and Trees

Put one tent beside each tree (`T`): directly above, below, left or right of it. Tents never touch each other, not even corner to corner, and the number at the end of each row and under each column says how many tents it holds.

The view ends with a state-aware `Buttons:` row whose labels are the exact commands to type (brackets and case are forgiven, so `[Hint]` works too): before play `Buttons: [w] [a] [s] [d] [x] [f] [hint] [v] [reset] [help]`, during play `[v]` gives way to `[undo]`, and after a win or loss `Buttons: [next] [reset] [help]`. Lowercase `w`, `a`, `s`, `d` (or `up`/`left`/`down`/`right`) move the cursor (`[ ]`). Lowercase `x` puts up or takes down a tent (`A`) and `f` lays or lifts a grass mark (`-`) for squares you have ruled out. A tally shows `=` once its tents are all placed and `!` once it has too many. A tent that touches another tent, or has no tree beside it, shows as `!`. The puzzle is solved when every tent is in place. `reset` retries the same seed at the same difficulty; `next` unlocks after a win or a loss and escalates to the next seed one difficulty harder (Hard stays Hard). `undo` restores the cursor and cell from before the last accepted action but never refunds presses or hints, and cannot un-win or un-lose. Unknown or refused commands (moving off the board, marking a tree, `v`/`next` at the wrong time, exhausted hints) change only the notice line, never the game state.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted move cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 6 by 6 with 7 trees, Normal (`2`) is 8 by 8 with 12 trees, and Hard (`3`) is 10 by 10 with 19 trees. Each level has a bank of twelve layouts with exactly one solution; the seed picks a layout (`seed % 12`) and one of eight symmetries (`(seed / 12 + seed) % 8`: transpose, flip rows, flip columns), which keep the rules and the single solution.

Every `x`/`f` press and every `hint` costs one press from a budget of six presses per tree (Easy 42, Normal 72, Hard 114); running out unsolved loses (`phase = "lost"`, grade F), as does reaching 900 accepted inputs (`max_path = 900`). A `hint` moves the cursor onto a square that needs a tent, but it is paid for: one press, 75 points, at most three per puzzle. Solving scores 500, plus 10 for every press under twice the number of trees (`par = 2 * trees`), minus 75 per hint, floored at 100. Mid-game score counts only tents placed (25 each, capped at the tree count) minus hint costs, so it never reveals whether a tent is correct. Grades: S for a hint-free solve within `trees + 2` presses, A within par with at most one hint, B within `3 * trees`, C within `4 * trees`, D for any other win, F for a loss. The view shows `GOAL:` and `DANGER:` lines with the press budget and presses left.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `TT1<seed+10><difficulty><path>` (3-byte prefix `TT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted command bytes, with undo recorded as `u` and refused commands never recorded; length `6..=906`). The format is unchanged from earlier versions, so older snapshots still restore (except tapes that relied on more than three free hints or more presses than the budget, which are now refused). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`, so edited or forged tapes are rejected.
- **Records & Wants:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `presses`, `trees`, `hints`, and `app_result` (`app_id: "tents-and-trees"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `{}`.

## Platforms, Build, and Test

Declared in [`app.toml`](app.toml) (`id = "tents-and-trees"`, `name = "Tents and Trees"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/tents-and-trees`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tents-and-trees-web.wasm"`, `purity = "pure"`, `permissions = []`, all 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; 24 inline `expect` tests in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                         |
| -------------- | ------------------ | ----------------------- | ------------------------------ |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/tents-and-trees.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/tents-and-trees-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/tents-and-trees-stdio`  |

All three build scripts delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh). In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text grid. From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 24 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/tents-and-trees/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tents-and-trees/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/tents-and-trees/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tents-and-trees/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tents-and-trees/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tents-and-trees/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tents-and-trees/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tents-and-trees/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tents-and-trees/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/tents-and-trees/test-web.mjs
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app tents-and-trees
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                                                                                                                     | Verified source                                                                                                                                                         |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `tents-and-trees` / `Tents and Trees` / `0.1.0`                                                                                                                                                    | `app.toml:2-4`, `game/Game.roc:456` (`app_id`, `title`)                                                                                                                 |
| `[app].description`                         | Put one tent beside each tree. Tents never touch, even corner to corner, and the numbers count the tents in each row and column. Seeded layouts with one solution; tallies check off as they fill. | `app.toml:5`                                                                                                                                                            |
| `[app].primary_genre` / `genres`            | `puzzle` / `["puzzle", "logic"]`                                                                                                                                                                   | `app.toml:6-7`                                                                                                                                                          |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                                                                           | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`tents-and-trees.wasm`)                          |
| `[interfaces.web].mode` / `route`           | `adapter` / `/tents-and-trees`                                                                                                                                                                     | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                                        |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                                                                                          | `app.toml:18` (8 platforms)                                                                                                                                             |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                                                                                                                    | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`tents-and-trees-stdio`) |
| `[platforms].wasm_bundle`                   | `web/tents-and-trees-web.wasm`                                                                                                                                                                     | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`tents-and-trees-web.wasm`)                                                                         |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                                                                                      | `app.toml:22-23`, `wants =                                                                                                                                              | _m  | "{}"`at`game/Game.roc:344-345` (`24`inline`expect` checks) |

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, [`game/Game.roc`](game/Game.roc) `game/Game.roc:34-44`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, bundle `web/tents-and-trees-web.wasm`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) via `Inspect.stdio(Game.program)` ([`stdio/main.roc`](stdio/main.roc) line 19; [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**: [`game/Game.roc`](game/Game.roc) (`game/Game.roc:344-345`) implements `wants = |_m| "{}"`, matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`) and the [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- **ID Roc game workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
