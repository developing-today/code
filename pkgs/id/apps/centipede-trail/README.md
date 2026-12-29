# Centipede Trail

Shoot a segmented centipede as it winds down a field of mushrooms. You (`@`) move in the bottom four rows and cannot walk through mushrooms. `w`/`a`/`s`/`d` (or WASD/Arrows/`up`/`left`/`down`/`right`) choose a step and `x`/`Space`/`fire` chooses a shot for the next beat; the last key before a beat counts and the status line shows what is queued. On each beat you act first, then your shot, then the centipede, then the visitors. The view always shows `GOAL:`, `SCORE:`, `GRADE:` (`S`/`A`/`B`/`C`/`D`/`E`/`F`, provisional while playing and final at win/loss; `S` needs a win, and the grade score is raw score minus carried hint debt, scaled by difficulty so Easy counts half), your seed, hints left and hint debt, plus a separate always-present `DANGER:` line (`DANGER: none right now.` when safe) — score messages never mask it.

One shot (`|`) can be in the air, climbing three cells a beat. It takes a mushroom down a step (`M`, `m`, then `,`), or kills a segment, which turns into a fresh mushroom; the segment behind it becomes the head (`O`) of a new centipede. Every segment moves along its row, or, when the edge or a mushroom is in the way, drops a row (or climbs back once it reaches the bottom) with its heading reversed. A segment that meets a poisoned mushroom (`P`) dives straight to the bottom row.

## Modes, AI & Waves

- **Classic Mode (default, Wave 1):** Preserves the deterministic 10-segment opening run (`seed % 90`, Normal difficulty, `v` cycles Easy/Normal/Hard before start). Visitors keep fixed clocks (flea `F` every 40 beats, spider `S` every 30 beats, scorpion `Z` every 70 beats).
- **Campaign Mode (`c` / `campaign`):** Starts a 3-life, 3-wave AI arcade run with combo multiplier (`x1`–`x5`), brief respawn invulnerability, and bonus goals:
  - **AI Spider:** evaluates diagonal moves to dodge active vertical shot lines, chase/weave near the player, and eat mushrooms in your zone.
  - **AI Scorpion:** scans upper rows `1..8` and targets the row with the most unpoisoned mushrooms.
  - **AI Flea:** inspects lower firing lanes (`rows 5..12`) and drops into the sparsest lane near the player.
  - **Pincer Awareness:** split centipede heads flanking the player aggressively dive on Wave 2+.
  - **Wave 1** (10 segs, grove palette) → **Wave 2** (12 segs split in 2 pincer squads, copper palette, faster visitors) → **Wave 3** (14 segs with 3-HP **Armored Queen** `Q` boss, dusk palette).
  - **Risk-Reward Scoring:** poisoned mushroom purge (`+15 × combo`), diving segment intercept (`+150 × combo`), Queen armor hits (`+75`) & kill (`+300 × combo`).
- **4 Bonus Goals:** Split the chain, hunt a visitor, purge a poisoned mushroom, and intercept a diver (or reach Wave 3).

## Controls, Pause & Help

The view ends with a state-aware `Buttons: [...]` row; every label works exactly as typed, and the text box / terminal accept the same commands (case-insensitively — aliases are canonicalised before anything is recorded, so snapshots stay canonical). Title: `Buttons: [w] [a] [s] [d] [x] [c] [v] [p] [h] [reset]`; playing: `Buttons: [w] [a] [s] [d] [x] [hint] [p] [h] [reset]` (the `[hint]` button leaves the row once hints are exhausted — no dead buttons); paused/help and win/loss show their own rows (`[p] [esc] [h] [reset]`, `[h] [esc] [p] [reset]`, `[next] [reset] [c] [h]`). Bracketed labels (`[w]`, `[hint]`, `[next]`, …) are accepted verbatim, so deck, text box, and terminal all drive the same commands.

