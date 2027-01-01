# Comet Rally

Race two computer pilots to the end of six sectors. The road scrolls toward you one turn at a time. Ghosts A and B share the course but never obstruct you. When they overlap a gate, debris or a charger, the track symbol takes precedence. The distance display always shows all three positions.

**Goal: reach row 48 before Amber (A) and Blue (B).** The view header shows your sector (1-6), score and grade; a `Notice:` line reports every gate, charge, impact, boost and danger, and the goal line always names the next gate lane.

Buttons: [Shift L] [Shift R] [Steer L] [Steer R] [Go] [Brake] [Boost] [Step] [Skill] [Pause] [Hint] [Help] [Retry] [Reset] [Trace] [Graph] — after a finish the row becomes [Next] [Retry] [Reset] [Hint] [Trace] [Graph] [Help], and while paused [Resume] [Hint] [Retry] [Reset] [Help]. Every label parses verbatim as a text command: brackets, spaces and case are ignored, so `[Boost]`, `BOOST` and `boost` are the same command in the text box and the Quake terminal. Word/arrow aliases: `up`/`forward`/`cruise`/`step` = Go, `down`/`slow` = Brake, `turbo` = Boost, `left`/`right`/`shift left`/`shift right` = Shift L/R, `steer left`/`steer right` = Steer L/R, `skill`/`difficulty`, `pause`/`resume` (also `p pause`/`p resume`), `hint`/`tip`, `help`/`?`/`commands`, `retry`/`restart`, `reset`/`new game`, `next`/`mirror` (after a finish), `trace`/`replay`, `graph`. Unknown words, boosting with no charge, shifting at the track edge, changing skill mid-race and pressing Next early all answer with an explanatory notice instead of doing nothing.

Q/E (Shift L/R) change lane for free without advancing. A/D (Steer L/R) change lanes and advance two rows. W (Go/Step) advances two without steering. S (Brake) advances one row. X (Boost) spends a charge to advance four rows. Every intermediate cell counts. Pass through the star (*) in each wall (rows 4/12/20/28/36/44) and stay in its lane for two more rows to collect the recharge (+). Hold up to two charges. Debris (#) drains all power and damages your hull. Three impacts end the race. A tie at the line goes to the player. `[Hint]` names the exact next move: which way to shift, the gate lane and wall row, or when to boost.

Press V / [Skill] before your first move (free shifts first are fine) to cycle Normal -> Hard -> Easy; the pre-race view line shows the current skill. On Easy the rivals sometimes brake. On Normal they boost on alternating sectors. On Hard they boost through five of the six sectors, so the back half of the course is the escalation: rival pace and gate pay both rise sector by sector. Start on either of two mirrored tracks depending on the seed; [Next] after a finish starts the mirror track keeping skill and ghost attempts.

Earn five points per row, and gates pay more the later they come: 50, 60, 70, 80, 90, then 100 points (450 for a clean sweep). A win adds 100 plus one point per unused turn out of 48 and 20 per remaining hull segment. Grades: **S** for a clean win in 18 turns or fewer, **A** for a win scoring 700+, **B** for any other win, **C**/**D**/**E** for a loss reaching row 40/24/below. The grade shows in the view header and in `records` as `"grade"`. Saves keep the legacy `CR1` format — seed, difficulty and the accepted-move tape (plus a trailing `P` when paused) — and restore replays the tape, so gate points and notices are re-derived exactly; transient notices (hint/unknown/retry) are not saved.

Your first move starts the race. The pilots keep moving and your craft cruises straight between inputs. Use [Pause] to stop the clock, [Resume] to restart it, or [Step]/`step` to advance one beat yourself. In the terminal, enter `tick` for one idle beat once the race is running.

## Replay overlay and ID-graph export

[`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "impure"` and `permissions = ["time.tick", "graph", "graph.read"]`.

| Command | Action                                                                                                 |
| ------- | ------------------------------------------------------------------------------------------------------ |
| `retry` | Archive the current driver attempt into the overlay timeline and restart the same seed and difficulty  |
| `trace` | Toggle `id.replay-overlay/v1` JSON export compatible with `pkgs/id-explorer/player/replay-overlay.mjs` |
| `graph` | Toggle ID-graph `{"operations":[...]}` export produced by `Graph.plan`                                 |

`reset` restarts the same seed/track keeping the chosen skill; `retry` does the same but archives the attempt (above), and `next` after a finish starts the mirror track. `hint` only sets the notice line; it never advances the race.
`records` preserves all existing fields (including `app_result`) and adds:

- `replay_trace`: `id.replay-overlay/v1` multi-attempt timeline containing prior driver attempts plus current `p1`, `amber`, and `blue` racer trajectories with `(tick=turn, x=lane, y=row, state)` frames and failure markers (`cause: "hull_cracked" | "outpaced" | "in_progress"`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`.

## Host ABI & Platform Contracts

[`app.toml`](app.toml) declares the runtime contract for `comet-rally` (`id = "comet-rally"`, `name = "Comet Rally"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/comet-rally"`):

- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/comet-rally-web.wasm`
- **Source & WANTS contract:** `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]` ([`app.toml`](app.toml), `app.toml:22-23`); [`game/Game.roc`](game/Game.roc) (51 inline `expect` checks) defines `wants` at `game/Game.roc:40-44` via `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress" and !m.paused, ms)` with `ms = 720` on Easy (`difficulty == 1`), `540` on Normal (`difficulty == 2`), and `420` on Hard (`difficulty == 3`), subscribing only to `time.tick` (the declared `"graph"` and `"graph.read"` permissions are not currently requested via `wants`; graph operations are emitted in `records` via `Graph.plan`), conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md#capability-protocol) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program` at `game/Game.roc:24-34`, 16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1` in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md))
  - `web/main.roc` (`roc-web-wasm`, bundle `web/comet-rally-web.wasm`): binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, 14 `web_*` exports + `memory`, `web_abi_version() -> 1` in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md))
  - `stdio/main.roc` (`roc-stdio`): binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc), 3-callback `roc_init`/`roc_update`/`roc_view` driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md))

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 51 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/comet-rally/game/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app comet-rally
nix develop ./pkgs/id --command bash pkgs/id/apps/comet-rally/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/comet-rally/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/comet-rally/stdio/build.sh
```

Second pass (lane UB): the declared `[Go] [Brake] [Boost] [Shift L/R]`
buttons and arrow words now drive (`go/brake/boost/shift l/shift r/
left/right/up/down` canonicalise to tape keys); `next` after a finish
starts the mirror track keeping skill and ghost attempts; `reset` keeps
the chosen skill; the hint line names the goal, next gate lane, and
DANGER states (hull critical, rival pulling away).

Third pass (lane VN): every button label now parses verbatim in any
case with or without brackets (`[Shift L]`, `SHIFT RIGHT`, `W`), the
button row is declared as `Buttons: [...]` in every state (including
[Steer L/R], [Step], [Skill], [Pause]/[Resume] and [Hint]), and dead
presses (no-charge boost, edge shift, locked skill, early Next,
unknown words) explain themselves in a `Notice:` line that also
reports gates, charges, impacts and rival danger. Gate pay escalates
50->100 by sector, wins/losses grade S/A/B/C/D/E (header + `records`),
[Hint] gives the exact next move, and skill can still be changed after
free pre-race shifts. The `CR1` snapshot format is unchanged.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` apps are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `10`–`360` min).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
