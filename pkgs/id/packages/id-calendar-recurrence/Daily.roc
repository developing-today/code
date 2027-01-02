# ABI.md drift audit (2027-01-02T13:31:58Z, base 5fecb1b5e577): pure Roc package for
# bounded civil daily recurrence (Daily, Ending, Rule, Preview, FirstMatch, Failure,
# preview; no timezone, alarm, or host capability). Contains zero host FFI bindings
# or ABI export symbols; no ABI.md drift detected. Refs #20792
import Ordinal
import Recurrence

## Bounded civil daily recurrence. No timezone, alarm, or host capability.
Daily := {}.{
    Ending := [Unlimited, Count(U64), Until(Recurrence.Date)].{}
    Rule := {
        start : Recurrence.Date,
        interval : U64,
        ending : Ending,
        excluded : List(Recurrence.Date),
    }.{}
    Preview := { dates : List(Recurrence.Date), truncated : Bool }.{}
    FirstMatch := [Found(Recurrence.Date), NoneInWindow].{}
    Failure := [InvalidDate, ReversedWindow, InvalidInterval, InvalidLimit, InvalidEnding, TooManyExclusions].{}

    ## Return at most limit dates in [from, through]. DTSTART is occurrence
    ## zero; COUNT includes excluded dates and dates before this window.
    ## Truncated is true only when another non-excluded date fits the window.
    preview : Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(Preview, Failure)
    preview = |rule, from, through, limit| {
        if rule.interval < 1 or rule.interval > 3652059 {
            Err(Failure.InvalidInterval)
        } else if limit < 1 or limit > 366 {
            Err(Failure.InvalidLimit)
        } else if List.len(rule.excluded) > 366 {
            Err(Failure.TooManyExclusions)
        } else {
            match (Recurrence.day_index(rule.start), Recurrence.day_index(from), Recurrence.day_index(through)) {
                (Ok(start), Ok(lo), Ok(hi)) => if lo > hi {
                    Err(Failure.ReversedWindow)
                } else if !List.all(rule.excluded, Recurrence.is_valid_date) {
                    Err(Failure.InvalidDate)
                } else {
                    match window_for(rule.ending, start, hi) {
                        Err(problem) => Err(problem)
                        Ok(window) => {
                            skipped = List.map(rule.excluded, known_index)
                            distance = if lo > start { lo - start } else { 0 }
                            quotient = distance / rule.interval
                            first = if distance % rule.interval == 0 { quotient } else { quotient + 1 }
                            Ok(collect(start, rule.interval, first, window, skipped, limit, []))
                        }
                    }
                }
                _ => Err(Failure.InvalidDate)
            }
        }
    }

    ## Return Bool.True iff `date` is an occurrence of `rule` (honoring COUNT, UNTIL, and exclusions).
    occurs_on : Rule, Recurrence.Date -> Try(Bool, Failure)
    occurs_on = |rule, date| match preview(rule, date, date, 1) {
        Err(problem) => Err(problem)
        Ok(res) => Ok(!List.is_empty(res.dates))
    }

    ## Return the first non-excluded occurrence in [from, through], or FirstMatch.NoneInWindow.
    first_in_window : Rule, Recurrence.Date, Recurrence.Date -> Try(FirstMatch, Failure)
    first_in_window = |rule, from, through| match preview(rule, from, through, 1) {
        Err(problem) => Err(problem)
        Ok(res) => match List.get(res.dates, 0) {
            Ok(date) => Ok(FirstMatch.Found(date))
            Err(_) => Ok(FirstMatch.NoneInWindow)
        }
    }

    ## Count non-excluded occurrences in [from, through] up to `limit` (1..=366).
    count_in_window : Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(U64, Failure)
    count_in_window = |rule, from, through, limit| match preview(rule, from, through, limit) {
        Err(problem) => Err(problem)
        Ok(res) => Ok(List.len(res.dates))
    }
}

Window : { through : U64, count : U64 }

window_for : Daily.Ending, U64, U64 -> Try(Window, Daily.Failure)
window_for = |ending, start, through| match ending {
    Daily.Ending.Unlimited => Ok({ through, count: 3652060 })
    Daily.Ending.Count(count) => if count == 0 { Err(Daily.Failure.InvalidEnding) } else { Ok({ through, count }) }
    Daily.Ending.Until(last) => match Recurrence.day_index(last) {
        Err(_) => Err(Daily.Failure.InvalidDate)
        Ok(index) => if index < start {
            Err(Daily.Failure.InvalidEnding)
        } else {
            Ok({ through: if index < through { index } else { through }, count: 3652060 })
        }
    }
}

## All callers first validate input, or generate a known valid month start.
known_index : Recurrence.Date -> U64
known_index = |date| Recurrence.day_index(date) ?? 0

collect : U64, U64, U64, Window, List(U64), U64, List(Recurrence.Date) -> Daily.Preview
collect = |start, interval, serial, window, skipped, limit, dates| {
    # serial is derived from a valid civil window and advances only while
    # the prior ordinal fits, so adding an interval cannot overflow U64.
    index = start + serial * interval
    if serial >= window.count or index > window.through {
        { dates, truncated: Bool.False }
    } else if List.any(skipped, |day| day == index) {
        collect(start, interval, serial + 1, window, skipped, limit, dates)
    } else if List.len(dates) == limit {
        { dates, truncated: Bool.True }
    } else {
        collect(start, interval, serial + 1, window, skipped, limit, List.append(dates, Ordinal.date_at(index)))
    }
}

expect {
    rule : Daily.Rule
    rule = {
        start: { year: 2026, month: 3, day: 1 },
        interval: 2,
        ending: Daily.Ending.Count(4),
        excluded: [{ year: 2026, month: 3, day: 3 }],
    }
    match (
        Daily.occurs_on(rule, { year: 2026, month: 3, day: 1 }),
        Daily.occurs_on(rule, { year: 2026, month: 3, day: 3 }),
        Daily.occurs_on(rule, { year: 2026, month: 3, day: 5 }),
        Daily.occurs_on(rule, { year: 2026, month: 3, day: 9 }),
    ) {
        (Ok(d1), Ok(d3), Ok(d5), Ok(d9)) => d1 and !d3 and d5 and !d9
        _ => Bool.False
    }
}

expect {
    rule : Daily.Rule
    rule = {
        start: { year: 2026, month: 3, day: 1 },
        interval: 3,
        ending: Daily.Ending.Until({ year: 2026, month: 3, day: 10 }),
        excluded: [{ year: 2026, month: 3, day: 4 }],
    }
    match (
        Daily.first_in_window(rule, { year: 2026, month: 3, day: 2 }, { year: 2026, month: 3, day: 10 }),
        Daily.first_in_window(rule, { year: 2026, month: 3, day: 11 }, { year: 2026, month: 3, day: 20 }),
        Daily.count_in_window(rule, { year: 2026, month: 3, day: 1 }, { year: 2026, month: 3, day: 31 }, 10),
    ) {
        (Ok(Daily.FirstMatch.Found(first)), Ok(Daily.FirstMatch.NoneInWindow), Ok(cnt)) =>
            first.year == 2026 and first.month == 3 and first.day == 7 and cnt == 3
        _ => Bool.False
    }
}
