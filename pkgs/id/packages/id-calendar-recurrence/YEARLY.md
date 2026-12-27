# Yearly civil recurrence

`Yearly.preview` expands occurrences from a valid civil DTSTART, on
the same month and day at an interval of 1–9999 years. The supplied
window and UNTIL date are inclusive. Supply a limit of 1–366 dates and
at most 366 exclusions. No timezone, alarms, parsing or app wiring.

For February 29, choose `Anniversary.Feb29Policy.LeapDayOnly` to skip
non-leap years, or `Feb28`/`Mar1` to use those dates. A skipped (missing)
February 29 does not consume COUNT. A valid occurrence before the
window or explicitly excluded does consume COUNT. The unmodified
DTSTART is eligible as occurrence one even if excluded. `truncated`
means more non-excluded dates fit the requested window.

`Anniversary.next` remains the separate next-date countdown API.