- `w`/`a`/`s`/`d` or Arrows or `up`/`left`/`down`/`right`: queue a step; `x`/`Space`/`fire`/`shoot`: queue a shot (one in the air at a time — firing again while it climbs is explained on the beat, as is a step blocked by a mushroom or the edge of your rows).
- `hint`: a tactical hint from the visible field (nearest head, diver, or shot in flight). At most 3 ever, −25 points each, only once the run has started; it never reveals a route. Spent hints and their grade debt (`HintDebt`, 25 per carried hint) survive `reset`/`next`/`c`/`v` and snapshot restore, so resetting cannot farm fresh hints.
- `p` / `pause`: toggle Pause (freezes ticks & `wants()`).
- `h` / `help` / `?`: toggle the Help & Legend overlay (freezes ticks & `wants()`).
- `esc` / `escape`: close Help if open, else toggle Pause (never stored in tape or JSON).
- `c` / `campaign`: start the 3-life AI Campaign (before a run starts, or after win/loss).
- `v` / `difficulty`: cycle difficulty (`Normal -> Hard -> Easy -> Normal`) before the run starts; locked afterwards.
- `next`: after win/loss, a new field at `seed + 1` keeping mode; a win escalates difficulty one step (Easy→Normal→Hard→Overdrive→Overdrive+, capped at 5; Overdrive visitors arrive faster), a loss eases it one step (floored at Easy). Assist debt carries either way.
- `reset` / `r` / `restart`: restart the exact current seed, difficulty, and mode — but spent hints and hint debt carry over.
- Anything else — unknown commands, `v`/`c`/`next` at the wrong time, moves while paused or after the run ends — is answered with an `ERROR: ...` line saying why, with zero gameplay change: no beat, tape, score, or hint consumed and the snapshot identical. The clock tick itself is never an error and never advances a title, paused, help, or finished screen.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `CT1<seed+10><difficulty><path>` (up to `max_path = 1200`, `max_beats = 900`); the idle snapshot is unchanged (`CT1102` for seed 0) and old snapshot strings still restore. Hints record as a single `i` tape byte (so their cost and cap replay exactly, and a forged leading `i` fails validation); carried hint debt records as leading `j` tape marks (additive — legacy `CT1` snapshots without them restore unchanged; `j` is not a player command, forged marks are capped at 3 and can only raise the forger's own debt); rejected commands record nothing. Difficulty in the header now ranges 1–5 (Overdrive), with out-of-range values still falling back to `init(0)`. Pause (`p`) and Help (`h`) toggle cleanly inside the tape (without duplicating bytes, so repeated toggles never hit `max_path`). `restore` validates tag, length, seed, difficulty, and exact replay equality, falling back to `init(0)` on any malformed, negative, or oversized input.
- **Records:** `records` emits JSON with `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `kills`, `segments`, `beats`, `wave`, `lives`, `combo`, `campaign`, `paused`, `show_help`, `goals_done`, `goals_total`, `splits`, `pest_kills`, `poison_cleared`, `dive_kills`, `hints_used`, `carried_hints`, `hint_debt`, `grade`, JSON-escaped `audio_cues`, adaptive `retro8bit` `mml`/`music`, declarative `15x14` `scene` (`layers`, `beams`, `entities`, `projectiles`, `hud`), and `app_result`.
- **Wants:** `wants` subscribes to `time.tick:250` via `RocCap.beat_subscription` only after gameplay starts (ignoring title-screen Pause/Help toggles), while `phase == "in_progress"`, `!paused`, and `!help_open`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "centipede-trail"`, `name = "Centipede Trail"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/centipede-trail"`, `wasm_bundle = "web/centipede-trail-web.wasm"`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`).

| Platform       | Entrypoint         | Build command (from repo root)                                                       | Output                         |
| -------------- | ------------------ | ------------------------------------------------------------------------------------ | ------------------------------ |
| `roc-world`    | `program/main.roc` | `nix develop ./pkgs/id --command bash pkgs/id/apps/centipede-trail/program/build.sh` | `program/centipede-trail.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `nix develop ./pkgs/id --command bash pkgs/id/apps/centipede-trail/web/build.sh`     | `web/centipede-trail-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `nix develop ./pkgs/id --command bash pkgs/id/apps/centipede-trail/stdio/build.sh`   | `stdio/centipede-trail-stdio`  |

Run the 38 inline `expect` tests in `game/Game.roc` from the repository root with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/centipede-trail/game/main.roc
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:32-42`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:32-42`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  via `Inspect.stdio(Game.program)` targeting the native `x64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: implements the host capability protocol in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  at `game/Game.roc:815-816` (`RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !(paused(m)) and !(help_open(m)), 250)`),
  matching `app.toml:22-23` (`purity = "impure"`, `permissions = ["time.tick"]`) across the
  three declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`) in
  `app.toml:18` (38 inline `expect` checks in `game/Game.roc`).
