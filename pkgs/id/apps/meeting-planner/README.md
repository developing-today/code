# Meeting Planner

Choose a time for a cross-zone meeting and export the selected slot to a calendar. One Python application drives the browser and terminal. Both use IANA timezone rules for the meeting date, including weeks when two countries change clocks on different dates.

## Run

Use Python 3.11 or later with an IANA time zone database. Most Linux and macOS installations include one; use the Python `tzdata` package on systems without it. From this directory:

```sh
python3 planner.py serve
```

Open the printed local URL. Enter the starting clock time and zone, the other zones, and the meeting duration. The results give the requested start and end in each zone and list starts at 30-minute increments over the next 24 hours when the full meeting fits Monday through Friday, 09:00 to 17:00 everywhere. These hours do not account for personal calendars or public holidays. A spring-forward gap is refused; choose the earlier or later occurrence when clocks repeat a time.

```sh
python3 planner.py plan --at 2026-03-12T08:30 --from-zone America/Chicago --zones Europe/London --minutes 30
python3 planner.py calendar --at 2026-03-12T08:30 --from-zone America/Chicago --zones Europe/London --minutes 30 --offset 30 > meeting.ics
```

The first common slot in that example is 09:00 in Chicago and 14:00 in London. Use a listed offset to export a suggestion, or leave it at zero to export the requested time. Both interfaces emit a UTC iCalendar event with a stable UID for the same start, end and title. Import the file into your preferred calendar. Local daylight-saving results depend on the installed timezone database.

### Open a typed date selection

The versioned selection contract is `pkgs/id/contract/calendar-date-selection.v1.schema.json`; a synthetic fixture is in `pkgs/id/contract/examples/calendar-date-selection.v1.json`. It carries one calendar date and an expiry, not a note body or account details. To preview a local draft from the fixture:

```sh
python3 planner.py draft --selection-file ../../contract/examples/calendar-date-selection.v1.json --from-zone America/Chicago
```

The browser entry point accepts a date and expiry at `/meeting-planner/draft?date=2026-03-08&expires_at=2030-03-08T18%3A00%3A00Z`. The draft stays local; use “Cancel draft” to return without changing the source. If no handler is installed, the original JSON selection remains the portable fallback. Multiple matching handlers require an explicit recipient.

This app follows ID's unpacked local-service convention. Its browser interface binds to loopback. No private calendar credentials or hosted storage are needed.

## Prior art and verification

The date-sensitive city comparison and calendar hand-off follow [timeanddate's Meeting Planner](https://www.timeanddate.com/worldclock/meeting-help.html). Zone transitions come from the [IANA Time Zone Database](https://www.iana.org/time-zones); the export uses [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545). Existing ID personal and shared calendar apps handle event storage and free/busy publication under [#21552](https://github.com/developing-today/code/issues/21552).

From `pkgs/id/e2e`, after installing the locked Bun dependencies and Chromium, run `bun ./node_modules/@playwright/test/cli.js test -c meeting-planner.config.ts` on Fleet. The verifier starts the real loopback service, uses Chromium controls, downloads its event, and compares it with output from the actual CLI. It checks the US/UK DST divergence, a skipped time, both repeated-hour choices and a previous-day rollover. The suite also checks that the browser and CLI show the same typed-date draft, that closing the browser draft leaves the source fixture unchanged, and that both entry points refuse expired selections (#22595). The cancel link does not revoke a portable selection. [Tracking issue #22574](https://github.com/developing-today/code/issues/22574)

### Choose a local date destination

By default, date handoffs open the Meeting Planner draft in the selected local
time zone. Launch `python3 planner.py serve --date-destinations both` to offer
that draft and a separate UTC draft. In the terminal, pass
`--date-destinations both` to `review` or `draft`, then choose with
`--recipient meeting-planner` or `--recipient meeting-planner-utc`. Use
`--date-destinations none` to keep only the portable date export, or `utc`
to enable only the UTC draft. These are built-in local destinations, not
connected calendars. Choosing one never writes a calendar event.
