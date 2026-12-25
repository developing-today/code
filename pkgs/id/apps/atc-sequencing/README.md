# Tower Control

A deterministic single-runway air-traffic sequencing puzzle written in Roc, played over three escalating shifts. Plane schedules are seeded; each `time.tick` advances fuel burn by one fixed step, and the clock speeds up every shift. Assign one aircraft to the runway, hold others in the pattern, and respect the two-tick runway separation (`runway_free = ticks + 2`). Land every plane in a shift to bank its bonus and move to the next, busier schedule; clear shift 3 to win, then press `n` for the endless tower: shift 4+ on the tight schedule with a faster clock and growing bonus. No real-world air-traffic data or wall clock is used by the simulation.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `atc-sequencing` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/atc-sequencing"`
- **WASM bundle:** `web/atc-sequencing-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Runtime `wants` (`game/Game.roc`):** emits `{"v":1,"subscribe":["time.tick:1000"],"requests":[]}` on shift 1 while `outcome == "in_progress"`, with the tick period dropping to `800` ms on shift 2 and `600` ms on shift 3; emits `{"v":1,"subscribe":[],"requests":[]}` once `"won"` or `"lost"`.

## Schedules & Scoring

Seeds are normalized modulo `100` (`0..99`), and `s = seed % 3` shifts every fuel deadline in a shift by the same amount, so the landing order a schedule demands never changes with the seed. Each shift starts at tick 0 with a clear runway; score and the event tape carry over between shifts.

**Shift 1** — three planes, tick every 1000 ms:

| Plane | Arrival Tick | Fuel Deadline |
| ----- | ------------ | ------------- |
| `a`   | `1`          | `6 + s`       |
| `b`   | `0`          | `2 + s`       |
| `c`   | `2`          | `8 + s`       |

**Shift 2** — five planes with more slack, tick every 800 ms:

| Plane | Arrival Tick | Fuel Deadline |
| ----- | ------------ | ------------- |
| `a`   | `2`          | `9 + s`       |
| `b`   | `0`          | `3 + s`       |
| `c`   | `4`          | `11 + s`      |
| `d`   | `1`          | `5 + s`       |
| `e`   | `6`          | `13 + s`      |

**Shift 3** — seven planes on tight fuel, tick every 600 ms:

| Plane | Arrival Tick | Fuel Deadline |
| ----- | ------------ | ------------- |
| `a`   | `3`          | `6 + s`       |
| `b`   | `0`          | `2 + s`       |
| `c`   | `7`          | `10 + s`      |
| `d`   | `1`          | `4 + s`       |
| `e`   | `9`          | `12 + s`      |
| `f`   | `5`          | `8 + s`       |
| `g`   | `11`         | `14 + s`      |

Landing an arrived plane when `ticks >= runway_free` and `ticks < plane.fuel` awards `plane.fuel - ticks` points and locks the runway until `ticks + 2`. A **close call** — landing with two or fewer ticks of fuel to spare (`plane.fuel - ticks <= 2`, shown with a `!!` urgent marker in the view while the plane is waiting) — earns 5 extra points. Landing the last plane of a shift adds a shift bonus of `25 * shift` (25 / 50 / 75 points); the final shift's 75-point bonus is awarded too, as the game is won. If any unlanded plane reaches `ticks >= plane.fuel` on a tick, the run ends with `outcome = "lost"`.

The view header reads `TOWER CONTROL  Shift <w>/3`, followed by tick, score, and landed count (`Landed x/y`), one row per plane (`b  ARRIVES 0  FUEL 2`, with ` !! ` appended when that plane is arrived, unlanded, and within two ticks of running dry), the runway status, and a controls/result line.

## Controls

Commands are lowercase and case-sensitive (`update` in `game/Game.roc`):

- `a`–`g`: assign the matching plane to land (requires `player > 0`, plane arrived, runway clear, and fuel remaining; letters beyond the current shift's roster, e.g. `h`, are ignored).
- `p` / `P` / `pause`: toggle pause/resume during active play (requires `player > 0`; freezes ticks, host `time.tick`, and landings, and clears the `time.tick` subscription while paused).
- `tick` or host JSON `{"cap":"time.tick"}`: advance the simulation clock by one tick (accepted for any player ID, including host `0`; ignored while paused).
- `reset`: restart shift 1 with the same normalized seed (`player > 0`).
- `records` _(stdio)_: toggle JSON `records` export view (`stdio/main.roc`).

## Export & Snapshot Formats

- **`records` JSON:** emits `ticks`, `wave` (the current shift, 1–3), `landed`, `score`, and `app_result` (`app_id: "atc-sequencing"`, `result_kind: "completion"`, `players: ["tower"]`, `outcome`, `score`, `summary` — the summary names the shift, e.g. `Tower Control shift 3/3 won / 7 arrivals / 235 points`).
- **Snapshot (`A1<seed><tape>[P]`):** 4 to 80 UTF-8 bytes (81 with optional trailing `P` when paused) consisting of `A1`, a two-digit zero-padded seed (`00`–`99`), and the accepted event tape (`a`–`g` for landings, `.` for ticks — e.g. `A100b..a`, or `A100b..aP` when paused). The tape runs continuously across all three shifts. `restore` replays the tape from `init(seed)` and requires canonical round-trip equality (`snapshot(resumed) == text`), falling back to `init(0)` on malformed input. Legacy snapshots from the single-shift version still restore: a tape that cleared the old three-plane game now replays into the start of shift 2 instead of a win.

The seed-zero campaign lands `b..a..c` on shift 1 (40 points with the close-call and shift bonuses), `b..d..a..c..e` on shift 2 (111 cumulative), and `b..d..a..f..c..e..g` on shift 3 — every shift-3 landing a close call — for 235 points and the win. `game/Game.roc` verifies each shift transition and replay after a mid-game save/restore.

## Test

`game/Game.roc` includes 25 `expect` tests covering the three shift schedules and transitions, close-call and shift-bonus scoring, the full seed-zero campaign, per-shift tick speeds in `wants`, the urgent marker, win/loss states (including idling out of fuel on shift 2), `records`, and `A1` snapshot/restore round-trips.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/stdio/build.sh
```
