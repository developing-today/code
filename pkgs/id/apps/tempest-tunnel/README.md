# Tempest Tunnel (`tempest-tunnel`)

Pure fixed-timestep geometric tunnel-web rim shooter built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26025`).

## Features

- **3 Geometric Web Shapes Across 5 Campaign Waves + Endless Continue:** `CIRCLE` (12 lanes, closed), `SQUARE` (12 lanes, closed), and `V-WING` (9 lanes, open), cycling with deterministic spawn tables per web shape. Clearing web 5 wins; `c`/`continue` deals web 6 and the tunnel keeps escalating (extra life every fifth web, max nine), with kill notices naming each climber down.
- **Lane-Indexed Enemies:** `Flipper` (climbs toward rim and flips into adjacent lanes), `Tanker` (splits into two flippers when destroyed above the rim), and `Spiker` (extends spikes down its lane).
- **Superzapper & Wave Warp:** Fire bolts down lanes (`x`), trigger the per-wave superzapper (`z`) to clear active foes (recharged on wave clear; firing it at an empty web is refused so it is never wasted), and warp forward to the next web on clear.
- **Goal / Danger / Next + Declared Buttons:** Every view ends with `GOAL:` (climbers left, on-web vs inbound), `DANGER:` (rim climber/bolt in your lane, stalking rim climber, last life, inbound spawns), `NEXT:` (contextual suggested move), and a bracket button row whose tokens are real commands in the state shown — e.g. `[a] [d] [x] [z] [tick] [step 5] [p] [v] [h] [reset]` in play (`[z]`/`[x]`/`[v]` omitted when spent/full/locked), `[p] [h] [reset]` paused, `[c] [n] [r] [h] [reset]` won, `[r] [n] [h] [reset]` lost. Deck buttons, the text box, and the terminal all send the same tokens. Rejected input (unknown/empty command, bad `step` count, locked difficulty, frozen paused/endgame commands, full bolt rack, empty zapper) changes only the notice and explains the unlock — it is never silent and never echoes raw input into the snapshot.
- **Difficulty & Engine Limits:** Starts on Normal (`2`, 3 lives); Easy (`1`) grants 4 lives and Hard (`3`) grants 2 lives. Bounded simulation caps: `max_waves = 5`, `max_depth = 8`, `max_bolts = 8`, `max_enemies = 20`, `max_ebolts = 12`, `max_tick = 1000000`, and `max_rng_draws = 1000000000000`.
- **Persistence & Replay:** Pure `wants = |_m| "{}"`, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` on Web 1, `"pinned_permanent"` at Web `>= 2`), and FNV-1a checksum-verified `TT1|...` snapshot/restore envelopes that fail closed to `init(0)`.

## Controls

- `a` / `A` / `j` / `J` / `left` / `Left` / `LEFT` / `move left` and `d` / `D` / `l` / `L` / `right` / `Right` / `RIGHT` / `move right`: Move claw along the rim (wraps on closed webs; on the open V-WING the edge lane answers that there is no wrap).
- `x` / `X` / `f` / `F` / `fire` / `Fire` / `FIRE` / `shoot` / `SHOOT`: Fire a bolt down the current lane (refused with a notice when 8 bolts are already in flight).
- `z` / `Z` / `zap` / `Zap` / `ZAP` / `zapper` / `ZAPPER`: Trigger superzapper (once per wave; refused when empty or when no climbers are on the web, so it is saved).
- `p` / `P` / `pause` / `Pause` / `PAUSE`: Toggle pause/resume during active play (freezes ticks, `step <n>`, movement, firing, zapper, and difficulty changes with a `Paused:` notice; persisted as `phase_c = 3` in `TT1`).
- `c` / `C` / `continue` / `Continue` / `CONTINUE` / `n` / `N` / `next` / `Next` / `NEXT`: After clearing web 5, continue into endless webs. After a loss, `n`/`next` starts the escalating rematch instead. Before either unlocks, these answer with what to do first.
- `r` / `R` / `rematch` / `Rematch` / `REMATCH`: After a win or loss, escalating rematch — fresh seed (`seed + 1`, wrapping at U64 max) and one difficulty step up (capped at Hard), fresh Web 1. During a run it explains that it unlocks at the end.
- `h` / `H` / `help` / `Help` / `HELP` / `?`: Show the goal/controls summary in the notice (any phase; changes nothing else).
- `tick` / `Tick` / `TICK` / `wait` / `WAIT` / `.` / `advance` / `go` / `step <n>` / `Step <n>` / `STEP <n>`: Advance simulation by 1 or `n` fixed ticks (`step <n>` accepts `1 <= n <= 500`; out-of-range or malformed counts are refused with a notice and advance nothing). Movement and firing are free; climbers only advance on ticks.
- `v` / `V` / `diff` / `Diff` / `DIFF` / `difficulty` / `DIFFICULTY`: Cycle difficulty (`2` Normal -> `3` Hard -> `1` Easy -> `2`) before tick 1; afterwards it explains the reset-then-`v` unlock instead of silently doing nothing.
- `reset` / `Reset` / `RESET` / `restart` / `RESTART`: Restart on the current seed and difficulty (the same-setup retry, distinct from the escalating `r` rematch).

### Line-host (`roc-stdio`) Meta-Commands

- `records` / `state`: Print the `id.run/v1` JSON records output.
- `snapshot`: Print the `TT1|...` snapshot string.
- `restore <payload>`: Restore from a `TT1|...` snapshot string (invalid payloads fail closed to `init(0)`).
- `view`: Return to the text board view.
- `quit` / `exit`: Emit `BYE tempest-tunnel`.

## Manifest & Layout (`app.toml`)

- **App:** `id = "tempest-tunnel"`, `name = "Tempest Tunnel"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `mode = "adapter"`, `route = "/tempest-tunnel"`, `wasm_bundle = "web/tempest-tunnel-web.wasm"`.
- **Platforms & capabilities:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_m| "{}"` at `game/Game.roc:311`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); 44 inline `expect` checks).
- **Adapters:** `game/Game.roc` + `game/main.roc` (pure core), `program/main.roc` (`roc-world`), `web/main.roc` + `web/build.sh` (`roc-web-wasm`), `stdio/main.roc` + `stdio/build.sh` (`roc-stdio`).

## Hosts and checks

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tempest-tunnel/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tempest-tunnel/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tempest-tunnel/web/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/tempest-tunnel/test-web.mjs
nix develop ./pkgs/id --command bash pkgs/id/apps/tempest-tunnel/stdio/build.sh
```

## Host ABI & Platform Contracts

`tempest-tunnel` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/tempest-tunnel"`, `wasm_bundle = "web/tempest-tunnel-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution and text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/tempest-tunnel`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio_full(Game.program, "tempest-tunnel")` via `id-midway-kit`): Bridges the shared `Game.program` contract to line-mode stdio inspection and CLI play.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:310-311`)**: `wants = |_m| "{}"` emits an empty capability request object on every state per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.
