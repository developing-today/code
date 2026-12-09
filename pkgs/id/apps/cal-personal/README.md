# Personal Calendar (cal-personal)

A personal calendar for `roc-world`, `roc-web-wasm` and `roc-stdio`, and the first app of the Starter Conformance Library calendar family (#21552).

## Features

- Events with a start, a duration, a title and an optional recurrence: daily, weekly (on chosen weekdays), monthly or yearly, with an interval and either a count or an end date.
- RFC 5545 iCalendar import and export. Import reads `VEVENT` with `UID`, `DTSTART`, `DTEND` or `DURATION`, `SUMMARY`, `RRULE` and `EXDATE`, unfolds folded lines, and reads the first `VALARM` whose `TRIGGER` is a duration at or before the start as the event's alarm; other nested components are ignored. Export writes CRLF lines folded at 75 octets. Importing an export gives the same export.
- Recurrence follows RFC 5545: `DTSTART` is the first instance, `COUNT` counts instances an `EXDATE` later removes, and a monthly event on the 31st or a yearly one on February 29 skips the months or years without that day.
- A month grid (Monday first) and an agenda list.
- Alarms: `alarm <uid> <minutes>` reminds that many minutes (up to four weeks) before every instance, and `alarm <uid> off` drops it. At most 32 events carry one. The app asks the host for `time.now`, then keeps each alarmed event's next fire inside the 30 day horizon scheduled with `schedule.at`, cancels fires that no longer apply with `schedule.cancel`, and on a fire shows `ALARM <uid> <title> at <date time>` and schedules the next instance. A platform without these capabilities still stores, imports and exports alarms.
- The calendar itself is deterministic; only alarms need the host (`purity = "impure"`, permissions `time.now`, `schedule.at` and `schedule.cancel`). Snapshot and restore carry the events as their own `.ics` export, plus the pending requests and scheduled fires.

## Limits of this slice

Every time is stored in UTC, to the minute; a floating time is read as UTC. An event whose times name a `TZID` other than UTC, or whose `RRULE` uses a part not listed above (such as `BYMONTHDAY` or `BYDAY=2MO`), is skipped on import and counted with its reason. The pinned tzdb dependency is the next slice of #21552. `DTSTAMP` repeats `DTSTART`, since the app has no clock.

## Commands

- `add <YYYY-MM-DD> <HH:MM> <minutes> <title>`
- `allday <YYYY-MM-DD> <days> <title>`
- `repeat <uid> daily|weekly|monthly|yearly [every N] [count N] [until YYYY-MM-DD] [on MO,WE]`
- `skip <uid> <YYYY-MM-DD>`
- `alarm <uid> <minutes>`, `alarm <uid> off`
- `remove <uid>`
- `month <YYYY-MM>`, `next`, `prev`
- `agenda <YYYY-MM-DD> [days]`
- `import <ics text>` (the whole calendar in one event, line breaks kept)
- `ics <content line>` (one line at a time; `ics END:VCALENDAR` imports what was collected)
- `export`
- `quit`
