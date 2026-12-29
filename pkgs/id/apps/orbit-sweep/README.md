# Orbit Sweep

**Goal: catch 8 stars (\*) by beat 36 — avoid debris (!) and protect the hull.** Each A or D press steers one lane, W holds position, and B asks the pilot to make one debris-safe move toward the next star. The bottom row is your ship. The row immediately above it lands after your next move. Stars arrive every third beat and the flight computer shows eight beats ahead.

Debris (!) takes one of your three hull segments and breaks a catch streak. Spend a pulse with X to hold steady and cancel debris on the incoming row and the one after it. You have two pulses, and every fourth star refills one. V before flight sets Easy with one debris lane per beat, Normal with two, or Hard with an extra drone that targets your previous position immediately before each star. The sweep direction, radius, and swing phase vary with the seed (16 seeds).

Score 100 for each star plus five for every earlier star in the unbroken streak. Winning awards 100, one point per beat left, 20 per intact hull segment and ten per unused pulse, less assist costs and anti-farm debt (below), floored at zero. The end of a sweep grades S–F (S is a near-perfect unassisted win; a seven-star loss still earns D). Every catch, miss, and hit is reported on the status line; junk and refused commands are loud `ERROR:` notices that change no gameplay state.

## Controls

The state-aware `Buttons:` row only offers labels that would do something right now (no `[level]` once flying, no `[pulse]` with the shield up, no `[reset]` on a fresh or won sweep, only `[next] [help]` after a win). At launch it is:

```
Buttons: [left] [hold] [right] [pulse] [pilot] [level] [hint] [next] [help]
```

Every label works verbatim as a text command in the text box / Quake terminal (any case, surrounding spaces forgiven): `left`/`right`/`hold` (also `wait`/`tick`)/`pulse`/`pilot`/`level`, plus `hint`, `next`, `reset` (also `restart`), and `help`. Single-letter aliases `a`/`d`/`w`/`x`/`b`/`v`/`h`/`n`/`r`/`?` work too.

- **Hint** (max 3, −15 score each) names the pilot's next move and the column the next star lands in, without spending a beat.
- **Pilot** (max 6, −20 each) makes one debris-safe move toward the next star — an assist, not an autopilot.
- **Next** always continues and advances the seed: after a win it escalates the level (capped at Hard), after a loss it eases one level (floored at Easy), and either finished sweep refreshes assists and clears debt. Skipping an unfinished sweep keeps the level but adds 50 debt and carries spent assists, so seed-shopping costs score.
- **Reset** retries the same seed and level at +25 debt with assists still spent; a won seed cannot be replayed at all.
- **Help** toggles the how-to-play text below the Buttons row.

The header always states the **GOAL** and the standing **DANGER**; a live **DANGER** warning also appears on the status line when the hull is one hit from gone, debris is about to land in your column, every remaining star must be caught, or eight stars have become unreachable (in which case Next or Reset is the way out). Winning and losing both end with the final score, grade, and the next/reset choices — neither is a dead end.

After your first move, stars and debris keep falling. Leave the controls alone to stay in your lane. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

Replays store at most 36 resolved moves, including those the pilot chose, in the `OS2` snapshot format (seed, difficulty, hints, pilots, debt, a two-digit checksum, then moves; bounded length, canonical replay required on restore, so editing assists/debt out is detected). Legacy `OS1` snapshots (seed, difficulty, moves) still restore with zero assists/debt. The status notice and help toggle are UI-only and are not stored in the snapshot.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-sweep/app.toml` (`id = "orbit-sweep"`, `name = "Orbit Sweep"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/orbit-sweep"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-sweep-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` uses `RocCap.beat_subscription` at 720 ms Easy / 540 ms Normal / 420 ms Hard while `m.turns > 0 and m.phase == "in_progress"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (91 `expect` checks via `roc test pkgs/id/apps/orbit-sweep/game/main.roc`)

## Host ABI & Platform Contracts

- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:**
  - `program/main.roc` binds `Game.program` against `../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` against `../../examples/roc-web-wasm/platform.roc`.
  - `stdio/main.roc` wraps `Game.program` with `Inspect.stdio(Game.program)` from `../../packages/id-midway-kit/package.roc` against `../../examples/roc-stdio/platform.roc`.
- **Capability Wants:** `game/Game.roc` (`Game.program` at line 37; `wants` at lines 43–47, checked at line 562) calls `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` at `720` ms (Easy), `540` ms (Normal), or `420` ms (Hard), matching `permissions = ["time.tick"]` in `app.toml`.

## Build & Test

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` accept no arguments (exiting with status `2` on unexpected arguments) and delegate to `../../scripts/build-midway.sh`. From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/orbit-sweep/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-sweep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-sweep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-sweep/stdio/build.sh
```
