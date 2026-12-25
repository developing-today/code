import cal.Daily
import cal.Recurrence

DailyConsumer := {}.{}

jan : U64 -> Recurrence.Date
jan = |day| { year: 2028, month: 1, day }

## One day at a time: compare the public ordinal-jumping implementation
## against integer positions within a fixed month, not its date helpers.
scan : U64, U64, U64, U64, U64, U64, U64, U64, List(Recurrence.Date) -> List(Recurrence.Date)
scan = |day, start, from, through, interval, count, skip, seen, dates| {
    if day > through or seen >= count {
        dates
    } else if day < start {
        scan(day + 1, start, from, through, interval, count, skip, seen, dates)
    } else if (day - start) % interval != 0 {
        scan(day + 1, start, from, through, interval, count, skip, seen, dates)
    } else {
        next = if day < from or day == skip { dates } else { List.append(dates, jan(day)) }
        scan(day + 1, start, from, through, interval, count, skip, seen + 1, next)
    }
}

date_key : Recurrence.Date -> U64
date_key = |d| d.year * 10000 + d.month * 100 + d.day

matches_preview : Try(Daily.Preview, Daily.Failure), List(Recurrence.Date), Bool -> Bool
matches_preview = |result, expected, truncated| match result {
    Ok(out) => out.truncated == truncated and List.map(out.dates, date_key) == List.map(expected, date_key)
    Err(_) => Bool.False
}

failure_code : Try(Daily.Preview, Daily.Failure) -> U64
failure_code = |result| match result {
    Ok(_) => 0
    Err(Daily.Failure.InvalidDate) => 1
    Err(Daily.Failure.ReversedWindow) => 2
    Err(Daily.Failure.InvalidInterval) => 3
    Err(Daily.Failure.InvalidLimit) => 4
    Err(Daily.Failure.InvalidEnding) => 5
    Err(Daily.Failure.TooManyExclusions) => 6
}

count_case : U64, U64, U64, U64, U64, U64 -> Bool
count_case = |start, from, through, interval, count, skip| {
    rule : Daily.Rule
    rule = { start: jan(start), interval, ending: Daily.Ending.Count(count), excluded: [jan(skip)] }
    matches_preview(Daily.preview(rule, jan(from), jan(through), 31), scan(1, start, from, through, interval, count, skip, 0, []), Bool.False)
}

expect count_case(1, 1, 10, 1, 6, 3)
expect count_case(3, 4, 20, 2, 4, 3)
expect count_case(2, 5, 26, 3, 5, 7)
expect count_case(24, 25, 31, 4, 7, 28)
expect count_case(26, 29, 31, 2, 2, 28)

expect {
    rule : Daily.Rule
    rule = { start: jan(1), interval: 3, ending: Daily.Ending.Until(jan(10)), excluded: [jan(4)] }
    matches_preview(Daily.preview(rule, jan(4), jan(11), 5), [jan(7), jan(10)], Bool.False)
}

expect {
    rule : Daily.Rule
    rule = { start: jan(1), interval: 2, ending: Daily.Ending.Count(3), excluded: [jan(3), jan(5)] }
    matches_preview(Daily.preview(rule, jan(1), jan(10), 1), [jan(1)], Bool.False)
        and matches_preview(Daily.preview({ ..rule, excluded: [jan(3)] }, jan(1), jan(10), 1), [jan(1)], Bool.True)
}

expect {
    before = { year: 2100, month: 2, day: 28 }
    after = { year: 2100, month: 3, day: 1 }
    rule : Daily.Rule
    rule = { start: before, interval: 1, ending: Daily.Ending.Unlimited, excluded: [] }
    matches_preview(Daily.preview(rule, before, after, 2), [before, after], Bool.False)
}

expect {
    last = { year: 9999, month: 12, day: 31 }
    rule : Daily.Rule
    rule = { start: last, interval: 3652059, ending: Daily.Ending.Unlimited, excluded: [] }
    matches_preview(Daily.preview(rule, last, last, 1), [last], Bool.False)
}

expect {
    rule : Daily.Rule
    rule = { start: jan(2), interval: 1, ending: Daily.Ending.Unlimited, excluded: [] }
    failure_code(Daily.preview({ ..rule, interval: 0 }, jan(1), jan(3), 3)) == 3
        and failure_code(Daily.preview(rule, jan(3), jan(1), 3)) == 2
        and failure_code(Daily.preview(rule, jan(1), jan(3), 0)) == 4
        and failure_code(Daily.preview({ ..rule, ending: Daily.Ending.Count(0) }, jan(1), jan(3), 3)) == 5
        and failure_code(Daily.preview({ ..rule, ending: Daily.Ending.Until(jan(1)) }, jan(1), jan(3), 3)) == 5
        and failure_code(Daily.preview({ ..rule, excluded: List.repeat(jan(1), 367) }, jan(1), jan(3), 3)) == 6
        and failure_code(Daily.preview({ ..rule, excluded: [jan(0)] }, jan(1), jan(3), 3)) == 1
}

expect {
    first : Recurrence.Date
    first = { year: 1, month: 1, day: 1 }
    next : Recurrence.Date
    next = { year: 1, month: 1, day: 2 }
    rule : Daily.Rule
    rule = { start: first, interval: 1, ending: Daily.Ending.Count(2), excluded: [] }
    matches_preview(Daily.preview(rule, first, next, 2), [first, next], Bool.False)
}

expect {
    first : Recurrence.Date
    first = { year: 2000, month: 2, day: 28 }
    leap : Recurrence.Date
    leap = { year: 2000, month: 2, day: 29 }
    next : Recurrence.Date
    next = { year: 2000, month: 3, day: 1 }
    rule : Daily.Rule
    rule = { start: first, interval: 1, ending: Daily.Ending.Unlimited, excluded: [] }
    matches_preview(Daily.preview(rule, first, next, 3), [first, leap, next], Bool.False)
}

## Index zero is December 27. Convert this bounded civil range directly;
## do not use production ordinal helpers or jump by the rule interval.
cross_year_day : U64 -> Recurrence.Date
cross_year_day = |offset| {
    if offset < 5 { { year: 2027, month: 12, day: offset + 27 } }
    else { { year: 2028, month: 1, day: offset - 4 } }
}

cross_year_until_case : U64, U64, U64, U64 -> Bool
cross_year_until_case = |interval, window_start, until, limit| {
    offsets = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    included = List.keep_if(offsets, |day|
        day >= window_start and day <= until and day % interval == 0 and day != 4 and day != 9)
    rule : Daily.Rule
    rule = {
        start: cross_year_day(0),
        interval,
        ending: Daily.Ending.Until(cross_year_day(until)),
        excluded: [cross_year_day(4), cross_year_day(9)],
    }
    result = Daily.preview(rule, cross_year_day(window_start), cross_year_day(16), limit)
    matches_preview(result, List.map(List.take_first(included, limit), cross_year_day), List.len(included) > limit)
}

expect List.all([1.U64, 2, 3, 5], |interval|
    List.all([0.U64, 3, 7, 13], |from|
        List.all([5.U64, 10, 16], |until|
            List.all([1.U64, 3, 17], |limit| cross_year_until_case(interval, from, until, limit)))))
