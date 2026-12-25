import cal.Anniversary
import cal.DateSet
import cal.Monthly
import cal.Recurrence
import cal.Weekly
import cal.Yearly

IcalSetConsumer := {}.{}

civil : U64, U64, U64 -> Recurrence.Date
civil = |year, month, day| { year, month, day }

key : Recurrence.Date -> U64
key = |date| date.year * 10000 + date.month * 100 + date.day

# Materialized all-day recurrence vector: RFC 5545 §§3.3.10, 3.8.5.1.
# This tests the civil model, not RFC property parsing, overrides, or TZID.
expect {
    start = civil(2096, 2, 29)
    through = civil(2116, 12, 31)
    rule = {
        start, interval: 1, feb29: Anniversary.Feb29Policy.LeapDayOnly,
        ending: Yearly.Ending.Count(3), excluded: [],
    }
    additions = [civil(2109, 1, 1), civil(2104, 2, 29), civil(2101, 7, 1), civil(2109, 1, 1)]
    exclusions = [start, civil(2101, 7, 1)]
    match Yearly.preview(rule, start, through, 10) {
        Err(_) => Bool.False
        Ok(rrule) => match DateSet.compose(rrule.dates, additions, exclusions) {
            Err(_) => Bool.False
            Ok(dates) =>
                !rrule.truncated and List.map(rrule.dates, key) == [20960229, 21040229, 21080229] and
                List.map(dates, key) == [21040229, 21080229, 21090101]
        }
    }
}

# COUNT limits the rule, not off-pattern RDATE values. An excluded DTSTART
# does not cause the rule to generate a replacement.
expect {
    start = civil(2024, 2, 29)
    extra = civil(2025, 6, 1)
    rule = {
        start, interval: 1, feb29: Anniversary.Feb29Policy.LeapDayOnly,
        ending: Yearly.Ending.Count(1), excluded: [],
    }
    match Yearly.preview(rule, start, civil(2030, 12, 31), 10) {
        Err(_) => Bool.False
        Ok(rrule) => match DateSet.compose(rrule.dates, [extra], [start]) {
            Err(_) => Bool.False
            Ok(dates) => List.map(rrule.dates, key) == [20240229] and List.map(dates, key) == [20250601]
        }
    }
}

# Civil day-31 counterpart to the yearly leap-day vector. February
# and April do not generate day 31, but their valid explicit dates
# enter the union before EXDATE. This does not parse RFC properties.
expect {
    start = civil(2024, 1, 31)
    through = civil(2024, 8, 31)
    rule = {
        start, interval: 1, month_end: Recurrence.MonthEnd.SkipMonth,
        ending: Monthly.Ending.Count(4), excluded: [],
    }
    february = civil(2024, 2, 29)
    april = civil(2024, 4, 30)
    may = civil(2024, 5, 31)
    july = civil(2024, 7, 31)
    additions = [through, april, february, july, february]
    exclusions = [may, start, april, april]
    match Monthly.preview(rule, start, through, 10) {
        Err(_) => Bool.False
        Ok(rrule) => match DateSet.compose(rrule.dates, additions, exclusions) {
            Err(_) => Bool.False
            Ok(dates) =>
                !rrule.truncated and List.map(rrule.dates, key) == [20240131, 20240331, 20240531, 20240731]
                and List.map(dates, key) == [20240229, 20240331, 20240731, 20240831]
        }
    }
}

# A two-week civil rule keeps its Monday anchor across December to January.
# Explicit dates do not use COUNT, and an excluded occurrence is not replaced.
expect {
    start = civil(2023, 12, 29)
    through = civil(2024, 2, 29)
    rule : Weekly.Rule
    rule = {
        start, interval: 2,
        weekdays: [Recurrence.Weekday.Friday, Recurrence.Weekday.Monday],
        ending: Weekly.Ending.Count(5), excluded: [],
    }
    off_week = civil(2024, 1, 1)
    duplicate = civil(2024, 1, 8)
    clash = civil(2024, 1, 9)
    tail = civil(2024, 2, 2)
    additions = [tail, duplicate, off_week, clash, off_week]
    exclusions = [start, civil(2024, 1, 12), clash]
    match Weekly.preview(rule, start, through, 10) {
        Err(_) => Bool.False
        Ok(rrule) => match DateSet.compose(rrule.dates, additions, exclusions) {
            Err(_) => Bool.False
            Ok(dates) => !rrule.truncated and List.map(rrule.dates, key) == [20231229, 20240108, 20240112, 20240122, 20240126]
                and List.map(dates, key) == [20240101, 20240108, 20240122, 20240126, 20240202]
        }
    }
}
