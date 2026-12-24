import cal.Anniversary
import cal.DateSet
import cal.Recurrence
import cal.Yearly

YearlyConsumer := {}.{}

key : Recurrence.Date -> U64
key = |d| d.year * 10000 + d.month * 100 + d.day

matches : Try(Yearly.Preview, Yearly.Failure), List(U64), Bool -> Bool
matches = |outcome, wanted, truncated| match outcome {
    Err(_) => Bool.False
    Ok(out) => out.truncated == truncated and List.all(out.dates, Recurrence.is_valid_date) and List.map(out.dates, key) == wanted
}

anchor : Recurrence.Date
anchor = { year: 2096, month: 2, day: 29 }

feb28 : U64, U64, U64 -> Yearly.Rule
feb28 = |interval, count, exclusion| {
    start: anchor, interval, feb29: Anniversary.Feb29Policy.Feb28,
    ending: Yearly.Ending.Count(count),
    excluded: [{ year: exclusion, month: 2, day: 28 }],
}

## Bounded day-by-day oracle over the two candidate days at
## February's boundary, deriving leap membership independently.
oracle : U64, U64, U64, U64, U64 -> List(U64)
oracle = |from_year, until_year, step, count, skip_year| {
    years = List.map_with_index(List.repeat(0.U8, 17), |_, i| 2096 + i)
    candidates = List.fold(years, [], |acc, year| {
        if (year - 2096) % step == 0 {
            leap = year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
            days = [28.U64, 29.U64]
            List.fold(days, acc, |seen, day| {
                if (leap and day == 29) or (!leap and day == 28) {
                    List.append(seen, year * 10000 + 200 + day)
                } else {
                    seen
                }
            })
        } else {
            acc
        }
    })
    within_count = List.sublist(candidates, { start: 0, len: count })
    List.keep_if(within_count, |d| d >= from_year * 10000 + 101 and d <= until_year * 10000 + 1231 and d != skip_year * 10000 + 228)
}

model_case : U64, U64, U64, U64, U64 -> Bool
model_case = |from_year, until_year, step, count, skip_year| {
    from = { year: from_year, month: 1, day: 1 }
    through = { year: until_year, month: 12, day: 31 }
    matches(Yearly.preview(feb28(step, count, skip_year), from, through, 20), oracle(from_year, until_year, step, count, skip_year), Bool.False)
}

expect model_case(2096, 2112, 1, 15, 2100)
expect model_case(2100, 2107, 2, 4, 2102)
expect model_case(2101, 2110, 3, 4, 2105)
expect model_case(2108, 2112, 4, 1, 2100)

expect {
    rule : Yearly.Rule
    rule = { start: anchor, interval: 1, feb29: Anniversary.Feb29Policy.LeapDayOnly,
        ending: Yearly.Ending.Count(3), excluded: [{year: 2104, month: 2, day: 29}] }
    matches(Yearly.preview(rule, anchor, {year: 2112, month: 3, day: 1}, 20), [20960229, 21080229], Bool.False)
}

expect {
    rule : Yearly.Rule
    rule = { start: anchor, interval: 1, feb29: Anniversary.Feb29Policy.Mar1,
        ending: Yearly.Ending.Until({year: 2100, month: 3, day: 1}), excluded: [{year: 2099, month: 3, day: 1}] }
    from = {year: 2098, month: 3, day: 1}
    through = {year: 2101, month: 3, day: 1}
    matches(Yearly.preview(rule, from, through, 1), [20980301], Bool.True)
        and matches(Yearly.preview(rule, from, through, 2), [20980301, 21000301], Bool.False)
}

expect {
    last = {year: 9999, month: 12, day: 31}
    rule : Yearly.Rule
    rule = { start: last, interval: 9999, feb29: Anniversary.Feb29Policy.LeapDayOnly, ending: Yearly.Ending.Unlimited, excluded: [] }
    matches(Yearly.preview(rule, last, last, 1), [99991231], Bool.False)
}

failure_code : Try(Yearly.Preview, Yearly.Failure) -> U64
failure_code = |result| match result {
    Ok(_) => 0
    Err(Yearly.Failure.InvalidDate) => 1
    Err(Yearly.Failure.ReversedWindow) => 2
    Err(Yearly.Failure.InvalidInterval) => 3
    Err(Yearly.Failure.InvalidLimit) => 4
    Err(Yearly.Failure.InvalidEnding) => 5
    Err(Yearly.Failure.TooManyExclusions) => 6
}

expect {
    rule = feb28(1, 4, 2100)
    after = { year: 2100, month: 3, day: 1 }
    failure_code(Yearly.preview(rule, after, anchor, 1)) == 2
        and failure_code(Yearly.preview({ ..rule, interval: 0 }, anchor, after, 1)) == 3
        and failure_code(Yearly.preview(rule, anchor, after, 0)) == 4
        and failure_code(Yearly.preview({ ..rule, ending: Yearly.Ending.Count(0) }, anchor, after, 1)) == 5
        and failure_code(Yearly.preview({ ..rule, ending: Yearly.Ending.Until({ year: 2096, month: 2, day: 28 }) }, anchor, after, 1)) == 5
        and failure_code(Yearly.preview({ ..rule, excluded: [ { year: 2100, month: 2, day: 29 } ] }, anchor, after, 1)) == 1
        and failure_code(Yearly.preview({ ..rule, excluded: List.repeat(anchor, 367) }, anchor, after, 1)) == 6
}

