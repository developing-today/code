# Orbit Sweep

**Goal: catch 8 stars (\*) by beat 36 — avoid debris (!) and protect the hull.** Each A or D press steers one lane, W holds position, and B asks the pilot to make one debris-safe move toward the next star. The bottom row is your ship. The row immediately above it lands after your next move. Stars arrive every third beat and the flight computer shows eight beats ahead.

Debris (!) takes one of your three hull segments and breaks a catch streak. Spend a pulse with X to hold steady and cancel debris on the incoming row and the one after it. You have two pulses, and every fourth star refills one. V before flight sets Easy with one debris lane per beat, Normal with two, or Hard with an extra drone that targets your previous position immediately before each star. The initial sweep direction and radius vary with the seed.

Score 100 for each star plus five for every earlier star in the unbroken streak. Winning awards 100, one point per beat left, 20 per intact hull segment and ten per unused pulse. Every catch, miss, hit, and refused action is reported on the status line with the points or hull change it caused; unknown commands and locked controls explain themselves instead of failing silently.

## Controls

The declared button row is:

```
[<] [hold] [>] [pulse] [pilot] [level] [Hint] [Next] [Reset] [Help]
```

The same actions work from the keyboard and as text commands in the text box / Quake terminal: `left`/`right`/`hold` (also `wait`/`tick`)/`pulse`/`pilot`/`level`, plus `hint`, `next`, `reset` (also `restart`), and `help`. Single-letter aliases `a`/`d`/`w`/`x`/`b`/`v`/`h`/`n`/`r`/`?` work too.

- **Hint** names the pilot's next move and the column the next star lands in, without spending a beat.
- **Next** always continues: after a win it advances the seed and escalates the level (capped at Hard); after a loss, or pressed mid-sweep to skip an unwinnable field, it advances the seed at the same level.
- **Reset** replays the same seed at the same level.
- **Help** toggles the how-to-play text below the button row.

A **DANGER** warning appears on the status line when the hull is one hit from gone, debris is about to land in your column, every remaining star must be caught, or eight stars have become unreachable (in which case Next or Reset is the way out). Winning and losing both end with the final score and the Next/Reset choices — neither is a dead end.

After your first move, stars and debris keep falling. Leave the controls alone to stay in your lane. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

Replays store at most 36 resolved moves, including those the pilot chose, in the unchanged `OS1` snapshot format (seed, difficulty, moves); older snapshots still restore. The status notice and help toggle are UI-only and are not stored in the snapshot.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-sweep/app.toml` (`id = "orbit-sweep"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/orbit-sweep"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-sweep-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` uses `RocCap.beat_subscription` at 720 ms Easy / 540 ms Normal / 420 ms Hard while `m.turns > 0 and m.phase == "in_progress"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (70 `expect` checks via `roc test pkgs/id/apps/orbit-sweep/game/main.roc`)
