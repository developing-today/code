# Lantern Boxes

Connect festival posts to light lanterns. **A** goes first. Each player claims one open edge per turn. Whoever completes a square earns its lantern, even if the rival strung all three other sides. Completing one or two boxes grants a bonus turn.

**GOAL:** claim more lanterns than your rival when every edge is strung. Arcade points sit on top of the lantern count: 100 per lantern, +50 per double capture, +10 per lantern in your best run. A `DANGER` line warns when hot 3-sided boxes are ready and how many lanterns the side to play can sweep right now.

## Board Presets

- `3x3` (default): 3x3 posts, 2x2 lanterns, 12 edges
- `4x4`: 4x4 posts, 3x3 lanterns, 24 edges
- `5x5`: 5x5 posts, 4x4 lanterns, 40 edges
- `size`: cycle to the next preset (starts a fresh game)

## Controls

The view declares `Buttons: [Left] [Right] [Up] [Down] [Place] [Hint] [Undo] [Rematch] [Reset]`; every label works exactly as typed. All commands are case-insensitive and ignore spaces, so the text box and the Quake terminal drive the same commands (`Place`, `PLACE`, and ` place ` are one command).

- `a`/`d` (or `left`/`right`): cycle backward/forward through open edges
- `w`/`s` (or `up`/`down`): jump up/down between bands
- `x` (or `enter`/`place`/`light`/`claim`): claim the selected `[.]` edge (or use `e00`..`e39` directly)
- `hint` / `h`: highlight and explain the strongest move (chain-aware analysis). Limited per game: 3 hints on `3x3`, 4 on `4x4`, 5 on `5x5`; re-asking while a hint is showing is free, and undo never refunds a spent hint
- `undo` / `u`: undo the last move (in vs-Bot mode, rewinds the bot's reply turn back to **A**), with the same per-game limit as hints. A finished game cannot be undone
- `pvp` / `vsai` / `mode`: choose 2-player shared controls or Lantern Bot (**B**). Changing mode or difficulty starts a fresh game, so a setup cannot be swapped mid-match; re-picking the current setup changes nothing
- `easy` / `normal` / `hard` / `diff`: select AI difficulty (greedy, safe-move, or chain-aware with double-cross)
- `ai` / `bot`: in vs-Bot mode, ask the bot to play **B**'s turn (for example after restoring a save on B's turn). The bot never plays a human's move
- `help` / `?`: toggle extended command line
- `reset` / `new`: restart with the current board preset, mode, difficulty, and help preference
- `rematch`: after a result, play again keeping mode/difficulty/help — winning as **A** escalates (next board size, then harder difficulty, then the hard bot, then the same champion gauntlet); a loss or draw replays the same board

Invalid commands, already-claimed or out-of-range edges, and refused actions (no hints/undos left, rematch before a result, bot on the wrong turn) all answer with a notice line instead of silence, and change nothing else.

In text mode, `+` marks posts, `[.]` marks the cursor, `(?)` marks a hint, `!` marks a hot 3-sided box, and `A`/`B` mark claimed strings and lanterns.

## Saves & Verification

- Default `3x3` PvP games emit compact Version 1 (`L1`) saves (cursor + edge order).
- Extended presets, AI mode, difficulty, and help flag emit canonical Version 2 (`L2`) saves with strict replay validation and fallback to `init(0)` on malformed input.
- States that have spent hints/undos or are showing a notice emit additive Version 3 (`L3`) saves carrying those fields; legacy `L1`/`L2` saves still restore exactly, with full hint/undo allowances. Forged `L3` headers (over-cap allowances, impossible notices, a free active hint) are rejected.
- At seed 0, playing `xxxdxxxxxxxxx` one letter at a time leaves the upper middle vertical string for last so **B** sweeps all four lanterns (`4-0`).

## Platforms and build

Declared in `app.toml` (`id = "lantern-boxes"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/lantern-boxes"`, `wasm_bundle = "web/lantern-boxes-web.wasm"`
- **Surface**: `default_surface = "text"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, and 41 inline `expect` checks in `game/Game.roc`

Build and test commands:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
