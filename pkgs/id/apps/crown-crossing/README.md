# Crown Crossing

Four pawns per side race across a four-by-four court. **A** starts at the bottom and moves up. **B** moves down. Reach the opposite back rank or leave your rival without a legal move to win.

- Move the cursor with **WASD** to any of your pawns. Its legal actions appear below the board.
- Press **X** to walk one square straight forward into an empty tile.
- Press **Z** to capture diagonally forward to the left or **F** to capture diagonally forward to the right. Left and right are always screen directions, including for **B**.

There are no double steps, sideways moves or straight captures. A pawn reaching the opposite rank ends the match immediately. Even with no captures, the eight pawns can advance at most 24 times in total.

In solo arcade play (`game/Game.roc`), you control **A** (moving up) and the CPU plays **B**, replying immediately by prioritizing a crown, then a capture, then an advance. Send `reset` to begin again. Each seed uses the same fair opening. Version 1 saves store the cursor and legal move sequence.

At seed 0 play `xwwdddxaaasxdddxwaaaf` one letter at a time. **A** advances along the left edge, then captures diagonally into the top rank for a win on move five.

## Platforms and Build

Declared in `app.toml` (`id = "crown-crossing"`, `name = "Crown Crossing"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/crown-crossing"`):

- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `mode = "adapter"`, `route = "/crown-crossing"`, `wasm_bundle = "web/crown-crossing-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_m| "{}"` in `game/Game.roc`)
- **Tests:** 13 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)

Build and check from `pkgs/id/apps/crown-crossing/`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
