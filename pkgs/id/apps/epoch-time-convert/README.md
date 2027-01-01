# Epoch & Duration Converter

Convert between Unix epoch seconds or milliseconds, RFC 3339 date-times and durations. `epoch 0` reads `1970-01-01T00:00:00Z`, and `duration 90061` reads `1d 1h 1m 1s`.

## Commands and limits

Commands work the same on every host, on the text box and the terminal alike, and ignore case (button labels in the view are verbatim commands). Single-line inputs are capped at 160 UTF-8 bytes; multiline input is rejected. Invalid input leaves the previous result in place and says what to fix.

- `epoch <seconds>` — whole seconds from `0` to `253402300799` (`9999-12-31T23:59:59Z`); shows UTC time, epoch seconds, and epoch milliseconds.
- `millis <milliseconds>` — whole milliseconds from `0` to `253402300799999` (`9999-12-31T23:59:59.999Z`); shows UTC time, epoch seconds (with `.mmm` when sub-second), and epoch milliseconds.
- `iso <rfc3339>` — parses `YYYY-MM-DD[T|t]HH:MM:SS[.d|.dd|.ddd](Z|z|+HH:MM|-HH:MM)` (two-digit date/time fields, up to three fractional digits normalized to milliseconds). The converted UTC instant must fall within `1970-01-01T00:00:00Z` to `9999-12-31T23:59:59.999Z` (for example, `iso 1969-12-31T19:00:00-05:00` is accepted as `1970-01-01T00:00:00Z`).
- `duration <seconds>` or `duration <parts...>` — accepts whole seconds or 1 to 4 non-repeating `d`, `h`, `m`, `s` parts in any order (for example, `duration 90061`, `duration 1d 1h 1m 1s`, or `duration 1s 1m`), strictly under `1,000,000` days (`86,400,000,000` seconds). A day is always 24 hours.
- `zone <offset>` — sets a display offset (`+HH:MM` or `-HH:MM`, two-digit hours and minutes with minutes `00`–`59`, up to 14 hours either way) to add an `At <offset>: ...` line; `zone Z` (or `zone z` / `zone -00:00` / `zone +00:00`) turns the extra line off.
- `example` (`epoch 0`), `reset` (clears the conversion, but keeps the seed and question rotation; locked during a challenge), and `help` (also `?` and `commands`). Command heads ignore case and strip `[` / `]` button brackets; word aliases include `play`, `guess`, `clue`, `continue`, `quit`, `seconds`, `ms`, `span`, `offset`, `demo`, and `restart`.
- Arcade challenge: `challenge` starts a 5-round game from a rotating set of 8 questions (weekday/month/year of an epoch, epoch for a midnight-UTC date, seconds-vs-milliseconds-vs-nanoseconds magnitude, days between two epochs); the host seed offsets the rotation and each new game advances it. `answer <text>` (case-insensitive; spaces, commas and underscores ignored, so a weekday abbreviation, a comma-grouped number and a `<n> days` form all count; `ms`/`ns` short forms accepted) gets 3 attempts in rounds 1-3 and 2 in pressure rounds 4-5, scoring 100/60/30 by wrong attempts used plus a streak bonus of 10 per prior consecutive solve (max 40). `hint` costs 25 once per round (re-reading a paid hint is free), `next` advances after a round resolves (or starts the rotated next game after a win/loss), and there is no undo, no free skip and no mid-game restart: `challenge off` or `lab` quits and forfeits the score. Reaching 400 points wins (grade S in 4 rounds; in 5, A from 450, B from 425, otherwise C; perfect play is 460 in 4 and solving every round on the second attempt is exactly 400); finishing round 5 below 400 loses (grade D from 300, E from 150, otherwise F). The view shows a state-aware `Buttons: [...]` row whose labels are verbatim commands valid in that state (`[example] [challenge] [help] [reset]` in the lab, `[hint] [help] [lab]` during a round, `[next] [help] [lab]` after a round, `[next] [challenge] [example] [lab] [reset] [help]` after a win/loss), a `GOAL: reach 400` score/round/streak line, and a DANGER warning on the last attempt. Mid-round `help` is masked to the arcade rules with no converter examples, and usage errors never show example answers, so neither can act as an oracle. The converter, `example` and `reset` are locked while a challenge is in progress (a conversion made beforehand stays hidden until the game ends, so it cannot answer a round), and a typed `game ...` snapshot segment is refused: challenge state only enters through snapshot restore, so score, tries and hints cannot be forged.

