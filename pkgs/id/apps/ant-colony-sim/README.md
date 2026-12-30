# Ant Colony

A deterministic ant-colony campaign for `id`. Twelve ants start at the nest on a 24 by 12 grid and forage from three food sources of 40 each (120 total), placed from the seed. A searching ant marks the way home as it walks; an ant carrying food marks the way to the food. Searching ants lean toward food trails and carrying ants toward home trails, so busy routes strengthen while unused ones fade.

## The challenge: seasons

Each **season** is a race against the clock: store the season goal before the season's ticks run out.

- **Season 1:** goal **60** stored in **3000** ticks.
- **Winning escalates:** goal +15 (75, 90, 105, capped at 110 of 120) and clock −200 ticks (2800, 2600, 2400, floored at 2000), and the stored food is banked into the campaign total. Food placement is re-derived from the same base seed, so a whole campaign is reproducible.
- **Losing retries:** running out the clock short of the goal banks nothing; `[next season]` retries the _same_ season at the same goal/clock on a fresh placement (seed rotation by attempt) with +1 scent debt. `[reset]` restarts the current season/attempt on the _same_ placement — it never drops you back to season 1 and never refunds scent debt.
- **Scent debt:** every scent lure spent, and every lost season, adds debt that survives reset and season changes. A season/attempt starts with 5 charges minus debt (capped at −3, so at least 2), so restarting cannot farm free lures.
- If you bank the goal early you may take the next season immediately instead of waiting out the clock, or keep foraging for a better grade / all 120.
- **Grades** scale with the goal (season 1 in parentheses): **S** all 120 stored, **A** goal+30 (90), **B** goal (60), **C** within 25 of the goal (35), **D** within 40 (20), **E** within 55 (5), **F** below that. The view's GOAL line always shows the goal, ticks left, attempt, charges, debt, and the grade if the season ended now.
- The status line always shows ticks left, food still needed, your pace per 100 ticks, and the rate now required. When the goal is unmet and either ≤300 ticks remain or holding your current pace would miss, it switches to a **DANGER** line telling you the exact shortfall.

## Controls

The view ends with a state-aware `Buttons:` row whose labels are exactly typed commands — live: `[tick] [step 50] [scent] [scent ne] [scent nw] [scent se] [scent sw] [pause] [reset] [help]` (scent buttons vanish at 0 charges, `[next season]` appears once the goal is banked, `[resume]` replaces `[pause]` while paused, and a finished season shows only `[next season] [reset] [help]`). The text box / terminal speaks the same commands; input is canonicalised (case, surrounding `[brackets]`, and extra spaces are ignored, so `[Tick]`, `STEP  50`, and `step50` all work). The ants also move on `time.tick` host events, subscribed every 200 ms while a season is live and unpaused.

Text commands (aliases in parentheses):

- `tick` (`t`, `advance`, `wait`) — advance one tick. Manual ticks/stepping still work while paused, for single-stepping.
- `step N` — advance N ticks, 1–1000.
- `scent` (`s`, `lure`) — drop a strong pheromone lure at the richest food source (the costed hint); `scent ne|nw|se|sw` drops it in that quadrant instead. Charges are capped (5 minus scent debt, at least 2) and each use adds debt. An unrecognised quadrant is refused and spends no charge and adds no debt.
- `pause` / `resume` (`p` toggles) — stop/start the host clock; each is refused with an explanation when already in that state. While paused the program unsubscribes from `time.tick`.
- `next season` (`next`, `n`, `continue`) — bank a won or goal-reached season and escalate, or retry a lost season on a fresh placement. Refused mid-season, so it cannot farm scent charges or skip a losing clock.
- `reset` (`r`, `retry`, `again`) — restart the current season/attempt on the same placement; scent debt survives.
- `help` (`h`, `?`) — list commands in the notice line.

Invalid input never silently does something else and consumes nothing: unknown commands, empty input, bad `step` counts, exhausted scent charges, and ticks after the season ends are all refused with an explanatory `! ERROR:` line in the view (successful actions report `! NOTICE:`; both also appear in the records `notice` field), changing nothing else.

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

A snapshot is `ant-colony v4 seed <seed> season <n> tick <t> wins <w> campaign <c> attempts <a> debt <d> scents <tick:code,...|none>` and restore replays the season/attempt's ticks and scent events. Pause is transient and not snapshotted (a restore comes back unpaused). Legacy snapshots still restore: **v3** (v4 without attempts/debt, read as attempt 0, no carried debt), **v1** (`ant-colony v1 seed <seed> tick <t>`, season 1) and **v2** (v1 plus `scents ...`). Out-of-bounds or unreachable snapshots restore to a fresh `init(0)` rather than replaying nonsense: ticks beyond the season clock, more wins than seasons finished, campaign beyond 120 per banked win (v4), more than 5 scent events, or a scent log longer than the charges the carried debt allows (checked by replay).

## Records

Records are JSON: season, attempt, scent debt, tick, season goal/ticks, ticks left, food still needed, pace and required rate per 100 ticks, a `danger` flag, paused flag, wins, campaign total, food stored/left, ants carrying, scent charges left, grade, notice, each food source and ant, and an `app_result` block of kind `completion` with the food stored as the score. `test-web.mjs` checks every tick of three full runs against an independent JavaScript model of the same rules.

## Platforms & Capabilities

Declared in `app.toml` (`id = "ant-colony-sim"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/ant-colony-sim"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`), `roc-stdio` (`stdio/main.roc`)
- **Surface & input mode:** `default_surface = "text"`, `line_mode = false`
- **WebAssembly bundle:** `web/ant-colony-sim-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and emits `{"v":1,"subscribe":["time.tick:200"],"requests":[]}` while a season is live and unpaused, then `{}` when paused or over (57 inline `expect` checks).
- **Living specifications:** conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (`subscribe` tick stream matching `purity = "impure"` and `permissions = ["time.tick"]`).

Build and test from the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/ant-colony-sim/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ant-colony-sim/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ant-colony-sim/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ant-colony-sim/stdio/build.sh
node pkgs/id/apps/ant-colony-sim/test-web.mjs
```

The standalone build scripts emit `program/ant-colony-sim.wasm` and
`web/ant-colony-sim-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
`wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`;
`web/build.sh` also checks `wasm_size_budget`), plus the native
`stdio/ant-colony-sim-stdio` binary (`--target=x64musl`).

## Host ABI & Platform Contracts

`ant-colony-sim` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = false`, `[interfaces.web] mode = "adapter"`, `route = "/ant-colony-sim"`, `wasm_bundle = "web/ant-colony-sim-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program` at `game/Game.roc:52-62`): Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1; bundle `program/ant-colony-sim.wasm`) specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program` at `game/Game.roc:52-62`): Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) targeting the Web Wasm ABI v1 (`web_*`, v1; bundle `web/ant-colony-sim-web.wasm`) specified in [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol) for browser adapter delivery at `/ant-colony-sim`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio_status(Game.program, "ant-colony-sim", summary, status)` via `id-midway-kit`): Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml:22-23`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:648-649`)**: emits `{"v":1,"subscribe":["time.tick:200"],"requests":[]}` while a season is active and unpaused, and `"{}"` when paused or finished, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, and `time.tick:200` subscription contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.
