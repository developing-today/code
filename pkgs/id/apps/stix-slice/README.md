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
- **Escalation Cycle**: `next` after a won/lost run starts seed+1 at cycle+1 (cap 3; `loop <0-3>` picks a cycle directly). Each cycle adds +1 Qix speed, +1 Sparx (cap 6), and +5% claim target (75% → 90% cap). `reset`/`restart`/`new` and `seed <n>` preserve the current cycle and draw mode, so a retry is the same setup.
- **Hints**: `hint` gives the safest step and exact capture payoff for 100 pts, max 5 per run (status hints while paused/finished are free). Every view carries `GOAL:` and `DANGER:` lines plus state-aware `Buttons:` rows whose labels work typed verbatim.
- **Multi-Attempt Replay Overlay**: Uses `id-replay-overlay` to record each failed and cleared attempt, rendering prior death markers (`x`) on the live grid and ghost cursors (`g`) inside the `replay [tick]` scrubber.
- **Deterministic RNG**: Uses `id-rng` for reproducible Qix placement and bounce nudges via `init(seed)` and `seed <n>`.

## Commands

| Command                     | Action                                                                                            |
| --------------------------- | ------------------------------------------------------------------------------------------------- |
| `u` / `d` / `l` / `r [n]`   | Move 1–30 steps (also `up`/`down`/`left`/`right`, `w`/`a`/`s`/`e`, `north`/`south`/`west`/`east`) |
| `fast [dir] [n]`            | Switch to fast draw (10 pts/cell), optionally move                                                |
| `slow [dir] [n]`            | Switch to slow draw (20 pts/cell, 2× bonus), optionally move                                      |
| `draw`                      | Toggle fast/slow draw mode                                                                        |
| `wait [n]` / `tick` / `.`   | Advance Qix and Sparx `n` ticks (1–30, stops on death)                                            |
| `hint` / `h`                | Safest next step + capture payoff (100 pts, max 5 per run, no tick)                               |
| `pause` / `resume` / `p`    | Freeze/unfreeze hazards (`p` toggles; moves and wait blocked while paused)                        |
| `replay [tick]`             | Toggle replay overlay view or scrub to `tick` (clamp is reported)                                 |
| `seed <n>`                  | Restart seed `n` (mod `1000000`), preserving cycle + draw mode                                    |
| `reset` / `restart` / `new` | Retry same seed, cycle and draw mode at Stage 1                                                   |
| `next`                      | After won/lost: seed+1 with cycle escalated (cap 3), draw mode preserved                          |
| `loop <0-3>`                | Restart current seed at that escalation cycle                                                     |
| `records`                   | Toggle JSON records output (`app_result`, `replay_overlay`)                                       |
| `legend` / `help`           | Toggle symbol legend or command help                                                              |

## Snapshot & Records

- **Snapshot format**: `SS1:<seed>:<count>:<tape>` — canonical versioned command replay, format unchanged from earlier lanes. Commands are case-insensitive and logged in one canonical spelling (aliases such as `up`/`north`/`^` log as `u`, `h` as `hint`, `restart` as `reset`, `p` as the `pause`/`resume` it performed, `draw` as the mode it selected); setup rides in the tape as a `loop <n>` / `slow` prefix, so pre-cycle tapes (no prefix) still mean cycle 0 / fast. Malformed tokens fall back cleanly to `init(0)`. Forgery is bounded: count/re-snapshot must match, log ≤ 400 commands, each ≤ 64 chars, cycle ≤ 3, counts 1–30, and every command is arity/range-checked — a forged tape can only name a state reachable by typing it. Every refusal (empty, unknown, wrong arity, bad count, locked mode, paused/terminal gate, exhausted hints, full log) answers with a notice and changes nothing else.
- **Records JSON**: Emits `"app_id":"stix-slice"`, `"stage"`, `"claimed_pct"`, `"score"`, `"lives"`, `"replay_overlay"` (`id.replay-overlay/v1`), and `"app_result"` with `"result_kind":"completion"`, plus additive `cycle`, `target_pct`, `hints_used`, and `hints_left` fields.

## Supported Platforms and Manifest Contract

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity**: `id = "stix-slice"`, `name = "Stix Slice"`, `version = "0.2.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "replay-overlay"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/stix-slice"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/stix-slice-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `game/Game.roc` exports `wants = |_m| "{}"` and defines 56 inline `expect` checks.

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

Lane XW (arcade-quarter second pass): declared verbatim state-aware
`Buttons:` rows replace the old bracket labels (which did not work typed
verbatim; dead buttons are now omitted per state, and every label —
including `loop 0` — is a working command in the text box / Quake
terminal), `GOAL:`/`DANGER:` lines in every non-records view, wrapped
notices, case-insensitive aliases canonicalised in the SS1 tape, a notice
for every refusal (empty/over-long/unknown/arity/count/lock/pause/
terminal/hint-cap/full-log; `resume` while running and counts over 30 no
longer silently do something else), `wait [n]`, hint capped at 5 per run
and costing 100 pts, `next` escalating the cycle (Qix speed, Sparx count,
claim target; cap cycle 3), setup-preserving `reset`/`seed`/`next`
(cycle + draw mode, encoded as a canonical tape prefix so legacy SS1
snapshots still restore), and expects playing a five-stage win and a
three-life loss to completion through `update` commands. Note: SS1 tapes
recorded under the old rules that relied on pause-toggling, count
clamping, or free hints replay under the new rules; the format itself is
unchanged.
