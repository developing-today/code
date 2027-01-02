import cal.FixedSeries
import cal.OccurrenceOverride

FixedSeriesConsumer := {}.{}

rule : FixedSeries.Rule
rule = { start: 100, interval_days: 1, count: 3, duration: 1500, summary: "Original" }

occ : U64 -> OccurrenceOverride.Occurrence
occ = |minute| { recurrence_id: minute, start: minute, duration: 1500, summary: "Original" }

expect FixedSeries.occurrences(rule) == Ok([occ(100), occ(1540), occ(2980)])
# Overlap includes a prior start, but excludes touching endpoints.
expect FixedSeries.window(rule, 1540, 1600) == Ok([occ(100), occ(1540)])
expect FixedSeries.window(rule, 1600, 2980) == Ok([occ(1540)])
expect FixedSeries.window(rule, 0, 100) == Ok([])
expect FixedSeries.window(rule, 4480, 5000) == Ok([])
expect FixedSeries.window(rule, 90, 90) == Err(FixedSeries.Failure.InvalidWindow)
expect FixedSeries.window(rule, 200, 100) == Err(FixedSeries.Failure.InvalidWindow)
expect FixedSeries.occurrences({ ..rule, count: 0 }) == Err(FixedSeries.Failure.InvalidCount)
expect FixedSeries.occurrences({ ..rule, count: 367 }) == Err(FixedSeries.Failure.InvalidCount)
expect FixedSeries.occurrences({ ..rule, interval_days: 0 }) == Err(FixedSeries.Failure.InvalidInterval)
expect FixedSeries.occurrences({ ..rule, interval_days: 367 }) == Err(FixedSeries.Failure.InvalidInterval)
expect FixedSeries.occurrences({ ..rule, duration: 0 }) == Err(FixedSeries.Failure.InvalidDuration)
expect FixedSeries.occurrences({ ..rule, duration: 20161 }) == Err(FixedSeries.Failure.InvalidDuration)
expect FixedSeries.occurrences({ ..rule, start: 18446744073709551615, count: 1 }) == Err(FixedSeries.Failure.Overflow)
expect FixedSeries.occurrences({ ..rule, start: 18446744073709551515, count: 2 }) == Err(FixedSeries.Failure.Overflow)
expect FixedSeries.occurrences({ ..rule, interval_days: 7 }) == Ok([occ(100), occ(10180), occ(20260)])
expect {
    weekly = { ..rule, interval_days: 7 }
    base = FixedSeries.occurrences(weekly) ?? []
    change = { recurrence_id: 100, action: Replace({ start: 10180, duration: 45, summary: "Moved" }) }
    OccurrenceOverride.apply(base, [change]) == Ok([{ recurrence_id: 100, start: 10180, duration: 45, summary: "Moved" }, occ(10180), occ(20260)])
}
expect {
    base = FixedSeries.occurrences({ ..rule, count: 366 }) ?? []
    List.len(base) == 366 and List.last(base) == Ok(occ(525700))
}
