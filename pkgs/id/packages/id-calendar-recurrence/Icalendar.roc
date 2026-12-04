import Recurrence

## Pure all-day iCalendar export (RFC 5545). No source of current time
## or identifiers is consulted. The caller supplies persistent, opaque UIDs
## and the explicit UTC creation timestamp shared by this export.
Icalendar := {}.{
    Stamp := { date : Recurrence.Date, hour : U64, minute : U64, second : U64 }.{}
    End := [NoEnd, Exclusive(Recurrence.Date)].{}
    Event := { uid : Str, title : Str, start : Recurrence.Date, end : End }.{}
    EventProblem := [BadUid, DuplicateUid, BadDate, BadDateOrder, TitleTooLong, BadTitleControl].{}
    Failure := [EmptyCalendar, TooManyEvents, BadStamp, BadEvent({ ordinal : U64, reason : EventProblem })].{}

    export : Stamp, List(Event) -> Try(Str, Failure)
    export = |stamp, events| {
        count = List.len(events)
        if count == 0 {
            Err(Failure.EmptyCalendar)
        } else if count > 128 {
            Err(Failure.TooManyEvents)
        } else if !Recurrence.is_valid_date(stamp.date) or stamp.hour > 23 or stamp.minute > 59 or stamp.second > 59 {
            # This common UTC subset accepts seconds 00..59 only.
            Err(Failure.BadStamp)
        } else {
            stamp_line = Str.concat("DTSTAMP:", utc_text(stamp))
            start = { seen: [], lines: ["BEGIN:VCALENDAR", "PRODID:-//developing.today//ID Calendar//EN", "VERSION:2.0", "CALSCALE:GREGORIAN"] }
            match List.fold_with_index(events, Ok(start), |result, event, index|
                match result {
                    Err(problem) => Err(problem)
                    Ok(acc) => match encode_event(event, stamp_line, acc.seen) {
                        Err(reason) => Err(Failure.BadEvent({ ordinal: index + 1, reason }))
                        Ok(event_lines) => Ok({ seen: List.append(acc.seen, event.uid), lines: List.concat(acc.lines, event_lines) })
                    }
                }) {
                Err(problem) => Err(problem)
                Ok(calendar) => {
                    all_lines = List.concat(calendar.lines, ["END:VCALENDAR", ""])
                    Ok(Str.join_with(List.map(all_lines, fold_line), "\r\n"))
                }
            }
        }
    }
}

encode_event : Icalendar.Event, Str, List(Str) -> Try(List(Str), Icalendar.EventProblem)
encode_event = |event, stamp_line, seen| {
    if !valid_uid(event.uid) {
        Err(Icalendar.EventProblem.BadUid)
    } else if List.any(seen, |uid| uid == event.uid) {
        Err(Icalendar.EventProblem.DuplicateUid)
    } else if !Recurrence.is_valid_date(event.start) {
        Err(Icalendar.EventProblem.BadDate)
    } else if Str.count_utf8_bytes(event.title) > 512 {
        Err(Icalendar.EventProblem.TitleTooLong)
    } else {
        match end_lines(event.start, event.end) {
            Err(problem) => Err(problem)
            Ok(ending) => match escape_text(event.title) {
                Err(_) => Err(Icalendar.EventProblem.BadTitleControl)
                Ok(title) => Ok(List.concat(
                    ["BEGIN:VEVENT", Str.concat("UID:", event.uid), stamp_line, Str.concat("DTSTART;VALUE=DATE:", date_text(event.start))],
                    List.concat(ending, [Str.concat("SUMMARY:", title), "END:VEVENT"]),
                ))
            }
        }
    }
}

valid_uid : Str -> Bool
valid_uid = |uid| {
    n = Str.count_utf8_bytes(uid)
    # Conservative opaque identifier alphabet avoids escaping ambiguity;
    # uniqueness beyond this batch is the caller's responsibility.
    n >= 1 and n <= 128 and List.all(Str.to_utf8(uid), |byte|
        (byte >= 48 and byte <= 57) or (byte >= 65 and byte <= 90) or
        (byte >= 97 and byte <= 122) or byte == 45 or byte == 46 or byte == 64 or byte == 95 or byte == 43)
}

end_lines : Recurrence.Date, Icalendar.End -> Try(List(Str), Icalendar.EventProblem)
end_lines = |start, ending| match ending {
    Icalendar.End.NoEnd => Ok([])
    Icalendar.End.Exclusive(date) =>
        if !Recurrence.is_valid_date(date) {
            Err(Icalendar.EventProblem.BadDate)
        } else if date_key(date) <= date_key(start) {
            Err(Icalendar.EventProblem.BadDateOrder)
        } else {
            Ok([Str.concat("DTEND;VALUE=DATE:", date_text(date))])
        }
}

date_key : Recurrence.Date -> U64
date_key = |date| date.year * 10000 + date.month * 100 + date.day

date_text : Recurrence.Date -> Str
date_text = |date| Str.join_with([year_text(date.year), two(date.month), two(date.day)], "")

utc_text : Icalendar.Stamp -> Str
utc_text = |stamp| Str.join_with([date_text(stamp.date), "T", two(stamp.hour), two(stamp.minute), two(stamp.second), "Z"], "")

year_text : U64 -> Str
year_text = |year| {
    number = year.to_str()
    if year < 10 { Str.concat("000", number) }
    else if year < 100 { Str.concat("00", number) }
    else if year < 1000 { Str.concat("0", number) }
    else { number }
}

