# Date Difference & Business Days

Count the days and business days between two dates, and move a date forward or back by calendar or business days. Business days are Monday to Friday, minus any holidays you add. This is plain date arithmetic with no events; the Personal Calendar app is the one with recurrence and import.

Commands work the same on every host:

- `between 2026-12-01 2026-12-15` shows 14 days and 10 business days. Counts include the first date and exclude the second; reversed dates give negative counts.
- `add 2026-12-11 5 business` lands on Fri 2026-12-18. Leave off `business` to count every day, and use `subtract` to go back. The start date is never counted, so moving zero business days from a Saturday stays on the Saturday.
- `holiday 2026-12-25` adds a holiday, `unholiday 2026-12-25` removes it and `holidays clear` removes them all. Up to 64 holidays; a holiday on a weekend changes nothing.
- `example`, `restart`, `reset` and `help`. Commands are case-insensitive, and extra words after a command are refused with nothing changed.

## Arcade challenge

`challenge` (aliases `play`, `arcade`, `start`) starts a seeded, deterministic game. The button row is state-aware and every label is exactly a typed command: `[example] [challenge] [help] [reset]` before a game, three `[answer N]` picks plus `[hint] [next] [restart] [quit] [help]` (`[undo]` replaces `[restart]` once a guess can be taken back) during a round, and `[next] [quit] [restart] [help]` after a loss — so a round can be won or lost by buttons alone, identically on every surface. The view and records show the live `Challenge Score:` (goal 300) and `Challenge Goal:` while a game is active. Each round asks one question from the app's own arithmetic — business days between two dates, the calendar span of adding N business days, or weekend days between two dates — with spans that keep growing as rounds escalate. Answer with a plain number or an answer button: 3 tries per round, too-high/too-low feedback, a danger warning on the last try, and an exact answer scores 100 plus 10 per streak round, with a round grade (S/A/B by tries to spare) and a campaign grade from S down to F by score. `hint` (alias `clue`) costs 25 and gives the answer's parity and decade; any part the score cannot pay becomes hint debt (capped at 50), repaid from the next win and kept across quit, restart and reset. `next` (alias `skip`) banks the score into a harder round, or skips the round in play and resets the streak, without revealing its answer; `undo` (alias `back`) takes back the last guess but never refunds spent tries, and cannot revive a lost round. Losing shows the score and grade, not the answer. Calculator commands pause mid-round so they cannot be used as an oracle for the question, and work again between rounds; holidays never count toward challenge answers. `restart` deals a fresh round 1 from an advanced seed while keeping the calculator result, holidays and debt; `reset` clears the calculator and game but keeps the seed (advanced past an abandoned game, so its questions cannot be replayed from memory) and any debt. Snapshots keep the legacy calculator format, append a `challenge-state` part only while a game is active (plus additive `challenge-seed`/`challenge-debt` parts when inactive with a non-classic seed or unpaid debt), and reject forged states outside reachable bounds, so old snapshots restore exactly as before.

Dates run from 1900-01-01 to 9999-12-31 on the Gregorian calendar. A move is at most 100000 calendar days or 10000 business days. All arithmetic uses whole numbers, invalid input leaves the previous result in place, and the app makes no network requests.

Worked example: from Tue 2026-12-01 up to Tue 2026-12-15 the weekdays are the 1st to the 4th, the 7th to the 11th and the 14th, so 10 business days in 14 days. Five business days after Fri 2026-12-11 are the 14th to the 18th, so the result is Fri 2026-12-18.

## Platforms & Capabilities

Declared in `app.toml` (`id = "date-business-days"`, `name = "Date Difference & Business Days"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`) and `core/App.roc`:

- **Route:** `/date-business-days` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/date-business-days-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`)
- **Build & test scripts:** `roc test core/main.roc` (147 inline `expect` checks in `core/App.roc`), `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`

## Manifest Drift Audit

- **Audit Anchor:** `80265d82966c` (`origin/main`)
- **Manifest (`app.toml`):** `id = "date-business-days"`, `name = "Date Difference & Business Days"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres` = [`calculator`, `everyday-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/date-business-days"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/date-business-days-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (1213 lines) exports `program` (`Panel.keep_status` at `L18`) and `stdio_program` (`L25`), defines `wants = |_model| "{}"` (`L32-33`), and contains 147 inline `expect` assertions (`L972-1213`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
