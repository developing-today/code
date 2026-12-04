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
    # These are all single-byte ASCII code points, never continuation
    # bytes. Replacing them preserves every non-ASCII UTF-8 byte exactly.
    safe = List.map(Str.to_utf8(title), |byte|
        if byte < 32 or byte == 127 { 32 } else { byte })
    Str.from_utf8_lossy(safe)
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
        title: Str.from_utf8_lossy([67, 97, 102, 195, 169, 10, 66, 13, 67, 9, 68, 27, 69, 0, 70, 127, 71]),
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
                "2026-01-09\n- Renew\n- Café B C D E F G\n- Review\n2026-01-16\n- Review"
    }
}

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, after_jan, through_jan, 2) {
        Err(_) => Bool.False
        Ok(page) =>
            AgendaText.render(page) ==
                "2026-01-09\n- Renew\n- Café B C D E F G\nMore events in this window."
    }
}

expect match Agenda.between(Journal.empty, after_jan, through_jan, 1) {
    Err(_) => Bool.False
    Ok(page) => AgendaText.render(page) == "No events in this window."
}

expect format_date({ year: 7, month: 1, day: 2 }) == "0007-01-02"
expect format_date({ year: 902, month: 11, day: 30 }) == "0902-11-30"
