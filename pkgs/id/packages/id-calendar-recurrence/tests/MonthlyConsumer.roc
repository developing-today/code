import cal.Monthly
import cal.Recurrence

MonthlyConsumer := {}.{}

start : Recurrence.Date
start = { year: 2100, month: 1, day: 31 }

d : U64, U64 -> Recurrence.Date
d = |month, day| { year: 2100, month, day }

k : Recurrence.Date -> U64
k = |date| date.year * 10000 + date.month * 100 + date.day

matches : Try(Monthly.Preview, Monthly.Failure), List(U64), Bool -> Bool
matches = |result, expected, truncated| match result {
    Ok(out) => List.map(out.dates, k) == expected and out.truncated == truncated
    Err(_) => Bool.False
}

## Independent fixed Jan–Aug 2100 civil day table, where February has 28 days.
## Expand every day and select by calendar membership, not package date helpers.
oracle : U64, Bool, U64 -> List(U64)
oracle = |every, clamp, count| {
    lengths = [31.U64, 28, 31, 30, 31, 30, 31, 31]
    month_ends = List.map_with_index(lengths, |days, offset| { days, offset })
    candidates = List.fold(month_ends, [], |acc, m| {
        days = List.map_with_index(List.repeat(0.U8, m.days), |_, i| i + 1)
        wanted = List.keep_if(days, |day|
            m.offset % every == 0 and (day == 31 or (clamp and day == m.days)))
        List.concat(acc, List.map(wanted, |day| k(d(m.offset + 1, day))))
    })
    List.keep_if(List.take_first(candidates, count), |x| x >= 21000301 and x != 21000531)
}

case_rule : U64, Recurrence.MonthEnd, U64 -> Monthly.Rule
case_rule = |interval, month_end, count| {
    start, interval, month_end, ending: Monthly.Ending.Count(count), excluded: [d(5, 31)],
}

expect List.all([1.U64, 2, 3, 4], |every| List.all([1.U64, 3, 5, 12], |count| {
    clamp = case_rule(every, Recurrence.MonthEnd.LastDay, count)
    skip = case_rule(every, Recurrence.MonthEnd.SkipMonth, count)
    matches(Monthly.preview(clamp, d(3, 1), d(8, 31), 20), oracle(every, Bool.True, count), Bool.False) and
        matches(Monthly.preview(skip, d(3, 1), d(8, 31), 20), oracle(every, Bool.False, count), Bool.False)
}))

expect {
    basic = case_rule(1, Recurrence.MonthEnd.LastDay, 4)
    matches(Monthly.preview(basic, d(2, 28), d(4, 30), 3), [21000228, 21000331, 21000430], Bool.False) and
        matches(Monthly.preview(basic, d(2, 28), d(4, 30), 2), [21000228, 21000331], Bool.True)
}

expect {
    basic = case_rule(2, Recurrence.MonthEnd.LastDay, 4)
    until = { ..basic, ending: Monthly.Ending.Until(d(7, 31)) }
    open = { ..basic, ending: Monthly.Ending.Unlimited }
    matches(Monthly.preview(until, d(4, 10), d(8, 1), 1), [21000731], Bool.False) and
        matches(Monthly.preview(open, d(4, 10), d(8, 1), 1), [21000731], Bool.False)
}

expect {
    from : Recurrence.Date
    from = { year: 2023, month: 12, day: 31 }
    through : Recurrence.Date
    through = { year: 2024, month: 5, day: 31 }
    basic = case_rule(2, Recurrence.MonthEnd.LastDay, 15)
    rule = { ..basic, start: from, ending: Monthly.Ending.Unlimited, excluded: [] }
    matches(Monthly.preview(rule, from, through, 3), [20231231, 20240229, 20240430], Bool.False)
}

expect {
    final : Recurrence.Date
    final = { year: 9999, month: 12, day: 31 }
    basic = case_rule(119988, Recurrence.MonthEnd.SkipMonth, 10)
    rule = { ..basic, start: final, excluded: [] }
    matches(Monthly.preview(rule, final, final, 1), [99991231], Bool.False)
}

expect match Monthly.preview(case_rule(0, Recurrence.MonthEnd.SkipMonth, 1), start, start, 1) {
    Err(Monthly.Failure.InvalidInterval) => Bool.True
    _ => Bool.False
}

expect match Monthly.preview(case_rule(1, Recurrence.MonthEnd.SkipMonth, 0), start, start, 1) {
    Err(Monthly.Failure.InvalidEnding) => Bool.True
    _ => Bool.False
}

## Literal civil oracle: every second month from Dec 2023 visits Dec,
## Feb, Apr, Jun, Aug and Oct. Dec consumes COUNT before the window.
leap_count_rule : Recurrence.MonthEnd -> Monthly.Rule
leap_count_rule = |month_end| {
    start: { year: 2023, month: 12, day: 31 },
    interval: 2,
    month_end,
    ending: Monthly.Ending.Count(3),
    excluded: [{ year: 2024, month: 2, day: 29 }],
}

expect {
    from : Recurrence.Date
    from = { year: 2024, month: 1, day: 1 }
    through : Recurrence.Date
    through = { year: 2024, month: 10, day: 31 }
    # The clamped leap day is valid and consumes COUNT even though excluded.
    rule = leap_count_rule(Recurrence.MonthEnd.LastDay)
    matches(Monthly.preview(rule, from, through, 1), [20240430], Bool.False)
}

