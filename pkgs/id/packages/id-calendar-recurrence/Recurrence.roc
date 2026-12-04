## Civil, timezone-free monthly occurrence for the personal-calendar witness.
Recurrence := {}.{
    Date := { year : U64, month : U64, day : U64 }.{}
    MonthEnd := [SkipMonth, LastDay].{}
    Failure := [InvalidDate, InvalidAnchor, NoLaterDate].{}

    next_monthly : Date, U64, MonthEnd -> Try(Date, Failure)
    next_monthly = |after, anchor, policy| {
        if !valid_date(after) {
            Err(Failure.InvalidDate)
        } else if anchor == 0 or anchor > 31 {
            Err(Failure.InvalidAnchor)
        } else {
            seek(after.year, after.month, after.day, anchor, policy)
        }
    }
}

valid_date : Recurrence.Date -> Bool
valid_date = |date|
    date.year >= 1 and date.year <= 9999 and date.month >= 1 and date.month <= 12 and
    date.day >= 1 and date.day <= month_days(date.year, date.month)

month_days : U64, U64 -> U64
month_days = |year, month| match month {
    2 => if year % 400 == 0 or (year % 4 == 0 and year % 100 != 0) { 29 } else { 28 }
    4 | 6 | 9 | 11 => 30
    _ => 31
}

seek : U64, U64, U64, U64, Recurrence.MonthEnd -> Try(Recurrence.Date, Recurrence.Failure)
seek = |year, month, minimum_day, anchor, policy| {
    end = month_days(year, month)
    candidate =
        if anchor <= end {
            anchor
        } else {
            match policy {
                Recurrence.MonthEnd.SkipMonth => 0
                Recurrence.MonthEnd.LastDay => end
            }
        }
    if candidate > minimum_day {
        Ok({ year, month, day: candidate })
    } else if month < 12 {
        seek(year, month + 1, 0, anchor, policy)
    } else if year < 9999 {
        seek(year + 1, 1, 0, anchor, policy)
    } else {
        Err(Recurrence.Failure.NoLaterDate)
    }
}

date_is : Try(Recurrence.Date, Recurrence.Failure), U64, U64, U64 -> Bool
date_is = |result, year, month, day| match result {
    Ok(date) => date.year == year and date.month == month and date.day == day
    Err(_) => Bool.False
}

expect date_is(Recurrence.next_monthly({ year: 2026, month: 1, day: 31 }, 31, Recurrence.MonthEnd.SkipMonth), 2026, 3, 31)
expect date_is(Recurrence.next_monthly({ year: 2026, month: 1, day: 31 }, 31, Recurrence.MonthEnd.LastDay), 2026, 2, 28)
expect date_is(Recurrence.next_monthly({ year: 2026, month: 2, day: 28 }, 31, Recurrence.MonthEnd.LastDay), 2026, 3, 31)
expect date_is(Recurrence.next_monthly({ year: 2000, month: 1, day: 31 }, 31, Recurrence.MonthEnd.LastDay), 2000, 2, 29)
expect date_is(Recurrence.next_monthly({ year: 2100, month: 1, day: 31 }, 31, Recurrence.MonthEnd.LastDay), 2100, 2, 28)
expect date_is(Recurrence.next_monthly({ year: 2026, month: 3, day: 10 }, 15, Recurrence.MonthEnd.SkipMonth), 2026, 3, 15)
expect date_is(Recurrence.next_monthly({ year: 2026, month: 12, day: 15 }, 15, Recurrence.MonthEnd.LastDay), 2027, 1, 15)

expect match Recurrence.next_monthly({ year: 2100, month: 2, day: 29 }, 1, Recurrence.MonthEnd.LastDay) {
    Err(Recurrence.Failure.InvalidDate) => Bool.True
    _ => Bool.False
}
expect match Recurrence.next_monthly({ year: 2026, month: 1, day: 1 }, 0, Recurrence.MonthEnd.LastDay) {
    Err(Recurrence.Failure.InvalidAnchor) => Bool.True
    _ => Bool.False
}
expect match Recurrence.next_monthly({ year: 9999, month: 12, day: 31 }, 31, Recurrence.MonthEnd.LastDay) {
    Err(Recurrence.Failure.NoLaterDate) => Bool.True
    _ => Bool.False
}
