import cal.Recurrence

Consumer := {}.{}

next : Try(Recurrence.Date, Recurrence.Failure)
next = Recurrence.next_monthly({ year: 2026, month: 4, day: 30 }, 31, Recurrence.MonthEnd.LastDay)

expect match next {
    Ok(date) => date.year == 2026 and date.month == 5 and date.day == 31
    Err(_) => Bool.False
}

weekdays : List(Recurrence.Weekday)
weekdays = [Recurrence.Weekday.Monday, Recurrence.Weekday.Friday]

weekly_next : Try(Recurrence.Date, Recurrence.WeeklyFailure)
weekly_next = Recurrence.next_weekly({ year: 2026, month: 1, day: 9 }, weekdays)

expect match weekly_next {
    Ok(date) => date.year == 2026 and date.month == 1 and date.day == 12
    Err(_) => Bool.False
}

preview_rule : Recurrence.Rule
preview_rule = Recurrence.Rule.Weekly([Recurrence.Weekday.Monday, Recurrence.Weekday.Friday])

preview_page : Try(Recurrence.Preview, Recurrence.PreviewFailure)
preview_page = Recurrence.preview({ year: 2026, month: 1, day: 9 }, { year: 2026, month: 1, day: 16 }, preview_rule, 1)

expect match preview_page {
    Ok(page) =>
        List.map(page.dates, |date| { year: date.year, month: date.month, day: date.day }) ==
            [{ year: 2026, month: 1, day: 12 }] and page.truncated
    Err(_) => Bool.False
}
