import Recurrence

## Pure all-day iCalendar export (RFC 5545). No source of current time
## or identifiers is consulted. The caller supplies persistent, opaque UIDs
## and the explicit UTC creation timestamp shared by this export.
Icalendar := {}.{
    Stamp := { date : Recurrence.Date, hour : U64, minute : U64, second : U64 }.{}
    End := [NoEnd, Exclusive(Recurrence.Date)].{}
    Event := { uid : Str, title : Str, start : Recurrence.Date, end : End }.{}
    EventProblem := [BadUid, DuplicateUid, BadDate, BadDateOrder, TitleTooLong, BadTitleControl].{}
    Imported := { stamp : Stamp, events : List(Event) }.{}
    ImportFailure := [
        TooLarge, BadFrame, BadFold, UnsupportedField, DuplicateField, MissingField,
        InvalidStamp, DifferentStamp, InvalidUid, RepeatedUid, InvalidDate, ReversedEnd, InvalidText,
    ].{}
    Failure := [EmptyCalendar, TooManyEvents, BadStamp, BadEvent({ ordinal : U64, reason : EventProblem })].{}

    Task := { uid : Str, title : Str, done : Bool }.{}
    TaskProblem := [BadUid, DuplicateUid, TitleTooLong, BadTitleControl].{}
    TaskFailure := [EmptyCalendar, TooManyTasks, BadStamp, BadTask({ ordinal : U64, reason : TaskProblem })].{}

    ## RFC 5545 snapshot of visible, reconciled tasks. The caller owns UID
    ## persistence and supplies the UTC export stamp. No completion date is inferred.
    export_tasks : Stamp, List(Task) -> Try(Str, TaskFailure)
    export_tasks = |stamp, tasks| {
        count = List.len(tasks)
        if count == 0 {
            Err(TaskFailure.EmptyCalendar)
        } else if count > 500 {
            Err(TaskFailure.TooManyTasks)
        } else if !valid_stamp(stamp) {
            Err(TaskFailure.BadStamp)
        } else {
            stamp_line = Str.concat("DTSTAMP:", utc_text(stamp))
            start = { seen: [], lines: calendar_headers }
            match List.fold_with_index(tasks, Ok(start), |result, task, index|
                match result {
                    Err(problem) => Err(problem)
                    Ok(acc) => match encode_task(task, stamp_line, acc.seen) {
                        Err(reason) => Err(TaskFailure.BadTask({ ordinal: index + 1, reason }))
                        Ok(lines) => Ok({ seen: List.append(acc.seen, task.uid), lines: List.concat(acc.lines, lines) })
                    }
                }) {
                Err(problem) => Err(problem)
                Ok(calendar) => Ok(finish_calendar(calendar.lines))
            }
        }
    }

    ## Strict all-day snapshot profile above: four calendar headers in
    ## exporter order, one or more VEVENT, only UID/DTSTAMP/DTSTART/
    ## optional DTEND/SUMMARY (any event-field order), and one shared
    ## UTC stamp. This reads no files and returns no partial snapshot.
    parse : Str -> Try(Imported, ImportFailure)
    parse = |text| {
        if Str.count_utf8_bytes(text) > 196608 {
            Err(ImportFailure.TooLarge)
        } else {
            match unfold(text) {
                Err(problem) => Err(problem)
                Ok(lines) => parse_profile(lines)
            }
        }
    }

    export : Stamp, List(Event) -> Try(Str, Failure)
    export = |stamp, events| {
        count = List.len(events)
        if count == 0 {
            Err(Failure.EmptyCalendar)
        } else if count > 128 {
            Err(Failure.TooManyEvents)
        } else if !valid_stamp(stamp) {
            # This common UTC subset accepts seconds 00..59 only.
            Err(Failure.BadStamp)
        } else {
            stamp_line = Str.concat("DTSTAMP:", utc_text(stamp))
            start = { seen: [], lines: calendar_headers }
            match List.fold_with_index(events, Ok(start), |result, event, index|
                match result {
                    Err(problem) => Err(problem)
                    Ok(acc) => match encode_event(event, stamp_line, acc.seen) {
                        Err(reason) => Err(Failure.BadEvent({ ordinal: index + 1, reason }))
                        Ok(event_lines) => Ok({ seen: List.append(acc.seen, event.uid), lines: List.concat(acc.lines, event_lines) })
                    }
                }) {
                Err(problem) => Err(problem)
                Ok(calendar) => Ok(finish_calendar(calendar.lines))
            }
        }
    }
}

