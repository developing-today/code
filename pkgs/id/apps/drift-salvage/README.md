# Drift Salvage

Guide the tug (`@`) through four intersecting streams of rock. **Goal: pick up all four crates (`*`), return to the home dock (`H`) and stop there** — passing over home at speed leaves the cargo aboard. Both edges wrap on each axis. Docking banks the sector score and earns a grade (S/A/B/C; a lost run grades C/D/F by cargo); press `next` for the next sector — cargo shifts, fuel and time shrink, and the clock ticks faster. Sector 20 is the final sector: docking there completes the campaign.

The view always shows `GOAL:`, `SCORE`, `GRADE` (S/A/B/C on docking, C/D/F on a loss, `-` mid-run), hints/retries/relief, fuel/time/drift, the queued order, and a state-aware `Buttons: [...]` row whose labels work exactly as typed (no `[tick]` before launch, no `[reset]` on a pristine start, no `[hint]` once hints are spent, `[next]` only after docking). A `DANGER:` line always names the rock/fuel/time threat and escalates when a rock is on your next-tick path. Every rejected or unknown command answers with a loud `ERROR:` notice and changes no game state at all — no turn, fuel, queued order, tape or snapshot change.

| Input           | Effect                                              |
| --------------- | --------------------------------------------------- |
| `^` `<` `v` `>` | Button thrust north, west, south or east            |
| `w` `a` `s` `d` | Queue one unit of thrust north, west, south or east |
| `stop` / `x`    | Stop both axes on the next tick (burns 1 fuel)      |
| `coast`         | Queue no burn; cancels a queued order, drifts free  |
| `hint`          | Direction to the nearest crate (or home) plus braking advice; max 3 per sector, -25 points per sector level each, grade capped |
| `help` / `?`    | Show the controls summary                           |
| `tick`          | Advance one frame on hosts without a clock          |
| `reset`         | Restart this sector, keeping seed, sector, bank, spent hints and retry debt; after a loss it also adds relief |
| `next` / `n`    | After docking, sail the next sector (locked before) |

Commands are case-insensitive and aliases (`north`, `brake`, `wait`, `[stop]`, `STOP`) all canonicalise to the same queued order before it is recorded. The tug waits for your first queued order; time then advances every 350 ms on clocked hosts (faster in later sectors, slower under loss relief). Only the last order before each tick counts. A burn or stop uses one of 24 fuel units (fewer in later sectors); coasting is free, and queueing thrust past the velocity cap or `stop` while already stopped warns that it still burns fuel. Plan around the rocks (`O`) and their next positions (`+`); a collision tick collects no cargo, so suicide-grabbing a crate on a rock's cell banks nothing. Deliver everything within the tick limit (120 in sector 1) before fuel runs dry.

There is no reset amnesty: hints already spent stay spent, and resetting after any progress counts as a retry (-25 points per sector level, grade capped — S needs a clean first attempt, A allows one hint/retry, B two), so memorised replays cannot farm a clean grade. Docking escalates to the next sector (shifted cargo, less fuel/time, faster clock); resetting after a loss instead eases the retry with relief (max 3 levels: +2 fuel, +10 ticks and a slower clock per level), bought with that same retry debt. A voluntary or post-docking reset gets no relief, and cancelling a queued order before launch is free.

Velocity saturates at two cells per axis and resets only on braking or restart. The tug visits an intermediate cell at high speed. Rocks move after the tug, so touching a rock before it moves also ends the run. Score 100 per crate plus a delivery bonus of 220 + remaining fuel - ticks, scaled by sector, minus 25 per sector level for each hint and retry; the S-grade fuel bar scales with the sector tank so S stays reachable in late sectors.

All three hosts use the same integer simulation. A snapshot stores the orbit offset, sector, bank, pending command and the input tape; the clean D2 form is byte-identical to before, D3 adds the hint count, and additive D4 adds hints/retries/relief so restoring cannot refund debt. Legacy D1 snapshots still restore. Every header field is range-checked before replay — shift, sector, bank (capped at what prior sectors could have earned, so sector 1 must have bank 0), hints/retries/relief (relief never exceeds retries), pending key and tape alphabet/length — and a forged or non-replaying snapshot is rejected with an `ERROR:` notice and a fresh start. The game tests cover wrap, cargo crossed at speed, a full delivery, fuel/time/collision losses, a loss-relief retry played to docking, snapshot replay and forgery, verbatim button labels, aliases, invalid input, hint/retry debt and grades.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `drift-salvage` (`version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/drift-salvage`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/drift-salvage-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` while `m.phase == "in_progress"` (`350 - 25 * (m.sector - 1)` ms, floored at `200` ms from sector 7 onward, plus `50` ms per relief level), and `{}` otherwise (46 inline `expect` checks).

Test and build each target from `pkgs/id` using `roc test apps/drift-salvage/game/main.roc`, `bash apps/drift-salvage/program/build.sh`, `bash apps/drift-salvage/web/build.sh`, and `bash apps/drift-salvage/stdio/build.sh`.
