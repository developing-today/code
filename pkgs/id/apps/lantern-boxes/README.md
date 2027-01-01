# Lantern Boxes

Connect festival posts to light lanterns. **A** goes first. Each player claims one open edge per turn. Whoever completes a square earns its lantern, even if the rival strung all three other sides. Completing one or two boxes grants a bonus turn.

**GOAL:** claim more lanterns than your rival when every edge is strung. Arcade points sit on top of the lantern count: 100 per lantern, +50 per double capture, +10 per lantern in your best run. A `DANGER` line warns when hot 3-sided boxes are ready and how many lanterns the side to play can sweep right now. A finished game earns **A** an S-F `GRADE` from lantern share minus a small hint/undo penalty (every grade is reachable on `3x3`; a loss caps the grade at D, a draw at C).

Seed 0 is the legacy opening (`3x3` PvP, normal, cursor on the first edge). Other seeds deterministically vary board size, difficulty, mode, and opening cursor, so a memorised opening line does not transfer between seeds.

## Board Presets

- `3x3` (default): 3x3 posts, 2x2 lanterns, 12 edges
- `4x4`: 4x4 posts, 3x3 lanterns, 24 edges
- `5x5`: 5x5 posts, 4x4 lanterns, 40 edges
- `size`: cycle to the next preset (starts a fresh game)

## Controls

