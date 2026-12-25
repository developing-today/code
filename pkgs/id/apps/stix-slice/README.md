# Stix Slice

Deterministic Qix-style area-slicing arcade game in pure Roc across **5 escalating stages**. Part of the **featured** pure-Roc 8-platform arcade suite.

## Overview

- **Playfield**: 24×14 grid (`22×12 = 264` unclaimed interior cells) enclosed by a claimed safe border (`#`).
- **Slicing & Flood-Fill**: Ride the safe border (`@`), launch into unclaimed space (`.`) trailing a fuse line (`+`), and return to any `#` edge to flood-fill capture every region _not_ containing the bouncing Qix (`Q`).
- **Draw Modes**: Choose **fast** draw (`10 pts/cell`, hazards advance 1× per step while drawing) or **slow** draw (`20 pts/cell`, double bonus, but hazards advance 2× per step while drawing — a real risk/reward tradeoff).
- **Stage Progression**: Reach **75%** claimed territory to clear each stage:
  1. **Grid Entry** — Qix speed 1, 1 Sparx
  2. **Twin Sparks** — Qix speed 1, 2 Sparx
  3. **Hyper Vector** — Qix speed 2, 2 Sparx
  4. **Arc Cage** — Qix speed 2, 3 Sparx
  5. **Core Overload** — Qix speed 3, 4 Sparx
- **Over-Capture Bonuses**: Clearing a stage at `85%+` grants `+500`, and `90%+` grants `+1000`.
- **Hazards & Lives**: 3 lives per run, +1 life (cap 5) per stage cleared. Contact with the Qix (`Q`), a border-patrolling Sparx (`*`), or your own active trail (`+`) costs a life and clears the active trail while preserving claimed territory.
- **Multi-Attempt Replay Overlay**: Uses `id-replay-overlay` to record each failed and cleared attempt, rendering prior death markers (`x`) on the live grid and ghost cursors (`g`) inside the `replay [tick]` scrubber.
- **Deterministic RNG**: Uses `id-rng` for reproducible Qix placement and bounce nudges via `init(seed)` and `seed <n>`.

## Commands

| Command                     | Action                                                                                            |
| --------------------------- | ------------------------------------------------------------------------------------------------- |
| `u` / `d` / `l` / `r [n]`   | Move 1–30 steps (also `up`/`down`/`left`/`right`, `w`/`a`/`s`/`e`, `north`/`south`/`west`/`east`) |
| `fast [dir] [n]`            | Switch to fast draw (10 pts/cell), optionally move                                                |
| `slow [dir] [n]`            | Switch to slow draw (20 pts/cell, 2× bonus), optionally move                                      |
| `draw`                      | Toggle fast/slow draw mode                                                                        |
| `wait` / `tick` / `.`       | Advance Qix and Sparx one tick                                                                    |
| `hint` / `h`                | Safest next step + exact capture payoff while drawing (free, no tick)                             |
| `pause` / `p` / `resume`    | Freeze/resume hazards; moves and wait are blocked while paused                                    |
| `replay [tick]`             | Toggle replay overlay view or scrub to `tick`                                                     |
| `seed <n>`                  | Restart with deterministic seed `n` (mod `1000000`)                                               |
| `reset` / `restart` / `new` | Restart current seed at Stage 1                                                                   |
| `records`                   | Toggle JSON records output (`app_result`, `replay_overlay`)                                       |
| `legend` / `help`           | Toggle symbol legend or command help                                                              |

## Snapshot & Records

- **Snapshot format**: `SS1:<seed>:<count>:<tape>` — canonical versioned command replay. Malformed tokens fall back cleanly to `init(0)`.
- **Records JSON**: Emits `"app_id":"stix-slice"`, `"stage"`, `"claimed_pct"`, `"score"`, `"lives"`, `"replay_overlay"` (`id.replay-overlay/v1`), and `"app_result"` with `"result_kind":"completion"`.

## Supported Platforms and Manifest Contract

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity**: `id = "stix-slice"`, `name = "Stix Slice"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "replay-overlay"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/stix-slice"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/stix-slice-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `game/Game.roc` exports `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and defines 48 inline `expect` checks.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test game/main.roc
roc check program/main.roc
roc check web/main.roc
roc check stdio/main.roc
python3 ../../scripts/roc_app_census.py --check --app stix-slice
```

Lane SW: arrow-glyph moves (`^v<>`), declared button row in the view
(default-controls deck / text box / Quake terminal drive it), DANGER
fuse-line/last-life warning, and `next` after won/lost opens seed+1.

Lane VL (second pass): draw mode locks while a fuse is lit (no fast-draw /
slow-collect exploit), multi-step moves stop at capture/wall instead of
blindly launching a second slice, `hint` gives the safest step and exact
capture payoff, `pause` freezes hazards, proximity DANGER lines name the
Qix-to-fuse / Sparx distance, stage clears grant +1 life (cap 5), and
won/lost runs get an S/A/B/C/D/F grade (view + additive `grade`/`paused`
records fields; SS1 snapshot tape unchanged, old tapes replay as before).
