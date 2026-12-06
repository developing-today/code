import Agenda
import Journal
import Recurrence

## A stable plain-text projection of an agenda page. No terminal commands,
## clock, locale, or rendering-side reordering of agenda entries.
AgendaText := {}.{
    render : Agenda.Page -> Str
    render = |page| {
        grouped = List.fold(page.entries, { day: "", lines: [] }, add_row)
        lines = if List.is_empty(grouped.lines) { ["No events in this window."] } else { grouped.lines }
        with_status = if page.truncated { List.append(lines, "More events in this window.") } else { lines }
        Str.join_with(with_status, "\n")
    }
}

RenderedRows : { day : Str, lines : List(Str) }

add_row : RenderedRows, Agenda.Entry -> RenderedRows
add_row = |current, entry| {
    day = format_date(entry.date)
    lines = if current.day == day { current.lines } else { List.append(current.lines, day) }
    line = Str.concat("- ", plain_title(entry.title))
    { day, lines: List.append(lines, line) }
}

format_date : Recurrence.Date -> Str
format_date = |date| Str.join_with([year_text(date.year), two_digits(date.month), two_digits(date.day)], "-")

year_text : U64 -> Str
year_text = |year| {
    suffix = year.to_str()
    if year < 10 { Str.concat("000", suffix) }
    else if year < 100 { Str.concat("00", suffix) }
    else if year < 1000 { Str.concat("0", suffix) }
    else { suffix }
}

two_digits : U64 -> Str
two_digits = |value| {
    digits = value.to_str()
    if value < 10 { Str.concat("0", digits) } else { digits }
}

plain_title : Str -> Str
plain_title = |title| {
    bytes = Str.to_utf8(title)
    Str.from_utf8_lossy(sanitize(bytes, 0, List.len(bytes), []))
}

sanitize : List(U8), U64, U64, List(U8) -> List(U8)
sanitize = |bytes, index, end, safe| {
    if index >= end {
        safe
    } else {
        first = List.get(bytes, index) ?? 0
        second = List.get(bytes, index + 1) ?? 0
        third = List.get(bytes, index + 2) ?? 0
        # Replace only complete UTF-8 encodings of C0/DEL, C1 (including
        # next-line U+0085), or U+2028/U+2029, one space per code point.
        if first < 32 or first == 127 {
            sanitize(bytes, index + 1, end, List.append(safe, 32))
        } else if first == 194 and second >= 128 and second <= 159 {
            sanitize(bytes, index + 2, end, List.append(safe, 32))
        } else if first == 226 and second == 128 and (third == 168 or third == 169) {
            sanitize(bytes, index + 3, end, List.append(safe, 32))
        } else {
            sanitize(bytes, index + 1, end, List.append(safe, first))
        }
    }
}

mixed : List(Journal.Edit)
mixed = [
    Journal.Edit.Add({
        id: "monthly", title: "Renew", schedule: Journal.Schedule.Repeating({
            start: { year: 2026, month: 1, day: 9 },
            rule: Recurrence.Rule.Monthly({ anchor: 9, month_end: Recurrence.MonthEnd.SkipMonth }),
        }),
    }),
    Journal.Edit.Add({
        id: "once",
        title: Str.from_utf8_lossy([67, 97, 102, 195, 169, 10, 66, 13, 67, 9, 68, 27, 69, 0, 70, 127, 71, 194, 133, 72, 226, 128, 168, 73, 226, 128, 169, 74, 194, 155, 75]),
        schedule: Journal.Schedule.OneOff({ year: 2026, month: 1, day: 9 }),
    }),
    Journal.Edit.Add({
        id: "weekly", title: "Review", schedule: Journal.Schedule.Repeating({
            start: { year: 2026, month: 1, day: 9 }, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday]),
        }),
    }),
]

after_jan : Recurrence.Date
after_jan = { year: 2026, month: 1, day: 1 }

through_jan : Recurrence.Date
through_jan = { year: 2026, month: 1, day: 16 }

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, after_jan, through_jan, 4) {
        Err(_) => Bool.False
        Ok(page) =>
            AgendaText.render(page) ==
                "2026-01-09\n- Renew\n- Café B C D E F G H I J K\n- Review\n2026-01-16\n- Review"
    }
}

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, after_jan, through_jan, 2) {
        Err(_) => Bool.False
        Ok(page) =>
            AgendaText.render(page) ==
                "2026-01-09\n- Renew\n- Café B C D E F G H I J K\nMore events in this window."
    }
}

expect match Agenda.between(Journal.empty, after_jan, through_jan, 1) {
    Err(_) => Bool.False
    Ok(page) => AgendaText.render(page) == "No events in this window."
}

expect format_date({ year: 7, month: 1, day: 2 }) == "0007-01-02"
expect format_date({ year: 902, month: 11, day: 30 }) == "0902-11-30"
