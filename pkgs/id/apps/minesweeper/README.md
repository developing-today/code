# Mine Sweep

GOAL: open every safe square of a seeded minefield. DANGER: opening a mine ends the run, and chording trusts your flags, so a wrong flag can set one off. Each open square shows how many of its eight neighbours hold mines.

| Level  | Board    | Mines |
| ------ | -------- | ----- |
| Easy   | 9 by 9   | 10    |
| Normal | 16 by 16 | 40    |
| Hard   | 30 by 16 | 99    |

The view ends with a state-aware buttons row, and every label works typed exactly as shown, in any case, bracketed or not — the same commands drive the button deck, the text box and the terminal:

- Before the first open or flag: `Buttons: [^] [<] [down] [>] [X open] [F flag] [V level] [Next] [Reset]`
- In play: `Buttons: [^] [<] [down] [>] [X open] [F flag] [Hint] [Next] [Reset]` (the Hint button drops off once hints run out)
- After a win: `Buttons: [Next] [Reset]`; after a loss: `Buttons: [Reset] [Next]`

WASD, arrows and `hjkl` move the cursor (`>`), wrapping around every edge. X opens the square under it. The mines are laid on the first opening, away from that square and its neighbours, so the first opening always clears a patch, even in a corner. A square with no neighbouring mines (`.`) opens all of its neighbours too. X on an open number whose flags already match it opens the rest of its neighbours (chording); a wrong flag there sets off a mine. F cycles a hidden square through flag (`F`), question mark (`?`) and back. Flags stop X and flooding; question marks do not. V changes the level any time before the first open or flag locks it. Aliases (`open`/`dig`/`confirm`, `flag`/`mark`, `up`/`down`/`left`/`right`, `retry`, `new`) and typed runs of single keys like `ddx` work too; everything canonicalises to the tape form (`wasdxfi`) before it is recorded, so case and spacing never reach a snapshot.

Hint (or I) puts the cursor on one safe square — a hidden frontier square if there is one — and reveals nothing about any other square. It costs 25 points, is capped at 3 per field, and is refused before the first opening, when the first square is already guaranteed clear. The header shows points and hints used; the status line shows the mine counter (mines minus flags), squares opened and the turn count, which stands in for a timer: every open, chord and flag is a turn.

The score is one point per open safe square, plus 10 per mine on a win, minus 25 per hint, never below zero. A win is graded S/A/B/C by effort — turns plus 15 per hint, against half the safe squares as par, with S reserved for a hint-free run at or under par; a loss grades F. Next after a win escalates Easy to Normal to Hard (Hard is the top level and deals a fresh Hard field); Next at any other time deals the next seed at the same level. Reset replays the same seed and level, so the chosen setup is never dropped. A loss shows every mine (`*`), the one that went off (`@`) and any wrong flags (`x`).

Nothing fails silently: an unknown command, extra words, X on a flagged or already-clear square, a chord whose flags do not match the number, F on an open square, V after the level locks, a spent hint and any move after the run ends are all refused with a note saying why, and a refusal costs no turn and records nothing.

The mines come from the seed and the first opening, so the same inputs always replay the same way. The result record holds counts only (including hints used and grade), never where an unopened mine is. Saves are the legacy `MS1` header plus the canonical tape and replay at most 1800 inputs; the only new tape letter is `i` for a hint, so older saves replay unchanged and a forged hint before the first opening cannot validate.

## Platforms and build

`app.toml` declares `id = "minesweeper"` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/minesweeper"`), and `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants` returns `{}`), and `wasm_bundle = "web/minesweeper-web.wasm"`.

From the repository root (remote CI is the supported verification path):

```sh
# Run the 39 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/minesweeper/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/minesweeper/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/minesweeper/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/minesweeper/stdio/build.sh
```

Lane RQ: cursor wraps around every edge; arrows/`hjkl`/`left`/`right`/`up`/`down`, `open`/`dig`, `flag`/`mark` aliases; `reset` keeps the chosen level and `next` deals the next seed at the same level; too-many-flags warning.

Arcade-quarter second pass: verbatim state-aware `Buttons: [...]` row with labels that work as typed in any case (brackets optional), canonicalised before the tape; every rejection explained and free; GOAL/DANGER line; capped, costed one-square Hint; S/A/B/C/F grade; Next escalates after a win while Reset preserves seed and level; typed key runs; legacy `MS1` snapshots preserved with `i` as the only new tape letter.

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:42`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` (`game/Game.roc:42`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/minesweeper-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `id-midway-kit` to `../../../examples/roc-stdio/platform.roc`.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"` and `permissions = []` match `wants` (`game/Game.roc:387-388`, `wants = |_m| "{}"`), with zero runtime capability requests and 39 inline `expect` checks in `game/Game.roc`.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `077336ac6d31`:

- **Identity & routing:** `id = "minesweeper"`, `name = "Mine Sweep"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/minesweeper"`, `wasm_bundle = "web/minesweeper-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_m| "{}"` (`game/Game.roc:387-388`) with zero host capability requests and `39` inline `expect` assertions (`game/Game.roc:533-615`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:12` bind `Game.program` (`game/Game.roc:42`) with zero code-level manifest drift.
