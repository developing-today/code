# Personal Calendar (cal-personal)

A personal calendar for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `web/cal-personal-web.wasm`), and the first app of the Starter Conformance Library calendar family (#21552).

## Features

- Events with a start, a duration, a title and an optional recurrence: daily, weekly (on chosen weekdays), monthly or yearly, with an interval and either a count or an end date.
- RFC 5545 iCalendar import and export. Import reads `VEVENT` with `UID`, `DTSTART`, `DTEND` or `DURATION`, `SUMMARY`, `RRULE` and `EXDATE`, unfolds folded lines, and reads the first `VALARM` whose `TRIGGER` is a duration at or before the start as the event's alarm; other nested components are ignored. Export writes CRLF lines folded at 75 octets. Importing an export gives the same export.
- Recurrence follows RFC 5545: `DTSTART` is the first instance, `COUNT` counts instances an `EXDATE` later removes, and a monthly event on the 31st or a yearly one on February 29 skips the months or years without that day.
- A month grid (Monday first) and an agenda list.
- An arcade challenge overlay (`challenge`): 5 escalating rounds derived from the calendar's own arithmetic (weekday of a date, days between dates, February's length, a monthly 31st skipping short months, the second Sunday of March), goal solve at least 3. Three tries per round, 100/60/30 points by tries left plus a +10 streak step, `hint` costs 25 once per round, `DANGER` flags the last try and the final round, and win/lose banners carry a grade (S/A/B/C/F). After a win or loss, `next` banks the score and deals a harder set (at any other time `next` still means next month); `reset` clears only the challenge. The view declares the button row `[Challenge] [Hint] [Next] [Help] [Reset]` (with matching host actions) so default controls, the text box and the Quake terminal can drive it; answers work as `answer <choice>` or a bare choice. Challenge state rides the snapshot as additive `ch_*` keys, so older snapshots restore with the challenge idle.
- Alarms: `alarm <uid> <minutes>` reminds that many minutes (up to four weeks) before every instance, and `alarm <uid> off` drops it. At most 32 events carry one. The app asks the host for `time.now`, then keeps each alarmed event's next fire inside the 30 day horizon scheduled with `schedule.at`, cancels fires that no longer apply with `schedule.cancel`, and on a fire shows `ALARM <uid> <title> at <date time>` and schedules the next instance. A platform without these capabilities still stores, imports and exports alarms.
- The calendar itself is deterministic; only alarms need the host (`purity = "impure"`, permissions `time.now`, `schedule.at` and `schedule.cancel`). Snapshot and restore carry the events as their own `.ics` export, plus the pending requests and scheduled fires.

## Manifest & Capabilities

`app.toml` declares app ID `cal-personal` (`name = "Personal Calendar"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cal-personal` (`mode = "adapter"`, `wasm_bundle = "web/cal-personal-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["time.now", "schedule.at", "schedule.cancel"]` across all 8 declared platforms.

`core/App.roc` implements `wants : Model -> Str`, returning `"{}"` when idle or a v1 envelope `{"v":1,"subscribe":[],"requests":[...]}` carrying outstanding `time.now`, `schedule.at`, and `schedule.cancel` capability requests.

## Limits of this slice

Times are kept to the minute; a floating time is read as UTC. An event whose `DTSTART` names a `TZID` keeps its wall-clock time in that zone and repeats in it, so a 09:00 meeting stays at 09:00 across daylight saving. Zones come from a pinned table of 72 IANA zones with their current rules, checked against tzdb 2025b, plus the Windows zone names Outlook writes (`Eastern Standard Time` and the like). A time the spring change skips reads with the offset before the change, and a time the autumn change repeats reads as its first instance (RFC 5545 section 3.3.5). Export writes `TZID` times with a `VTIMEZONE` built from the same rules; a file's own `VTIMEZONE` is not read. An event in a zone outside the table, one dated before its zone's current rules took effect, or one whose `RRULE` uses a part not listed above (such as `BYMONTHDAY` or `BYDAY=2MO`) is skipped on import and counted with its reason. Views show times in UTC. `DTSTAMP` repeats `DTSTART` in UTC, since the app has no clock. The core can also write and read RFC 9557 (IXDTF) timestamps such as `2026-03-08T03:30:00-04:00[America/New_York]`; reading one refuses an offset that disagrees with its zone at that instant, so a skipped spring time is an error rather than a guess. Its conformance vectors sit with the time-zone tests in `core/App.roc` (#22988).

## Commands

- `add <YYYY-MM-DD> <HH:MM> <minutes> <title>`
- `allday <YYYY-MM-DD> <days> <title>`
- `repeat <uid> daily|weekly|monthly|yearly [every N] [count N] [until YYYY-MM-DD] [on MO,WE]`
- `skip <uid> <YYYY-MM-DD>`
- `alarm <uid> <minutes>`, `alarm <uid> off`
- `zone <uid> <tzid>` (keeps the wall-clock time and reads it in that zone), `zone <uid> utc`
- `remove <uid>`
- `month <YYYY-MM>`, `next` (next month, or the harder challenge set after a win/lose), `prev`
- `challenge`, `answer <choice>` (or a bare choice), `hint`, `reset` (challenge only)
- `agenda <YYYY-MM-DD> [days]`
- `import <ics text>` (the whole calendar in one event, line breaks kept)
- `ics <content line>` (one line at a time; `ics END:VCALENDAR` imports what was collected)
- `export`
- `quit`
