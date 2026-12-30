import Anniversary
import Recurrence

## Bounded civil yearly recurrence; no clock, timezones, or host effects.
Yearly := {}.{
    Ending := [Unlimited, Count(U64), Until(Recurrence.Date)].{}
    Rule := {
        start : Recurrence.Date,
        interval : U64,
        feb29 : Anniversary.Feb29Policy,
        ending : Ending,
        excluded : List(Recurrence.Date),
    }.{}
    Preview := { dates : List(Recurrence.Date), truncated : Bool }.{}
    Next := [On(Recurrence.Date), None].{}
    Failure := [InvalidDate, ReversedWindow, InvalidInterval, InvalidLimit, InvalidEnding, TooManyExclusions].{}

    ## Inclusive window. Missing leap dates never consume COUNT; valid
    ## occurrences before the window or excluded by the caller do consume it.
    preview : Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(Preview, Failure)
    preview = |rule, from, through, limit| {
        if rule.interval < 1 or rule.interval > 9999 {
            Err(Failure.InvalidInterval)
        } else if limit < 1 or limit > 366 {
            Err(Failure.InvalidLimit)
        } else if List.len(rule.excluded) > 366 {
            Err(Failure.TooManyExclusions)
        } else if !Recurrence.is_valid_date(rule.start) or !Recurrence.is_valid_date(from) or
            !Recurrence.is_valid_date(through) or !List.all(rule.excluded, Recurrence.is_valid_date) {
            Err(Failure.InvalidDate)
        } else if key(from) > key(through) {
            Err(Failure.ReversedWindow)
        } else {
            match bounds(rule.ending, rule.start, through) {
                Err(reason) => Err(reason)
                Ok(window) => {
                    skipped = List.map(rule.excluded, key)
                    Ok(collect(rule, rule.start.year, 0, key(from), window, skipped, limit, []))
                }
            }
        }
    }

    ## True when date is a non-excluded occurrence of rule.
    occurs_on : Rule, Recurrence.Date -> Try(Bool, Failure)
    occurs_on = |rule, date| match preview(rule, date, date, 1) {
        Err(failure) => Err(failure)
        Ok(result) => Ok(!List.is_empty(result.dates))
    }

    ## First non-excluded occurrence in [from, through], or Next.None.
    next_on_or_after : Rule, Recurrence.Date, Recurrence.Date -> Try(Next, Failure)
    next_on_or_after = |rule, from, through| match preview(rule, from, through, 1) {
        Err(failure) => Err(failure)
        Ok(result) => match List.first(result.dates) {
            Ok(date) => Ok(Next.On(date))
            Err(_) => Ok(Next.None)
        }
    }
}

Bounds : { max_date : U64, max_year : U64, count : U64 }

key : Recurrence.Date -> U64
key = |date| date.year * 10000 + date.month * 100 + date.day

bounds : Yearly.Ending, Recurrence.Date, Recurrence.Date -> Try(Bounds, Yearly.Failure)
bounds = |ending, start, through| {
    whole = { max_date: key(through), max_year: through.year, count: 9999.U64 }
    match ending {
        Yearly.Ending.Unlimited => Ok(whole)
        Yearly.Ending.Count(count) => if count == 0 { Err(Yearly.Failure.InvalidEnding) } else { Ok({ ..whole, count }) }
        Yearly.Ending.Until(last) => if !Recurrence.is_valid_date(last) {
            Err(Yearly.Failure.InvalidDate)
        } else if key(last) < key(start) {
            Err(Yearly.Failure.InvalidEnding)
        } else if key(last) < whole.max_date {
            Ok({ ..whole, max_date: key(last), max_year: last.year })
        } else {
            Ok(whole)
        }
    }
}

project : U64, Yearly.Rule -> Try(Recurrence.Date, {})
project = |year, rule| {
    date = { year, month: rule.start.month, day: rule.start.day }
    if Recurrence.is_valid_date(date) {
        Ok(date)
    } else {
        # A validated DTSTART and a supported candidate year leave only Feb 29.
        match rule.feb29 {
            Anniversary.Feb29Policy.LeapDayOnly => Err({})
            Anniversary.Feb29Policy.Feb28 => Ok({ year, month: 2, day: 28 })
            Anniversary.Feb29Policy.Mar1 => Ok({ year, month: 3, day: 1 })
        }
    }
}

collect : Yearly.Rule, U64, U64, U64, Bounds, List(U64), U64, List(Recurrence.Date) -> Yearly.Preview
collect = |rule, year, seen, min_date, window, skipped, limit, dates| {
    if year > window.max_year or seen >= window.count {
        { dates, truncated: Bool.False }
    } else {
        next_year = year + rule.interval
        match project(year, rule) {
            Err(_) => collect(rule, next_year, seen, min_date, window, skipped, limit, dates)
            Ok(date) => {
                date_key = key(date)
                if date_key > window.max_date {
                    { dates, truncated: Bool.False }
                } else if date_key < min_date or List.any(skipped, |e| e == date_key) {
                    collect(rule, next_year, seen + 1, min_date, window, skipped, limit, dates)
                } else if List.len(dates) == limit {
                    { dates, truncated: Bool.True }
                } else {
                    collect(rule, next_year, seen + 1, min_date, window, skipped, limit, List.append(dates, date))
                }
            }
        }
    }
}