expect {
    from : Recurrence.Date
    from = { year: 2024, month: 1, day: 1 }
    through : Recurrence.Date
    through = { year: 2024, month: 10, day: 31 }
    # Feb, Apr and Jun lack day 31: none consume COUNT in skip mode.
    rule = leap_count_rule(Recurrence.MonthEnd.SkipMonth)
    matches(Monthly.preview(rule, from, through, 2), [20240831, 20241031], Bool.False) and
        matches(Monthly.preview(rule, from, through, 1), [20240831], Bool.True)
}

## Jan–Jun 2100 ends: this literal table is independent of the expander.
## Use run bounds immediately around February and April month ends.
until_model : U64, Bool, U64, U64 -> List(U64)
until_model = |interval, clamp, from, stop| {
    ends = [21000131.U64, 21000228, 21000331, 21000430, 21000531, 21000630]
    dates = List.map_with_index(ends, |date, i| { date, i })
    active = List.keep_if(dates, |row| row.i % interval == 0 and
        (clamp or row.date % 100 == 31) and row.date >= from and
        row.date <= stop and row.date != 21000331)
    List.map(active, |row| row.date)
}

until_case : U64, Recurrence.MonthEnd, Recurrence.Date, Recurrence.Date, U64 -> Bool
until_case = |interval, policy, from, stop, limit| {
    rule : Monthly.Rule
    rule = { start, interval, month_end: policy, ending: Monthly.Ending.Until(stop), excluded: [d(3, 31)] }
    clamp = match policy {
        Recurrence.MonthEnd.LastDay => Bool.True
        Recurrence.MonthEnd.SkipMonth => Bool.False
    }
    expected = until_model(interval, clamp, k(from), k(stop))
    matches(Monthly.preview(rule, from, d(6, 30), limit),
        List.take_first(expected, limit), List.len(expected) > limit)
}

expect List.all([1.U64, 2, 3], |interval|
    List.all([Recurrence.MonthEnd.LastDay, Recurrence.MonthEnd.SkipMonth], |policy|
        List.all([d(2, 1), d(2, 28), d(4, 1)], |from|
            List.all([d(2, 27), d(2, 28), d(4, 29), d(4, 30), d(6, 30)], |stop|
                List.all([1.U64, 2, 5], |limit| until_case(interval, policy, from, stop, limit))))))

expect {
    clamp_rule = {
        start: { year: 2024, month: 1, day: 31 },
        interval: 1,
        month_end: Recurrence.MonthEnd.LastDay,
        ending: Monthly.Ending.Count(3),
        excluded: [],
    }
    skip_rule = {
        start: { year: 2024, month: 1, day: 31 },
        interval: 1,
        month_end: Recurrence.MonthEnd.SkipMonth,
        ending: Monthly.Ending.Count(2),
        excluded: [],
    }
    feb_clamped = match Monthly.occurs_on(clamp_rule, { year: 2024, month: 2, day: 29 }) {
        Ok(hit) => hit
        Err(_) => Bool.False
    }
    skip_jumps_to_mar = match Monthly.next_on_or_after(skip_rule, { year: 2024, month: 2, day: 1 }, { year: 2024, month: 5, day: 31 }) {
        Ok(Monthly.Next.On(date)) => date.year == 2024 and date.month == 3 and date.day == 31
        _ => Bool.False
    }
    past_end = match Monthly.next_on_or_after(clamp_rule, { year: 2024, month: 4, day: 1 }, { year: 2024, month: 6, day: 30 }) {
        Ok(Monthly.Next.None) => Bool.True
        _ => Bool.False
    }
    feb_clamped and skip_jumps_to_mar and past_end
}

# RFC 5545 monthly weekday set position, with independently known civil days.
business_days = [Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday, Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday]
position_days : U64, U64, List(Recurrence.Weekday), List(I64) -> List(U64)
position_days = |year, month, weekdays, positions| match Monthly.weekday_positions(year, month, weekdays, positions) {
    Ok(dates) => List.map(dates, k)
    Err(_) => [0]
}
expect position_days(1997, 9, business_days, [-1]) == [19970930]
expect position_days(1997, 10, business_days, [-1]) == [19971031]
expect position_days(1997, 11, business_days, [-1]) == [19971128]
expect position_days(2024, 2, business_days, [-1, 1, 21, 1, -21, 366, -366]) == [20240201, 20240229]
expect position_days(2100, 2, business_days, [-1]) == [21000226]
expect position_days(2024, 2, [Recurrence.Weekday.Monday, Recurrence.Weekday.Monday], [2, -1]) == [20240212, 20240226]
expect position_days(2024, 2, [Recurrence.Weekday.Monday], [5, -5]) == []
expect position_days(9999, 12, business_days, [-1]) == [99991231]
expect match Monthly.weekday_positions(0, 1, business_days, [1]) {
    Err(Monthly.PositionFailure.InvalidMonth) => Bool.True
    _ => Bool.False
}
expect match Monthly.weekday_positions(2024, 2, [], [1]) {
    Err(Monthly.PositionFailure.NoWeekdays) => Bool.True
    _ => Bool.False
}
expect List.all([[], [0], [367], [-367], List.repeat(1.I64, 367)], |positions|
    match Monthly.weekday_positions(2024, 2, business_days, positions) {
        Err(Monthly.PositionFailure.InvalidPositions) => Bool.True
        _ => Bool.False
    })
