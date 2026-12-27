# Date Difference & Business Days

Count the days and business days between two dates, and move a date forward or back by calendar or business days. Business days are Monday to Friday, minus any holidays you add. This is plain date arithmetic with no events; the Personal Calendar app is the one with recurrence and import.

Commands work the same on every host:

- `between 2026-12-01 2026-12-15` shows 14 days and 10 business days. Counts include the first date and exclude the second; reversed dates give negative counts.
- `add 2026-12-11 5 business` lands on Fri 2026-12-18. Leave off `business` to count every day, and use `subtract` to go back. The start date is never counted, so moving zero business days from a Saturday stays on the Saturday.
- `holiday 2026-12-25` adds a holiday, `unholiday 2026-12-25` removes it and `holidays clear` removes them all. Up to 64 holidays; a holiday on a weekend changes nothing.
- `example`, `reset` and `help`. Commands are case-insensitive.

## Arcade challenge

`challenge` (aliases `play`, `arcade`, `start`) starts a seeded, deterministic game shown with a `[Challenge] [Hint] [Next] [Undo] [Reset] [Help]` button row; the view and records show the live `Challenge Score:` (goal 300) and `Challenge Goal:` while a game is active. Each round asks one question from the app's own arithmetic — business days between two dates, the calendar span of adding N business days, or weekend days between two dates — with spans that grow as rounds escalate. Answer with a plain number: 3 tries per round, too-high/too-low feedback, a danger warning on the last try, and an exact answer scores 100 plus 10 per streak round, with a grade (S/A/B by tries to spare). `hint` (alias `clue`) costs 25 and gives the answer's parity and decade; `next` (alias `skip`) banks the score into a harder round, or skips the round in play and resets the streak; `undo` (alias `back`) takes back the last guess, even a losing one. Losing a round shows the answer, score and grade; `next` then deals a harder round with the score banked. Calculator commands keep working mid-game and never disturb it, and holidays never count toward challenge answers. Snapshots keep the legacy calculator format and append a `challenge-state` part only while a game is active, so old snapshots restore exactly as before.

Dates run from 1900-01-01 to 9999-12-31 on the Gregorian calendar. A move is at most 100000 calendar days or 10000 business days. All arithmetic uses whole numbers, invalid input leaves the previous result in place, and the app makes no network requests.

Worked example: from Tue 2026-12-01 up to Tue 2026-12-15 the weekdays are the 1st to the 4th, the 7th to the 11th and the 14th, so 10 business days in 14 days. Five business days after Fri 2026-12-11 are the 14th to the 18th, so the result is Fri 2026-12-18.

## Platforms & Capabilities

Declared in `app.toml` (`id = "date-business-days"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`) and `core/App.roc`:

- **Route:** `/date-business-days` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/date-business-days-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`)
- **Build & test scripts:** `roc test core/main.roc` (86 inline `expect` checks in `core/App.roc`), `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`
