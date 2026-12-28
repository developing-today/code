# Shutter Nine

Shut numbered wooden tiles to match each dice roll. Every closed tile adds its face value to your score. If no subset of remaining open tiles sums to the rolled target, the round ends blocked with the points earned so far.

## Rule Variants

- **`9-tile`** (default, `m9` / `9-tile` / `classic`): Tiles `1..9`, max `45` points. Switches from two dice to one die once `7`, `8`, and `9` are shut.
- **`12-tile`** (`m12` / `12-tile` / `twelve`): Tiles `1..12`, max `78` points. Switches to one die once `7..12` are shut.
- **`double-round`** (`md` / `double-round` / `double`): Two consecutive 9-tile rounds, max `90` points total. After Round 1 finishes, press `n` / `next` to continue to Round 2.

## Play & Commands

- `a` / `d` (also `left`/`right`, `ArrowLeft`/`ArrowRight`, `west`/`east`, `up`/`down`): Move cursor left/right (wraps around). All arrow/word/button aliases are canonicalised to one token before dispatch, so snapshot/tape replay stays valid whichever alias was used.
- `x` (also `pick` / `toggle` / `select` / `space`): Toggle pick/unpick on the highlighted open tile (`+` marks picks, `#` marks shut tiles).
- `1`..`9` (and `10`..`12` in `12-tile`): Direct toggle by tile number.
- `z` (also `shut` / `close` / `confirm` / `enter`): Shut the picked tiles if they sum exactly to the target.
- `u` / `undo` / `[Undo]` (also `back` / `takeback`): Undo selection changes first; with no selection steps left, take back the last shut turn (replayed deterministically from the seed). Undo is a no-op once a round has finished and been recorded.
- `c` / `clear` / `0`: Clear current selections (undoable).
- `h` / `hint` / `[Hint]` (also `tip` / `advice`): Toggle the optimal-move probability panel (valid combinations, exact next-roll survival odds out of `36`, die mode after moving, and remaining sum; the footer compares your exact pick against the best, or calls out a dead pick). Available even after the round ends. The first hint-on each round counts as an **assist**.
- `b` / `best`: Load the highest-ranked valid combination into the current selection (press `z` to confirm). Each successful load counts as an **assist**.
- `p` / `pause` / `[Pause]` (also `resume`): Pause/resume. While paused, moves, picks, shuts, undo, best, and `next` are ignored; resume, reset, mode switches, and the help/legend/hint panels still work.
- `l` / `legend`: Toggle the symbol and rules legend.
- `help`: Toggle the command reference panel.
- `n` / `next` / `[Next]` (also `continue` / `advance`): Advance to Round 2 in `double-round`; after a **win**, start the next seed (`+137 mod 6000`) on a harder board (`9-tile` -> `12-tile` -> `double-round` -> `double-round`); after a blocked round, retry the same variant at the next seed. Session `best`, `won/played`, `streak`, and `total` are kept; assists and the hint panel reset for the fresh round (assists persist across both rounds of `double-round`).
- `reset` / `[Reset]` (also `restart` / `replay`): Restart the current variant at the same seed, keeping session records (assists, hint, and pause reset).
- `records`: Print JSON telemetry including live `live_score`/`score_pct`/`phase`/`target`/`picked_value`, plus `grade`/`assists`/`paused`/`dead_pick`/`only_move`/`pick_survival36`/`last_shut_value`/`rank`/`goal_grade`/`goal_next_pts`/`goal_need` and `app_result` (`result_kind: "completion"`). The view footer shows a `[Hint] [Undo] [Next] [Reset] [Best] [Clear] [Legend] [Help] [Pause]` button row and a live-score line (`Live: n/max pts (pct%) | Best ... | To shut ... | Turn ...`).

## Grades, goals & danger warnings

Every round is graded `E`/`D`/`C`/`B`/`A`/`S` at 0/30/50/70/85/100% of the variant maximum, but assists cap the grade: a clean box is `S`, 1–2 assists cap at `A`, 3+ cap at `B` — so hint/best are a real trade-off, not free optimal play. The goal line always shows the next attainable grade and points needed, your best, and your campaign rank (`Novice` → `Hinge Hand` → `Tile Turner` → `Shutter Keeper` → `Box Master` at 1/3/5/10 lifetime wins). The status line warns about a **dead pick** (no open subset can complete it), an **only move**, and a **risky exact pick** (its own next-roll survival odds, e.g. `leaves 10/36`), feeds back the last shut combo (`Last [7] +7`), and calls a blocked round within 3 points a near miss with its final grade.

## Seed-zero route (`9-tile`)

Send one letter per input:

| Keys       | Tiles shut | Next target |
| ---------- | ---------- | ----------- |
| `aaaxz`    | 7          | 8           |
| `aaxz`     | 8          | 7           |
| `dxdddxz`  | 2 and 5    | 10          |
| `dddxddxz` | 4 and 6    | 3           |
| `ddxz`     | 3          | 9           |
| `axz`      | 9          | 3           |

Only tile `1` remains: `blocked` with `44/45` points in six turns. Shutting every tile gives `won` (`45/45` in `9-tile`, `78/78` in `12-tile`, up to `90/90` `DOUBLE SHUT!` in `double-round`).

## Portability & Saves

This pure solo game (`id = "shutter-nine"`, `name = "Shutter Nine"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/shutter-nine"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, 50 inline `expect` tests in `game/Game.roc`) needs no clock or network and targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/shutter-nine-web.wasm"`. Seeds wrap modulo `6000`. The canonical `S2|v=2|...` snapshot encodes mode, seed, round, session bests/stats, cursor, picks, UI toggles (including pause/hint-seen flag bits), turn history (replayed strictly against rolled dice targets), Round 1 history for `double-round`, the current turn's undo stack, and a trailing `a=` assist count. Pre-assist 19-field `S2` snapshots still restore (a shown hint is grandfathered as seen, assists 0), as do legacy `S1` snapshots, strictly decoded for compatibility. Any malformed or non-canonical save falls back to `init(0)`.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc`, the platform adapters, [ABI.md](../../examples/roc-world/ABI.md), and [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md):

- **Identity & genres:** `id = "shutter-nine"`, `name = "Shutter Nine"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/shutter-nine"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/shutter-nine-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants : Model -> Str` / `wants = |_m| "{}"` at `game/Game.roc:74-75`; 50 inline `expect` checks)
- **Adapter bindings & build scripts:** `program/main.roc` and `web/main.roc` export `Game.program`; `stdio/main.roc` exports `Inspect.stdio(Game.program)` via `id-midway-kit`. All three `build.sh` scripts delegate to `scripts/build-midway.sh` and reject arguments with exit `2`.

## Build and test

From the repository root, through Fleet:

```sh
# Run the 50 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/shutter-nine/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shutter-nine/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shutter-nine/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shutter-nine/stdio/build.sh
```

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `10`–`360` min).
