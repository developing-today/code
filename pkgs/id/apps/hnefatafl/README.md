# Hnefatafl

The Viking siege game on the 11 by 11 Fetlar board, for two players on one board or one player against the CPU. The attackers (`A`, 24 pieces) move first and try to capture the king (`K`). The defenders (`D`, 12 pieces) try to bring the king to one of the four corners. Empty squares are `.`.

Every piece moves like a rook, any clear number of squares along a row or a column. Only the king may stop on the throne (the centre square) or a corner.

- **Captures:** moving a piece so that an enemy soldier sits between it and another piece of its own side, a corner or the empty throne captures that soldier. A piece that moves between two enemies is safe. The king can help the defenders capture.
- **The king:** he is captured when attackers close all four sides, or three sides and the empty throne. He cannot be captured on the board's edge.
- **Winning:** the defenders win when the king reaches a corner, and the attackers win by capturing him. A side left with no legal move loses, and threefold repetition (or 200 plies) draws.

Type a move as two squares, with files `a` to `k` (case-insensitive) and ranks `1` to `11` counted from the bottom, such as `f10 e10` or `f10-e10` (spaces and hyphens are ignored). The board shows the ranks on the left and the files underneath. JSON events of the form `{"kind":"move","from":16,"to":15}` with row-major indices also work. Threefold repetition of the position (or 200 plies) is a draw.

All input is canonicalised — case, extra spacing and one pair of surrounding brackets are ignored, and aliases (`u`, `h`, `?`, `restart`, `rematch`, `concede`, `hotseat`, `tip`, `cpu a`/`cpu d`) fold to the canonical command. Every rejection (unknown command, malformed JSON, illegal move, locked CPU side, exhausted hint/undo budget, move after the finish) leaves the board untouched and explains itself in the notice line; illegal moves name the reason (wrong side, occupied, blocked, throne/corner, not a rook move).

