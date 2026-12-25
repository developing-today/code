# Mini Crossword

Solve a five-by-five crossword from its across and down clues. The seed picks one of sixteen grids from the bank; `next` moves to the following grid and `puzzle 1` to `puzzle 16` picks one.

Enter a whole answer with `across 1 CRAB` or `down 2 RISEN` (`a` and `d` work too), in either case. To type letter by letter, move the cursor with `go 2 1` (row, then column), switch between across and down with `turn`, and enter `type WHI`: the letters run from the cursor until the next block, and the cursor moves past them. A dot clears a square, as in `across 1 C.AB`, and `erase 2 3` clears one square.

`check` checks every letter you have filled, and `check 2 3` checks one; wrong letters show a `!`. `reveal 2 3` shows one letter of the key, marked `*`, and that letter can't change afterwards; bare `reveal`/`erase` act on the cursor square. Arrow words `up`/`down`/`left`/`right` move the cursor (skipping blocks), `hint` points at an unsolved clue for -50 pts, `undo` takes back the last move (again redoes it), and `restart`/`reset` replay the same grid keeping your streak and solved count. The view shows a live score (filled letters minus check/reveal/hint penalties), streak, and button rows `[Hint] [Check] [Undo] [Reveal] [Erase]` and `[Up] [Down] [Left] [Right] [Turn] [Next] [Restart]`; solving shows a banner with a grade (A+ for a clean solve) and final score. The `example`, `help` and `reset` commands work across hosts.

The view shows the grid, the cursor, both clue lists with their lengths and a tally. The answer key is never in the view or the records. A snapshot holds the whole board as v2 JSON (including hints and the undo point); older v2 snapshots without those fields and legacy `MC1|puzzle|cells|marks|cursor|direction|checks|reveals` snapshots still restore. Restore accepts only a consistent board.

## Platforms and manifest

Declared in `app.toml` (`id = "mini-crossword"`, `name = "Mini Crossword"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/mini-crossword"`
- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/mini-crossword-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` in `game/Game.roc` (`42` inline `expect` tests)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mini-crossword/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mini-crossword/stdio/build.sh
node pkgs/id/apps/mini-crossword/test-web.mjs
```
