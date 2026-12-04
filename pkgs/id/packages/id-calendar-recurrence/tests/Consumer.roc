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
