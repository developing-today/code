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

# A moved-in occurrence keeps its original identity and is not lost when
# its original start was outside the requested window. A moved-out
# occurrence is absent even when it originally overlapped that window.
expect {
    moved = { recurrence_id: 100, action: Replace({ start: 3500, duration: 100, summary: "Moved in" }) }
    moved_out = { recurrence_id: 2980, action: Replace({ start: 6000, duration: 30, summary: "Moved out" }) }
    FixedSeries.window_with_changes(rule, [moved, moved_out], 3500, 3600) ==
        Ok([{ recurrence_id: 100, start: 3500, duration: 100, summary: "Moved in" }])
}
# Touching endpoints are excluded and overlapping full durations retained.
expect {
    moved = { recurrence_id: 100, action: Replace({ start: 2000, duration: 200, summary: "Moved" }) }
    cancel = { recurrence_id: 1540, action: Cancel }
    FixedSeries.window_with_changes(rule, [moved, cancel], 2100, 2200) ==
        Ok([{ recurrence_id: 100, start: 2000, duration: 200, summary: "Moved" }])
    and FixedSeries.window_with_changes(rule, [moved, cancel], 2200, 2300) == Ok([])
}
# Collision retains both distinct recurrence IDs, ordered deterministically.
expect {
    moved = { recurrence_id: 100, action: Replace({ start: 1540, duration: 1500, summary: "Collision" }) }
    FixedSeries.window_with_changes(rule, [moved], 1540, 1600) ==
        Ok([{ recurrence_id: 100, start: 1540, duration: 1500, summary: "Collision" }, occ(1540)])
    and FixedSeries.window_with_changes(rule, [], 1540, 1600) == Ok([occ(100), occ(1540)])
}
expect match FixedSeries.window_with_changes(rule, [{ recurrence_id: 101, action: Cancel }], 0, 1) {
    Err(FixedSeries.ProjectionFailure.Change(UnknownIdentity)) => Bool.True
    _ => Bool.False
}
expect match FixedSeries.window_with_changes(rule, [{ recurrence_id: 100, action: Cancel }, { recurrence_id: 100, action: Cancel }], 0, 1) {
    Err(FixedSeries.ProjectionFailure.Change(DuplicateIdentity)) => Bool.True
    _ => Bool.False
}
expect match FixedSeries.window_with_changes(rule, [{ recurrence_id: 100, action: Replace({ start: 500, duration: 20161, summary: "Too long" }) }], 0, 1) {
    Err(FixedSeries.ProjectionFailure.InvalidReplacementDuration) => Bool.True
    _ => Bool.False
}
expect match FixedSeries.window_with_changes(rule, [{ recurrence_id: 100, action: Replace({ start: 18446744073709551615, duration: 1, summary: "Overflow" }) }], 0, 1) {
    Err(FixedSeries.ProjectionFailure.Change(InvalidOccurrence)) => Bool.True
    _ => Bool.False
}
expect match FixedSeries.window_with_changes(rule, [], 1, 1) {
    Err(FixedSeries.ProjectionFailure.Series(FixedSeries.Failure.InvalidWindow)) => Bool.True
    _ => Bool.False
}

expect match FixedSeries.window_with_changes(rule, List.repeat({ recurrence_id: 100, action: Cancel }, 367), 0, 1) {
    Err(FixedSeries.ProjectionFailure.Change(TooMany)) => Bool.True
    _ => Bool.False
}
