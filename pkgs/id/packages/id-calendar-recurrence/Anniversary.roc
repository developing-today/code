import Recurrence

## Pure annual countdown. Every call supplies today's civil date; no
## machine time, timezone, locale, state or side effect is consulted.
Anniversary := {}.{
    Feb29Policy := [LeapDayOnly, Feb28, Mar1].{
        is_eq : Feb29Policy, Feb29Policy -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Feb29Policy -> U64
        rank = |value| match value {
            LeapDayOnly => 0
            Feb28 => 1
            Mar1 => 2
        }
    }
    Annual := { month : U64, day : U64, feb29 : Feb29Policy }.{
        is_eq : Annual, Annual -> Bool
        is_eq = |a, b| a.month == b.month and a.day == b.day and a.feb29 == b.feb29
    }
    Countdown := { occurrence : Recurrence.Date, days : U64 }.{
        is_eq : Countdown, Countdown -> Bool
        is_eq = |a, b| a.occurrence == b.occurrence and a.days == b.days
    }
    Failure := [InvalidToday, InvalidRule, NoLaterDate].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidToday => 0
            InvalidRule => 1
            NoLaterDate => 2
        }
    }

    ## True when month and day form a valid Gregorian calendar date (including Feb 29).
    is_valid_rule : Annual -> Bool
    is_valid_rule = |rule| Recurrence.is_valid_date({ year: 2000, month: rule.month, day: rule.day })

    ## Resolve the observed civil date for an annual rule in a specific year (1..=9999).
    ## Returns NoLaterDate when a LeapDayOnly rule is queried on a non-leap year.
    on_year : U64, Annual -> Try(Recurrence.Date, Failure)
    on_year = |year, rule| {
        if year < 1 or year > 9999 {
            Err(Failure.InvalidToday)
        } else if !is_valid_rule(rule) {
            Err(Failure.InvalidRule)
        } else {
            match in_year(year, rule) {
                Ok(date) => Ok(date)
                Err(_) => Err(Failure.NoLaterDate)
            }
        }
    }

    ## Report whether today is an observed occurrence of the annual rule.
    occurs_on : Recurrence.Date, Annual -> Try(Bool, Failure)
    occurs_on = |today, rule| match Recurrence.day_index(today) {
        Err(_) => Err(Failure.InvalidToday)
        Ok(_) =>
            if !is_valid_rule(rule) {
                Err(Failure.InvalidRule)
            } else {
                match in_year(today.year, rule) {
                    Err(_) => Ok(Bool.False)
                    Ok(occurrence) => Ok(
                        occurrence.year == today.year
                            and occurrence.month == today.month
                            and occurrence.day == today.day
                    )
                }
            }
    }

    ## Return only the non-negative civil-day countdown until the next occurrence.
    days_until : Recurrence.Date, Annual -> Try(U64, Failure)
    days_until = |today, rule| match next(today, rule) {
        Err(reason) => Err(reason)
        Ok(countdown) => Ok(countdown.days)
    }

    next : Recurrence.Date, Annual -> Try(Countdown, Failure)
    next = |today, rule| match Recurrence.day_index(today) {
        Err(_) => Err(Failure.InvalidToday)
        Ok(minimum) =>
            # A known Gregorian leap year validates every allowable
            # annual month/day, including Feb 29 but not April 31.
            if !is_valid_rule(rule) {
                Err(Failure.InvalidRule)
            } else {
                seek(today.year, minimum, rule)
            }
    }
}

in_year : U64, Anniversary.Annual -> Try(Recurrence.Date, {})
in_year = |year, rule| {
    date = { year, month: rule.month, day: rule.day }
    if Recurrence.is_valid_date(date) {
        Ok(date)
    } else {
        # On a valid rule and year, only a non-leap February 29 can fail.
        match rule.feb29 {
            Anniversary.Feb29Policy.LeapDayOnly => Err({})
            Anniversary.Feb29Policy.Feb28 => Ok({ year, month: 2, day: 28 })
            Anniversary.Feb29Policy.Mar1 => Ok({ year, month: 3, day: 1 })
        }
    }
}

seek : U64, U64, Anniversary.Annual -> Try(Anniversary.Countdown, Anniversary.Failure)
seek = |year, minimum, rule| match in_year(year, rule) {
    Err(_) => next_year(year, minimum, rule)
    Ok(occurrence) => match Recurrence.day_index(occurrence) {
        Err(_) => Err(Anniversary.Failure.InvalidRule)
        Ok(day_number) =>
            if day_number >= minimum {
                Ok({ occurrence, days: day_number - minimum })
            } else {
                next_year(year, minimum, rule)
            }
    }
}

next_year : U64, U64, Anniversary.Annual -> Try(Anniversary.Countdown, Anniversary.Failure)
next_year = |year, minimum, rule| {
    if year < 9999 {
        seek(year + 1, minimum, rule)
    } else {
        Err(Anniversary.Failure.NoLaterDate)
    }
}

