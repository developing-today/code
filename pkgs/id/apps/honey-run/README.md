# Honey Run

Fly a worker bee through three shifts in the meadow. Bank honey at the moving hive before dusk ends each shift: cumulative targets of **10 honey in 48 beats**, then **24 in 44**, then **40 in 40**. Clearing the third shift harvests the run.

- **W A S D** move one cell. **X** hovers. The bee also hovers when no new command arrives.
- Land on fresh flowers (*) to collect 1, then 2, then 3 pollen and so on — a chain of *n* blooms is worth *n(n+1)/2*. Four flowers yield 10, five yield 15. Leaving and revisiting any picked bloom (-) breaks the chain and empties your load. Hovering in place is safe.
- You have **3 hearts** for the whole run; they do not refill between shifts. Sharing a wasp's (!) landing cell drops your load and costs a heart. Losing the last heart ends the run **stung**. Banked honey stays safe.
- Shift 1 has one wasp pair patrolling rows 3 and 6. From shift 2 a **second wasp pair** joins the same rows, offset half a patrol cycle, so both rows carry two wasps.
- Meet the hive (H) anywhere on the rail. It shifts every other beat on shifts 1–2 and **every beat on shift 3**. You can wait for it. Docking (@) banks all pollen as honey and refreshes the flowers.
- A deposit that reaches the shift target clears the shift: the bee and blooms reset, the clock restarts, and honey and hearts carry over. Running out of beats first ends the run at **dusk**.

Each honey scores 10 points. Clearing a shift also banks a bonus of 2 points per unused beat, so score is `10 × honey + bonus`. The clock runs at 460 ms per beat on shift 1, 400 ms on shift 2 and 340 ms on shift 3; it pauses between shifts until your next command. Odd seeds reverse the patrols and hive travel. The latest command wins. Send **tick** manually on a line host or **reset** to replay the same meadow.

In this solo seed-zero route each character is one beat (`.` hovers): `wddwwaaww...` clears shift 1 in 12 beats with 10 honey, a 72-point bonus and 172 points. A full winning run is `wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx` — 37 beats, 40 honey, 190 bonus, 590 points, all 3 hearts intact.

The H1 checkpoint stores the course, pending command and one byte per beat across all three shifts (at most 132 beats; restore accepts up to 140 characters). Legacy single-shift tapes replay under the three-shift rules: the old 12-beat harvest route now clears shift 1 and continues into shift 2 instead of ending the game.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/honey-run/app.toml` (`id = "honey-run"`, `version = "0.1.0"`, `route = "/honey-run"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/honey-run-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` returns `{"v":1,"subscribe":["time.tick:460"],"requests":[]}` on shift 1 while active — 400 on shift 2, 340 on shift 3 — and `"{}"` before the first command of a shift or after completion)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (19 `expect` checks via `roc test pkgs/id/apps/honey-run/game/main.roc`)
