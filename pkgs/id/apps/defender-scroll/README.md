# Defender Scroll (`defender-scroll`)

Wrap-around side-scrolling planetary rescue shooter built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26047`).

## Features
- **Wrap-Around `64×10` Planetary Sector + Live Radar Minimap:** Full modular ring arithmetic (`mod 64`) across the seam, rendered with a 32-column full-sector radar minimap strip above a scrolling `32×10` viewport centered on the player ship.
- **Humanoid Abduction, Mid-Air Catch & Safe Return:** Landers (`L`) descend to abduct surface Humanoids (`H`) and mutate into aggressive Mutants (`M`) upon reaching high sky (`y = 0`). Shooting a carrying Lander drops the humanoid into free-fall — catch falling humanoids mid-air (`+250` pts) and return them safely to the surface (`+500` pts)! Losing all humanoids shatters the planet and mutates remaining Landers.
- **Bombers, Mines, Smart-Bombs & Seeded-Cooldown Hyperspace:** Bombers (`B`) lay decaying Mines (`*`). Smart-bombs (`z`) vaporize all enemies inside the 32-column visible viewport while freeing abducted humanoids. Hyperspace (`f`) teleports deterministically to a safe sector coordinate and enters a seeded cooldown (`15..24` ticks).
- **Deterministic Radar-Order Ticks & `TickLoop` Lifecycle:** Subscribes to `time.tick:80` while playing and `[]` when paused or finished; handles both JSON `{"cap":"time.tick",...}` and plain `"tick"` identically; `pause`/`resume`/`next_tick` tracks `next_tick_assisted` to gate leaderboard eligibility.
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph`, `persistence_hint: "auto_saved"` with `autosave_milestone: true` on wave clears and run end, and verified `< 2048` B `DF2|...` snapshots.

## Controls
- `w` / `s` (or `up` / `down`): Climb / dive altitude.
- `a` / `d` (or `left` / `right`): Face and thrust left / right.
- `x` (or `fire`): Fire horizontal laser bolt.
- `z` (or `bomb`): Detonate smart-bomb (clears visible viewport).
- `f` (or `hyper`): Engage seeded-cooldown hyperspace jump.
- `p` / `pause` / `resume` / `next_tick`: Pause, resume, or single-step (sets `next_tick_assisted`).
- `v`: Cycle difficulty before tick 1.
- `tick` / `step N`: Advance fixed ticks.
- `reset`: Restart on current seed.
