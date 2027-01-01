# Dockyard Dash

Race a tugboat up its channel and bring the entire tow to the dock marked `=`. The uppercase letters are the tugs and the lowercase letters are the barges. A bow reaching the dock alone leaves one row to go. If both barges dock on the same tick the race is a draw. Every view carries `GOAL:` and `DANGER:` lines plus one verbatim `Buttons:` row whose bracketed labels are exact commands for the current state.

Play **solo** against the CPU tug, or **launch** a two-player race on parallel channels on one screen. The CPU sails a clean line and will dock if you dawdle, so beating it means winching the tow through the pile fields and spending bursts on clean water. The seed deals one of five rotations of the pile field, so the channel changes from race to race and no single memorised line keeps working.

Docking (a win, or a draw you docked in) unlocks **next**: the level rises, the course rotates, the tide clock quickens, the CPU starts bursting sooner, and at the top level each crew starts with a single burst. Losing, resetting or rematching keeps the current level and course — levels are earned, never farmed, and reset cannot reroll the seed's channel.

| Skipper | Launch or straight ahead | Turn left / right | Winch | Burst |
| ------- | ------------------------ | ----------------- | ----- | ----- |
| A       | w                        | a / d             | s     | x     |
| B       | i                        | j / l             | k     | m     |

Either launch key starts both tugs in two-player mode; **c** starts solo. Both crews choose their next move before the clock advances. Each tug goes one row forward and can turn one lane. Steering returns to straight after moving. The straight key cancels queued commands, and pressing a queued turn, winch or burst again toggles just that piece back off.

Keys, the declared `Buttons:` row in the view (`[solo] [launch]`, then `[left] [right] [straight] [winch] [burst] [reset]`, or `[a-left]`…/`[b-left]`… in two-player, with `[next]` added after a docking finish), and typed text commands all take the same path. Words steer A — **left**, **right**, **straight**, **winch**, **burst** — and B takes the same words with a `b-` prefix (**b-left**, **b-winch**, …) so two skippers sharing one text box never fight over a command. Case and spaces don't matter: `SOLO`, `Left` and `a left` all work. **reset** (or **rematch**) re-moors at the same level and course at any time, and at the finish line **solo**/**launch** start the rematch directly while **next** levels up when it is offered. Anything else — junk, extra arguments, B commands in solo, a burst with none in hand, commands that do nothing in the current state — is a loud `ERROR:` notice with zero change to the race.

- The barge trails one row behind. It swings toward the outside of a turn by up to one lane, then follows the tug as you straighten out.
- A winch (`~`) pulls the barge into the tug's previous spot. A burst (`+`) adds a second straight step. Each crew normally has two bursts, and a burst is only spent when its second step actually happens — bursting into a snag or into the dock row keeps it in hand. You can combine a turn with either action. If you queue both actions, the last one wins.
- Clipping a wall or a piling (`#`) with either end stops the move and costs the following tick. The panel and status line show **tow** or **hull** during recovery, who leads, and how many rows are left. You can queue your next move while stuck. A piling hit by the tug cannot immediately catch the trailing barge.
- The tide quickens as the leader nears the dock: the clock drops from 600ms to 480ms and then 360ms, and each level shaves a further 60ms (240ms floor), so the endgame is steered under real time pressure.
- Score is shown live: 100 a row, 5 a burst still in hand, −80 a snag, plus a docking bonus that shrinks 10 a tick, so dawdling cleanly can never outscore a fast clean docking. The grade runs S (reserved for the fastest clean docking) through A, B, C, D and E down to F, and is shown at every finish, win, draw or loss.

Local multiplayer uses one shared input stream. Clock hosts receive a request for `time.tick:600` during a race, tightening as the leader advances and the level rises. Line hosts can send **tick** manually. Send **reset** to re-moor and race the same channel again.

The `D1` save holds both pending commands and a bounded history of paired inputs; score, grade and tide pace are derived from that state. A `|LC|` level/course suffix is appended only when either is nonzero, and a trailing `!` only while the `ERROR:` notice shows, so legacy saves restore byte-identically and every reachable state — noticed or not — round-trips exactly. Restore replays the tape and accepts only states real play can reach (no solo tape the CPU would not have sailed, no queued helm past the finish). Records include each barge's progress out of 14, collision counts, elapsed ticks, mode (`moored`/`solo`/`2p`), both scores and grades, level, course and the match outcome.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `dockyard-dash` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/dockyard-dash`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/dockyard-dash-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`, `game/Game.roc:500-506`, [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and emits `{"v":1,"subscribe":["time.tick:600"],"requests":[]}` while racing at the first level (tightening to `time.tick:480` and `time.tick:360` as the leader advances, and 60ms faster per level down to a 240ms floor), and `{}` while moored (`m.a.helm == 64`) or after the race ends (`over(m)`) (78 inline `expect` checks at `game/Game.roc:637-845`).
- **Host ABI bindings:** `program/main.roc` (`Game.program`) binds `../../../examples/roc-world/platform.roc` (16 `plaza_*` Wasm32 symbols + linear `memory`, Plaza guest ABI v1 in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)); `web/main.roc` (`Game.program`) binds `../../../examples/roc-web-wasm/platform.roc` (import-free Wasm32 module with 14 `web_*` symbols in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` (`Inspect.stdio(Game.program)`) wraps `Game.program` via `id-midway-kit` for [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)); `wants` conforms to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and the [capability protocol](../../examples/roc-world/ABI.md#capability-protocol) (`time.tick` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`.

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/dockyard-dash/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dockyard-dash/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dockyard-dash/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dockyard-dash/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dockyard-dash/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dockyard-dash/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dockyard-dash/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app dockyard-dash
```

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (849 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `dd8dee0c0386` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "dockyard-dash"`, `name = "Dockyard Dash"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/dockyard-dash"`.
- **Platforms & bundle:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/dockyard-dash-web.wasm"`.
- **Purity, capabilities & source anchors:** `purity = "impure"` and `permissions = ["time.tick"]` match `wants` (`game/Game.roc:500-506`, emitting `{"v":1,"subscribe":["time.tick:${pace}"],"requests":[]}` while active and `"{}"` when moored or over), with `Game.program` (`39`), `layout` (`497-498`), `records` (`508-521`, emitting `"app_id":"dockyard-dash"`), `snapshot` (`548`), `restore` (`569`), and `78` inline `expect` checks (`637-845`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app dockyard-dash` alongside `roc test pkgs/id/apps/dockyard-dash/game/main.roc`.
