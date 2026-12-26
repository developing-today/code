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
row (your cannon is `A`; shots are `|`). Clearing a wave wins it.
`next` then starts a harder wave — more invaders, a second rank, then a
low front rank, a faster formation (every 4 ticks on waves 1–3, every 3
on waves 4–5, every 2 after), and richer hits (10 points × wave, capped
at 90) — keeping your score and tick. If an invader lands on your row
you are overrun and lose the wave: `next` retries the same wave,
`reset` starts a fresh run at wave 1. The view shows the goal, live
score/wave/tick, when the formation next moves, a `DANGER` warning when
an invader is low (including the tick it would descend onto you), and
a message explaining every outcome and refusal.

Plain words or buttons play the whole game — no JSON needed. The view
declares the button row
`[Left] [Right] [Fire] [Step] [Hint] [Next] [Reset] [Help]`;
labels are accepted case-insensitively, with aliases `a`/`d`/`f`/`s`,
`shoot`, `wait`, `restart`, `?`, and combos like `left fire` /
`right fire` (move and shoot in one tick). Unknown or illegal input is
refused with an explanatory message and spends no tick; `hint`
suggests a move toward the lowest invader. One plain move/fire is one
lockstep tick: it canonicalises to a deterministic `QueueControls`
order (id `pilot-<tick+1>`) for the next tick and runs that tick, so
`LEFT`, `[Left]`, and `a` replay and snapshot identically. `step` runs
the next tick alone, applying any order already queued for it — a
plain move will not steal a tick that already has queued controls.

## Lockstep protocol (JSON)

The original JSON protocol is unchanged: `QueueControls` queues
`{id, for_tick, steer, fire}` for exactly `tick + 1` (one order per
tick), `Tick` advances monotonically one tick at a time, `Redeliver`
and duplicate orders fold idempotently (`already-folded`), and
`RenderFrames` is presentation-only. `NewWave`/`Next` escalates after
a clear and retries after an overrun; `Reset` restarts the run;
`Help`/`Hint` mirror the plain commands. Formation movement is paced
by a wave-local clock, so each wave plays identically whenever it
starts. Snapshots stay `v: 1` with additive `wave`, `wave_tick`, and
`message` keys (also added to records); legacy snapshots without them
restore as wave 1 with `wave_tick = tick`, reproducing the original
formation pace. Records additionally report `formation_moves_in` and
`danger`.

## Manifest & Transport

`app.toml` declares app ID `orbit` (`name = "Orbit Arcade"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/orbit` (`mode = "adapter"`, `wasm_bundle = "web/orbit-web.wasm"`), `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`[platforms.transport]` declares `latency_class = "interactive"`, `preferred_carriers = ["ws"]`, `degraded_carriers = ["poll"]`, and `degraded_warning = "Polling delays the next visible tick in a shared session; use a WebSocket client for pushed updates."`.

`game/Game.roc` emits the empty `wants` envelope `"{}"` and includes 40 inline `expect` checks.

## Hosts and Checks

Run these commands in the pinned ID build environment on a Fleet runner from `pkgs/id/apps/orbit/`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/orbit.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/orbit-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/orbit-stdio` (`--target=x64musl`); `stdio/main.roc` exposes `records`/`state`, `quit`/`exit`, and forwards all other lines to `Game.program.update`.
