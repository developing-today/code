# Hitori

A deterministic single-player shading puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26231).

Shade cells of the digit grid so that no digit repeats among the unshaded
cells of any row or column, no two shaded cells touch side by side, and the
unshaded cells stay connected side by side. Any shading that meets all three
rules wins. The board is losable: each recorded move spends from a budget
(40/57/78/102 moves at sizes 5/6/7/8), and spending it without solving
loses and locks the board. A finished board is graded S-F (a loss is F)
from spent moves, cumulative hints and reset attempts.

## Host & Manifest Contract

From `app.toml`:

- **App metadata:** `id = "hitori"`, `name = "Hitori"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web interface:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/hitori"`
- **Supported hosts (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `default_surface = "text"`, `line_mode = true`
- **WASM bundle:** `wasm_bundle = "web/hitori-web.wasm"`
- **Purity / Permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc:662-663`)

## Deals

The seed builds a Latin square (each digit once per row and column) by
seeded row, column and digit shuffles, grows a shading in a seeded order
that keeps shaded cells apart and the rest connected, and gives each shaded
cell a copy of another digit in its row or column. The same seed and size
always give the same deal; `init(seed)` selects from `[5, 6, 7, 8]` via
`seed % 4` so every size is reachable.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                                                                                                                                         |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `shade <row> <col>`, `circle <row> <col>` (mark as kept), `clear <row> <col>`, `select <row> <col>` (aliases `black`/`darken`, `white`/`keep`, `erase`, `sel`/`goto`; `shade 1,1` and any case/spacing canonicalise)                           |
| stdio, text | On the selected cell: `s` or `#` shades, `o` circles, `.` or `0` clears; `^ < v >` (or `hjkl`/arrow words) move the selection for free                                                                                                         |
| stdio, text | `undo` replays without the last move but never refunds spent moves or hints; `hint` (max 3 per attempt, escalating score cost) selects a cell to consider shading                                                                              |
| stdio, text | `reset` repeats the same seed/size but keeps cumulative hints and adds an attempt to the score; `next` unlocks only after a win (size up, capped at 8) or a loss (new seed, same size); `new <seed> [5\|6\|7\|8]` deals again; `help` explains |
| web, world  | Primary click shades a cell or clears a shade; secondary click circles it or clears the circle. `x` is the column and `y` the row, from 0.                                                                                                     |

Pointer input accepts JSON objects of the form
`{"type":"pointer","event":"release","is_click":true,"button":"primary"|"secondary","x":<col>,"y":<row>}`
(0-based `x`, `y`).

The view opens with GOAL and DANGER lines, marks with `!` every unshaded
digit that still repeats in a line and every shaded cell that touches
another, and the status line says whether the unshaded cells are connected
or split, how many moves are left and how many hints are used. A verbatim
state-aware `Buttons:` row lists only exact typed commands that do
something right now (the same commands work in the text box / terminal).
Illegal moves (out of range, malformed, no change, or any move after the
win or loss) change nothing but the feedback notice, which reports
`ERROR:` and why; successful actions report `NOTICE:`. Non-click pointer
events (press/hover) are ignored silently.

## State

`snapshot` emits JSON (`{"version":1,"seed":<u64>,"size":<5|6|7|8>,"history":[...],"marks":[...],"won":<bool>,"hints":<u64>,"hints_used":<u64>,"spent":<u64>,"attempts":<u64>,"notice":<str>,"selected":<u64>}`);
the last five fields are additive, so legacy version-1 snapshots without
them still restore (`spent` defaults to the history length, a legacy
history longer than today's budget restores as a loss). `restore` checks
`version == 1`, numeric `seed`, valid `size`, re-deals and replays
`history`, validates the counters are reachable (spent covers the history
and fits the budget, hints fit the per-attempt cap, attempts and selection
are in range, the notice is a real NOTICE/ERROR), and falls back to
`init(0)` if any move does not apply or a check field disagrees, so a
forged snapshot cannot refund spent moves or hints. `records` emits JSON
with `app_id`, `seed`, `size`, `digits`, `marks`, `selected`,
`duplicates`, `touching`, `connected`, `moves`, `spent`, `budget`,
`moves_left`, `attempts`, `hints`, `hints_used`, `grade`, `lost`,
`notice`, `won`, and `app_result` (`result_kind: "completion"`,
`players: ["player"]`, `outcome: "won" | "lost" | "in_progress"`). The
generator's shading is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hitori/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/hitori/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/hitori/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/hitori/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/stdio/build.sh
node pkgs/id/apps/hitori/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app hitori
```

All game rules and 33 inline `expect` tests live in `game/Game.roc`; `program/main.roc` and `web/main.roc` expose `Game.program`, while `stdio/main.roc` exposes `Game.stdio_program`.

- All three `build.sh` scripts reject extra arguments (`if [[ $# -ne 0 ]]`, exiting with status `2`).
- `program/build.sh` builds `program/hitori.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
- `web/build.sh` builds `web/hitori-web.wasm` with the same wasm32 build/optimize/strip/validate pipeline and checks `wasm_size_budget hitori hitori-web.wasm`.
- `stdio/build.sh` builds `stdio/hitori-stdio` (`--target=x64musl`).

Lane RQ: live score, `undo`, `hint`, `next`, `^ v < >`/`hjkl`/arrow-word selection navigation, bare `shade`/`circle`/`clear` on the selected cell.

Lane YZ (issue #31910, arcade-quarter second pass): GOAL/DANGER lines, a
losable move budget with S-F grading, verbatim state-aware `Buttons:` row
replacing the capitalised dead labels, NOTICE/ERROR feedback on every
action and refusal (zero core-state change on refusal), hint cap (3 per
attempt) with escalating cost, undo/reset that never refund spent moves,
hints or attempts (no hint-then-reset score farming), `next` earned by a
win (size up) or a loss (new seed) instead of free skipping, command
canonicalisation and aliases, and reachable-state snapshot validation
with legacy version-1 saves preserved. Button-only win and loss expects
play both endings to completion.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "hitori"`, `name = "Hitori"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/hitori"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hitori-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`game/Game.roc:662-663` declares `wants = |_model| "{}"`; 33 inline `expect` checks in `game/Game.roc`)

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:662-663` returns `wants = |_model| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching `app.toml` (`purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:47-57`, `Game.stdio_program` at `game/Game.roc:58-63`, 33 inline
  `expect` checks).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T20:05:46Z` (`origin/main` `7ac01f6bd25a`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                    | Verified source / contract alignment                                                                                                                                                                                               |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "hitori"`, `name = "Hitori"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                                                                                            | Matches `records` `app_id = "hitori"` (`game/Game.roc:670,694`) and directory `pkgs/id/apps/hitori/`.                                                                                                                              |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                    | [`program/main.roc`](program/main.roc) (`L8`) binds `Game.program` (`game/Game.roc:57`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/hitori.wasm`.   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/hitori"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L8`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/hitori-web.wasm`.                                  |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hitori-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L8`) binds `Game.stdio_program` (`game/Game.roc:63`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/hitori-stdio`. `game/Game.roc` has 33 inline `expect` checks (`L818-1013`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                          | `wants = \|_model\| "{}"` (`game/Game.roc:662-663`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                       |
