import cal.Icalendar
import cal.Journal
import cal.Portable

PortableScopeConsumer := {}.{}

## A permitted first event remains present in every negative input. The
## second event must not cause a misleading partial all-day restore.
calendar : Str, List(Str) -> Str
calendar = |second_start, extra| {
    before = [
        "BEGIN:VCALENDAR", "PRODID:-//developing.today//ID Calendar//EN",
        "VERSION:2.0", "CALSCALE:GREGORIAN",
        "BEGIN:VEVENT", "UID:leap-day@example", "DTSTAMP:20260101T090807Z",
        "DTSTART;VALUE=DATE:20280229", "DTEND;VALUE=DATE:20280301", "SUMMARY:Leap day",
        "END:VEVENT", "BEGIN:VEVENT", "UID:second@example", "DTSTAMP:20260101T090807Z",
        second_start, "SUMMARY:Second",
    ]
    Str.join_with(List.concat(before, List.concat(extra, ["END:VEVENT", "END:VCALENDAR", ""])), "\r\n")
}

ordinary = "DTSTART;VALUE=DATE:20280301"

refuses : Str -> Bool
refuses = |wire| match Portable.restore(wire) {
    Err(Portable.ImportFailure.Profile(Icalendar.ImportFailure.UnsupportedField)) => Bool.True
    _ => Bool.False
}

expect match Portable.restore(calendar(ordinary, [])) {
    Ok(result) => match (List.get(result.state.events, 0), List.get(result.state.events, 1)) {
        (Ok(first), Ok(second)) => match (first.schedule, second.schedule) {
            (Journal.Schedule.OneOff(leap), Journal.Schedule.OneOff(after)) =>
                List.len(result.state.events) == 2 and first.id == "leap-day@example" and second.id == "second@example" and
                leap.year == 2028 and leap.month == 2 and leap.day == 29 and after.year == 2028 and after.month == 3 and after.day == 1
            _ => Bool.False
        }
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect refuses(calendar(ordinary, ["RDATE;VALUE=DATE:20280303,20280317"]))
expect refuses(calendar(ordinary, ["EXDATE;VALUE=DATE:20280301"]))
expect refuses(calendar(ordinary, ["RECURRENCE-ID;VALUE=DATE:20280301"]))
expect refuses(calendar(ordinary, ["RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"]))
expect refuses(calendar("DTSTART;TZID=America/Chicago:20280312T013000", []))
