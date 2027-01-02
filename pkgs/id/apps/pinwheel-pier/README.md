# Pinwheel Pier

Tilt a two-marble table under the lights of a seaside pier. Score 16 points before the third round drains or the pier closes in 64 beats.

- **A / D** add left or right momentum to both marbles. Momentum persists and bounces off the sides. **S** cancels sideways motion. At launch **S** serves both straight down.
- **X** pulses a pair of linked flippers for a single beat. Use it when either ball is on row 7 and moving down. Each catch scores two points. A pulse takes six beats to recharge (eight from beat 32), even if it misses; pressing flip while recharging spends that beat and says so.
- Pins score one point each. Arrows redirect the marble, spring pins (^) send it up and stars (*) score on the top rail. The two marbles travel independently and can overlap (8). Their headings are below the board.
- **Hint** (H) spends a beat and one point (floored at zero) to report how many beats each marble has before draining if never tilted or flipped; a hint paid on a draining or result beat says so instead of silently swallowing the point. Row 7 warns **DANGER** — flip now if ready, or that the drain is unavoidable while the flipper recharges. **Help** answers for free without spending a beat.
- A missed catch costs one round and serves a new pair. If both drain together only one round is lost. Odd seeds add a second pair of springs.

This is a solo game. Commands queue three deep until the next beat (430 ms, quickening to 360 ms at beat 32 and 300 ms at beat 48); a full queue, an unknown command, `next` before a result, and game keys after a result all answer with a notice instead of silence. Dispatch is case-insensitive and trims stray whitespace (a lone space still flips), so the declared state-aware `Buttons: [Left] [Right] [Brake] [Flip] [Hint] [Help] [Reset]` row while live and `Buttons: [Next] [Reset] [Help]` after a result, the text box, and a terminal (`A`/`D`/`S`/`X`/`H`, arrows, `<`/`>`, space, `serve`) all mean the same thing, with no dead buttons in either state. Any game key starts play; empty and unknown commands answer with a notice. On line hosts send **tick** manually. Send **reset** to reopen the same table; **next** after a result switches table. Reaching 16 on a draining beat still wins. Snapshots are P2 (queue length + queue + tape, `h` = paid hint; queued keys are cleared when a result lands); legacy P1 saves still restore.

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity & metadata:** `id = "pinwheel-pier"`, `name = "Pinwheel Pier"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics"]`
- **Program entrypoint:** `[program]` `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/pinwheel-pier"`, `wasm_bundle = "web/pinwheel-pier-web.wasm"`
- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & I/O:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions (`app.toml:22-23`):** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc:317-320` `wants = |m|` returns `"{}"` while inactive/idle and `{"v":1,"subscribe":["time.tick:<tempo>"],"requests":[]}` while active, with 430/360/300 ms tempo by beat)

### Manifest (`app.toml`) Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (446 lines, 53 col-0 `expect` checks at `L361–446`, `program` at `L36`, `wants` at `L318`, `records` at `L257`, `app_id` at `L259`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` via `Inspect.stdio(Game.program)`), and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) (re-audited `2027-01-02T08:05:24Z` / `2027-01-02T02:05:24-06:00` at `b2491a940d63` by `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T08:05:24Z|2027-01-02T02:05:24-0600`; 0 manifest/source drift):

| Field                                       | Declared value                                                   | Verified source                                                                                                                                               |
| ------------------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `pinwheel-pier` / `Pinwheel Pier` / `0.1.0`                      | `app.toml:2-4`, `game/Game.roc:256-259` (`app_id: "pinwheel-pier"`)                                                                                           |
| `[app].description`                         | Tilt a seaside pin table and keep twin marbles out of the drain. | `app.toml:5`                                                                                                                                                  |
| `[app].primary_genre` / `genres`            | `arcade` / `["arcade", "physics"]`                               | `app.toml:6-7`                                                                                                                                                |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                         | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`Game.program`, `game/Game.roc:26-36`), [`program/build.sh`](program/build.sh) -> `build-midway.sh` |
| `[interfaces.web].mode` / `route`           | `adapter` / `/pinwheel-pier`                                     | `app.toml:14-15`, [`web/main.roc`](web/main.roc) (`Game.program`)                                                                                             |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`                         | `app.toml:18` (3 platforms)                                                                                                                                   |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                  | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh`                 |
| `[platforms].wasm_bundle`                   | `web/pinwheel-pier-web.wasm`                                     | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh`                                                                                            |
| `[platforms].purity` / `permissions`        | `impure` / `["time.tick"]`                                       | `app.toml:22-23`, `wants = \|m\|` at `game/Game.roc:317-320` (`time.tick:<tempo>`, 430/360/300 ms; `53` inline `expect` checks)                               |

Run unit tests and host builds from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinwheel-pier/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinwheel-pier/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinwheel-pier/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinwheel-pier/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinwheel-pier/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/pinwheel-pier/game/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app pinwheel-pier
nix develop ./pkgs/id --command bash pkgs/id/apps/pinwheel-pier/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pinwheel-pier/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pinwheel-pier/stdio/build.sh
```

