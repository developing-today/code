# Roc space-invaders world

A single-player Space Invaders world program for `id`, sharing the
platform in `../../examples/roc-world` (slice 4 of #14861, #14938).

A 4x8 alien formation marches across a 40x20 field, drops a row at
each edge, and drops bombs from its bottom row. The player ship moves
along the bottom, fires one bullet at a time, and has three lives.
**Goal: clear wave 5 to win** (Next then runs endless waves); losing
every life — or letting the formation reach the ground row — ends
the game. A status line under the field reports every hit, kill,
bonus, and dead press, and warns about inbound bombs, a low
formation, and your last life; the best score survives resets.

The game advances on the host's `time.tick:500` subscription. Everything is a pure
function of the model and the event: keystrokes and ticks are
journaled like any other world input, and the bomb pattern comes
from a xorshift PRNG carried in the model, so the journal replays a
game exactly. `update` routes host events by their JSON `cap` field
and everything else through `Key.parse`.

Controls: Left/Right arrows, A/D or J/L move **two columns per press**,
Space/Up/F/W/K fires, P pauses/resumes, Enter (or R) starts the next
wave after a clear and retries after a loss. The frame declares its
button row — `[Left] [Right] [Fire] [Pause]` / `[Next] [Reset]` —
for the default-controls deck, and the same words work as text-box or
terminal commands (any case, padded ok; `shoot`, `resume`, `retry`,
`new`, and `help`/`?` too). Unknown commands and presses that cannot
act right now (mid-wave Next, moving while paused, firing while
reloading, bumping the field edge) answer on the status line instead
of failing silently. Clearing a wave pays a `100*wave` bonus and an
extra life (max 5). Challenge escalates: the formation marches faster
as it thins (extra step at ≤16 aliens on odd ticks, ≤8 every tick)
and in later waves (extra step every 4th tick from wave 3, every 2nd
from wave 6), starts one row lower per wave (capped at row 7), and
bombs more often (4-in-12 ticks on wave 1 rising to 8-in-12 from
wave 5) with more bombs in flight (cap 3 rising to 6). A bomb hit
respawns the ship centered with a clear sky.

The frame is data: `view`/`layout` render a `Screen` document, and
the shell paints it in whichever presentation mode the session
negotiated — alternate screen, primary, or low-write text
(#14936/#14937). The game never changes when the mode does.

Records are published as JSON: `{"score":120,"lives":3,
"wave":1,"phase":"playing","aliens_left":17,"ticks":42,
"ship_x":20,"best":120,"msg":"..."}` (plus an `app_result` whose
outcome is `win` on the wave-5 victory, `wave_clear`, `game_over`,
or `in_progress`), so `id world records` and `id world mirror` show
the game state and can replicate it peer-to-peer. Snapshots are the
same model as one JSON object; `restore` reads it back with per-field
defaults and clamps — legacy snapshots without `best`/`msg` restore
with best = score and pause preserved — and reconciles impossible
states (zero aliens mid-play is a wave clear, zero lives or a landed
formation is a loss, an out-of-field bullet is dropped, rng 0 is
reseeded), so a checkpoint it cannot parse restarts sensibly instead
of trapping or softlocking.

## Build

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/space-invaders.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: arrow keys / A/D, Space to fire
```

## Verification + artifact

The `id roc game` workflow (`.github/workflows/id-roc-game.yml`,
#14939; `17 7 * * *` daily 07:17 UTC plus `workflow_dispatch`, 5–180 min
per-job timeouts; see
[doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md))
builds the game with the pinned toolchain, runs the Roc
module tests and inline expects (`roc test game/main.roc` for the 66
expects in `game/Game.roc` and `roc test stdio/main.roc` for the 9
expects in `stdio/main.roc`, 75 total — `program/main.roc` is a thin
entrypoint delegating to `game/Game.roc`), and drives the
built module through the plaza ABI with the same script
(`smoke/drive.mjs`; run it after a build with `smoke/smoke.sh`).
Each green run publishes this directory — including
`program/space-invaders.wasm` — as the `space-invaders-<sha>`
workflow artifact, so other machines pull the binary instead of
rebuilding.

## Standalone browser WASM (`roc-web-wasm`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`),
shared across `program/main.roc` (`roc-world` for `id` CLI/server),
`web/main.roc` (`roc-web-wasm`, `[interfaces.web] mode = "adapter"`, route `/space-invaders`, `web/space-invaders-web.wasm`), and
`stdio/main.roc` (`roc-stdio`, `stdio/build.sh`). `app.toml` (`id = "space-invaders"`, `name = "Space Invaders"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`) also declares
gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` (`default_surface = "screen"`, `line_mode = false`,
`purity = "impure"`, `permissions = ["time.tick"]`; `wants` emits
`{"v":1,"subscribe":["time.tick:500"],"requests":[]}`):

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/space-invaders/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/space-invaders/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/space-invaders/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/space-invaders/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/space-invaders/stdio/build.sh
# Or build and stage space-invaders via the multi-app browser builder (omit the app ID to build all apps):
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-web-wasm/build-apps.sh space-invaders
```

Buttons [Left] [Right] [Fire] [Pause] [Next] [Reset] / text left/right/fire/pause/next/reset/help work (same commands in the text box and the ~ terminal); tick is 500ms.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program` (`game/Game.roc:68`); `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) provides a custom line-oriented `program = { init, update, view }` adapter translating `left`, `right`, `fire`, `tick`, and `next` alongside `records`/`state`, `reset`, and `quit`.
- **Capability declarations:** `app.toml` declares `purity = "impure"` and `permissions = ["time.tick"]`, matching `game/Game.roc:759-766` (`wants` returns `{"v":1,"subscribe":["time.tick:500"],"requests":[]}`, checked by the inline `expect` at `game/Game.roc:1079`).
- **Build scripts & outputs:** `program/build.sh` builds, optimizes, strips, and validates `program/space-invaders.wasm`; `web/build.sh` builds and validates `web/space-invaders-web.wasm` (checked via `wasm_size_budget space-invaders space-invaders-web.wasm`); `stdio/build.sh` builds the native `stdio/space-invaders-stdio` binary.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:58:45Z` / `2026-12-31T02:58:45-06:00` (base commit `9a8b46087cbdbc8a413aa1f911cad5c0e6705d3d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "space-invaders"`, `name = "Space Invaders"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/space-invaders"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, `roc-stdio`), `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/space-invaders-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source parity (`game/Game.roc`, 1,151 lines; 66 inline `expect` checks at `L940-1148`, plus 9 in `stdio/main.roc` at `L80-88`):** `program` (`L68`), `records` (`L732-733`), `wants` (`L759-766`, subscribing to `time.tick:500`, verified at `L1079`), `web/build.sh` emits `space-invaders-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