Times use the proleptic Gregorian calendar without leap seconds, and all arithmetic uses whole numbers so no result drifts.

## Snapshots and hosts

`snapshot` writes canonical semicolon-separated commands (`zone ±HH:MM; millis <ms>` or `zone ±HH:MM; duration <secs>`, omitting the `zone` prefix when UTC), plus a trailing `game <phase> <round> <score+10000> <streak> <tries> <hinted> <question-offset> <plays>` segment whenever a challenge is active, has been played, or the seed offset is non-zero, so arcade state and seed rotation round-trip exactly. `restore` replays only canonical `zone`, `millis`, `duration`, and `game` segments in that order, at most one of each (so raw `epoch ...` strings, duplicate or out-of-order segments, arcade states no real game can reach — banked points the rounds and streak cannot explain, extra pressure-round tries, a win before round 3 — or malformed segments fall back to a fresh session); legacy snapshots without a `game` segment restore with the challenge off, and a legacy snapshot of a game won under the old 300-point goal still restores as a win.

Declared in `app.toml`: app ID `epoch-time-convert` (`name = "Epoch & Duration Converter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/epoch-time-convert` (`mode = "adapter"`, `wasm_bundle = "web/epoch-time-convert-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` (no network requests) across all 8 declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). `core/App.roc` emits `wants = |_model| "{}"`, serializes public panel records via `Panel.records(panel(model))`, and carries 165 inline `expect` checks.

## Hosts and Checks

Run these commands in the pinned ID build environment on a Fleet runner from `pkgs/id/apps/epoch-time-convert/` (the three `build.sh` scripts take no arguments and exit `2` if any are passed):

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

- `roc test core/main.roc` runs the `165` inline `expect` checks in `core/App.roc`.
- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/epoch-time-convert.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/epoch-time-convert-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/epoch-time-convert-stdio` (`--target=x64musl`).
- `node test-web.mjs` loads `web/epoch-time-convert-web.wasm` via `../../examples/roc-web-wasm/web/runtime.mjs` and checks `2,469` conversions and snapshot round-trips (`410` timestamps across `6` UTC offsets `0`, `+05:30`, `-05:00`, `+14:00`, `-14:00`, `+00:45`, plus `9` duration round-trips) against JavaScript's `Date` oracle.

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **World platform (`program/main.roc`)**: exports `App.program` via `Panel.keep_status` for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "semantic"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: exports `App.program` for `roc-web-wasm` (`route = "/epoch-time-convert"`, `mode = "adapter"`, `wasm_bundle = "web/epoch-time-convert-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: exports `App.stdio_program` for `roc-stdio` line-mode terminals (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same semantic surface).
- **Capabilities & purity**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:33` (`wants = |_model| "{}"`; zero host capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T03:07:33Z` (`origin/main` `64db582ebc91`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                                    | Verified source / contract alignment                                                                                                                                                                                                          |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "epoch-time-convert"`, `name = "Epoch & Duration Converter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`                                                            | Matches `app_id = "epoch-time-convert"` (`core/App.roc:143`) and directory `pkgs/id/apps/epoch-time-convert/`.                                                                                                                                |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                                    | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:18`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/epoch-time-convert.wasm`.   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/epoch-time-convert"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/epoch-time-convert-web.wasm`.                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/epoch-time-convert-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:25`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/epoch-time-convert-stdio`. `core/App.roc` has 165 inline `expect` checks (`L881-1089`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                          | `wants = \|_model\| "{}"` (`core/App.roc:32-33`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                          |
