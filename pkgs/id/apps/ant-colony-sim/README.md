# Ant Colony

A deterministic ant-colony campaign for `id`. Twelve ants start at the nest on a 24 by 12 grid and forage from three food sources of 40 each (120 total), placed from the seed. A searching ant marks the way home as it walks; an ant carrying food marks the way to the food. Searching ants lean toward food trails and carrying ants toward home trails, so busy routes strengthen while unused ones fade.

## The challenge: seasons

Each **season** is a race against the clock: store the season goal before the season's ticks run out.

- **Season 1:** goal **60** stored in **3000** ticks.
- **Each next season escalates:** goal +15 (75, 90, 105, capped at 110 of 120) and clock −200 ticks (2800, 2600, 2400, floored at 2000). Food placement is re-derived from the same base seed, so a whole campaign is reproducible.
- **Win** by banking the goal; **lose** by running out the clock short of it. Either way `[Next Season]` advances the campaign (wins and a cumulative campaign total are tracked), and `[Reset]` retries the *current* season from the same seed — it never drops you back to season 1.
- If you bank the goal early you may take the next season immediately instead of waiting out the clock, or keep foraging for a better grade / all 120.
- **Grades** scale with the goal (season 1 in parentheses): **S** all 120 stored, **A** goal+30 (90), **B** goal (60), **C** within 25 of the goal (35), **D** below that.
- The status line always shows ticks left, food still needed, your pace per 100 ticks, and the rate now required. When the goal is unmet and either ≤300 ticks remain or holding your current pace would miss, it switches to a **DANGER** line telling you the exact shortfall.

## Controls

Buttons: `[Tick] [Step 50] [Scent] [Pause] [Next Season] [Reset]`. The ants also move on `time.tick` host events, subscribed every 200 ms while a season is live and unpaused.

Text commands (aliases in parentheses):

- `tick` (`t`) — advance one tick. Manual ticks/stepping still work while paused, for single-stepping.
- `step N` — advance N ticks, 1–1000.
- `scent` (`s`) — drop a strong pheromone lure at the richest food source; `scent ne|nw|se|sw` drops it in that quadrant instead. **5 charges per season**, refilled next season. An unrecognised quadrant is refused and spends no charge.
- `pause` (`p`, also `resume`) — stop/start the host clock. While paused the program unsubscribes from `time.tick`.
- `next season` (`next`, `n`) — bank a finished or goal-reached season and escalate. Refused mid-season, so it cannot farm scent charges or skip a losing clock.
- `reset` (`r`) — restart the current season from the same seed.
- `help` (`?`) — list commands in the notice line.

Invalid input never silently does something else: unknown commands, empty input, bad `step` counts, exhausted scent charges, and ticks after the season ends are all refused with an explanatory `! notice` line in the view (and a `notice` field in records), changing nothing else.

## Simulation rules

Each tick:

- Every trail loses 4 percent, rounded up, so a trail nobody renews fades to zero.
- Ants move in a fixed order. Each adds one deposit (1000, capped at 50000 per cell) of its own trail where it stands, then looks straight ahead, half right and half left.
- A searching ant next to food steps onto it, takes one unit and turns around. Otherwise it picks a move with chance in proportion to the food trail there plus 50.
- A carrying ant weighs the home trail plus 50, plus 600 if the move brings it closer to the nest. Reaching the nest stores the food and turns it around.
- An ant facing the edge with no move turns around.
- A scent lure sets a 5×5 block of food-trail cells to the cap, pulling searching ants toward it until it evaporates.

Every value is a whole number and every random choice comes from a seeded Park-Miller generator, so the same seed and commands always give the same colony.

## Snapshots

A snapshot is `ant-colony v3 seed <seed> season <n> tick <t> wins <w> campaign <c> scents <tick:code,...|none>` and restore replays the season's ticks and scent events. Pause and notice state are transient and not snapshotted (a restore comes back unpaused). Legacy snapshots still restore as season 1: **v1** (`ant-colony v1 seed <seed> tick <t>`) and **v2** (v1 plus `scents ...`). Out-of-bounds or tampered snapshots (ticks beyond the season clock, more wins/campaign than seasons played, more than 5 scent events) restore to a fresh `init(0)` rather than replaying nonsense.

## Records

Records are JSON: season, tick, season goal/ticks, ticks left, food still needed, pace and required rate per 100 ticks, a `danger` flag, paused flag, wins, campaign total, food stored/left, ants carrying, scent charges left, grade, notice, each food source and ant, and an `app_result` block of kind `completion` with the food stored as the score. `test-web.mjs` checks every tick of three full runs against an independent JavaScript model of the same rules.

## Platforms & Capabilities

Declared in `app.toml` (`id = "ant-colony-sim"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/ant-colony-sim"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`), `roc-stdio` (`stdio/main.roc`)
- **Surface & input mode:** `default_surface = "text"`, `line_mode = false`
- **WebAssembly bundle:** `web/ant-colony-sim-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:200"],"requests":[]}` while a season is live and unpaused, then `{"v":1,"subscribe":[],"requests":[]}` when paused or over (43 inline `expect` checks).

Build each target from `pkgs/id` using `bash apps/ant-colony-sim/program/build.sh`, `bash apps/ant-colony-sim/web/build.sh`, and `bash apps/ant-colony-sim/stdio/build.sh`.
