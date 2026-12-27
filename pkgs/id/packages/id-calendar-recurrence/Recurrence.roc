## Civil, timezone-free recurrence for the personal-calendar witness.
Recurrence := {}.{
    Date := { year : U64, month : U64, day : U64 }.{}
    MonthEnd := [SkipMonth, LastDay].{}
    Weekday := [Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday].{}
    WeeklyFailure := [InvalidDate, NoWeekdays, NoLaterDate].{}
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

    ## Return the first selected weekday strictly after a valid civil date.
    next_weekly : Date, List(Weekday) -> Try(Date, WeeklyFailure)
    next_weekly = |after, days| {
        if !valid_date(after) {
            Err(WeeklyFailure.InvalidDate)
        } else if List.is_empty(days) {
            Err(WeeklyFailure.NoWeekdays)
        } else {
            selected = List.map(days, weekday_number)
            seek_week(after, civil_weekday(after), selected, 7)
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

weekday_number : Recurrence.Weekday -> U64
weekday_number = |day| match day {
    Recurrence.Weekday.Monday => 0
    Recurrence.Weekday.Tuesday => 1
    Recurrence.Weekday.Wednesday => 2
    Recurrence.Weekday.Thursday => 3
    Recurrence.Weekday.Friday => 4
    Recurrence.Weekday.Saturday => 5
    Recurrence.Weekday.Sunday => 6
}

# Proleptic Gregorian 0001-01-01 was Monday. Count completed years,
# completed months, and zero-based days of this month.
civil_weekday : Recurrence.Date -> U64
civil_weekday = |date| {
    years = date.year - 1
    year_days = 365 * years + years / 4 - years / 100 + years / 400
    earlier_months = List.take_first([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], date.month - 1)
    month_offset = List.fold(earlier_months, 0, |sum, month| sum + month_days(date.year, month))
    (year_days + month_offset + date.day - 1) % 7
}

tomorrow : Recurrence.Date -> Try(Recurrence.Date, Recurrence.WeeklyFailure)
tomorrow = |date| {
    if date.day < month_days(date.year, date.month) {
        Ok({ ..date, day: date.day + 1 })
    } else if date.month < 12 {
        Ok({ ..date, month: date.month + 1, day: 1 })
    } else if date.year < 9999 {
        Ok({ year: date.year + 1, month: 1, day: 1 })
    } else {
        Err(Recurrence.WeeklyFailure.NoLaterDate)
    }
}

seek_week : Recurrence.Date, U64, List(U64), U64 -> Try(Recurrence.Date, Recurrence.WeeklyFailure)
seek_week = |date, weekday, selected, remaining| {
    if remaining == 0 {
        Err(Recurrence.WeeklyFailure.NoLaterDate)
    } else {
        match tomorrow(date) {
            Err(problem) => Err(problem)
            Ok(next) => {
                number = (weekday + 1) % 7
                if List.any(selected, |choice| choice == number) {
                    Ok(next)
                } else {
                    seek_week(next, number, selected, remaining - 1)
                }
            }
        }
    }
}

weekly_date_is : Try(Recurrence.Date, Recurrence.WeeklyFailure), U64, U64, U64 -> Bool
weekly_date_is = |result, year, month, day| match result {
    Ok(date) => date.year == year and date.month == month and date.day == day
    Err(_) => Bool.False
}

expect weekly_date_is(Recurrence.next_weekly({ year: 1, month: 1, day: 1 }, [Recurrence.Weekday.Tuesday]), 1, 1, 2)
expect weekly_date_is(Recurrence.next_weekly({ year: 2026, month: 1, day: 5 }, [Recurrence.Weekday.Monday]), 2026, 1, 12)
expect weekly_date_is(Recurrence.next_weekly({ year: 2026, month: 1, day: 5 }, [Recurrence.Weekday.Friday, Recurrence.Weekday.Wednesday, Recurrence.Weekday.Wednesday]), 2026, 1, 7)
expect weekly_date_is(Recurrence.next_weekly({ year: 2000, month: 2, day: 28 }, [Recurrence.Weekday.Tuesday]), 2000, 2, 29)
expect weekly_date_is(Recurrence.next_weekly({ year: 2100, month: 2, day: 28 }, [Recurrence.Weekday.Monday]), 2100, 3, 1)
expect weekly_date_is(Recurrence.next_weekly({ year: 2026, month: 12, day: 31 }, [Recurrence.Weekday.Friday]), 2027, 1, 1)

expect match Recurrence.next_weekly({ year: 2026, month: 1, day: 5 }, []) {
    Err(Recurrence.WeeklyFailure.NoWeekdays) => Bool.True
    _ => Bool.False
}
expect match Recurrence.next_weekly({ year: 2100, month: 2, day: 29 }, [Recurrence.Weekday.Monday]) {
    Err(Recurrence.WeeklyFailure.InvalidDate) => Bool.True
    _ => Bool.False
}
expect match Recurrence.next_weekly({ year: 9999, month: 12, day: 31 }, [Recurrence.Weekday.Saturday]) {
    Err(Recurrence.WeeklyFailure.NoLaterDate) => Bool.True
    _ => Bool.False
}
