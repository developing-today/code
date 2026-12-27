# Epoch & Duration Converter

Convert between Unix epoch seconds or milliseconds, RFC 3339 date-times and durations. `epoch 0` reads 1970-01-01T00:00:00Z, and `duration 90061` reads 1d 1h 1m 1s.

Commands work the same on every host:

- `epoch 1700000000` or `millis 1700000000000` shows the UTC time, epoch seconds and epoch milliseconds.
- `iso 2024-02-29T12:30:00.250+05:30` reads a date-time with a Z or a `+HH:MM` / `-HH:MM` offset and up to three fractional digits.
- `duration 90061` or `duration 1d 1h 1m 1s` shows a duration both ways.
- `zone +05:30` also shows each time at that offset; `zone Z` turns it off. Offsets go up to 14 hours either way.
- `example`, `reset` and `help`.

Times run from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z on the Gregorian calendar, without leap seconds. A day in a duration is always 24 hours. All arithmetic uses whole numbers, so no result drifts, and invalid input leaves the previous result in place. The app makes no network requests.
