# Artillery Duel

Two cannons face each other across seeded hills: yours (`P`) on the left and the computer's (`C`) on the right. Land a shell within one column of the enemy cannon before it lands one beside yours.

W and S raise and lower the angle in steps of five degrees, from 15 to 75. A and D lower and raise the power, from 10 to 30. X fires. Shells fly a fixed-point arc, falling a little faster every step, and the wind shown in the header pushes them left (`<`) or right (`>`) every step. A shell that leaves the field is lost; any other landing digs a crater, so the hills wear down as the duel goes on. The shell's path stays on screen as dots.

The computer answers each of your shots in the same wind, then the wind changes. It aims wide at first and closes in by one column every volley: from 8 columns off on Easy, 6 on Normal and 4 on Hard (V before play). Win within 20 volleys for 300 points plus 20 for each volley left. A shell that comes down on your own cannon loses.

## Platforms and manifest

Declared in `app.toml` (`[app]`: `id = "artillery-wind"`, `name = "Artillery Duel"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "strategy"]`; `[program]`: `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]`: `mode = "adapter"`, `route = "/artillery-wind"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/artillery-wind-web.wasm`), `roc-stdio` (`stdio/main.roc`), plus gateway platforms `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:330-331` defines `wants = |_m| "{}"`)
- **Records & snapshots:** `records` emits `Record.completion` with fields `volley`, `round`, `closest`; `snapshot`/`restore` replay `AW1` input tapes (90 seeds, 3 difficulty levels, 2400-input budget)

## Host ABI & Platform Contracts

- **Host ABI & platform bindings:** `program/main.roc` (`line 10`: `program = Game.program`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md), [`platform.roc`](../../examples/roc-world/platform.roc)); `web/main.roc` (`line 10`: `program = Game.program`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md), [`platform.roc`](../../examples/roc-web-wasm/platform.roc)); `stdio/main.roc` (`line 12`: `program = Inspect.stdio(Game.program)`) wraps `Game.program` for `roc-stdio` ([`README.md`](../../examples/roc-stdio/README.md), [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Program hooks & capability wants:** `game/Game.roc` exports `program` (`line 48`) with `wants = |_m| "{}"` (`lines 330-331`), `layout` (`lines 391-392`), `records` (`lines 394-395`), `snapshot` (`lines 415-416`), and `restore` (`lines 418-419`) — matching [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol), `purity = "pure"`, and `permissions = []` in `app.toml`.
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are zero-argument wrappers (exiting with status `2` on unexpected arguments) that delegate to `pkgs/id/scripts/build-midway.sh`.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 32 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/artillery-wind/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/web/build.sh
node pkgs/id/apps/artillery-wind/test-web.mjs
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/stdio/build.sh
```

Buttons/words (`[angle-][angle+] [power-][power+] [FIRE]`, `fire`, `power+5`) canonicalise to the tape keys; miss distance and win prize show live; `next` after a result deals a new field, reset keeps the level.

## Manifest Drift Audit

- **Audited at:** `28f59c3902f5ab4ebfa5d6906226880b19cad5e1` (`2027-01-01T11:54:19Z` / `2027-01-01T05:54:19-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `game/Game.roc` (`wants = |_m| "{}"` at lines 330–331, `purity = "pure"`, `permissions = []`).
- **Doc fixes:** Updated stale inline `expect` count (`31` -> `32`) and stale `snapshot`/`restore` line references (`411-412`/`414-415` -> `415-416`/`418-419`).
