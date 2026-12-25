## Civil, timezone-free recurrence for the personal-calendar witness.
Recurrence := {}.{
    Date := { year : U64, month : U64, day : U64 }.{
        is_eq : Date, Date -> Bool
        is_eq = |a, b| a.year == b.year and a.month == b.month and a.day == b.day
    }
    MonthEnd := [SkipMonth, LastDay].{
        is_eq : MonthEnd, MonthEnd -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : MonthEnd -> U64
        rank = |value| match value {
            SkipMonth => 0
            LastDay => 1
        }
    }
    Weekday := [Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday].{
        is_eq : Weekday, Weekday -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Weekday -> U64
        rank = |value| match value {
            Monday => 0
            Tuesday => 1
            Wednesday => 2
            Thursday => 3
            Friday => 4
            Saturday => 5
            Sunday => 6
        }
    }
    Rule := [Monthly({ anchor : U64, month_end : MonthEnd }), Weekly(List(Weekday))].{}
    Preview := { dates : List(Date), truncated : Bool }.{}
    PreviewFailure := [InvalidDate, ReversedWindow, InvalidLimit, InvalidAnchor, NoWeekdays].{
        is_eq : PreviewFailure, PreviewFailure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : PreviewFailure -> U64
        rank = |value| match value {
            InvalidDate => 0
            ReversedWindow => 1
            InvalidLimit => 2
            InvalidAnchor => 3
            NoWeekdays => 4
        }
    }
    WeeklyFailure := [InvalidDate, NoWeekdays, NoLaterDate].{
        is_eq : WeeklyFailure, WeeklyFailure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : WeeklyFailure -> U64
        rank = |value| match value {
            InvalidDate => 0
            NoWeekdays => 1
            NoLaterDate => 2
        }
    }
    Failure := [InvalidDate, InvalidAnchor, NoLaterDate].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidDate => 0
            InvalidAnchor => 1
            NoLaterDate => 2
        }
    }

    ## Validate a civil date without selecting a recurrence rule.
    is_valid_date : Date -> Bool
    is_valid_date = |date| valid_date(date)

    ## Whether a valid civil date itself matches the selected rule.
    occurs_on : Date, Rule -> Bool
    occurs_on = |date, rule| {
        if !valid_date(date) {
            Bool.False
        } else {
            match rule {
                Rule.Monthly(monthly) =>
                    monthly.anchor > 0 and monthly.anchor <= 31 and
                    date.day == monthly_day(date.year, date.month, monthly.anchor, monthly.month_end)
                Rule.Weekly(days) =>
                    List.any(days, |day| weekday_index(day) == civil_weekday(date))
            }
        }
    }

    ## Zero-based civil day ordinal, with 0001-01-01 at zero.
    day_index : Date -> Try(U64, Failure)
    day_index = |date| {
        if valid_date(date) { Ok(civil_day_index(date)) } else { Err(Failure.InvalidDate) }
    }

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
            selected = List.map(days, weekday_index)
            seek_week(after, civil_weekday(after), selected, 7)
        }
    }

    ## Return at most limit occurrences in (after, through].
    ## Truncation is true only when another occurrence is inside that window.
    preview : Date, Date, Rule, U64 -> Try(Preview, PreviewFailure)
    preview = |after, through, rule, limit| {
        if !valid_date(after) or !valid_date(through) {
            Err(PreviewFailure.InvalidDate)
        } else if date_key(after) > date_key(through) {
            Err(PreviewFailure.ReversedWindow)
        } else if limit < 1 or limit > 366 {
            Err(PreviewFailure.InvalidLimit)
        } else {
            collect_preview(after, date_key(through), rule, limit, [])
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

monthly_day : U64, U64, U64, Recurrence.MonthEnd -> U64
monthly_day = |year, month, anchor, policy| {
    end = month_days(year, month)
    if anchor <= end {
        anchor
    } else {
        match policy {
            Recurrence.MonthEnd.SkipMonth => 0
            Recurrence.MonthEnd.LastDay => end
        }
    }
}

seek : U64, U64, U64, U64, Recurrence.MonthEnd -> Try(Recurrence.Date, Recurrence.Failure)
seek = |year, month, minimum_day, anchor, policy| {
    candidate = monthly_day(year, month, anchor, policy)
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

weekday_index : Recurrence.Weekday -> U64
weekday_index = |day| match day {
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
civil_weekday = |date| civil_day_index(date) % 7

civil_day_index : Recurrence.Date -> U64
civil_day_index = |date| {
    years = date.year - 1
    year_days = 365 * years + years / 4 - years / 100 + years / 400
    earlier_months = List.take_first([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], date.month - 1)
    month_offset = List.fold(earlier_months, 0, |sum, month| sum + month_days(date.year, month))
    year_days + month_offset + date.day - 1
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

# Numeric order matches civil order for validated dates.
date_key : Recurrence.Date -> U64
date_key = |date| date.year * 10000 + date.month * 100 + date.day

next_for_rule : Recurrence.Date, Recurrence.Rule -> Try([Occurrence(Recurrence.Date), Done], Recurrence.PreviewFailure)
next_for_rule = |after, rule| match rule {
    Recurrence.Rule.Monthly(monthly) => match Recurrence.next_monthly(after, monthly.anchor, monthly.month_end) {
        Ok(date) => Ok(Occurrence(date))
        Err(Recurrence.Failure.NoLaterDate) => Ok(Done)
        Err(Recurrence.Failure.InvalidDate) => Err(Recurrence.PreviewFailure.InvalidDate)
        Err(Recurrence.Failure.InvalidAnchor) => Err(Recurrence.PreviewFailure.InvalidAnchor)
    }
    Recurrence.Rule.Weekly(days) => match Recurrence.next_weekly(after, days) {
        Ok(date) => Ok(Occurrence(date))
        Err(Recurrence.WeeklyFailure.NoLaterDate) => Ok(Done)
        Err(Recurrence.WeeklyFailure.InvalidDate) => Err(Recurrence.PreviewFailure.InvalidDate)
        Err(Recurrence.WeeklyFailure.NoWeekdays) => Err(Recurrence.PreviewFailure.NoWeekdays)
    }
}

collect_preview : Recurrence.Date, U64, Recurrence.Rule, U64, List(Recurrence.Date) -> Try(Recurrence.Preview, Recurrence.PreviewFailure)
collect_preview = |after, through, rule, remaining, dates| match next_for_rule(after, rule) {
    Err(problem) => Err(problem)
    Ok(Done) => Ok({ dates, truncated: Bool.False })
    Ok(Occurrence(next)) => {
        if date_key(next) > through {
            Ok({ dates, truncated: Bool.False })
        } else if remaining == 0 {
            Ok({ dates, truncated: Bool.True })
        } else {
            collect_preview(next, through, rule, remaining - 1, List.append(dates, next))
        }
    }
}

preview_is : Try(Recurrence.Preview, Recurrence.PreviewFailure), List(U64), Bool -> Bool
preview_is = |result, expected, truncated| match result {
    Ok(page) => List.map(page.dates, date_key) == expected and page.truncated == truncated
    Err(_) => Bool.False
}

preview_jan : Recurrence.Date
preview_jan = { year: 2026, month: 1, day: 31 }

preview_apr : Recurrence.Date
preview_apr = { year: 2026, month: 4, day: 30 }

end_month : Recurrence.Rule
end_month = Recurrence.Rule.Monthly({ anchor: 31, month_end: Recurrence.MonthEnd.LastDay })

preview_fridays : Recurrence.Rule
preview_fridays = Recurrence.Rule.Weekly([Recurrence.Weekday.Friday])

expect preview_is(Recurrence.preview(preview_jan, preview_apr, end_month, 3), [20260228, 20260331, 20260430], Bool.False)
expect preview_is(Recurrence.preview(preview_jan, preview_apr, end_month, 2), [20260228, 20260331], Bool.True)
expect preview_is(Recurrence.preview(preview_jan, { year: 2026, month: 4, day: 29 }, end_month, 2), [20260228, 20260331], Bool.False)
expect preview_is(Recurrence.preview(preview_jan, preview_apr, Recurrence.Rule.Monthly({ anchor: 31, month_end: Recurrence.MonthEnd.SkipMonth }), 366), [20260331], Bool.False)
expect preview_is(Recurrence.preview({ year: 2026, month: 1, day: 2 }, { year: 2026, month: 1, day: 16 }, preview_fridays, 2), [20260109, 20260116], Bool.False)
expect preview_is(Recurrence.preview(preview_jan, preview_jan, end_month, 1), [], Bool.False)
expect preview_is(Recurrence.preview({ year: 9999, month: 12, day: 30 }, { year: 9999, month: 12, day: 31 }, end_month, 1), [99991231], Bool.False)
expect preview_is(Recurrence.preview({ year: 9999, month: 12, day: 31 }, { year: 9999, month: 12, day: 31 }, preview_fridays, 1), [], Bool.False)

expect match Recurrence.preview(preview_apr, preview_jan, end_month, 1) {
    Err(Recurrence.PreviewFailure.ReversedWindow) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview(preview_jan, { year: 2100, month: 2, day: 29 }, end_month, 1) {
    Err(Recurrence.PreviewFailure.InvalidDate) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview({ year: 0, month: 1, day: 1 }, preview_apr, end_month, 1) {
    Err(Recurrence.PreviewFailure.InvalidDate) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview(preview_jan, preview_apr, end_month, 0) {
    Err(Recurrence.PreviewFailure.InvalidLimit) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview(preview_jan, preview_apr, end_month, 367) {
    Err(Recurrence.PreviewFailure.InvalidLimit) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview(preview_jan, preview_jan, Recurrence.Rule.Weekly([]), 1) {
    Err(Recurrence.PreviewFailure.NoWeekdays) => Bool.True
    _ => Bool.False
}
expect match Recurrence.preview(preview_jan, preview_jan, Recurrence.Rule.Monthly({ anchor: 32, month_end: Recurrence.MonthEnd.LastDay }), 1) {
    Err(Recurrence.PreviewFailure.InvalidAnchor) => Bool.True
    _ => Bool.False
}
