import Agenda
import Journal
import Recurrence

## Trusted local edit helper, not a wire protocol. Fields have no escapes:
## add|ID|once|YYYY-MM-DD|TITLE
## replace|ID|weekly|YYYY-MM-DD|mon,fri|TITLE
## add|ID|monthly|YYYY-MM-DD|31|skip|TITLE
## delete|ID
## Add/replace may use any schedule. Weekdays are lowercase mon..sun,
## optionally comma-separated; monthly policy is skip or last.
EditText := {}.{
    InputFailure := [TooLong, BadStructure, BadId, BlankTitle, BadDate, BadRule].{}
    Failure := [Input(InputFailure), Rejected(Journal.Failure)].{}

    parse : Str -> Try(Journal.Edit, InputFailure)
    parse = |text| {
        if Str.count_utf8_bytes(text) > 512 {
            Err(InputFailure.TooLong)
        } else if List.any(Str.to_utf8(text), |byte| byte < 32 or byte == 127) {
            Err(InputFailure.BadStructure)
        } else {
            fields = Str.split_on(text, "|")
            verb = field(fields, 0)
            id = field(fields, 1)
            if verb == "delete" and List.len(fields) == 2 {
                if valid_id(id) { Ok(Journal.Edit.Delete(id)) } else { Err(InputFailure.BadId) }
            } else if verb == "add" or verb == "replace" {
                parse_event(fields, verb, id)
            } else {
                Err(InputFailure.BadStructure)
            }
        }
    }

    apply : Journal.State, Str -> Try(Journal.State, Failure)
    apply = |state, text| match parse(text) {
        Err(problem) => Err(Failure.Input(problem))
        Ok(edit) => match Journal.apply(state, edit) {
            Err(problem) => Err(Failure.Rejected(problem))
            Ok(next) => Ok(next)
        }
    }
}

field : List(Str), U64 -> Str
field = |fields, index| List.get(fields, index) ?? ""

valid_id : Str -> Bool
valid_id = |id| id != "" and Str.trim(id) == id

parse_event : List(Str), Str, Str -> Try(Journal.Edit, EditText.InputFailure)
parse_event = |fields, verb, id| {
    kind = field(fields, 2)
    size = List.len(fields)
    if !((kind == "once" and size == 5) or (kind == "weekly" and size == 6) or (kind == "monthly" and size == 7)) {
        Err(EditText.InputFailure.BadStructure)
    } else if !valid_id(id) {
        Err(EditText.InputFailure.BadId)
    } else {
        title = field(fields, size - 1)
        if Str.trim(title) == "" {
            Err(EditText.InputFailure.BlankTitle)
        } else {
            match civil_date(field(fields, 3)) {
                Err(problem) => Err(problem)
                Ok(start) => match schedule_for(kind, fields, start) {
                    Err(problem) => Err(problem)
                    Ok(schedule) => {
                        event = { id, title, schedule }
                        if verb == "add" { Ok(Journal.Edit.Add(event)) } else { Ok(Journal.Edit.Replace(event)) }
                    }
                }
            }
        }
    }
}

schedule_for : Str, List(Str), Recurrence.Date -> Try(Journal.Schedule, EditText.InputFailure)
schedule_for = |kind, fields, start| {
    if kind == "once" {
        Ok(Journal.Schedule.OneOff(start))
    } else if kind == "weekly" {
        match selected_days(field(fields, 4)) {
            Err(_) => Err(EditText.InputFailure.BadRule)
            Ok(days) => Ok(Journal.Schedule.Repeating({ start, rule: Recurrence.Rule.Weekly(days) }))
        }
    } else {
        raw = field(fields, 4)
        width = Str.count_utf8_bytes(raw)
        if width < 1 or width > 2 {
            Err(EditText.InputFailure.BadRule)
        } else {
            match decimal(raw, width) {
                Err(_) => Err(EditText.InputFailure.BadRule)
                Ok(anchor) => {
                    if anchor < 1 or anchor > 31 or anchor.to_str() != raw {
                        Err(EditText.InputFailure.BadRule)
                    } else {
                        match field(fields, 5) {
                            "skip" => Ok(Journal.Schedule.Repeating({
                                start, rule: Recurrence.Rule.Monthly({ anchor, month_end: Recurrence.MonthEnd.SkipMonth }),
                            }))
                            "last" => Ok(Journal.Schedule.Repeating({
                                start, rule: Recurrence.Rule.Monthly({ anchor, month_end: Recurrence.MonthEnd.LastDay }),
                            }))
                            _ => Err(EditText.InputFailure.BadRule)
                        }
                    }
                }
            }
        }
    }
}