two : U64 -> Str
two = |number| if number < 10 { Str.concat("0", number.to_str()) } else { number.to_str() }

escape_text : Str -> Try(Str, {})
escape_text = |raw| {
    bytes = Str.to_utf8(raw)
    match escape_from(bytes, 0, List.len(bytes), []) {
        Err(_) => Err({})
        Ok(escaped) => Ok(Str.from_utf8_lossy(escaped))
    }
}

escape_from : List(U8), U64, U64, List(U8) -> Try(List(U8), {})
escape_from = |bytes, index, end, escaped| {
    if index >= end {
        Ok(escaped)
    } else {
        byte = List.get(bytes, index) ?? 0
        second = List.get(bytes, index + 1) ?? 0
        if byte == 13 {
            width = if second == 10 { 2 } else { 1 }
            escape_from(bytes, index + width, end, List.concat(escaped, [92, 110]))
        } else if byte == 10 {
            escape_from(bytes, index + 1, end, List.concat(escaped, [92, 110]))
        } else if byte < 32 or byte == 127 or (byte == 194 and second >= 128 and second <= 159) {
            Err({})
        } else if byte == 92 or byte == 44 or byte == 59 {
            escape_from(bytes, index + 1, end, List.concat(escaped, [92, byte]))
        } else {
            escape_from(bytes, index + 1, end, List.append(escaped, byte))
        }
    }
}

fold_line : Str -> Str
fold_line = |line| {
    bytes = Str.to_utf8(line)
    Str.from_utf8_lossy(fold_from(bytes, 0, List.len(bytes), 0, []))
}

fold_from : List(U8), U64, U64, U64, List(U8) -> List(U8)
fold_from = |bytes, index, end, column, result| {
    if index >= end {
        result
    } else {
        # The input is known-valid UTF-8. Advance by one whole code point,
        # counting the continuation space against the next line's 75 octets.
        lead = List.get(bytes, index) ?? 0
        width = if lead < 128 { 1 } else if lead < 224 { 2 } else if lead < 240 { 3 } else { 4 }
        unit = List.take_first(List.drop_first(bytes, index), width)
        if column + width > 75 {
            fold_from(bytes, index + width, end, width + 1, List.concat(result, List.concat([13, 10, 32], unit)))
        } else {
            fold_from(bytes, index + width, end, column + width, List.concat(result, unit))
        }
    }
}

stamp : Icalendar.Stamp
stamp = { date: { year: 2026, month: 1, day: 1 }, hour: 9, minute: 8, second: 7 }

sample : Icalendar.Event
sample = {
    uid: "event-1@example.test", title: "Unescaped", start: { year: 2026, month: 1, day: 2 },
    end: Icalendar.End.NoEnd,
}

expect match Icalendar.export(stamp, [sample]) {
    Err(_) => Bool.False
    Ok(text) =>
        text ==
            "BEGIN:VCALENDAR\r\nPRODID:-//developing.today//ID Calendar//EN\r\nVERSION:2.0\r\nCALSCALE:GREGORIAN\r\nBEGIN:VEVENT\r\nUID:event-1@example.test\r\nDTSTAMP:20260101T090807Z\r\nDTSTART;VALUE=DATE:20260102\r\nSUMMARY:Unescaped\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
}

expect match Icalendar.export(stamp, [{
    ..sample, title: "Café, milk; tea\\bag\r\nsecond\rthird\nfourth",
    end: Icalendar.End.Exclusive({ year: 2026, month: 1, day: 3 }),
}]) {
    Err(_) => Bool.False
    Ok(text) =>
        Str.contains(text, "DTEND;VALUE=DATE:20260103\r\n") and
        Str.contains(text, "SUMMARY:Café\\, milk\\; tea\\\\bag\\nsecond\\nthird\\nfourth\r\n")
}

expect match Icalendar.export(stamp, [{
    ..sample, title: Str.concat(Str.join_with(List.repeat("a", 66), ""), "é🔥tail"),
}]) {
    Err(_) => Bool.False
    Ok(text) => {
        prefix = Str.concat("SUMMARY:", Str.join_with(List.repeat("a", 66), ""))
        expected = Str.concat(prefix, "\r\n é🔥tail\r\n")
        rows = Str.split_on(text, "\r\n")
        Str.contains(text, expected) and List.all(rows, |row| Str.count_utf8_bytes(row) <= 75) and
        Str.contains(Str.join_with(Str.split_on(text, "\r\n "), ""), Str.concat(prefix, "é🔥tail"))
    }
}

expect match Icalendar.export(stamp, [sample, sample]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.DuplicateUid => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{ ..sample, uid: "bad\nUID" }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadUid => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{ ..sample, end: Icalendar.End.Exclusive(sample.start) }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadDateOrder => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{ ..sample, start: { year: 2100, month: 2, day: 29 } }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadDate => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{ ..sample, title: Str.from_utf8_lossy([88, 27, 89]) }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadTitleControl => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{ ..sample, title: Str.join_with(List.repeat("a", 513), "") }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.TitleTooLong => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export({ ..stamp, hour: 24 }, [sample]) {
    Err(Icalendar.Failure.BadStamp) => Bool.True
    _ => Bool.False
}
expect match Icalendar.export(stamp, []) {
    Err(Icalendar.Failure.EmptyCalendar) => Bool.True
    _ => Bool.False
}
expect match Icalendar.export(stamp, List.repeat(sample, 129)) {
    Err(Icalendar.Failure.TooManyEvents) => Bool.True
    _ => Bool.False
}
