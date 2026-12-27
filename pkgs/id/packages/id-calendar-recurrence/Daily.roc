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

year_at : U64, U64, U64 -> U64
year_at = |index, lo, hi| {
    if hi - lo <= 1 {
        lo
    } else {
        mid = lo + (hi - lo) / 2
        first = known_index({ year: mid, month: 1, day: 1 })
        if first > index { year_at(index, lo, mid) } else { year_at(index, mid, hi) }
    }
}

month_at : U64, U64, U64 -> U64
month_at = |index, year, month| {
    if month == 12 {
        month
    } else if known_index({ year, month: month + 1, day: 1 }) > index {
        month
    } else {
        month_at(index, year, month + 1)
    }
}

date_at : U64 -> Recurrence.Date
date_at = |index| {
    year = year_at(index, 1, 10000)
    month = month_at(index, year, 1)
    first = known_index({ year, month, day: 1 })
    { year, month, day: index - first + 1 }
}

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
        collect(start, interval, serial + 1, window, skipped, limit, List.append(dates, date_at(index)))
    }
}
