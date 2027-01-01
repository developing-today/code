# Orbit Arcade

A platform-agnostic Roc deterministic arcade simulation with manual lockstep ticks, idempotent `QueueControls`/`Redeliver` folding, and presentation-only `RenderFrames`.

- Pure game logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/orbit-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

When a host serves Orbit as a shared session, the app manifest advises
WebSocket over polling for prompt tick updates. Its player-driven,
manual lockstep does not declare a fixed tick rate, RTT target, or
minimum carrier tier. The advisory does not change line-mode play.

## How to play

Goal: blast every invader (`T`) before one descends onto your bottom
row (your cannon is `A`; shots are `|`). Danger: the formation shifts
sideways and descends at the wall, faster in later waves, and a `T`
landing on your row overruns you. You have 3 hull: an overrun costs
one hull and rolls your score back to the start of that wave, so a
failed wave cannot be farmed for points. `next` retries the wave
while hull remains; at zero hull the run is lost (`GAME OVER`, with a
grade) and only `reset` starts again. Clearing a wave restores one
hull (up to 3); clearing wave 5 wins the campaign (`VICTORY`, with a
grade) and `next` then plays endless waves. Waves escalate in
invader count, formation pace (every 4 ticks on waves 1–3, every 3
on waves 4–6, every 2 after), and points per hit (10 × wave, capped
at 90). The grade (S/A/B/C/D/F) rewards score, waves, remaining hull
and perfect accuracy, and drops for each hint spent; type `grade`
any time to see it with your accuracy and hints used.

The seed rotates every formation, so openings differ by seed and
cannot simply be memorised. `reset` starts a fresh run with the same
seed setup, preserving the monotonic tick and folded order ids so
old orders cannot be replayed into the new run. Only one shot may be
airborne at a time: firing again is refused (or, in a move+fire
combo, the move happens and the blocked shot is explained). Hints
are limited to 3 per run, give direction only, and lower the grade.
A shot that an invader descends through still hits; a sideways shift
can dodge, so lead a shifting formation. Every outcome and refusal
— hits, misses, wall bumps, blocked shots, descents, illegal input
— is explained in the view message, and illegal input spends no tick.

Plain words or buttons play the whole game — no JSON needed. The view
declares a verbatim state-aware button row, e.g.
`Buttons: [Left] [Right] [Fire] [Left Fire] [Right Fire] [Step] [Hint] [Help]`
while aiming; only commands that can act in the current state are
listed (for example `[Next] [Reset] [Help]` after a clear,
`[Reset] [Help]` at game over, no `Fire` while a shot is airborne,
no `Hint` once hints are spent), so the button deck, text box and
terminal all drive the same commands and button-only play completes
the core loop. Labels are accepted case-insensitively, with aliases
`a`/`d`/`f`/`s`, `shoot`, `wait`, `restart`, `?`, and combos like
`left fire` / `right fire` (move and shoot in one tick). One plain
move/fire is one lockstep tick: it canonicalises to a deterministic
`QueueControls` order (id `pilot-<tick+1>`) for the next tick and
runs that tick, so `LEFT`, `[Left]`, and `a` replay and snapshot
identically. `step` runs the next tick alone, applying any order
already queued for it — a plain move will not steal a tick that
already has queued controls.

## Lockstep protocol (JSON)

The original JSON protocol is unchanged: `QueueControls` queues
`{id, for_tick, steer, fire}` for exactly `tick + 1` (one order per
tick), `Tick` advances monotonically one tick at a time, `Redeliver`
and duplicate orders fold idempotently (`already-folded`), and
`RenderFrames` is presentation-only. `NewWave`/`Next` escalates after
a clear and retries after an overrun while hull remains; `Reset`
restarts the run with the same seed; `Help`/`Hint` mirror the plain
commands. Formation movement is paced by a wave-local clock, so each
wave plays identically whenever it starts. Snapshots stay `v: 1`
with additive `wave`, `wave_tick`, `message`, `seed`, `lives`,
`wave_start_score`, `hints`, `shots_fired`, and `hits` keys (also
reported in records, together with `grade`, `victory`, `game_over`,
and the current `buttons`). Legacy snapshots without the additive
keys restore as wave 1, seed 1, with `wave_tick = tick`, reproducing
the original formation pace. Restore validates that a snapshot is a
reachable state — exact score for the wave and kills, phase/enemy
consistency, unique ids and cells, pending orders for the next tick
only, and hull/hint/accuracy counts a run could actually reach —
and forged or inconsistent snapshots fall back to a fresh run
instead of being clamped into an advantage. Records additionally
report `formation_moves_in` and `danger`.

## Manifest & Transport

`app.toml` declares app ID `orbit` (`name = "Orbit Arcade"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "shooter"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/orbit` (`mode = "adapter"`, `wasm_bundle = "web/orbit-web.wasm"`), `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`[platforms.transport]` declares `latency_class = "interactive"`, `preferred_carriers = ["ws"]`, `degraded_carriers = ["poll"]`, and `degraded_warning = "Polling delays the next visible tick in a shared session; use a WebSocket client for pushed updates."`.

`game/Game.roc:1121` emits the empty `wants` envelope `wants = |_model| "{}"` and `game/Game.roc` includes `96` inline `expect` checks.

## Hosts and Checks

Run these commands from the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/orbit/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/stdio/build.sh
```

- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/orbit.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/orbit-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/orbit-stdio` (`--target=x64musl`); `stdio/main.roc` exposes `records`/`state`, `quit`/`exit`, and forwards all other lines to `Game.program.update`.

## Host ABI & Platform Contracts

Follows the [`roc-world` Host ABI](../../examples/roc-world/ABI.md):

- **`program/main.roc` (`roc-world`):** Binds `../../../examples/roc-world/platform.roc` with `program = Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `game/Game.roc:72`). `layout` (`game/Game.roc:1073`) delegates to `view(model)`, `records` (`game/Game.roc:1080`), `wants = |_model| "{}"` (`game/Game.roc:1121`, matching `app.toml` `purity = "pure"` and `permissions = []`), `snapshot` (`game/Game.roc:1131`), and `restore` (`game/Game.roc:1157`) implement the host ABI hooks. Built by standalone `program/build.sh` to `program/orbit.wasm`.
- **`web/main.roc` (`roc-web-wasm`):** Binds `../../../examples/roc-web-wasm/platform.roc` with `program = Game.program`. Built by standalone `web/build.sh` to `web/orbit-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds `../../../examples/roc-stdio/platform.roc` with a custom `program = { init, update, view }` wrapper over `Game.program` and `../../../examples/roc-world/package.roc`. Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/orbit-stdio`.
- **Screen-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "screen"`, `line_mode = true`, and `[platforms.transport]` (`latency_class = "interactive"`, `preferred_carriers = ["ws"]`, `degraded_carriers = ["poll"]`).
- **Repo-root verification commands (`96` inline `expect` checks in `game/Game.roc`):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/orbit/game/main.roc`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/orbit/stdio/build.sh`

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`c9c14a1c33ab`) on `2026-12-30T20:10:58Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "orbit"`, `name = "Orbit Arcade"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "shooter"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/orbit"`, `wasm_bundle = "web/orbit-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `[platforms.transport]` (`latency_class = "interactive"`, `preferred_carriers = ["ws"]`, `degraded_carriers = ["poll"]`).
  - [`game/Game.roc`](game/Game.roc) exports `program` (`game/Game.roc:72`), implements `wants = |_model| "{}"` (`game/Game.roc:1120-1121`), and contains `96` inline `expect` assertions (`game/Game.roc:1469-1675`); zero code-level manifest drift observed.
