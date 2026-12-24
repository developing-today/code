# Date Difference & Business Days

Count the days and business days between two dates, and move a date forward or back by calendar or business days. Business days are Monday to Friday, minus any holidays you add. This is plain date arithmetic with no events; the Personal Calendar app is the one with recurrence and import.

Commands work the same on every host:

- `between 2026-12-01 2026-12-15` shows 14 days and 10 business days. Counts include the first date and exclude the second; reversed dates give negative counts.
- `add 2026-12-11 5 business` lands on Fri 2026-12-18. Leave off `business` to count every day, and use `subtract` to go back. The start date is never counted, so moving zero business days from a Saturday stays on the Saturday.
- `holiday 2026-12-25` adds a holiday, `unholiday 2026-12-25` removes it and `holidays clear` removes them all. Up to 64 holidays; a holiday on a weekend changes nothing.
- `example`, `reset` and `help`.

Dates run from 1900-01-01 to 9999-12-31 on the Gregorian calendar. A move is at most 100000 calendar days or 10000 business days. All arithmetic uses whole numbers, invalid input leaves the previous result in place, and the app makes no network requests.

Worked example: from Tue 2026-12-01 up to Tue 2026-12-15 the weekdays are the 1st to the 4th, the 7th to the 11th and the 14th, so 10 business days in 14 days. Five business days after Fri 2026-12-11 are the 14th to the 18th, so the result is Fri 2026-12-18.

## Platforms & Capabilities

Declared in `app.toml` (`id = "date-business-days"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`) and `core/App.roc`:

- **Route:** `/date-business-days` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/date-business-days-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`)
- **Build & test scripts:** `roc test core/main.roc` (51 inline `expect` checks in `core/App.roc`), `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`
