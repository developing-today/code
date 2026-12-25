# Honey Run

Fly a worker bee through three shifts in the meadow. Bank honey at the moving hive before dusk ends each shift: cumulative targets of **10 honey in 48 beats**, then **24 in 44**, then **40 in 40**. Clearing the third shift harvests the run. The view always shows the goal line, the queued beat, an alert line explaining the last thing that happened, and a button row — **[W] [A] [S] [D] [Hover] [Hint] [Tick] [Next] [Reset]** while flying, **[Hint] [Next] [Reset]** once the run has ended.

- **W A S D** move one cell. **X** hovers. The bee also hovers when no new command arrives. Capitals, button labels (`[W]`, `[Hover]`, …), arrows (↑ ← ↓ →) and words (`up`/`north`, `left`/`west`, `down`/`south`, `right`/`east`, `hover`/`wait`) all canonicalise to the same queued beat before anything reaches the tape; unknown commands answer with an alert instead of silence.
- Land on fresh flowers (*) to collect 1, then 2, then 3 pollen and so on — a chain of *n* blooms is worth *n(n+1)/2*. Four flowers yield 10, five yield 15. Leaving and revisiting any picked bloom (-) breaks the chain and empties your load. Hovering in place is safe.
- You have **3 hearts** for the whole run; they do not refill between shifts. Sharing a wasp's (!) landing cell drops your load and costs a heart. Losing the last heart ends the run **stung**. Banked honey stays safe.
- Shift 1 has one wasp pair patrolling rows 3 and 6. From shift 2 a **second wasp pair** joins the same rows, offset half a patrol cycle, so both rows carry two wasps.
- Meet the hive (H) anywhere on the rail. It shifts every other beat on shifts 1–2 and **every beat on shift 3**. You can wait for it. Docking (@) banks all pollen as honey and refreshes the flowers; docking empty, bumping the meadow edge, banking, reaching the target load, losing a heart and every ending each get their own alert line.
- A deposit that reaches the shift target clears the shift: the bee and blooms reset, the clock restarts, and honey and hearts carry over. Running out of beats first ends the run at **dusk**.
- **DANGER** lines warn about the beat about to happen: a wasp sharing your queued landing cell next beat, a spent bloom or the meadow edge ahead, dusk within three beats, or your last heart.
- **Hint** queues one greedy beat and explains it: toward the nearest fresh bloom, or toward the hive when the carried chain already reaches the target, dusk is close, or no fresh bloom remains — penalising landing cells a wasp reaches next beat, spent blooms and edge bumps. After the run ends, Hint points at Next and Reset instead.
- **Next** (`new`) is gated while a run is live — it explains the gate rather than acting — and once the run ends (harvested, stung or dusk) it starts the **mirrored meadow** (the other seed). **Reset** (`restart`) replays the same course. Moving after the run ends answers with an alert pointing at Next/Reset.

Each honey scores 10 points. Clearing a shift also banks a bonus of 2 points per unused beat, so score is `10 × honey + bonus`. The clock runs at 460 ms per beat on shift 1, 400 ms on shift 2 and 340 ms on shift 3; it pauses between shifts until your next command, and a clock tick leaves a paused shift idle. A manual **Tick** (`step`) steps the queued beat and starts a paused shift by hovering, so a line host can play beat by beat. Odd seeds reverse the patrols and hive travel. The latest command wins.

In this solo seed-zero route each character is one beat (`.` hovers): `wddwwaaww...` clears shift 1 in 12 beats with 10 honey, a 72-point bonus and 172 points. A full winning run is `wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx` — 37 beats, 40 honey, 190 bonus, 590 points, all 3 hearts intact. The same win works pressing the button labels (`[W]`, `[D]`, …, `[Hover]`) with `[Tick]` after each.

The H2 checkpoint stores the course, pending command, a one-character alert code (the feedback line is derived from it, so restore rebuilds the exact alert) and one byte per beat across all three shifts (at most 132 beats; restore accepts up to 140 characters and validates that the alert code is one the restored state could have raised). Legacy H1 checkpoints without the alert code still restore, validated against the H1 format, with the alert taken from the replayed tape. Legacy single-shift tapes replay under the three-shift rules: the old 12-beat harvest route now clears shift 1 and continues into shift 2 instead of ending the game.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/honey-run/app.toml` (`id = "honey-run"`, `version = "0.1.0"`, `route = "/honey-run"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/honey-run-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` returns `{"v":1,"subscribe":["time.tick:460"],"requests":[]}` on shift 1 while active — 400 on shift 2, 340 on shift 3 — and `"{}"` before the first command of a shift or after completion)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (34 `expect` checks via `roc test pkgs/id/apps/honey-run/game/main.roc`)