Commands (the view's declared, state-aware `Buttons:` row lists exactly the ones that work right now, and each label works typed verbatim, brackets and all — the same in text and terminal):

- **`cpu`** toggles the CPU playing the defenders — you attack and move first, and the CPU answers inside the same update. **`cpu attackers`** hands the CPU the attackers, so it moves immediately; **`cpu off`** returns to two-player hotseat. The CPU side is **locked once the first move is played**, so a losing side cannot be handed to (or taken from) the CPU mid-game; finish, resign or reset to change it. The CPU is a greedy one-ply player (attackers maximise captures, king-surround and approach pressure; defenders maximise king progress toward a corner, captures, and king mobility/safety) whose pressure weights grow with the level, and whose near-ties break by a seed-derived jitter: the same seed replays the same line, a rematch's fresh seed varies it.
- **`hint`** suggests the greedy best move for the side to move. **`undo`** takes back the last ply, or the last round (both plies) against the CPU, reopening a finished game. Both are **capped per game** (3 at levels 1–2, 2 at level 3, 1 at levels 4–5) and **cost grade points** (hint −15, undo −25), including undoing a loss; undoing a finish also winds the win/loss record back so it cannot double-count.
- **`resign`** concedes: against the CPU you lose (recorded), in hotseat the side to move loses.
- **`next`** starts a rematch once the game is finished, swapping the CPU side (a fresh board in hotseat) with a fresh seed; beating the CPU **raises the level** (stronger CPU, scarcer hints/undos, up to level 5) and losing **eases it** back down. Before the finish it just explains itself.
- **`reset`** starts again **preserving the setup** — CPU side, level and win/loss record survive, hints/undos refill, and the seed is kept so the CPU line replays; abandoning an unfinished CPU game counts as a loss. **`help`** lists the commands.

The view shows a **GOAL** line, a live **score (defenders)** — material (a defender counts double an attacker, so the opening scores 0) plus king progress toward the nearest corner and king mobility — a **grade** (A–F from the score less hint/undo penalties), the level, record and remaining hint/undo budgets, and a **DANGER** line (the king one move from a corner, surrounded on three sides, or `DANGER: none right now.`).

## Wants, records, and snapshots

Implemented in `game/Game.roc`:

- **`wants`**: `wants = |_model| "{}"` (`game/Game.roc:1091`, no host subscriptions or capability requests).
- **`records`**: emits JSON with `board` (121-cell string), `turn` (`"attackers"` | `"defenders"`), `phase` (`"playing"` | `"finished"`), `winner` (`""` | `"attackers"` | `"defenders"` | `"draw"`), `plies`, `attackers` (count), `defenders` (count), `king` (square name such as `"f6"`), `cpu` (`""` | `"attackers"` | `"defenders"`), `score` (the live defenders' score), `danger` (the warning line, or `""`), `ending` (`""` | `"escape"` | `"capture"` | `"no-move"` | `"resign"` | `"draw-repetition"` | `"draw-limit"`), `level`, `grade`, `hints_used`, `undos_used`, `wins`, and `losses`.
- **`snapshot` / `restore`**: emits version-1 JSON with `version` (`1`), `board`, `seed`, `turn`, `phase`, `winner`, and `plies`, extended with the optional fields `cpu`, `history` (the boards before each ply, concatenated, for `undo`), `notice`, and then `ending`, `level`, `hints_used`, `undos_used`, `wins`, `losses`. `restore` reads every field with a default, so a snapshot written before the optional fields existed still restores (hotseat, level 1, no undo history), and an older `restore` ignores them. Forged values are clamped or dropped: board length/cells, single king, piece counts no larger than the opening, only the king on the throne or a corner, `turn`, a `playing` position that is not already decided (king neither escaped nor captured, side to move has a move), a `finished` ending that matches the board (legacy snapshots without `ending` are checked against the old invariants), the `cpu` side, history holding exactly one legal board per ply (otherwise it is dropped, so `undo` cannot teleport), and numeric fields clamped to their real ranges (level 1–5, hints/undos ≤ 5, record ≤ 999, plies ≤ 10000). Invalid input falls back to `init(0)`.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/hnefatafl/app.toml` and verified against `game/Game.roc` and the host adapters (conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "hnefatafl"`, `name = "Hnefatafl"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/hnefatafl"`), `wasm_bundle = "web/hnefatafl-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `game/Game.roc:1091` (45 inline `expect` tests).
- **Adapter Bindings & Build Scripts:** `program/main.roc` and `web/main.roc` export `program = Game.program`; `stdio/main.roc` wraps it with `Inspect.stdio(Game.program)` via `pkgs/id/packages/id-midway-kit/package.roc`. All three `build.sh` scripts reject extra arguments (`if (($#))`, exiting `2`) and delegate to `pkgs/id/scripts/build-midway.sh`.

Run the 45 inline `expect` rules oracles, builds, and the browser check from repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hnefatafl/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/hnefatafl/test-web.mjs   # after web/build.sh
```

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T14:17:23Z` / `2027-01-01T08:17:23-06:00` (base `a094ea15eedd40f6669c9945cfba9c6856a0fde7`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T14:17:23Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                 | Verified source alignment                                                                                                                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "hnefatafl"`, `name = "Hnefatafl"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`                                  | Matches `records` (`game/Game.roc:1033-1034+`) and directory `pkgs/id/apps/hnefatafl/`.                                                                                                               |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                 | `program/main.roc:11` binds `Game.program` (`game/Game.roc:75-85`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                                                                  |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/hnefatafl"`                                                                                                                  | `web/main.roc:14` binds `Game.program` with `wasm_bundle = "web/hnefatafl-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.                                                    |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "screen"`; `line_mode = true` | `stdio/main.roc:12` binds `Inspect.stdio(Game.program)`; `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 1,575 lines and 45 inline `expect` checks (`L1236-1564`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                       | `wants =                                                                                                                                                                                              | _model | "{}"` (`game/Game.roc:1090-1091`) matches zero runtime capability requests. |
