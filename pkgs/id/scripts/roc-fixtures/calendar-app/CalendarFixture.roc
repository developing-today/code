import calendar.App

CalendarFixture := {}.{}

## Read only the date tokens of displayed agenda lines for our synthetic event.
visible_dates : App.State -> List(Str)
visible_dates = |model| {
    output = (App.stdio_program.view)(model)
    rows = List.keep_if(Str.split_on(output, "\n"), |line| Str.contains(line, "Calendar oracle [ev1]"))
    List.map(rows, |line| List.first(List.keep_if(Str.split_on(line, " "), |word| word != "")) ?? "")
}

date_text : U64 -> Str
date_text = |day| {
    two = if day < 10 { "0${day.to_str()}" } else { day.to_str() }
    "2028-01-${two}"
}

## Visit every calendar day in the bounded month. A matching occurrence is
## charged to COUNT before applying its exception, including DTSTART.
daily_oracle : U64, U64, U64, U64, U64, U64, List(Str) -> List(Str)
daily_oracle = |day, first, interval, cap, exception, consumed, found| {
    if day > 31 or consumed >= cap {
        found
    } else if day < first {
        daily_oracle(day + 1, first, interval, cap, exception, consumed, found)
    } else if (day - first) % interval != 0 {
        daily_oracle(day + 1, first, interval, cap, exception, consumed, found)
    } else {
        next = if day == exception { found } else { List.append(found, date_text(day)) }
        daily_oracle(day + 1, first, interval, cap, exception, consumed + 1, next)
    }
}

daily_case : U64, U64, U64, U64 -> Bool
daily_case = |first, interval, cap, exception| {
    a = (App.program.update)((App.program.init)(0), 1, "add ${date_text(first)} 09:00 15 Calendar oracle")
    b = (App.program.update)(a, 1, "repeat ev1 daily every ${interval.to_str()} count ${cap.to_str()}")
    c = (App.program.update)(b, 1, "skip ev1 ${date_text(exception)}")
    d = (App.program.update)(c, 1, "month 2028-01")
    visible_dates(d) == daily_oracle(1, first, interval, cap, exception, 0, [])
        and (App.program.wants)(d) == "{}"
}

expect daily_case(1, 1, 5, 3)
expect daily_case(3, 2, 4, 3)
expect daily_case(2, 3, 5, 7)
expect daily_case(24, 4, 7, 28)
expect daily_case(26, 2, 2, 28)

expect {
    a = (App.program.update)((App.program.init)(0), 1, "add 2028-01-01 09:00 15 Calendar oracle")
    b = (App.program.update)(a, 1, "repeat ev1 daily every 3 until 2028-01-10")
    c = (App.program.update)(b, 1, "skip ev1 2028-01-04")
    d = (App.program.update)(c, 1, "month 2028-01")
    visible_dates(d) == ["2028-01-01", "2028-01-07", "2028-01-10"]
}

expect {
    a = (App.program.update)((App.program.init)(0), 1, "allday 2096-02-29 1 Calendar oracle")
    b = (App.program.update)(a, 1, "repeat ev1 yearly count 2")
    c = (App.program.update)(b, 1, "skip ev1 2096-02-29")
    visible_dates((App.program.update)(c, 1, "month 2096-02")) == []
        and visible_dates((App.program.update)(c, 1, "month 2100-02")) == []
        and visible_dates((App.program.update)(c, 1, "month 2104-02")) == ["2104-02-29"]
        and visible_dates((App.program.update)(c, 1, "month 2108-02")) == []
}
