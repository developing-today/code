# Lantern Boxes

Connect festival posts to light lanterns. **A** goes first. Each player claims one open edge per turn. Whoever completes a square earns its lantern, even if the rival strung all three other sides. Completing one or two boxes grants a bonus turn.

## Board Presets

- `3x3` (default): 3x3 posts, 2x2 lanterns, 12 edges
- `4x4`: 4x4 posts, 3x3 lanterns, 24 edges
- `5x5`: 5x5 posts, 4x4 lanterns, 40 edges

## Controls

- `a`/`d` (or `left`/`right`): cycle backward/forward through open edges
- `w`/`s` (or `up`/`down`): jump up/down between bands
- `x` (or `enter`/`place`): claim the selected `[.]` edge (or use `e00`..`e39` directly)
- `hint` / `h`: highlight and explain the strongest move (chain-aware analysis)
- `undo` / `u`: undo the last move (in vs-Bot mode, rewinds the bot's reply turn back to **A**)
- `pvp` / `vsai` / `mode`: toggle 2-player shared controls vs Lantern Bot (**B**)
- `easy` / `normal` / `hard` / `diff`: select AI difficulty (greedy, safe-move, or chain-aware with double-cross)
- `ai` / `bot`: ask the bot to play the next move immediately
- `help` / `?`: toggle extended command line
- `reset` / `new`: restart with the current board preset, mode, and difficulty

In text mode, `+` marks posts, `[.]` marks the cursor, `(?)` marks a hint, `!` marks a hot 3-sided box, and `A`/`B` mark claimed strings and lanterns.

## Saves & Verification

- Default `3x3` PvP games emit compact Version 1 (`L1`) saves (cursor + edge order).
- Extended presets, AI mode, difficulty, help flag, and active hints emit canonical Version 2 (`L2`) saves with strict replay validation and fallback to `init(0)` on malformed input.
- At seed 0, playing `xxxdxxxxxxxxx` one letter at a time leaves the upper middle vertical string for last so **B** sweeps all four lanterns (`4-0`).

## Platforms and build

Declared in `app.toml` (`id = "lantern-boxes"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/lantern-boxes"`, `wasm_bundle = "web/lantern-boxes-web.wasm"`
- **Surface**: `default_surface = "text"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, and 31 inline `expect` checks in `game/Game.roc`

Build and test commands:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

- `rematch`: after a result, play again keeping mode/difficulty — winning as **A** steps up to the next board size; a DANGER line warns while hot 3-sided boxes are ready to claim