- `game/Game.roc` contains 53 inline `expect` tests executed via `game/main.roc`.

## `app_result` Schema

`records(m)` ([`game/Game.roc`](game/Game.roc) L256–L260, verified at `1f4cb891098c`) emits a top-level JSON object (`rounds`, `ticks`, `score`, `app_result`) whose nested `app_result` object contains `app_id: "pinwheel-pier"`, `result_kind: "completion"`, `players` (`["roller"]`), `outcome` (`m.phase`), `score`, and `summary` (`"<score> points, <phase>"`). `snapshot`/`restore` (`game/Game.roc` L326–L332) encodes `P2` (shift + queue length + pending queue + tape) while retaining legacy `P1` restore compatibility.

## Host ABI & Platform Contracts

- **`roc-world` ABI & WANTS:** [`game/Game.roc`](game/Game.roc) (`game/Game.roc:26-36`) exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with `wants` at `game/Game.roc:317-320` matching `purity = "impure"` and `permissions = ["time.tick"]` in [`app.toml`](app.toml) (`app.toml:22-23`), conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza ABI v1: 16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`; [capability protocol](../../examples/roc-world/ABI.md#capability-protocol)) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md). [`program/main.roc`](program/main.roc) ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and [`web/main.roc`](web/main.roc) ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md): 14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) bind `Game.program`, while [`stdio/main.roc`](stdio/main.roc) ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)) wraps it via `Inspect.stdio(Game.program)` from [`id-midway-kit`](../../packages/id-midway-kit/package.roc).
- **Host build scripts:** [`program/build.sh`](program/build.sh), [`web/build.sh`](web/build.sh), and [`stdio/build.sh`](stdio/build.sh) all delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh).

Arcade pass 3 (lane WZ tranche FV): state-aware Buttons rows (no dead Next while live, no dead game keys after a result) plus a free Help button; whitespace-trimmed dispatch (lone space still flips) with serve/unicode-arrow aliases; DANGER row-7 warnings that never advise a recharging flip; hint paid on a drain/result beat is acknowledged; queued keys display as button names; view lines shortened to a sane width; the published seed-zero solution tape was removed from this README. Physics, scoring, and the P2/P1 snapshot formats are unchanged, so legacy snapshots replay identically. Arcade pass 2 (lane WM tranche FI): the advertised `[<][Brake][>] [Flip]` buttons were dead (capitalised/word commands were case-sensitive and `<`/`>` unmapped) — dispatch is now case-insensitive with a verbatim `Buttons:` row; silent invalid/queue-full/cooldown/next-early/round-over inputs now notice; queued keys no longer survive a result and break snapshot restore; 16-on-a-drain wins; tempo and flip recharge escalate after halfway; paid tape-recorded hint added. Arcade pass (lane RJ): inputs queue three deep between beats (a tilt+flip is no longer dropped), arrows/brake/flip/enter/space aliases canonicalise to the tape keys, button row in view, drained-out notice corrected, and `next` after a result switches table. Snapshots are P2 (queue length + queue + tape); P1 saves still restore.

## Fleet Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`)
- Roc game app workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)

### Manifest (`app.toml`) Audit

- **Run:** `20270102-080524z` (`2027-01-02T08:05:24Z` / `2027-01-02T02:05:24-06:00`)
- **Model:** `Gemini (executing runtime exposes only the generic model name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T08:05:24Z|2027-01-02T02:05:24-0600`
- **Base SHA:** `b2491a940d634150a6675892c40390302cf91367`
- **Parity:** `id = "pinwheel-pier"`, `name = "Pinwheel Pier"`, `version = "0.1.0"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `purity = "impure"`, `permissions = ["time.tick"]`, `game/Game.roc` (446 lines, `53` col-0 `expect` checks at `L361-446`, `program` `L26-36`, `records` `L256-259`, `wants` `L317-320`), `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`), and `build-midway.sh` wrappers at `L9`; zero code drift.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
