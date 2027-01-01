import Recurrence

## Bounded civil monthly recurrence, with no clock or time zone.
Monthly := {}.{
    Ending := [Unlimited, Count(U64), Until(Recurrence.Date)].{}
    Rule := {
        start : Recurrence.Date,
        interval : U64,
        month_end : Recurrence.MonthEnd,
        ending : Ending,
        excluded : List(Recurrence.Date),
    }.{}
    Preview := { dates : List(Recurrence.Date), truncated : Bool }.{}
    Next := [On(Recurrence.Date), None].{}
    Failure := [InvalidDate, ReversedWindow, InvalidInterval, InvalidLimit, InvalidEnding, TooManyExclusions].{}

    PositionFailure := [InvalidMonth, NoWeekdays, InvalidPositions].{}

    ## Select BYSETPOS-style positions within one civil month after filtering
    ## to the given weekdays. Positions are one-based, negative from the end;
    ## repeated/overlapping positions yield one chronological date. Outside
    ## the candidate set does not select a date. This is not RRULE expansion.
    weekday_positions : U64, U64, List(Recurrence.Weekday), List(I64) -> Try(List(Recurrence.Date), PositionFailure)
    weekday_positions = |year, month, weekdays, positions| {
        if !Recurrence.is_valid_date({ year, month, day: 1 }) {
            Err(PositionFailure.InvalidMonth)
        } else if List.is_empty(weekdays) {
            Err(PositionFailure.NoWeekdays)
        } else if List.is_empty(positions) or List.len(positions) > 366 or
            List.any(positions, |pos| pos == 0 or pos < -366 or pos > 366) {
            Err(PositionFailure.InvalidPositions)
        } else {
            days = List.map_with_index(List.repeat(0.U8, 31), |_, i| { year, month, day: i + 1 })
            candidates = List.keep_if(days, |date| Recurrence.occurs_on(date, Recurrence.Rule.Weekly(weekdays)))
            n = U64.to_i64_wrap(List.len(candidates))
            indexed = List.map_with_index(candidates, |date, i| { date, index: U64.to_i64_wrap(i) })
            selected = List.keep_if(indexed, |item| List.any(positions, |pos|
                pos == item.index + 1 or pos == item.index - n))
            Ok(List.map(selected, |item| item.date))
        }
    }

    ## Inclusive preview window. Step on the original DTSTART month lattice:
    ## clamping February to its last day never changes the original anchor.
    ## Skipped short months do not consume COUNT; excluded valid dates do.
    preview : Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(Preview, Failure)
    preview = |rule, from, through, limit| {
        if rule.interval < 1 or rule.interval > 119988 {
            Err(Failure.InvalidInterval)
        } else if limit < 1 or limit > 366 {
            Err(Failure.InvalidLimit)
        } else if List.len(rule.excluded) > 366 {
            Err(Failure.TooManyExclusions)
        } else if !Recurrence.is_valid_date(rule.start) or !Recurrence.is_valid_date(from) or
            !Recurrence.is_valid_date(through) or !List.all(rule.excluded, Recurrence.is_valid_date) {
            Err(Failure.InvalidDate)
        } else if date_key(from) > date_key(through) {
            Err(Failure.ReversedWindow)
        } else {
            match bounds(rule.ending, rule.start, through) {
                Err(failure) => Err(failure)
                Ok(window) => {
                    start = slot(rule.start)
                    from_slot = slot(from)
                    aligned = if from_slot <= start { start } else {
                        distance = from_slot - start
                        start + ((distance + rule.interval - 1) / rule.interval) * rule.interval
                    }
                    first = match rule.ending {
                        Ending.Count(_) => start
                        _ => aligned
                    }
                    skipped = List.map(rule.excluded, date_key)
                    Ok(collect(rule, first, 0, date_key(from), window, skipped, limit, []))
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

Bounds : { end_key : U64, end_slot : U64, count : U64 }

slot : Recurrence.Date -> U64
slot = |date| (date.year - 1) * 12 + date.month - 1

date_key : Recurrence.Date -> U64
date_key = |date| date.year * 10000 + date.month * 100 + date.day

bounds : Monthly.Ending, Recurrence.Date, Recurrence.Date -> Try(Bounds, Monthly.Failure)
bounds = |ending, start, through| {
    full = { end_key: date_key(through), end_slot: slot(through), count: 119988.U64 }
    match ending {
        Monthly.Ending.Unlimited => Ok(full)
        Monthly.Ending.Count(n) =>
            if n == 0 { Err(Monthly.Failure.InvalidEnding) } else { Ok({ ..full, count: n }) }
        Monthly.Ending.Until(last) =>
            if !Recurrence.is_valid_date(last) {
                Err(Monthly.Failure.InvalidDate)
            } else if date_key(last) < date_key(start) {
                Err(Monthly.Failure.InvalidEnding)
            } else if date_key(last) < full.end_key {
                Ok({ ..full, end_key: date_key(last), end_slot: slot(last) })
            } else {
                Ok(full)
            }
    }
}

last_valid : Recurrence.Date -> Recurrence.Date
last_valid = |date| {
    if Recurrence.is_valid_date(date) { date }
    else { last_valid({ ..date, day: date.day - 1 }) }
}

collect : Monthly.Rule, U64, U64, U64, Bounds, List(U64), U64, List(Recurrence.Date) -> Monthly.Preview
collect = |rule, month_slot, seen, from_key, window, skipped, limit, dates| {
    if month_slot > window.end_slot or seen >= window.count {
        { dates, truncated: Bool.False }
    } else {
        requested : Recurrence.Date
        requested = { year: month_slot / 12 + 1, month: month_slot % 12 + 1, day: rule.start.day }
        next = month_slot + rule.interval
        skip_short = match rule.month_end {
            Recurrence.MonthEnd.SkipMonth => Bool.True
            Recurrence.MonthEnd.LastDay => Bool.False
        }
        if skip_short and !Recurrence.is_valid_date(requested) {
            collect(rule, next, seen, from_key, window, skipped, limit, dates)
        } else {
            date = last_valid(requested)
            key = date_key(date)
            if key > window.end_key {
                { dates, truncated: Bool.False }
            } else if key < from_key or List.any(skipped, |excluded| excluded == key) {
                collect(rule, next, seen + 1, from_key, window, skipped, limit, dates)
            } else if List.len(dates) == limit {
                { dates, truncated: Bool.True }
            } else {
                collect(rule, next, seen + 1, from_key, window, skipped, limit, List.append(dates, date))
            }
        }
    }
}
