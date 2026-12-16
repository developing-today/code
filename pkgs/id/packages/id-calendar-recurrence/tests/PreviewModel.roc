import cal.Recurrence

PreviewModel := {}.{}

## This calendar table supplies civil dates and weekday anchors without
## calling the production day-index, matching, or next-occurrence helpers.
Day : { date : Recurrence.Date, weekday : Recurrence.Weekday, last_day : U64 }

week : List(Recurrence.Weekday)
week = [
    Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday,
    Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday, Recurrence.Weekday.Saturday,
    Recurrence.Weekday.Sunday,
]

calendar_month : U64, U64, U64, U64 -> List(Day)
calendar_month = |year, month, first, count| {
    List.map_with_index(List.repeat(0.U64, count), |_unused, i| {
        date : Recurrence.Date
        date = { year, month, day: i + 1 }
        weekday = List.get(week, (first + i) % 7) ?? Recurrence.Weekday.Monday
        { date, weekday, last_day: count }
    })
}

leap_days : List(Day)
leap_days = List.concat(calendar_month(2024, 2, 3, 29), calendar_month(2024, 3, 4, 31))

century_days : List(Day)
century_days = List.concat(calendar_month(2100, 2, 0, 28), calendar_month(2100, 3, 0, 31))

key : Recurrence.Date -> U64
key = |d| d.year * 10000 + d.month * 100 + d.day

check : List(Day), Recurrence.Date, Recurrence.Date, Recurrence.Rule, (Day -> Bool), U64 -> Bool
check = |calendar, after, through, rule, matches, limit| {
    expected = List.map(
        List.keep_if(calendar, |d| key(d.date) > key(after) and key(d.date) <= key(through) and matches(d)),
        |d| key(d.date),
    )
    match Recurrence.preview(after, through, rule, limit) {
        Ok(result) => List.map(result.dates, key) == List.take_first(expected, limit) and
            result.truncated == (List.len(expected) > limit)
        Err(_) => Bool.False
    }
}

limits : List(U64)
limits = [1, 2, 12, 366]

check_months : List(Day), U64 -> Bool
check_months = |calendar, year| {
    after : Recurrence.Date
    after = { year, month: 2, day: 1 }
    through : Recurrence.Date
    through = { year, month: 3, day: 31 }
    anchors : List(U64)
    anchors = [1, 15, 28, 29, 30, 31]
    List.all(anchors, |anchor| List.all(limits, |limit| {
        skip = Recurrence.Rule.Monthly({ anchor, month_end: Recurrence.MonthEnd.SkipMonth })
        clamp = Recurrence.Rule.Monthly({ anchor, month_end: Recurrence.MonthEnd.LastDay })
        check(calendar, after, through, skip, |d| d.date.day == anchor, limit) and
            check(calendar, after, through, clamp,
                  |d| d.date.day == (if anchor < d.last_day { anchor } else { d.last_day }), limit)
    }))
}

check_weekdays : List(Day), U64 -> Bool
check_weekdays = |calendar, year| {
    after : Recurrence.Date
    after = { year, month: 2, day: 1 }
    through : Recurrence.Date
    through = { year, month: 3, day: 31 }
    weekday_rules = [
        [Recurrence.Weekday.Monday],
        [Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday],
        [Recurrence.Weekday.Friday, Recurrence.Weekday.Saturday, Recurrence.Weekday.Friday],
        week,
    ]
    List.all(weekday_rules, |days| List.all(limits, |limit| {
        rule = Recurrence.Rule.Weekly(days)
        check(calendar, after, through, rule, |d| List.any(days, |wanted| wanted == d.weekday), limit)
    }))
}

expect check_months(leap_days, 2024)
expect check_months(century_days, 2100)
expect check_weekdays(leap_days, 2024)
expect check_weekdays(century_days, 2100)

expect {
    after : Recurrence.Date
    after = { year: 2024, month: 2, day: 1 }
    through = { ..after, day: 2 }
    friday = Recurrence.Weekday.Friday
    check(leap_days, after, through, Recurrence.Rule.Weekly([friday]), |d| d.weekday == friday, 1) and
        check(leap_days, through, through, Recurrence.Rule.Weekly([friday]), |d| d.weekday == friday, 1)
}