## Scan civil years one by one instead of jumping by the interval.
## Only actual leap dates enter COUNT, including those outside the visible
## window or explicitly excluded later. In particular, 2100 is not a leap year.
leap_only_visible : U64, U64, U64 -> List(U64)
leap_only_visible = |interval, count, first_year| {
    years = List.map_with_index(List.repeat(0.U8, 37), |_, index| 2096 + index)
    actual_leaps = List.keep_if(years, |year|
        (year - 2096) % interval == 0 and year % 4 == 0 and
            (year % 100 != 0 or year % 400 == 0))
    counted = List.sublist(actual_leaps, { start: 0, len: count })
    visible = List.keep_if(counted, |year| year >= first_year and year != 2108)
    List.map(visible, |year| year * 10000 + 229)
}

expect List.all([1.U64, 2, 3, 4], |interval| {
    List.all([1.U64, 3, 7], |count| {
        List.all([2099.U64, 2108], |first_year| {
            rule : Yearly.Rule
            rule = { start: anchor, interval, feb29: Anniversary.Feb29Policy.LeapDayOnly,
                ending: Yearly.Ending.Count(count), excluded: [{ year: 2108, month: 2, day: 29 }] }
            from = { year: first_year, month: 1, day: 1 }
            through = { year: 2132, month: 12, day: 31 }
            wanted = leap_only_visible(interval, count, first_year)
            limited = List.sublist(wanted, { start: 0, len: 1 })
            matches(Yearly.preview(rule, from, through, 10), wanted, Bool.False) and
                matches(Yearly.preview(rule, from, through, 1), limited, List.len(wanted) > 1)
        })
    })
})

## Civil table independent from production anniversary projection: each year
## lists the only candidate for a March 1 fallback from the 2096 leap day.
mar1_table : List(U64)
mar1_table = [
    20960229, 20970301, 20980301, 20990301, 21000301, 21010301,
    21020301, 21030301, 21040229, 21050301, 21060301, 21070301,
]

mar1_until_case : U64, U64, Recurrence.Date, U64, U64 -> Bool
mar1_until_case = |interval, start_year, until, skip_year, limit| {
    excluded = { year: skip_year, month: 3, day: 1 }
    rule : Yearly.Rule
    rule = { start: anchor, interval, feb29: Anniversary.Feb29Policy.Mar1,
        ending: Yearly.Ending.Until(until), excluded: [excluded] }
    start = { year: start_year, month: 1, day: 1 }
    through = { year: 2107, month: 12, day: 31 }
    expected = List.keep_if(mar1_table, |candidate|
        (candidate / 10000 - 2096) % interval == 0 and
            candidate >= key(start) and candidate <= key(until) and candidate != key(excluded)
    )
    matches(Yearly.preview(rule, start, through, limit),
        List.take_first(expected, limit), List.len(expected) > limit)
}

mar1_until_corpus : List(Recurrence.Date) -> Bool
mar1_until_corpus = |endings| {
    List.all([1.U64, 2, 3, 4], |interval|
        List.all([2096.U64, 2099, 2101], |start_year|
            List.all(endings, |until|
                List.all([2099.U64, 2100, 2103], |skip_year|
                    List.all([1.U64, 2, 12], |limit|
                        mar1_until_case(interval, start_year, until, skip_year, limit))))))
}

expect mar1_until_corpus([
    { year: 2100, month: 2, day: 28 },
    { year: 2100, month: 3, day: 1 },
    { year: 2104, month: 2, day: 29 },
    { year: 2107, month: 3, day: 1 },
])

## RFC 5545 §§3.3.10 and 3.8.5.3: invalid instances do not consume
## COUNT; explicit additions are deduplicated and exclusions take precedence.
expect {
    leap_rule : Yearly.Rule
    leap_rule = { start: anchor, interval: 1, feb29: Anniversary.Feb29Policy.LeapDayOnly,
        ending: Yearly.Ending.Count(3), excluded: [] }
    year_end = { year: 2112, month: 12, day: 31 }
    match Yearly.preview(leap_rule, anchor, year_end, 12) {
        Err(_) => Bool.False
        Ok(generated) => {
            adds = [
                { year: 2100, month: 3, day: 1 },
                { year: 2100, month: 2, day: 28 },
                { year: 2104, month: 2, day: 29 },
                { year: 2108, month: 2, day: 29 },
            ]
            excludes = [
                { year: 2100, month: 3, day: 1 },
                { year: 2104, month: 2, day: 29 },
            ]
            List.map(generated.dates, key) == [20960229, 21040229, 21080229]
                and !generated.truncated
                and match DateSet.compose(generated.dates, adds, excludes) {
                    Ok(final_dates) => List.map(final_dates, key) == [20960229, 21000228, 21080229]
                    Err(_) => Bool.False
                }
        }
    }
}

expect {
    leap_only = {
        start: { year: 2096, month: 2, day: 29 },
        interval: 4,
        feb29: Anniversary.Feb29Policy.LeapDayOnly,
        ending: Yearly.Ending.Count(2),
        excluded: [],
    }
    skips_2100 = match Yearly.next_on_or_after(leap_only, { year: 2097, month: 1, day: 1 }, { year: 2110, month: 12, day: 31 }) {
        Ok(Yearly.Next.On(date)) => date.year == 2104 and date.month == 2 and date.day == 29
        _ => Bool.False
    }
    hits_2104 = match Yearly.occurs_on(leap_only, { year: 2104, month: 2, day: 29 }) {
        Ok(hit) => hit
        Err(_) => Bool.False
    }
    exhausted_2108 = match Yearly.next_on_or_after(leap_only, { year: 2105, month: 1, day: 1 }, { year: 2112, month: 12, day: 31 }) {
        Ok(Yearly.Next.None) => Bool.True
        _ => Bool.False
    }
    skips_2100 and hits_2104 and exhausted_2108
}
