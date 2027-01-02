# Tower Control

A deterministic single-runway air-traffic sequencing puzzle written in Roc, played over three escalating shifts and then an endless tower. Plane schedules are seeded; each `time.tick` advances fuel burn by one fixed step, and the clock speeds up every shift. Assign one aircraft to the runway, hold others in the pattern, and respect the two-tick runway separation (`runway_free = ticks + 2`). Land every plane in a shift to bank its bonus and move to the next, busier schedule; clear shift 3 to win, then press `n` for the endless tower: shift 4+ on the tight seven-plane schedule with a faster clock, a growing bonus, and the schedule slots rotated among the plane letters by seed and shift number, so a memorised letter sequence stops working. Any shift can be retried with `retry`, but the score reverts to what it was when the shift began. No real-world air-traffic data or wall clock is used by the simulation.

## Manifest & Capabilities (`app.toml`)

- **App ID / Name / Version:** `atc-sequencing` (`Tower Control`, `0.1.0`)
- **Genres:** `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/atc-sequencing"`
- **WASM bundle:** `web/atc-sequencing-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Runtime `wants` (`game/Game.roc`):** emits `{"v":1,"subscribe":["time.tick:1000"],"requests":[]}` on shift 1 while `outcome == "in_progress"`, with the tick period dropping to `800` ms on shift 2, `600` ms on shift 3, and 50 ms less per endless shift down to a `300` ms floor; emits `{}` once `"won"`, `"lost"`, or paused.

## Schedules & Scoring

Seeds are normalized modulo `100` (`0..99`), and `s = seed % 3` shifts every fuel deadline in a shift by the same amount, so the landing order a campaign shift demands never changes with the seed — only the slack does. Each shift starts at tick 0 with a clear runway; score and the event tape carry over between shifts, and the score/tape at the start of the current shift are kept as the retry checkpoint.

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

**Endless shifts (4+)** reuse the shift-3 arrival/fuel slots, but rotate which letter flies which slot by `(seed + shift - 4) % 7` (shift 4 on seed 0 is unrotated), and the clock keeps speeding up. The shift bonus keeps growing with the shift number, but the schedule stays the tight seven-plane one — endless shifts never fall back to an easier roster.

Landing an arrived plane when `ticks >= runway_free` and `ticks < plane.fuel` awards `plane.fuel - ticks` points and locks the runway until `ticks + 2`. A **close call** — landing with two or fewer ticks of fuel to spare (`plane.fuel - ticks <= 2`, shown with a `!!` urgent marker in the view while the plane is waiting) — earns 5 extra points, so shaving a landing closer to the deadline pays, at the risk of running dry. Landing the last plane of a shift adds a shift bonus of `25 * shift` (25 / 50 / 75 points in the campaign, more in the endless tower); the final campaign shift's 75-point bonus is awarded too, as the game is won. If any unlanded plane reaches `ticks >= plane.fuel` on a tick, the run ends with `outcome = "lost"`.

At completion the view and `records` show a grade. A win is graded on score (`S` at 230+, then `A`/`B`/`C`/`D` at 210/190/170); a loss is graded on how far the tower got (`F` on shifts 1–2, `D` on shift 3, and `B`/`A`/`S` for losing on endless shift 4/5/6+).

The view header reads `TOWER CONTROL  Shift <w>/3` (or `Shift <w> endless`), followed by tick, score, and landed count (`Landed x/y`), a `GOAL:` line naming the current objective, one row per plane (`b  ARRIVES 0  FUEL 2`, with `!!` appended when that plane is arrived, unlanded, and within two ticks of running dry), the runway status, a `DANGER:` warning when a plane has two or fewer ticks of fuel left — or cannot reach the runway before its fuel runs out at all — any refusal notice, a state-aware `Buttons:` row, and a help line. The `Buttons:` row lists only commands that work right now, typed exactly as shown: the letters of planes that can actually land this tick, plus `tick`, `pause`, `retry`, `reset`, and `help` during play; `pause`/`retry`/`reset`/`help` while paused; `n`/`retry`/`reset`/`help` after a win; and `retry`/`reset`/`help` after a loss.

## Controls

Commands are canonicalised before anything is recorded: case-insensitive, surrounding whitespace ignored, one pair of surrounding brackets stripped, and aliases accepted — so `B`, `[b]`, `land b`, and `b` are the same command, and only the canonical form ever reaches the event tape. Every refused command (unknown, empty, extra words, mistimed, off-roster, or after the game has ended) is answered with an explanatory `Notice:` line and consumes nothing: no tick, no tape entry, no score change.

- `a`–`g` (also `land <letter>`, `assign <letter>`, `clear <letter>`): assign the matching plane to land (requires `player > 0`, plane arrived, runway clear, and fuel remaining; letters beyond the current shift's roster are refused with a notice naming the roster).
- `p` / `pause`: toggle pause/resume during active play (requires `player > 0`; freezes ticks, host `time.tick`, and landings, and clears the `time.tick` subscription while paused). `resume` unpauses and is refused with a notice when the clock is already running.
- `tick` / `wait` / `step` / `.`, or host JSON `{"cap":"time.tick"}`: advance the simulation clock by one tick (host ticks are accepted for any player ID, including host `0`, and ignored while paused or after the game ends; a typed `tick` in those states is refused with a notice).
- `retry` / `r`: restart the current shift from its checkpoint — same seed, same shift, score and tape reverted to the start of the shift, so re-landing planes cannot farm points. Works during play, while paused, after a loss, and after a win (replays shift 3).
- `n` / `next` / `endless`: after a win, open the endless tower at shift 4. Before a win it is refused with a notice.
- `reset` / `restart` / `again`: restart shift 1 with the same normalized seed (`player > 0`).
- `help` / `?`: show the help line (already in the view; never mutates state).
- `records` _(stdio)_: toggle JSON `records` export view (`stdio/main.roc`).

## Export & Snapshot Formats

- **`records` JSON:** emits `ticks`, `wave` (the current shift, 1–3 in the campaign, 4+ in the endless tower), `landed`, `score`, `paused`, `grade`, `help`, and `app_result` (`app_id: "atc-sequencing"`, `result_kind: "completion"`, `players: ["tower"]`, `outcome`, `score`, `summary` — the summary names the shift and, at completion, the grade, e.g. `Tower Control shift 3/3 won / 7 arrivals / 235 points / grade S`).
- **Snapshot (`A1<seed><tape>[P]`):** 4 to 960 UTF-8 bytes (961 with optional trailing `P` when paused) consisting of `A1`, a two-digit zero-padded seed (`00`–`99`), and the accepted event tape (`a`–`g` for landings, `.` for ticks, `n` for entering the endless tower, `r` for a shift retry — the tape is truncated back to the shift checkpoint on retry, so repeated retries cannot grow it without bound). The tape runs continuously across shifts. `restore` replays the tape from `init(seed)` and requires canonical round-trip equality (`snapshot(resumed) == text`), falling back to `init(0)` on malformed or forged input — a tape claiming a landing that could not have happened, or an endless entry before the win, does not replay to itself and is rejected. Refusal notices are not part of the snapshot. Legacy snapshots from the single-shift version still restore: a tape that cleared the old three-plane game now replays into the start of shift 2 instead of a win, and campaign tapes from the three-shift version restore byte-identically. (Tapes that reached endless shift 5+ under the old fallback schedule, which mistakenly reused the three-plane roster, may no longer replay and fall back to `init(0)`.)

`game/Game.roc` verifies each shift transition, the full campaign win and a one-tick-late lower-grade win, idle losses, retry score reversion, endless rotation, and replay after a mid-game save/restore — without printing the winning letter sequences here.

## Test

`game/Game.roc` includes 36 `expect` tests covering the three shift schedules and transitions, close-call and shift-bonus scoring, the full seed-zero campaign win and a delayed grade-A win, per-shift tick speeds in `wants`, the GOAL/DANGER/Buttons view lines per state, input canonicalisation and refusal notices, pause/resume, retry after loss/mid-shift/after win with score reversion, grades, the endless tower (schedule, rotation, clock, and clearing rotated shifts), win/loss states (including idling out of fuel), `records`, and `A1` snapshot/restore round-trips including forged-tape rejection.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/atc-sequencing/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/atc-sequencing/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/atc-sequencing/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/atc-sequencing/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/atc-sequencing/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app atc-sequencing
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                            | Verified source                                                                                                                                                                                           |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `atc-sequencing` / `Tower Control` / `0.1.0`                                                              | `app.toml:2-4`, [`game/Game.roc`](game/Game.roc)                                                                                                                                                          |
| `[app].description`                         | Sequence safe landings through three shifts, then climb the endless tower on a faster clock.              | `app.toml:5`                                                                                                                                                                                              |
| `[app].primary_genre` / `genres`            | `simulation` / `["simulation", "sandbox"]`                                                                | `app.toml:6-7`                                                                                                                                                                                            |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`atc-sequencing.wasm`)                                                             |
| `[interfaces.web].mode` / `route`           | `adapter` / `/atc-sequencing`                                                                             | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                                                                          |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `app.toml:18` (8 platforms)                                                                                                                                                                               |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`atc-sequencing-stdio`)                                    |
| `[platforms].wasm_bundle`                   | `web/atc-sequencing-web.wasm`                                                                             | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`atc-sequencing-web.wasm`)                                                                                                            |
| `[platforms].purity` / `permissions`        | `impure` / `["time.tick"]`                                                                                | `app.toml:22-23`, `wants` at `game/Game.roc:478-485` subscribes to `time.tick:<speed>` (`1000`/`800`/`600`..`300` ms) while active and emits `"{}"` when paused or finished (`33` inline `expect` checks) |

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:37-47`) targeting the
  Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`,
  `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:37-47`) targeting the Web Wasm ABI v1
  (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional
  diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  via `Inspect.stdio(Game.program)` targeting the native `x64musl` and `arm64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: implements the host capability protocol in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  at `game/Game.roc:507-517` (`wants` via `OptionalCap.filter_wants_caps` wrapping `id_raw_wants`), matching `purity = "impure"` and
  `permissions = ["time.tick"]` in [`app.toml`](app.toml) (`app.toml:22-23`): emits
  `{"v":1,"subscribe":["time.tick:<speed>"],"requests":[]}` while
  `outcome == "in_progress"` and unpaused (`1000` ms on wave 1, `800` ms on
  wave 2, `600` ms on wave 3, stepping `-50` ms per endless wave down to a
  `300` ms floor at `wave >= 9`), and `"{}"` when paused, won, or lost.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

### Manifest (`app.toml`) Audit

- **Run:** `20270102-120605z` (`2027-01-02T12:06:05Z` / `2027-01-02T06:06:05-06:00`)
- **Model:** `Gemini (executing runtime only exposes the generic name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T12:06:05Z`
- **Base SHA:** `baedd583f8af9cfdb8b768bb4efa4bb3011280a8`
- **Parity:** `id = "atc-sequencing"`, `name = "Tower Control"`, `version = "0.1.0"`, `purity = "impure"`, `permissions = ["time.tick"]`, `wants` at `game/Game.roc:507-517` (`OptionalCap.filter_wants_caps` wrapping `id_raw_wants`; `time.tick:<speed>` 1000/800/600..300 ms while active, `{}` when paused/finished), `records` at `game/Game.roc:519-520` (`app_id: "atc-sequencing"`), `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`), `build-midway.sh` wrappers at `L9`, and `36` col-0 `expect` checks in `game/Game.roc` (1,125 lines, `L737-1109`).
- **Notes:** No semantic or schema drift found between `app.toml` and `game/Game.roc`.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
