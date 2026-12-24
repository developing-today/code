# Shutter Nine

Shut numbered wooden tiles to match each dice roll. Every closed tile adds its face value to your score. If no subset of remaining open tiles sums to the rolled target, the round ends blocked with the points earned so far.

## Rule Variants

- **`9-tile`** (default, `m9` / `9-tile` / `classic`): Tiles `1..9`, max `45` points. Switches from two dice to one die once `7`, `8`, and `9` are shut.
- **`12-tile`** (`m12` / `12-tile` / `twelve`): Tiles `1..12`, max `78` points. Switches to one die once `7..12` are shut.
- **`double-round`** (`md` / `double-round` / `double`): Two consecutive 9-tile rounds, max `90` points total. After Round 1 finishes, press `n` / `next` to continue to Round 2.

## Play & Commands

- `a` / `d`: Move cursor left/right (wraps around).
- `x`: Toggle pick/unpick on the highlighted open tile (`+` marks picks, `#` marks shut tiles).
- `1`..`9` (and `10`..`12` in `12-tile`): Direct toggle by tile number.
- `z`: Shut the picked tiles if they sum exactly to the target.
- `u` / `undo`: Undo the last selection change in the current turn.
- `c` / `clear` / `0`: Clear current selections (undoable).
- `h` / `hint`: Toggle the optimal-move probability panel (valid combinations, exact next-roll survival odds out of `36`, die mode after moving, and remaining sum).
- `b` / `best`: Load the highest-ranked valid combination into the current selection (press `z` to confirm).
- `l` / `legend`: Toggle the symbol and rules legend.
- `help`: Toggle the command reference panel.
- `n` / `next`: Advance to Round 2 in `double-round`, or start the next seeded match while keeping session `best`, `won/played`, `streak`, and `total`.
- `reset`: Restart the current variant at the same seed.
- `records`: Print JSON telemetry including `app_result` (`result_kind: "completion"`).

## Seed-zero route (`9-tile`)

Send one letter per input:

| Keys       | Tiles shut | Next target |
| ---------- | ---------- | ----------- |
| `aaaxz`    | 7          | 8           |
| `aaxz`     | 8          | 7           |
| `dxdddxz`  | 2 and 5    | 10          |
| `dddxddxz` | 4 and 6    | 3           |
| `ddxz`     | 3          | 9           |
| `axz`      | 9          | 3           |

Only tile `1` remains: `blocked` with `44/45` points in six turns. Shutting every tile gives `won` (`45/45` in `9-tile`, `78/78` in `12-tile`, up to `90/90` `DOUBLE SHUT!` in `double-round`).

## Portability & Saves

This pure solo game (`id = "shutter-nine"`, `version = "0.1.0"`, `[interfaces.web]` `mode = "adapter"`, `route = "/shutter-nine"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, 32 inline `expect` tests in `game/Game.roc`) needs no clock or network and targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/shutter-nine-web.wasm"`. Seeds wrap modulo `6000`. The canonical `S2|v=2|...` snapshot encodes mode, seed, round, session bests/stats, cursor, picks, UI toggles, turn history (replayed strictly against rolled dice targets), Round 1 history for `double-round`, and the current turn's undo stack. Legacy `S1` snapshots are still decoded strictly for compatibility. Any malformed or non-canonical save falls back to `init(0)`.

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
# Run the 32 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