calendar_headers : List(Str)
calendar_headers = ["BEGIN:VCALENDAR", "PRODID:-//developing.today//ID Calendar//EN", "VERSION:2.0", "CALSCALE:GREGORIAN"]

valid_stamp : Icalendar.Stamp -> Bool
valid_stamp = |stamp| Recurrence.is_valid_date(stamp.date) and stamp.hour <= 23 and stamp.minute <= 59 and stamp.second <= 59

finish_calendar : List(Str) -> Str
finish_calendar = |lines| Str.join_with(List.map(List.concat(lines, ["END:VCALENDAR", ""]), fold_line), "\r\n")

encode_task : Icalendar.Task, Str, List(Str) -> Try(List(Str), Icalendar.TaskProblem)
encode_task = |task, stamp_line, seen| {
    if !bounded_uid(task.uid, 1024) {
        Err(Icalendar.TaskProblem.BadUid)
    } else if List.any(seen, |uid| uid == task.uid) {
        Err(Icalendar.TaskProblem.DuplicateUid)
    } else if Str.count_utf8_bytes(task.title) > 512 {
        Err(Icalendar.TaskProblem.TitleTooLong)
    } else {
        match escape_text(task.title) {
            Err(_) => Err(Icalendar.TaskProblem.BadTitleControl)
            Ok(title) => Ok([
                "BEGIN:VTODO", Str.concat("UID:", task.uid), stamp_line,
                Str.concat("SUMMARY:", title),
                if task.done { "STATUS:COMPLETED" } else { "STATUS:NEEDS-ACTION" },
                "END:VTODO",
            ])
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
valid_uid = |uid| bounded_uid(uid, 128)

bounded_uid : Str, U64 -> Bool
bounded_uid = |uid, max_bytes| {
    n = Str.count_utf8_bytes(uid)
    # Conservative opaque identifier alphabet avoids escaping ambiguity;
    # uniqueness beyond this batch is the caller's responsibility.
    n >= 1 and n <= max_bytes and List.all(Str.to_utf8(uid), |byte|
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

sample_stamp : Icalendar.Stamp
sample_stamp = { date: { year: 2026, month: 1, day: 1 }, hour: 9, minute: 8, second: 7 }

sample : Icalendar.Event
sample = {
    uid: "event-1@example.test", title: "Unescaped", start: { year: 2026, month: 1, day: 2 },
    end: Icalendar.End.NoEnd,
}

expect match Icalendar.export(sample_stamp, [sample]) {
    Err(_) => Bool.False
    Ok(text) =>
        text ==
            "BEGIN:VCALENDAR\r\nPRODID:-//developing.today//ID Calendar//EN\r\nVERSION:2.0\r\nCALSCALE:GREGORIAN\r\nBEGIN:VEVENT\r\nUID:event-1@example.test\r\nDTSTAMP:20260101T090807Z\r\nDTSTART;VALUE=DATE:20260102\r\nSUMMARY:Unescaped\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
}

expect match Icalendar.export(sample_stamp, [{
    ..sample, title: "Café, milk; tea\\bag\r\nsecond\rthird\nfourth",
    end: Icalendar.End.Exclusive({ year: 2026, month: 1, day: 3 }),
}]) {
    Err(_) => Bool.False
    Ok(text) =>
        Str.contains(text, "DTEND;VALUE=DATE:20260103\r\n") and
        Str.contains(text, "SUMMARY:Café\\, milk\\; tea\\\\bag\\nsecond\\nthird\\nfourth\r\n")
}

expect match Icalendar.export(sample_stamp, [{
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

expect match Icalendar.export(sample_stamp, [sample, sample]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.DuplicateUid => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(sample_stamp, [{ ..sample, uid: "bad\nUID" }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadUid => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(sample_stamp, [{ ..sample, end: Icalendar.End.Exclusive(sample.start) }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadDateOrder => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(sample_stamp, [{ ..sample, start: { year: 2100, month: 2, day: 29 } }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadDate => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(sample_stamp, [{ ..sample, title: Str.from_utf8_lossy([88, 27, 89]) }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.BadTitleControl => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export(sample_stamp, [{ ..sample, title: Str.join_with(List.repeat("a", 513), "") }]) {
    Err(Icalendar.Failure.BadEvent(problem)) => match problem.reason {
        Icalendar.EventProblem.TitleTooLong => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Icalendar.export({ ..sample_stamp, hour: 24 }, [sample]) {
    Err(Icalendar.Failure.BadStamp) => Bool.True
    _ => Bool.False
}
expect match Icalendar.export(sample_stamp, []) {
    Err(Icalendar.Failure.EmptyCalendar) => Bool.True
    _ => Bool.False
}
expect match Icalendar.export(sample_stamp, List.repeat(sample, 129)) {
    Err(Icalendar.Failure.TooManyEvents) => Bool.True
    _ => Bool.False
}


Unfolder : { previous : Try(Str, {}), lines : List(Str) }

unfold : Str -> Try(List(Str), Icalendar.ImportFailure)
unfold = |text| {
    physical = Str.split_on(text, "\r\n")
    if List.last(physical) != Ok("") {
        Err(Icalendar.ImportFailure.BadFrame)
    } else {
        match List.fold(List.drop_last(physical, 1), Ok({ previous: Err({}), lines: [] }), unfold_row) {
            Err(problem) => Err(problem)
            Ok(result) => match result.previous {
                Err(_) => Err(Icalendar.ImportFailure.BadFrame)
                Ok(last_line) => Ok(List.append(result.lines, last_line))
            }
        }
    }
}

unfold_row : Try(Unfolder, Icalendar.ImportFailure), Str -> Try(Unfolder, Icalendar.ImportFailure)
unfold_row = |outcome, row| match outcome {
    Err(problem) => Err(problem)
    Ok(current) => {
        bytes = Str.to_utf8(row)
        if row == "" or List.any(bytes, |byte| byte == 10 or byte == 13) {
            Err(Icalendar.ImportFailure.BadFrame)
        } else if List.len(bytes) > 75 {
            Err(Icalendar.ImportFailure.BadFold)
        } else {
            lead = List.first(bytes) ?? 0
            if lead == 32 or lead == 9 {
                match current.previous {
                    Err(_) => Err(Icalendar.ImportFailure.BadFold)
                    Ok(previous) => {
                        if List.len(bytes) == 1 or Str.count_utf8_bytes(previous) + List.len(bytes) - 1 > 1100 {
                            Err(Icalendar.ImportFailure.BadFold)
                        } else {
                            tail = Str.from_utf8_lossy(List.drop_first(bytes, 1))
                            Ok({ ..current, previous: Ok(Str.concat(previous, tail)) })
                        }
                    }
                }
            } else {
                completed = match current.previous {
                    Err(_) => current.lines
                    Ok(prior) => List.append(current.lines, prior)
                }
                Ok({ lines: completed, previous: Ok(row) })
            }
        }
    }
}

parse_profile : List(Str) -> Try(Icalendar.Imported, Icalendar.ImportFailure)
parse_profile = |lines| {
    product = row_at(lines, 1)
    if row_at(lines, 0) != "BEGIN:VCALENDAR" or row_at(lines, 2) != "VERSION:2.0" or
        row_at(lines, 3) != "CALSCALE:GREGORIAN" or !Str.starts_with(product, "PRODID:") {
        Err(Icalendar.ImportFailure.BadFrame)
    } else {
        product_name = suffix_bytes(product, 7)
        if product_name == "" or Str.count_utf8_bytes(product_name) > 128 or
            !List.all(Str.to_utf8(product_name), |byte| byte >= 32 and byte <= 126) {
            Err(Icalendar.ImportFailure.UnsupportedField)
        } else {
            parse_events(lines, 4, Err({}), [])
        }
    }
}

row_at : List(Str), U64 -> Str
row_at = |lines, index| List.get(lines, index) ?? ""

suffix_bytes : Str, U64 -> Str
suffix_bytes = |text, count| Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), count))

Fields : {
    uid : Try(Str, {}), timestamp : Try(Str, {}), start_date : Try(Str, {}),
    end_date : Try(Str, {}), title : Try(Str, {}),
}
EventRows : { fields : Fields, next_index : U64 }
StampedEvent : { stamp : Icalendar.Stamp, event : Icalendar.Event }

blank_fields : Fields
blank_fields = { uid: Err({}), timestamp: Err({}), start_date: Err({}), end_date: Err({}), title: Err({}) }

parse_events : List(Str), U64, Try(Icalendar.Stamp, {}), List(Icalendar.Event) -> Try(Icalendar.Imported, Icalendar.ImportFailure)
parse_events = |lines, index, shared_stamp, events| match row_at(lines, index) {
    "END:VCALENDAR" =>
        if index + 1 != List.len(lines) {
            Err(Icalendar.ImportFailure.BadFrame)
        } else {
            match shared_stamp {
                Err(_) => Err(Icalendar.ImportFailure.MissingField)
                Ok(stamp_value) => Ok({ stamp: stamp_value, events })
            }
        }
    "BEGIN:VEVENT" =>
        if List.len(events) >= 128 {
            Err(Icalendar.ImportFailure.TooLarge)
        } else {
            match parse_event_rows(lines, index + 1, blank_fields) {
                Err(problem) => Err(problem)
                Ok(event_rows) => match decode_event(event_rows.fields) {
                    Err(problem) => Err(problem)
                    Ok(decoded) => {
                        if List.any(events, |event| event.uid == decoded.event.uid) {
                            Err(Icalendar.ImportFailure.RepeatedUid)
                        } else {
                            match shared_stamp {
                                Err(_) => parse_events(lines, event_rows.next_index, Ok(decoded.stamp), [decoded.event])
                                Ok(previous_stamp) =>
                                    if utc_text(previous_stamp) != utc_text(decoded.stamp) {
                                        Err(Icalendar.ImportFailure.DifferentStamp)
                                    } else {
                                        parse_events(lines, event_rows.next_index, shared_stamp, List.append(events, decoded.event))
                                    }
                            }
                        }
                    }
                }
            }
        }
    _ => Err(Icalendar.ImportFailure.BadFrame)
}

parse_event_rows : List(Str), U64, Fields -> Try(EventRows, Icalendar.ImportFailure)
parse_event_rows = |lines, index, fields| {
    row = row_at(lines, index)
    if row == "END:VEVENT" {
        Ok({ fields, next_index: index + 1 })
    } else if row == "" or Str.starts_with(row, "BEGIN:") or Str.starts_with(row, "END:") {
        Err(Icalendar.ImportFailure.BadFrame)
    } else {
        match assign_property(fields, row) {
            Err(problem) => Err(problem)
            Ok(updated) => parse_event_rows(lines, index + 1, updated)
        }
    }
}

assign_property : Fields, Str -> Try(Fields, Icalendar.ImportFailure)
assign_property = |fields, row| {
    if Str.starts_with(row, "UID:") {
        match fields.uid {
            Ok(_) => Err(Icalendar.ImportFailure.DuplicateField)
            Err(_) => Ok({ ..fields, uid: Ok(suffix_bytes(row, 4)) })
        }
    } else if Str.starts_with(row, "DTSTAMP:") {
        match fields.timestamp {
            Ok(_) => Err(Icalendar.ImportFailure.DuplicateField)
            Err(_) => Ok({ ..fields, timestamp: Ok(suffix_bytes(row, 8)) })
        }
    } else if Str.starts_with(row, "DTSTART;VALUE=DATE:") {
        match fields.start_date {
            Ok(_) => Err(Icalendar.ImportFailure.DuplicateField)
            Err(_) => Ok({ ..fields, start_date: Ok(suffix_bytes(row, 19)) })
        }
    } else if Str.starts_with(row, "DTEND;VALUE=DATE:") {
        match fields.end_date {
            Ok(_) => Err(Icalendar.ImportFailure.DuplicateField)
            Err(_) => Ok({ ..fields, end_date: Ok(suffix_bytes(row, 17)) })
        }
    } else if Str.starts_with(row, "SUMMARY:") {
        match fields.title {
            Ok(_) => Err(Icalendar.ImportFailure.DuplicateField)
            Err(_) => Ok({ ..fields, title: Ok(suffix_bytes(row, 8)) })
        }
    } else {
        Err(Icalendar.ImportFailure.UnsupportedField)
    }
}

decode_event : Fields -> Try(StampedEvent, Icalendar.ImportFailure)
decode_event = |fields| match { uid: fields.uid, time: fields.timestamp, day: fields.start_date, title: fields.title } {
    { uid: Ok(uid), time: Ok(timestamp), day: Ok(start_text), title: Ok(title_text) } =>
        if !valid_uid(uid) {
            Err(Icalendar.ImportFailure.InvalidUid)
        } else {
            match import_stamp(timestamp) {
                Err(problem) => Err(problem)
                Ok(stamp_value) => match import_date(start_text) {
                    Err(_) => Err(Icalendar.ImportFailure.InvalidDate)
                    Ok(start) => match import_end(start, fields.end_date) {
                        Err(problem) => Err(problem)
                        Ok(ending) => match import_title(title_text) {
                            Err(problem) => Err(problem)
                            Ok(title) => Ok({ stamp: stamp_value, event: { uid, title, start, end: ending } })
                        }
                    }
                }
            }
        }
    _ => Err(Icalendar.ImportFailure.MissingField)
}

import_end : Recurrence.Date, Try(Str, {}) -> Try(Icalendar.End, Icalendar.ImportFailure)
import_end = |start, field| match field {
    Err(_) => Ok(Icalendar.End.NoEnd)
    Ok(raw) => match import_date(raw) {
        Err(_) => Err(Icalendar.ImportFailure.InvalidDate)
        Ok(date) =>
            if date_key(date) <= date_key(start) { Err(Icalendar.ImportFailure.ReversedEnd) }
            else { Ok(Icalendar.End.Exclusive(date)) }
    }
}

import_stamp : Str -> Try(Icalendar.Stamp, Icalendar.ImportFailure)
import_stamp = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) != 16 or (List.get(bytes, 8) ?? 0) != 84 or (List.get(bytes, 15) ?? 0) != 90 {
        Err(Icalendar.ImportFailure.InvalidStamp)
    } else {
        date = import_date(Str.from_utf8_lossy(List.take_first(bytes, 8)))
        pieces = {
            date, hour: digits(List.take_first(List.drop_first(bytes, 9), 2)),
            minute: digits(List.take_first(List.drop_first(bytes, 11), 2)),
            second: digits(List.take_first(List.drop_first(bytes, 13), 2)),
        }
        match pieces {
            { date: Ok(day), hour: Ok(hour), minute: Ok(minute), second: Ok(second) } =>
                if hour <= 23 and minute <= 59 and second <= 59 {
                    Ok({ date: day, hour, minute, second })
                } else {
                    Err(Icalendar.ImportFailure.InvalidStamp)
                }
            _ => Err(Icalendar.ImportFailure.InvalidStamp)
        }
    }
}

import_date : Str -> Try(Recurrence.Date, {})
import_date = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) != 8 {
        Err({})
    } else {
        pieces = {
            year: digits(List.take_first(bytes, 4)),
            month: digits(List.take_first(List.drop_first(bytes, 4), 2)),
            day: digits(List.drop_first(bytes, 6)),
        }
        match pieces {
            { year: Ok(year), month: Ok(month), day: Ok(day) } => {
                date = { year, month, day }
                if Recurrence.is_valid_date(date) { Ok(date) } else { Err({}) }
            }
            _ => Err({})
        }
    }
}

digits : List(U8) -> Try(U64, {})
digits = |bytes| {
    if List.any(bytes, |byte| byte < 48 or byte > 57) {
        Err({})
    } else {
        Ok(List.fold(bytes, 0, |acc, digit| acc * 10 + (digit - 48).to_u64()))
    }
}

import_title : Str -> Try(Str, Icalendar.ImportFailure)
import_title = |text| {
    bytes = Str.to_utf8(text)
    match unescape(bytes, 0, List.len(bytes), []) {
        Err(problem) => Err(problem)
        Ok(decoded) =>
            if List.len(decoded) > 512 { Err(Icalendar.ImportFailure.TooLarge) }
            else { Ok(Str.from_utf8_lossy(decoded)) }
    }
}

unescape : List(U8), U64, U64, List(U8) -> Try(List(U8), Icalendar.ImportFailure)
unescape = |bytes, index, end, decoded| {
    if index >= end {
        Ok(decoded)
    } else {
        byte = List.get(bytes, index) ?? 0
        second = List.get(bytes, index + 1) ?? 0
        if byte == 92 {
            if second == 110 or second == 78 {
                unescape(bytes, index + 2, end, List.append(decoded, 10))
            } else if second == 92 or second == 44 or second == 59 {
                unescape(bytes, index + 2, end, List.append(decoded, second))
            } else {
                Err(Icalendar.ImportFailure.InvalidText)
            }
        } else if byte == 44 or byte == 59 or byte < 32 or byte == 127 or (byte == 194 and second >= 128 and second <= 159) {
            Err(Icalendar.ImportFailure.InvalidText)
        } else {
            unescape(bytes, index + 1, end, List.append(decoded, byte))
        }
    }
}


import_fixture : List(Str) -> Str
import_fixture = |fields| Str.join_with(List.concat(
    ["BEGIN:VCALENDAR", "PRODID:-//Example//Calendar//EN", "VERSION:2.0", "CALSCALE:GREGORIAN", "BEGIN:VEVENT"],
    List.concat(fields, ["END:VEVENT", "END:VCALENDAR", ""]),
), "\r\n")

valid_properties : List(Str)
valid_properties = ["UID:example-1", "DTSTAMP:20260101T090807Z", "DTSTART;VALUE=DATE:20260102", "SUMMARY:Title"]

expect {
    # Exact exporter input, CRLF normalization, multibyte folding,
    # optional/exclusive ends, and each TEXT escape in one round trip.
    first_title = Str.concat(Str.join_with(List.repeat("a", 66), ""), "é🔥,;\\\r\nx\ry\nz")
    expected_title = Str.concat(Str.join_with(List.repeat("a", 66), ""), "é🔥,;\\\nx\ny\nz")
    next_event = {
        ..sample, uid: "next@id", title: "Other",
        end: Icalendar.End.Exclusive({ year: 2026, month: 1, day: 3 }),
    }
    match Icalendar.export(sample_stamp, [{ ..sample, title: first_title }, next_event]) {
        Err(_) => Bool.False
        Ok(text) => match Icalendar.parse(text) {
            Err(_) => Bool.False
            Ok(snapshot) => {
                normalized = List.map(snapshot.events, |event| { id: event.uid, title: event.title, day: event.start.day })
                end_days = List.map(snapshot.events, |event| match event.end {
                    Icalendar.End.NoEnd => 0
                    Icalendar.End.Exclusive(date) => date.day
                })
                utc_text(snapshot.stamp) == "20260101T090807Z" and
                normalized == [{ id: sample.uid, title: expected_title, day: 2 }, { id: "next@id", title: "Other", day: 2 }] and
                end_days == [0, 3]
            }
        }
    }
}

expect match Icalendar.parse(import_fixture([
    "SUMMARY:one", "\ttwo\\Nthree", "DTSTART;VALUE=DATE:20260102", "DTSTAMP:20260101T090807Z", "UID:example-1",
])) {
    Err(_) => Bool.False
    Ok(snapshot) => List.map(snapshot.events, |event| event.title) == ["onetwo\nthree"]
}

expect match Icalendar.parse(import_fixture(List.append(valid_properties, "UID:example-2"))) {
    Err(Icalendar.ImportFailure.DuplicateField) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.drop_last(valid_properties, 1))) {
    Err(Icalendar.ImportFailure.MissingField) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.append(valid_properties, "RRULE:FREQ=DAILY"))) {
    Err(Icalendar.ImportFailure.UnsupportedField) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.append(valid_properties, "BEGIN:VALARM"))) {
    Err(Icalendar.ImportFailure.BadFrame) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.append(valid_properties, "DTEND;VALUE=DATE:20260102"))) {
    Err(Icalendar.ImportFailure.ReversedEnd) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(["UID:example", "DTSTAMP:20260101T090807", "DTSTART;VALUE=DATE:20260102", "SUMMARY:X"])) {
    Err(Icalendar.ImportFailure.InvalidStamp) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(["UID:example", "DTSTAMP:20260101T090807Z", "DTSTART;VALUE=DATE:21000229", "SUMMARY:X"])) {
    Err(Icalendar.ImportFailure.InvalidDate) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(["UID:example", "DTSTAMP:20260101T090807Z", "DTSTART;VALUE=DATE:20260102", "SUMMARY:bad\\q"])) {
    Err(Icalendar.ImportFailure.InvalidText) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(["UID:ex ample", "DTSTAMP:20260101T090807Z", "DTSTART;VALUE=DATE:20260102", "SUMMARY:X"])) {
    Err(Icalendar.ImportFailure.InvalidUid) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.concat(valid_properties, ["END:VEVENT", "BEGIN:VEVENT", "UID:example-1", "DTSTAMP:20260101T090807Z", "DTSTART;VALUE=DATE:20260102", "SUMMARY:Second"]))) {
    Err(Icalendar.ImportFailure.RepeatedUid) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.concat(valid_properties, ["END:VEVENT", "BEGIN:VEVENT", "UID:example-2", "DTSTAMP:20260101T090808Z", "DTSTART;VALUE=DATE:20260102", "SUMMARY:Second"]))) {
    Err(Icalendar.ImportFailure.DifferentStamp) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse(import_fixture(List.append(valid_properties, Str.join_with(List.repeat("a", 76), "")))) {
    Err(Icalendar.ImportFailure.BadFold) => Bool.True
    _ => Bool.False
}
expect match Icalendar.parse("BEGIN:VCALENDAR\nEND:VCALENDAR\n") {
    Err(Icalendar.ImportFailure.BadFrame) => Bool.True
    _ => Bool.False
}