is_due : Try(Anniversary.Countdown, Anniversary.Failure), U64, U64, U64, U64 -> Bool
is_due = |result, year, month, day, days| match result {
    Err(_) => Bool.False
    Ok(answer) =>
        answer.occurrence.year == year and answer.occurrence.month == month and
        answer.occurrence.day == day and answer.days == days
}

leap_only : Anniversary.Annual
leap_only = { month: 2, day: 29, feb29: Anniversary.Feb29Policy.LeapDayOnly }

century : Recurrence.Date
century = { year: 2100, month: 2, day: 28 }

expect is_due(Anniversary.next({ year: 2026, month: 6, day: 12 }, { month: 6, day: 12, feb29: Anniversary.Feb29Policy.LeapDayOnly }), 2026, 6, 12, 0)
expect is_due(Anniversary.next({ year: 2026, month: 12, day: 31 }, { month: 1, day: 1, feb29: Anniversary.Feb29Policy.LeapDayOnly }), 2027, 1, 1, 1)
expect is_due(Anniversary.next(century, leap_only), 2104, 2, 29, 1461)
expect is_due(Anniversary.next(century, { ..leap_only, feb29: Anniversary.Feb29Policy.Feb28 }), 2100, 2, 28, 0)
expect is_due(Anniversary.next(century, { ..leap_only, feb29: Anniversary.Feb29Policy.Mar1 }), 2100, 3, 1, 1)
expect is_due(Anniversary.next({ year: 2000, month: 2, day: 28 }, { ..leap_only, feb29: Anniversary.Feb29Policy.Mar1 }), 2000, 2, 29, 1)
expect is_due(Anniversary.next({ year: 2024, month: 2, day: 29 }, leap_only), 2024, 2, 29, 0)
expect is_due(Anniversary.next({ year: 9999, month: 12, day: 31 }, { month: 12, day: 31, feb29: Anniversary.Feb29Policy.LeapDayOnly }), 9999, 12, 31, 0)
expect is_due(Anniversary.next({ year: 1, month: 1, day: 1 }, { month: 1, day: 2, feb29: Anniversary.Feb29Policy.LeapDayOnly }), 1, 1, 2, 1)

expect match Anniversary.next({ year: 2100, month: 2, day: 29 }, leap_only) {
    Err(Anniversary.Failure.InvalidToday) => Bool.True
    _ => Bool.False
}

expect match Anniversary.next(century, { month: 4, day: 31, feb29: Anniversary.Feb29Policy.Feb28 }) {
    Err(Anniversary.Failure.InvalidRule) => Bool.True
    _ => Bool.False
}

expect match Anniversary.next({ year: 9999, month: 12, day: 31 }, leap_only) {
    Err(Anniversary.Failure.NoLaterDate) => Bool.True
    _ => Bool.False
}

expect Anniversary.is_valid_rule(leap_only)
expect !Anniversary.is_valid_rule({ month: 4, day: 31, feb29: Anniversary.Feb29Policy.Feb28 })
expect !Anniversary.is_valid_rule({ month: 0, day: 1, feb29: Anniversary.Feb29Policy.Feb28 })
expect Anniversary.on_year(2024, leap_only) == Ok({ year: 2024, month: 2, day: 29 })
expect Anniversary.on_year(2100, { ..leap_only, feb29: Anniversary.Feb29Policy.Feb28 }) == Ok({ year: 2100, month: 2, day: 28 })
expect Anniversary.on_year(2100, { ..leap_only, feb29: Anniversary.Feb29Policy.Mar1 }) == Ok({ year: 2100, month: 3, day: 1 })
expect Anniversary.on_year(2100, leap_only) == Err(Anniversary.Failure.NoLaterDate)
expect Anniversary.on_year(0, leap_only) == Err(Anniversary.Failure.InvalidToday)
expect Anniversary.on_year(2026, { month: 2, day: 30, feb29: Anniversary.Feb29Policy.Feb28 }) == Err(Anniversary.Failure.InvalidRule)
expect Anniversary.occurs_on({ year: 2024, month: 2, day: 29 }, leap_only) == Ok(Bool.True)
expect Anniversary.occurs_on(century, leap_only) == Ok(Bool.False)
expect Anniversary.occurs_on(century, { ..leap_only, feb29: Anniversary.Feb29Policy.Feb28 }) == Ok(Bool.True)
expect Anniversary.occurs_on({ year: 2100, month: 3, day: 1 }, { ..leap_only, feb29: Anniversary.Feb29Policy.Mar1 }) == Ok(Bool.True)
expect Anniversary.days_until(century, leap_only) == Ok(1461)
expect Anniversary.days_until(century, { ..leap_only, feb29: Anniversary.Feb29Policy.Feb28 }) == Ok(0)
expect Anniversary.days_until({ year: 9999, month: 12, day: 31 }, leap_only) == Err(Anniversary.Failure.NoLaterDate)
