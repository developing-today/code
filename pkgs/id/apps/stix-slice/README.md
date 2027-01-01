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
- **Escalation Cycle**: `next` after a won run starts seed+1 at cycle+1 (cap 3); after a lost/quit run it eases to cycle−1 (floor 0). `loop <0-3>` picks a cycle directly. Each cycle adds +1 Qix speed, +1 Sparx (cap 6), and +5% claim target (75% → 90% cap). `reset`/`restart`/`new` and `seed <n>` preserve the current cycle and draw mode, so a retry is the same setup.
- **Hints & Debt**: `hint` gives the safest step and exact capture payoff for 100 pts, max 5 per run (status hints while paused/finished are free). The charge is paid from score first; any unpaid remainder is **debt** (cap 1500, so a hint at score 0 is never free), repaid from future capture/stage earnings before they raise the score, and unpaid debt caps a winning grade at B. Debt, hints-used and the quit tally survive `reset`/`seed`/`loop`/`next`/`quit` and snapshot restore; the hint cap refills only on `next` after a finished run. Every non-records view carries `GOAL:`/`DANGER:`/`SCORE:`/`GRADE:` lines plus state-aware `Buttons:` rows whose labels work typed verbatim (hint omitted once exhausted, `loop 0` only when it would ease).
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
| `hint` / `h`                | Safest next step + capture payoff (100 pts/debt, max 5 per run, no tick)                          |
| `quit` / `forfeit`          | Forfeit the run: counted loss + 100 pts/debt; `next` then eases the cycle                         |
| `pause` / `resume` / `p`    | Freeze/unfreeze hazards (`p` toggles; moves and wait blocked while paused)                        |
| `replay [tick]`             | Toggle replay overlay view or scrub to `tick` (clamp is reported)                                 |
| `seed <n>`                  | Restart seed `n` (mod `1000000`), preserving cycle + draw mode + debt/hints/quits                 |
| `reset` / `restart` / `new` | Retry same setup at Stage 1 (abandoning a started run = quit debt; debt/hints carry)              |
| `next`                      | After won/lost: seed+1, win escalates / loss eases cycle, hint cap refills, debt carries          |
| `loop <0-3>`                | Restart current seed at that escalation cycle                                                     |
| `records`                   | Toggle JSON records output (`app_result`, `replay_overlay`)                                       |
| `legend` / `help`           | Toggle symbol legend or command help                                                              |

## Snapshot & Records

- **Snapshot format**: `SS1:<seed>:<count>:<tape>` — canonical versioned command replay, format unchanged from earlier lanes. Commands are case-insensitive and logged in one canonical spelling (aliases such as `up`/`north`/`^` log as `u`, `h` as `hint`, `restart` as `reset`, `p` as the `pause`/`resume` it performed, `draw` as the mode it selected); setup rides in the tape as a `loop <n>` / `debt <d> <hints> <quits>` / `slow` prefix, so pre-cycle tapes (no prefix) still mean cycle 0 / fast / no debt, and debt-free snapshots are byte-identical to legacy. The `debt` token is fresh-run-only, monotonic and capped (debt ≤ 1500, hints ≤ 5, quits ≤ 999), so typing or forging it can only worsen your own state. Malformed tokens fall back cleanly to `init(0)`. Forgery is bounded: count/re-snapshot must match, log ≤ 400 commands, each ≤ 64 chars, cycle ≤ 3, counts 1–30, and every command is arity/range-checked — a forged tape can only name a state reachable by typing it. Every refusal (empty, unknown, wrong arity, bad count, locked mode, paused/terminal gate, exhausted hints, full log, forged `debt`) answers `ERROR: …` with zero gameplay change (only the notice and its canonical tape entry, so restore reproduces it).
- **Records JSON**: Emits `"app_id":"stix-slice"`, `"stage"`, `"claimed_pct"`, `"score"`, `"lives"`, `"replay_overlay"` (`id.replay-overlay/v1`), and `"app_result"` with `"result_kind":"completion"`, plus additive `cycle`, `target_pct`, `hints_used`, `hints_left`, `debt`, and `quits` fields.

## Supported Platforms and Manifest Contract

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity**: `id = "stix-slice"`, `name = "Stix Slice"`, `version = "0.2.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "replay-overlay"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/stix-slice"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/stix-slice-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `game/Game.roc:1807` exports `wants = |_m| "{}"` (per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) and defines 60 inline `expect` checks.
- **Build scripts**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.

## Verification

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/stix-slice/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stix-slice/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stix-slice/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stix-slice/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/stix-slice/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stix-slice/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stix-slice/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app stix-slice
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

Lane JC (arcade-quarter third pass): hints at score 0 were free and
`reset`/`seed`/`loop` refilled the hint cap and erased the cost, loss
escalated exactly like a win, there was no quit, junk refusals cleared
the inspect view, and the hint/`loop 0` buttons stayed up when dead.
Now hint/quit/abandon charges become capped debt (paid from score
first, repaid from earnings, winning grade capped at B while unpaid)
carried across reset/seed/loop/next/quit/restore via a monotonic
capped `debt` setup-prefix token (legacy debt-free SS1 byte-identical),
abandoning a started run via reset/seed/loop counts as a quit,
`quit`/`forfeit` is a counted loss, `next` escalates on a win and
eases on a loss (hint cap refills only there), refusals are `ERROR:`
with zero gameplay change, buttons omit exhausted hint / non-easing
`loop 0` and expose `quit`, and views carry literal `SCORE:`/`GRADE:`
lines. Expects 56 → 60, including debt survival/repayment, quit +
ease, grade cap, and forged-debt refusal.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`game/Game.roc:1807`)**: returns `wants = |_m| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T21:19:26Z` (`origin/main` `92e7948af908`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                        | Verified source / contract alignment                                                                                                                                                                                                                          |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "stix-slice"`, `name = "Stix Slice"`, `version = "0.2.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "replay-overlay"]`                                                                     | Matches `records` `"app_id":"stix-slice"` (`game/Game.roc:2074,2082,2452`) and directory `pkgs/id/apps/stix-slice/`.                                                                                                                                          |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                        | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:85`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).     |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/stix-slice"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                    |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/stix-slice-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `Game.stdio_program` (`game/Game.roc:92`); [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 60 inline `expect` checks (`L2171-2824`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                              | `wants = \|_m\| "{}"` (`game/Game.roc:1806-1807`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                    |
