# Epoch & Duration Converter

Convert between Unix epoch seconds or milliseconds, RFC 3339 date-times and durations. `epoch 0` reads `1970-01-01T00:00:00Z`, and `duration 90061` reads `1d 1h 1m 1s`.

## Commands and limits

Commands work the same on every host. Single-line inputs are capped at 160 UTF-8 bytes; multiline input is rejected. Invalid input leaves the previous result in place.

- `epoch <seconds>` — whole seconds from `0` to `253402300799` (`9999-12-31T23:59:59Z`); shows UTC time, epoch seconds, and epoch milliseconds.
- `millis <milliseconds>` — whole milliseconds from `0` to `253402300799999` (`9999-12-31T23:59:59.999Z`); shows UTC time, epoch seconds (with `.mmm` when sub-second), and epoch milliseconds.
- `iso <rfc3339>` — parses `YYYY-MM-DD[T|t]HH:MM:SS[.d|.dd|.ddd](Z|z|+HH:MM|-HH:MM)` (two-digit date/time fields, up to three fractional digits normalized to milliseconds). The converted UTC instant must fall within `1970-01-01T00:00:00Z` to `9999-12-31T23:59:59.999Z` (for example, `iso 1969-12-31T19:00:00-05:00` is accepted as `1970-01-01T00:00:00Z`).
- `duration <seconds>` or `duration <parts...>` — accepts whole seconds or 1 to 4 non-repeating `d`, `h`, `m`, `s` parts in any order (for example, `duration 90061`, `duration 1d 1h 1m 1s`, or `duration 1s 1m`), strictly under `1,000,000` days (`86,400,000,000` seconds). A day is always 24 hours.
- `zone <offset>` — sets a display offset (`+HH:MM` or `-HH:MM`, two-digit hours and minutes with minutes `00`–`59`, up to 14 hours either way) to add an `At <offset>: ...` line; `zone Z` (or `zone z` / `zone -00:00` / `zone +00:00`) turns the extra line off.
- `example` (`epoch 0`), `reset`, and `help`.
- Arcade challenge: `challenge` starts a 5-round game from a rotating set of 8 questions (weekday/month/year of an epoch, epoch for a midnight-UTC date, seconds-vs-milliseconds-vs-nanoseconds magnitude, days between two epochs). `answer <text>` (case-insensitive; spaces, commas and underscores ignored, so `answer Tue`, `answer 946,684,800` and `answer 366 days` count; `ms`/`ns` short forms accepted) gets 3 attempts per round scoring 100/60/30 plus a streak bonus of 10 per prior consecutive solve (max 40). `hint` costs 25 once per round, `next` advances after a round resolves (or starts a new game after a win/loss), and `challenge off` or `lab` exits. Reaching 300 points wins (grade S in 3 rounds, A in 4, B in 5); finishing round 5 below 300 loses. The view shows `[Example] [Challenge] [Hint] [Next] [Help] [Reset]`, a goal/score/round/streak line, and a DANGER warning on the last attempt. Converter commands still work mid-game.

Times use the proleptic Gregorian calendar without leap seconds, and all arithmetic uses whole numbers so no result drifts.

## Snapshots and hosts

`snapshot` writes canonical semicolon-separated commands (`zone ±HH:MM; millis <ms>` or `zone ±HH:MM; duration <secs>`, omitting the `zone` prefix when UTC), plus a trailing `game <phase> <round> <score+10000> <streak> <tries> <hinted> <question-offset> <plays>` segment whenever a challenge is active or has been played, so arcade state round-trips exactly. `restore` replays only canonical `zone`, `millis`, `duration`, and `game` segments (so raw `epoch ...` strings or malformed segments fall back to a fresh session); legacy snapshots without a `game` segment restore with the challenge off.

Declared in `app.toml`: app ID `epoch-time-convert` (`name = "Epoch & Duration Converter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/epoch-time-convert` (`mode = "adapter"`, `wasm_bundle = "web/epoch-time-convert-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` (no network requests) across all 8 declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). `core/App.roc` emits `wants = |_model| "{}"` and carries 92 inline `expect` checks.
