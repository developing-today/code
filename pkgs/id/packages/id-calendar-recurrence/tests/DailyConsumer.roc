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

count_case : U64, U64, U64, U64, U64, U64 -> Bool
count_case = |start, from, through, interval, count, skip| {
    rule : Daily.Rule
    rule = { start: jan(start), interval, ending: Daily.Ending.Count(count), excluded: [jan(skip)] }
    match Daily.preview(rule, jan(from), jan(through), 31) {
        Ok(out) => !out.truncated and out.dates == scan(1, start, from, through, interval, count, skip, 0, [])
        Err(_) => Bool.False
    }
}

expect count_case(1, 1, 10, 1, 6, 3)
expect count_case(3, 4, 20, 2, 4, 3)
expect count_case(2, 5, 26, 3, 5, 7)
expect count_case(24, 25, 31, 4, 7, 28)
expect count_case(26, 29, 31, 2, 2, 28)

expect {
    rule : Daily.Rule
    rule = { start: jan(1), interval: 3, ending: Daily.Ending.Until(jan(10)), excluded: [jan(4)] }
    Daily.preview(rule, jan(4), jan(11), 5) == Ok({ dates: [jan(7), jan(10)], truncated: Bool.False })
}

expect {
    rule : Daily.Rule
    rule = { start: jan(1), interval: 2, ending: Daily.Ending.Count(3), excluded: [jan(3), jan(5)] }
    Daily.preview(rule, jan(1), jan(10), 1) == Ok({ dates: [jan(1)], truncated: Bool.False })
        and Daily.preview({ ..rule, excluded: [jan(3)] }, jan(1), jan(10), 1)
            == Ok({ dates: [jan(1)], truncated: Bool.True })
}

expect {
    before = { year: 2100, month: 2, day: 28 }
    after = { year: 2100, month: 3, day: 1 }
    rule : Daily.Rule
    rule = { start: before, interval: 1, ending: Daily.Ending.Unlimited, excluded: [] }
    Daily.preview(rule, before, after, 2) == Ok({ dates: [before, after], truncated: Bool.False })
}

expect {
    last = { year: 9999, month: 12, day: 31 }
    rule : Daily.Rule
    rule = { start: last, interval: 3652059, ending: Daily.Ending.Unlimited, excluded: [] }
    Daily.preview(rule, last, last, 1) == Ok({ dates: [last], truncated: Bool.False })
}

expect {
    rule : Daily.Rule
    rule = { start: jan(2), interval: 1, ending: Daily.Ending.Unlimited, excluded: [] }
    Daily.preview({ ..rule, interval: 0 }, jan(1), jan(3), 3) == Err(Daily.Failure.InvalidInterval)
        and Daily.preview(rule, jan(3), jan(1), 3) == Err(Daily.Failure.ReversedWindow)
        and Daily.preview(rule, jan(1), jan(3), 0) == Err(Daily.Failure.InvalidLimit)
        and Daily.preview({ ..rule, ending: Daily.Ending.Count(0) }, jan(1), jan(3), 3) == Err(Daily.Failure.InvalidEnding)
        and Daily.preview({ ..rule, ending: Daily.Ending.Until(jan(1)) }, jan(1), jan(3), 3) == Err(Daily.Failure.InvalidEnding)
        and Daily.preview({ ..rule, excluded: List.repeat(jan(1), 367) }, jan(1), jan(3), 3) == Err(Daily.Failure.TooManyExclusions)
        and Daily.preview({ ..rule, excluded: [jan(0)] }, jan(1), jan(3), 3) == Err(Daily.Failure.InvalidDate)
}
