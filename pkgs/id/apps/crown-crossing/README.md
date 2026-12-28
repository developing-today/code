# Crown Crossing

Four pawns per side race across a four-by-four court. **A** starts at the bottom and moves up. **B** moves down. Reach the opposite back rank or leave your rival without a legal move to win.

- Move the cursor with **WASD** (or the `[Up] [Left] [Down] [Right]` buttons) to any of your pawns. Its legal actions appear below the board. You can also type a square like `b1` (files a–d, ranks 1–4 from your home row) or `select b1`.
- Press **X** / `[Walk]` to walk one square straight forward into an empty tile.
- Press **Z** / `[Take L]` to capture diagonally forward to the left or **F** / `[Take R]` to capture diagonally forward to the right. Left and right are always screen directions, including for **B**.

The state-aware `Buttons:` rows shown in the view work verbatim, brackets and all: movement and action buttons during a court, `[Next]` only when a win actually unlocks it, and `[Level 1]` / `[Level 2]` / `[Level 3]` between courts. The same commands work from a text box or terminal with word aliases and sloppy case/spacing/punctuation: `walk`, `take left`, `capture-right`, `take_left`, `north`, `hint`, `help`, `next`, `reset`, `level-3`. Illegal moves explain themselves (no pawn under the cursor, blocked walk, no rival to take, court edge, unknown or empty command) instead of failing silently. A danger line warns when **B** can crown, block **A** for the win, or capture on its next move, and calls out a winning move when **A** has one.

There are no double steps, sideways moves or straight captures. A pawn reaching the opposite rank ends the match immediately. Even with no captures, the eight pawns can advance at most 24 times in total.

## Solo arcade: levels, score, grade

In solo arcade play (`game/Game.roc`), you control **A** (moving up) and the CPU plays **B**, replying immediately inside the same keypress.

- **Level 1:** the CPU prefers a crown, then a capture, then advancing.
- **Level 2:** it also avoids letting you crown next and builds its own crown threat.
- **Level 3:** it looks one reply ahead and picks the move that leaves you the worst best reply.

Win a court and press **Next** (`[Next]`) to advance a level; winning level 3 makes you champion. `level 1|2|3` (or `easy`/`normal`/`hard`) jumps straight to a level, and **Reset** restarts the current level rather than dropping your setup, announcing the preserved level above level 1. Each seed uses the same fair opening, like a chess start position.

Score rewards pawn advancement, captures and surviving pawns, plus 100 for a win and 50 per level above the first **paid only on a win** (jumping to level 3 banks nothing by itself), minus 2 per recorded move and 15 per hint. `[Hint]` moves the cursor to a suggested pawn (a crown first, then a capture, then blocking the CPU's crown), judged after the CPU reply so it does not walk into a capture or a CPU win. Hints are capped at three per court — shown as `Hints n/3` in the view and `hints_left` in `records` — repeating the same hint is free, and exhausting them explains itself instead of farming the oracle past the score floor. Finished courts are graded **S/A/B/C** for a win and **C/D/F** for a loss, shown in the view and in `records` alongside level, score and hint count.

Plain level-1 play keeps the version 1 (`C1`) save format — cursor plus the legal move sequence — byte for byte, and old `C1` saves still restore, including lost courts where your cursor is not where the CPU's last pawn landed. States `C1` cannot express (higher levels, hint charges, feedback notes) use a `C2` header carrying level, notice and hint count. Restore validates that the stored notice is one the position could actually show (no forged crown banner mid-court, no hint pointing at an illegal move), and a transcript that stops after **A**'s move is completed with the CPU reply rather than leaving **B** to play under the player's keys.

At seed 0 play `xsdxsdfxx` one letter at a time. **A** walks up the a- and b-files, captures from c1 to d2, then walks d3–d4 to crown on move five (score 162, grade A). The greedy line `xsdxx` instead lets **B** crown, so both endings are reachable at level 1.

## Platforms and Build

Declared in `app.toml` (`id = "crown-crossing"`, `name = "Crown Crossing"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/crown-crossing"`):

- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `mode = "adapter"`, `route = "/crown-crossing"`, `wasm_bundle = "web/crown-crossing-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` exports the 8-field `program` record — `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore` — with `wants = |_m| "{}"` and 50 inline `expect` tests)
- **Living Specifications & Build:** conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `stdio/main.roc` binds `Inspect.stdio(Game.program)`, and `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`
- **Tests:** 50 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`), covering a win and a loss to completion at each level, button-only and alias commands, hint cap/repeat and danger feedback, unearned-bonus and other exploit regressions, and legacy `C1` plus new `C2` snapshot round trips and forged-snapshot rejection

Build and check from `pkgs/id/apps/crown-crossing/`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
