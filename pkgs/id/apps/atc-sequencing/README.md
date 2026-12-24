# Tower Control

A deterministic single-runway air-traffic sequencing puzzle written in Roc. Plane schedules are seeded; each `time.tick` advances fuel burn by one fixed step. Assign one aircraft to the runway, hold others in the pattern, and respect the two-tick runway separation (`runway_free = ticks + 2`). No real-world air-traffic data or wall clock is used by the simulation.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `atc-sequencing` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/atc-sequencing"`
- **WASM bundle:** `web/atc-sequencing-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Runtime `wants` (`game/Game.roc`):** emits `{"v":1,"subscribe":["time.tick:1000"],"requests":[]}` while `outcome == "in_progress"`, and `{"v":1,"subscribe":[],"requests":[]}` once `"won"` or `"lost"`.

## Schedule & Scoring

Seeds are normalized modulo `100` (`0..99`). Each run spawns three aircraft:

| Plane | Arrival Tick | Initial Fuel Deadline |
| ----- | ------------ | --------------------- |
| `a`   | `1`          | `6 + (seed % 3)`      |
| `b`   | `0`          | `2 + (seed % 3)`      |
| `c`   | `2`          | `8 + (seed % 3)`      |

Landing an arrived plane when `ticks >= runway_free` and `ticks < plane.fuel` awards `plane.fuel - ticks` points and locks the runway until `ticks + 2`. If any unlanded plane reaches `ticks >= plane.fuel` on a tick, the run ends with `outcome = "lost"`.

## Controls

Commands are lowercase and case-sensitive (`update` in `game/Game.roc`):

- `a`, `b`, `c`: assign the matching plane to land (requires `player > 0`, plane arrived, runway clear, and fuel remaining).
- `tick` or host JSON `{"cap":"time.tick"}`: advance the simulation clock by one tick (accepted for any player ID, including host `0`).
- `reset`: restart the same normalized seed (`player > 0`).
- `records` _(stdio)_: toggle JSON `records` export view (`stdio/main.roc`).

## Export & Snapshot Formats

- **`records` JSON:** emits `ticks`, `landed`, `score`, and `app_result` (`app_id: "atc-sequencing"`, `result_kind: "completion"`, `players: ["tower"]`, `outcome`, `score`, `summary`).
- **Snapshot (`A1<seed><tape>`):** 4 to 64 UTF-8 bytes consisting of `A1`, a two-digit zero-padded seed (`00`–`99`), and the accepted event tape (`a`/`b`/`c` for landings, `.` for ticks — e.g. `A100b..a`). `restore` replays the tape from `init(seed)` and requires canonical round-trip equality (`snapshot(resumed) == text`), falling back to `init(0)` on malformed input.

The seed-zero solution lands `b` at tick 0, `a` at tick 2, and `c` at tick 4 (`10` points), and `game/Game.roc` verifies replay after a mid-game save/restore.

## Test

`game/Game.roc` includes 13 `expect` tests covering scheduling, tick/capability decoding, win/loss states, `wants`, `records`, and `A1` snapshot/restore round-trips.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/stdio/build.sh
```
