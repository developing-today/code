# Mini Crossword

Solve a five-by-five crossword from its across and down clues. The seed picks one of sixteen grids from the bank; `next` moves to the following grid and `puzzle 1` to `puzzle 16` picks one.

Enter a whole answer with `across 1 CRAB` or `down 2 RISEN` (`a` and `d` work too), in either case. To type letter by letter, move the cursor with `go 2 1` (row, then column), switch between across and down with `turn`, and enter `type WHI`: the letters run from the cursor until the next block, and the cursor moves past them. A dot clears a square, as in `across 1 C.AB`, and `erase 2 3` clears one square.

**Goal:** fill every square correctly. **Danger:** budgets — wrong letters found by `check` add strikes (12 in round 1), `reveal` is capped (5), and `hint` is capped (3, -50 pts each, rotating through unsolved clues). Busting the strike or reveal budget **fails the grid** (the busting reveal stays hidden); `surrender` also fails it without leaking answers. A failed grid only accepts `restart`/`next`/`puzzle`. `check` checks every letter you have filled (`check-word across 1` one entry, `check 2 3` one square); wrong letters show a `!`. `reveal 2 3` shows one letter of the key, marked `*`, and that letter can't change afterwards; bare `reveal`/`erase` (alias `clear`) act on the cursor square, and erasing an empty square is a named rejection, as is any unknown/misspelled command. Arrow words `up`/`down`/`left`/`right` move the cursor (skipping blocks), `turn` (alias `flip`) switches direction, and `undo` takes back the last move (again redoes it) but never refunds check/reveal/hint/strike costs, so memorize-then-undo can't farm a clean solve. `restart`/`again`/`reset` replay the same grid keeping your round, streak and solved count, but an assisted attempt (any check/reveal/hint/strike) makes the retry tainted: no clean streak or top grade. Re-solving a grid already counted this tour earns no extra streak/total, and abandoning an attempted grid breaks the streak. `next`/`rematch` after a solve **raises the round**: tighter strike/reveal/hint budgets and a bigger score bonus. A full-but-wrong grid says so instead of sitting silent. The view shows goal/danger budgets, a live score, streak, and one button row `Buttons: [Hint] [Check] [Undo] [Reveal] [Erase] [Up] [Down] [Left] [Right] [Turn] [Next] [Restart] [Surrender]` — every label works exactly as typed, case-insensitively, in the text box and terminal alike. Solving shows a banner with a grade (A+ for a clean solve) and final score; failing shows a GRID FAILED banner. The `example`, `help` and `reset` commands work across hosts.

The view shows the grid, the cursor, both clue lists with their lengths and a tally. The answer key is never in the view or the records. A snapshot holds the whole board as v2 JSON (including hints, round, strikes, failed/tainted state, counted-grid mask and the undo point) with an integrity tag over every field, so hand-edited streak/score/board values no longer restore. Older untagged v2 snapshots and legacy `MC1|puzzle|cells|marks|cursor|direction|checks|reveals` snapshots still restore, but sanitized: streak/total are capped and a restored solved board grants no new streak/total. Restore accepts only a consistent board.

## Platforms and manifest

Declared in `app.toml` (`id = "mini-crossword"`, `name = "Mini Crossword"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/mini-crossword"`
- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/mini-crossword-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` at `game/Game.roc:901-902` (`60` inline `expect` tests; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md))

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mini-crossword/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/stdio/build.sh
node pkgs/id/apps/mini-crossword/test-web.mjs
```

## Host ABI & Platform Contracts

See [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three standalone `build.sh` scripts reject arguments with exit `2`.

- **`program/main.roc` (`roc-world`):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program` (`game/Game.roc:23-33`: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). `wants = |_m| "{}"` at `game/Game.roc:901-902` matches `app.toml:22-23` (`purity = "pure"`, `permissions = []`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`) to `program/mini-crossword.wasm`.
- **`web/main.roc` (`roc-web-wasm`):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program` (`game/Game.roc:23-33`). Built by standalone `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`, and `wasm_size_budget`) to `web/mini-crossword-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = Game.stdio_program` (`game/Game.roc:35-44`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/mini-crossword-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/mini-crossword/app.toml`, `game/Game.roc` (1,633 lines, 60 inline `expect` checks at `L1302-1626`), and platform build scripts (`base_sha` `38c583add2be8e7aa3b288a56cf6fa34f157e4fe`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                              |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"mini-crossword"`                                                                                        | `game/Game.roc:99,928,943,997` (`app_id = "mini-crossword"`)                                            |
| `[app] name` / `version`                    | `"Mini Crossword"` / `"0.1.0"`                                                                            | `game/Game.roc:98` (`title = "Mini Crossword"`) & manifest metadata                                     |
| `[app] primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "logic"]`                                                                        | Five-by-five seeded crossword puzzle                                                                    |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc:10` (`Game.program`, `game/Game.roc:33`) & `program/build.sh` (`mini-crossword.wasm`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/mini-crossword"`                                                                         | `web/main.roc:10` (`Game.program`), `web/build.sh`, & `test-web.mjs`                                    |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:10` (`Game.stdio_program`, `game/Game.roc:40`)      |
| `[platforms] default_surface` / `line_mode` | `"semantic"` / `true`                                                                                     | `game/Game.roc:910-911` (`layout`) & `stdio/build.sh` (`mini-crossword-stdio`)                          |
| `[platforms] wasm_bundle`                   | `"web/mini-crossword-web.wasm"`                                                                           | `web/build.sh` emits `mini-crossword-web.wasm`                                                          |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `game/Game.roc:901-902` (`wants = \|_m\| "{}"`)                                                         |

### Records JSON Schema & Persistence Anchors (`game/Game.roc:956-1008`, `L1024`, `L1242`)

`records` (`game/Game.roc:956-1008`) emits 30 top-level keys (`snapshot` at `L1024`, `restore` at `L1242`):

| Field                                                                    | Type                     | Source (`game/Game.roc`)                                                                                   |
| ------------------------------------------------------------------------ | ------------------------ | ---------------------------------------------------------------------------------------------------------- |
| `app_id`, `title`, `lines`, `message`, `ok`                              | string / string[] / bool | Panel projection fields (`L965-969`)                                                                       |
| `run_schema`                                                             | string                   | Constant `"id.run/v1"` (`L970`)                                                                            |
| `seed`, `puzzle_index`, `puzzle_count`                                   | number                   | Seed, 1-based grid index (`1..=16`), and total grids (`L971-973`)                                          |
| `solved`, `filled`, `open`                                               | bool / number            | Solve flag, filled square count, and remaining open squares (`L974-976`)                                   |
| `checks`, `reveals`, `hints`, `score`, `grade`                           | number / string          | Assist counters, live score, and grade (`L977-981`)                                                        |
| `round`, `strikes`, `strike_limit`, `reveal_cap`, `hint_cap`, `failed`   | number / bool            | Round escalation state, active budgets, and failure flag (`L982-987`)                                      |
| `streak`, `total_solved`                                                 | number                   | Clean-solve streak and cumulative solved grids (`L988-989`)                                                |
| `persistence_hint`, `autosave_milestone`, `state_hash`, `graph_proposal` | string / bool            | `"auto_saved"`, `is_solved`, hex checksum (`L920`), and `RunGraph` JSON (`L923-954`, `L990-993`)           |
| `app_result`                                                             | object                   | `{ app_id: "mini-crossword", result_kind: "completion", players: ["solver"], score, outcome: "in_progress" | "solved" | "failed", leaderboard_eligible, summary }` (`L995-1005`) |