The view declares a state-aware `Buttons:` row of verbatim lowercase commands (for example `Buttons: [left] [right] [up] [down] [place] [hint] [help] [reset]` at the opening; `[undo]` appears once a move exists, `[hint]` disappears when hints are spent, the bot's turn offers `[ai]` instead of `[place]`, and a finished game offers `[rematch] [reset] [size] [help]`). Every bracketed token is an exact accepted command for that phase, and navigation plus `[place]` alone can claim every edge, so button-only wins and losses are both reachable. All commands are also case-insensitive and ignore spaces, so the text box and the Quake terminal drive the same commands (`place`, `PLACE`, and `place` are one command). Empty input is a no-op; junk or extra-argument input earns a notice and changes nothing else.

- `a`/`d` (or `left`/`right`): cycle backward/forward through open edges
- `w`/`s` (or `up`/`down`): jump up/down between bands
- `x` (or `enter`/`place`/`light`/`claim`): claim the selected `[.]` edge (or use `e00`..`e39` directly)
- `hint` / `h`: highlight and explain the strongest move (chain-aware analysis). Limited per game: 3 hints on `3x3`, 4 on `4x4`, 5 on `5x5`; re-asking while a hint is showing is free, undo never refunds a spent hint, and a hint on the bot's turn is refused rather than oracling the bot's move
- `undo` / `u`: undo the last move (in vs-Bot mode, rewinds the bot's reply turn back to **A**), with the same per-game limit as hints. A finished game cannot be undone
- Spent hints/undos are **debt**: they survive `reset`, `quit`, `rematch`, and setup changes (capped at the new board's allowance), so restarting cannot farm fresh allowances for a memorised line. Completing a game pays one unit of each debt back.
- `pvp` / `vsai` / `mode`: choose 2-player shared controls or Lantern Bot (**B**). Changing mode or difficulty starts a fresh game, so a setup cannot be swapped mid-match; re-picking the current setup changes nothing
- `easy` / `normal` / `hard` / `diff`: select AI difficulty (greedy, safe-move, or chain-aware with double-cross)
- `ai` / `bot`: in vs-Bot mode, ask the bot to play **B**'s turn (for example after restoring a save on B's turn). The bot never plays a human's move
- `help` / `?`: toggle extended command line
- `reset` / `new`: restart with the current board preset, mode, difficulty, and help preference; the opening-cursor variant advances instead of replaying the identical opening
- `quit` / `exit` / `q`: abandon to a fresh festival with the same setup (debt carries, variant advances, as on `reset`)
- `rematch`: after a result, play again keeping mode/difficulty/help — winning as **A** escalates (next board size, then harder difficulty, then the hard bot, then the same champion gauntlet); a draw or PvP loss replays the same board, and a loss to the bot eases its difficulty one step instead of escalating

Invalid commands, already-claimed or out-of-range edges, and refused actions (no hints/undos left, rematch before a result, bot on the wrong turn) all answer with a notice line instead of silence, and change nothing else.

In text mode, `+` marks posts, `[.]` marks the cursor, `(?)` marks a hint, `!` marks a hot 3-sided box, and `A`/`B` mark claimed strings and lanterns.

## Saves & Verification

- Default `3x3` PvP games emit compact Version 1 (`L1`) saves (cursor + edge order).
- Extended presets, AI mode, difficulty, and help flag emit canonical Version 2 (`L2`) saves with strict replay validation and fallback to `init(0)` on malformed input.
- States that have spent hints/undos (including fresh games carrying hint/undo debt) or are showing a notice emit additive Version 3 (`L3`) saves carrying those fields; legacy `L1`/`L2` saves still restore exactly. A legacy `L2` save carrying an active hint is charged one hint on restore instead of coming back free, and re-snapshots as `L3`. Forged `L3` headers (over-cap allowances, impossible notices, a free active hint) are rejected.

## Platforms and build

Declared in `app.toml` (`id = "lantern-boxes"`, `name = "Lantern Boxes"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/lantern-boxes"`, `wasm_bundle = "web/lantern-boxes-web.wasm"`
- **Surface**: `default_surface = "text"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, and 49 inline `expect` checks in `game/Game.roc`

Build and test commands from the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lantern-boxes/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` host guide](../../examples/roc-stdio/README.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program` (`game/Game.roc:45-55`); `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio(Game.program)` from `id-midway-kit`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:1042-1043` (`wants = |_m| "{}"`).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (1,874 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `dd8dee0c0386` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "lantern-boxes"`, `name = "Lantern Boxes"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/lantern-boxes"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/lantern-boxes-web.wasm"`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_m| "{}"` (`game/Game.roc:1042-1043`), with `Game.program` (`55`), `Inspect.stdio(Game.program)` in `stdio/main.roc`, `layout` (`1039-1040`), `records` (`1045-1051`, emitting 17 top-level keys including `"app_id":"lantern-boxes"`), `snapshot` (`1087`), `restore` (`1302`), and `49` inline `expect` checks (`1340-1861`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app lantern-boxes` alongside `roc test pkgs/id/apps/lantern-boxes/game/main.roc`.

### Records JSON Schema (`game/Game.roc:1045-1051`)

`records` emits 17 top-level keys:

| Field                      | Type   | Description                                                                                |
| -------------------------- | ------ | ------------------------------------------------------------------------------------------ |
| `turns`                    | number | Accepted moves count (`List.len(m.moves)`)                                                 |
| `a_score`, `b_score`       | number | Completed lantern counts for A and B                                                       |
| `board`                    | string | Active board preset label (`"3x3"`, `"4x4"`, `"5x5"`)                                      |
| `mode`                     | string | Game mode (`"pvp"` or `"ai"`)                                                              |
| `difficulty`               | string | AI difficulty (`"easy"`, `"normal"`, `"hard"`)                                             |
| `a_doubles`, `b_doubles`   | number | Double-capture counts for A and B                                                          |
| `a_best_run`, `b_best_run` | number | Best single-turn lantern run for A and B                                                   |
| `hot_boxes`                | number | Open 3-sided boxes currently on the board                                                  |
| `a_points`, `b_points`     | number | Arcade point totals for A and B                                                            |
| `hints_used`, `undos_used` | number | Spent hint and undo debt counters                                                          |
| `grade`                    | string | Current/final grade (`"S"`..`"F"`)                                                         |
| `app_result`               | object | `{ app_id: "lantern-boxes", result_kind: "match", players: ["A", "B"], outcome, summary }` |