civil_date : Str -> Try(Recurrence.Date, EditText.InputFailure)
civil_date = |raw| {
    parts = Str.split_on(raw, "-")
    if List.len(parts) != 3 {
        Err(EditText.InputFailure.BadDate)
    } else {
        match decimal(field(parts, 0), 4) {
            Err(_) => Err(EditText.InputFailure.BadDate)
            Ok(year) => match decimal(field(parts, 1), 2) {
                Err(_) => Err(EditText.InputFailure.BadDate)
                Ok(month) => match decimal(field(parts, 2), 2) {
                    Err(_) => Err(EditText.InputFailure.BadDate)
                    Ok(day) => {
                        date = { year, month, day }
                        if Recurrence.is_valid_date(date) { Ok(date) } else { Err(EditText.InputFailure.BadDate) }
                    }
                }
            }
        }
    }
}

decimal : Str, U64 -> Try(U64, {})
decimal = |raw, width| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) != width or List.any(bytes, |byte| byte < 48 or byte > 57) {
        Err({})
    } else {
        Ok(List.fold(bytes, 0, |acc, digit| acc * 10 + (digit - 48).to_u64()))
    }
}

selected_days : Str -> Try(List(Recurrence.Weekday), {})
selected_days = |raw| {
    parts = Str.split_on(raw, ",")
    if List.is_empty(parts) or List.len(parts) > 7 or
        List.any(parts, |day| List.len(List.keep_if(parts, |other| day == other)) != 1) {
        Err({})
    } else {
        List.fold(parts, Ok([]), |result, token| match result {
            Err(_) => Err({})
            Ok(days) => match weekday(token) {
                Err(_) => Err({})
                Ok(day) => Ok(List.append(days, day))
            }
        })
    }
}

weekday : Str -> Try(Recurrence.Weekday, {})
weekday = |token| match token {
    "mon" => Ok(Recurrence.Weekday.Monday)
    "tue" => Ok(Recurrence.Weekday.Tuesday)
    "wed" => Ok(Recurrence.Weekday.Wednesday)
    "thu" => Ok(Recurrence.Weekday.Thursday)
    "fri" => Ok(Recurrence.Weekday.Friday)
    "sat" => Ok(Recurrence.Weekday.Saturday)
    "sun" => Ok(Recurrence.Weekday.Sunday)
    _ => Err({})
}

advance_all : List(Str) -> Try(Journal.State, EditText.Failure)
advance_all = |lines| List.fold(lines, Ok(Journal.empty), |result, line| match result {
    Err(problem) => Err(problem)
    Ok(state) => EditText.apply(state, line)
})

expect match advance_all([
    "add|one|once|2026-01-05|Café visit",
    "add|weekly|weekly|2026-01-05|mon,fri|Weekly",
    "add|monthly|monthly|2026-01-31|31|skip|Renew",
    "replace|one|weekly|2026-01-05|fri|Friday visit",
    "replace|weekly|monthly|2026-01-31|31|last|Month end",
    "replace|monthly|once|2026-02-03|One-time renewal",
    "delete|monthly",
]) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, { year: 2026, month: 2, day: 26 }, { year: 2026, month: 2, day: 28 }, 3) {
        Err(_) => Bool.False
        Ok(page) =>
            state.sequence == 7 and !page.truncated and
            List.map(page.entries, |entry| { id: entry.event_id, title: entry.title, day: entry.date.day }) ==
                [{ id: "one", title: "Friday visit", day: 27 }, { id: "weekly", title: "Month end", day: 28 }]
    }
}

expect match EditText.apply(Journal.empty, "delete|missing") {
    Err(EditText.Failure.Rejected(Journal.Failure.MissingEvent)) => Bool.True
    _ => Bool.False
}

expect match EditText.apply(Journal.empty, "add|one|once|2100-02-29|Invalid") {
    Err(EditText.Failure.Input(EditText.InputFailure.BadDate)) => Bool.True
    _ => Bool.False
}

expect match EditText.parse("add|one|once|2026-1-05|Invalid") {
    Err(EditText.InputFailure.BadDate) => Bool.True
    _ => Bool.False
}

expect match EditText.parse("add|one|weekly|2026-01-05|mon,mon|Invalid") {
    Err(EditText.InputFailure.BadRule) => Bool.True
    _ => Bool.False
}

expect match EditText.parse("replace|one|monthly|2026-01-05|31|later|Invalid") {
    Err(EditText.InputFailure.BadRule) => Bool.True
    _ => Bool.False
}

expect match EditText.parse("add|one|once|2026-01-05| ") {
    Err(EditText.InputFailure.BlankTitle) => Bool.True
    _ => Bool.False
}

expect match EditText.parse("delete|one|extra") {
    Err(EditText.InputFailure.BadStructure) => Bool.True
    _ => Bool.False
}

expect match EditText.parse(Str.join_with(List.repeat("x", 513), "")) {
    Err(EditText.InputFailure.TooLong) => Bool.True
    _ => Bool.False
}

expect match EditText.apply(Journal.empty, "add|same|once|2026-01-05|Original") {
    Err(_) => Bool.False
    Ok(state) => match EditText.apply(state, "add|same|once|2026-01-06|Duplicate") {
        Err(EditText.Failure.Rejected(Journal.Failure.AlreadyExists)) =>
            state.sequence == 1 and List.map(state.events, |event| event.title) == ["Original"]
        _ => Bool.False
    }
}
