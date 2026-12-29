import Ordinal
import Recurrence

## Reusable civil weekly recurrence with Monday as the week boundary.
## No timezone logic and no iCalendar parsing or serialization.
Weekly := {}.{
    Ending := [Unlimited, Count(U64), Until(Recurrence.Date)].{}
    Rule := {
        start : Recurrence.Date,
        interval : U64,
        weekdays : List(Recurrence.Weekday),
        ending : Ending,
        excluded : List(Recurrence.Date),
    }.{}
    Preview := { dates : List(Recurrence.Date), truncated : Bool }.{}
    Next := [On(Recurrence.Date), None].{}
    Failure := [InvalidDate, ReversedWindow, InvalidInterval, InvalidLimit, InvalidEnding,
        NoWeekdays, StartNotSelected, TooManyExclusions].{}

    ## DTSTART must match a selected weekday. Compare COUNT against the
    ## series before the preview window and exclusions clip its dates.
    preview : Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(Preview, Failure)
    preview = |rule, from, through, limit| {
        if rule.interval < 1 or rule.interval > 521723 {
            Err(Failure.InvalidInterval)
        } else if limit < 1 or limit > 366 {
            Err(Failure.InvalidLimit)
        } else if List.len(rule.excluded) > 366 {
            Err(Failure.TooManyExclusions)
        } else if List.is_empty(rule.weekdays) {
            Err(Failure.NoWeekdays)
        } else {
            match (Recurrence.day_index(rule.start), Recurrence.day_index(from), Recurrence.day_index(through)) {
                (Ok(start), Ok(lo), Ok(hi)) => {
                    if lo > hi {
                        Err(Failure.ReversedWindow)
                    } else if !List.all(rule.excluded, Recurrence.is_valid_date) {
                        Err(Failure.InvalidDate)
                    } else {
                        input = List.map(rule.weekdays, weekday_index)
                        selected = List.keep_if([0.U64, 1, 2, 3, 4, 5, 6], |i| List.any(input, |j| j == i))
                        if !List.any(selected, |i| i == start % 7) {
                            Err(Failure.StartNotSelected)
                        } else match bounds(rule.ending, start, hi) {
                            Err(failure) => Err(failure)
                            Ok(window) => {
                                first_week = start - start % 7
                                step = rule.interval * 7
                                block = if lo > first_week { (lo - first_week) / step } else { 0 }
                                first_count = List.len(List.keep_if(selected, |i| i >= start % 7))
                                prior = if block == 0 { 0 } else { first_count + (block - 1) * List.len(selected) }
                                skipped = List.map(rule.excluded, |date| Recurrence.day_index(date) ?? 0)
                                plan = { step, selected, window, lo, start, skipped, limit }
                                Ok(collect(plan, first_week + block * step, 0, prior, []))
                            }
                        }
                    }
                }
                _ => Err(Failure.InvalidDate)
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

Window : { count : U64, through : U64 }
Plan : { step : U64, selected : List(U64), window : Window, lo : U64, start : U64, skipped : List(U64), limit : U64 }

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

bounds : Weekly.Ending, U64, U64 -> Try(Window, Weekly.Failure)
bounds = |ending, start, through| match ending {
    Weekly.Ending.Unlimited => Ok({ count: 3652060, through })
    Weekly.Ending.Count(count) => if count == 0 { Err(Weekly.Failure.InvalidEnding) } else { Ok({ count, through }) }
    Weekly.Ending.Until(date) => match Recurrence.day_index(date) {
        Err(_) => Err(Weekly.Failure.InvalidDate)
        Ok(last) => if last < start {
            Err(Weekly.Failure.InvalidEnding)
        } else {
            Ok({ count: 3652060, through: if last < through { last } else { through } })
        }
    }
}

collect : Plan, U64, U64, U64, List(Recurrence.Date) -> Weekly.Preview
collect = |plan, week, position, seen, dates| {
    if week > plan.window.through or seen >= plan.window.count {
        { dates, truncated: Bool.False }
    } else match List.get(plan.selected, position) {
        Err(_) => collect(plan, week + plan.step, 0, seen, dates)
        Ok(offset) => {
            day = week + offset
            if day > plan.window.through {
                { dates, truncated: Bool.False }
            } else if day < plan.start {
                collect(plan, week, position + 1, seen, dates)
            } else if day < plan.lo or List.any(plan.skipped, |skip| skip == day) {
                collect(plan, week, position + 1, seen + 1, dates)
            } else if List.len(dates) == plan.limit {
                { dates, truncated: Bool.True }
            } else {
                collect(plan, week, position + 1, seen + 1, List.append(dates, Ordinal.date_at(day)))
            }
        }
    }
}
