# Missile Command

A real-time arcade defence of six cities (`C`) and three silos (`A`) on the ground row of a 25 by 14 sky. Warheads (`v`) fall from the top toward a city or silo, and you stop them with interceptors.

**Goal:** keep at least one city alive through wave 5. Move the crosshair (`+`) with W, A, S and D (arrow keys, capitals and words like `up` work too) and launch from the left, middle or right silo with J, K or L, or from the nearest silo with stock with F (or Space). Q, E, Z and C leap five cells diagonally. G / `[Track]` snaps the crosshair to a lead point under the lowest warhead, but it is not a free oracle: at most three tracks per wave (refilled when a wave clears), 10 points each, taken on credit against future earnings when the score cannot cover it — the header shows tracks left and any track debt. The view declares a state-aware button row beginning `Buttons:` — while playing it offers aiming, leaping, each silo's fire (`[FireLeft]` / `[FireMiddle]` / `[FireRight]`) plus `[Fire]`, `[Track]`, `[Tick]` once started, `[Pause]`, `[Help]`, `[Restart]` and `[Next]`; paused it offers `[Resume] [Help] [Restart] [Next]`, and after a win or loss `[Restart] [Next] [Help]`. Every label is a command the parser accepts verbatim in that state, and every alias canonicalises to the same tape token, so snapshots and replays are unchanged. R / `[Restart]` replays the seed; N / `[Next]` starts seed + 1 (wrapping after 89); both preserve whether help is open. Unknown commands and unavailable actions (firing a destroyed or empty silo, tracking with nothing to track or no tracks left, acting while paused or after the game ends) change no tape, score, ammo or board state, but say so loudly on the notice line instead of failing silently. Each interceptor (`^`) flies two cells a beat and bursts where the crosshair stood. Its cloud (`*`) grows from radius 1 to 2 and back over four beats. Every warhead caught in a cloud is destroyed for 25 points and bursts in a smaller cloud of its own for two beats, so one well-placed shot can set off a chain — lead each warhead and burst where it will be.

| Wave | Warheads | Launch gap | Fall speed      |
| ---: | -------: | ---------: | --------------- |
|    1 |        8 |    7 beats | 1 row / 4 beats |
|    2 |       10 |    6 beats | 1 row / 3 beats |
|    3 |       12 |    5 beats | 1 row / 2 beats |
|    4 |       14 |    4 beats | 1 row / 2 beats |
|    5 |       16 |    3 beats | 1 row / 2 beats |

From the second wave about one warhead in four is a MIRV (`V`). On row 5 it splits, sending two more warheads at targets of their own; the notice line warns while one is in the sky. A warhead that lands destroys the city or silo it was aimed at — the notice announces the loss and how many cities remain — and a destroyed silo loses its stock for the rest of the wave. Warheads about to land raise a `DANGER` warning, and empty silos warn that there is nothing left to fire.

A wave ends when the sky is clear: each surviving city scores 100 and each unspent interceptor 5 (the notice previews that bonus live), then the silos are rebuilt and restocked with 10 each and tracks refill to three. Losing every city ends the game; surviving the fifth wave wins. Either way, `[Next]` starts the next seed and `[Restart]` replays the same one. The view always shows the seed, a `Goal:` line and a grade line — the grade you would get if the sky cleared now, or the final grade at the end (S 4500+, A 3500+, B 2500+, C 1500+, D 750+, F below).

Where each warhead starts, what it aims at, which ones split and where their children go all come from one stream seeded by the run, so the same seed and keys always replay the same game. The first key starts the beat, one every 200 ms; `p`/`pause`/`resume` toggles pause, `help`/`?` toggles controls help, and in the terminal, enter `tick` for one beat. Saves replay at most 8,000 inputs, beats included (`MC2` preserves paused state without altering the tape; track charges and debt are rebuilt from the tape). The snapshot format is unchanged, so a legacy save whose tape is still legal play restores to byte-identical snapshot text; a forged tape padded with refused inputs (extra fires, tracks or junk) or over the input budget is rejected to a fresh seed 0. The transient notice line is not saved.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/missile-command/app.toml` (`id = "missile-command"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/missile-command"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/missile-command-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` emits `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 200)` for `time.tick:200`)
- **Entrypoints & tests:** `program/` (`Game.program`), `web/` (`Game.program`), `stdio/` (`Inspect.stdio(Game.program)` via `id-midway-kit`), `test-web.mjs`, and `game/Game.roc` (31 inline `expect` checks via `roc test pkgs/id/apps/missile-command/game/main.roc`)

## Hosts and Checks

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/missile-command/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/missile-command/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/missile-command/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/missile-command/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/missile-command/test-web.mjs
```

- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`, producing `program/missile-command.wasm` (`roc-world`, `--target=wasm32 --wasm-memory=8454144`), `web/missile-command-web.wasm` (`roc-web-wasm`, `--target=wasm32 --wasm-memory=8454144`), and `stdio/missile-command-stdio` (`roc-stdio`, `--target=x64musl`).
- `node test-web.mjs` (run after `bash web/build.sh`) instantiates `web/missile-command-web.wasm` via `pkgs/id/examples/roc-web-wasm/web/runtime.mjs` and replays the seed-5 route from `game/Game.roc`, verifying snapshot round-trips, refused-input handling, the state-aware `Buttons:` row, grade line, and `14x25` sky.

## Host ABI & Platform Contracts

`missile-command` targets three Roc platform hosts declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/missile-command"`, `wasm_bundle = "web/missile-command-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for in-process native/host execution.
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/missile-command`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via `id-midway-kit`): Bridges the shared `Game.program` contract to line-mode stdio inspection and CLI play.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:466-467`)**: conforms to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 200)` requests `time.tick:200` only while a session is active (`m.path != ""`), in progress (`m.phase == "in_progress"`), and unpaused (`!m.paused`).
- **Audit status**: Manifest permissions and `wants` emissions match across `app.toml` and Roc bindings with zero runtime ABI drift observed.
