import OccurrenceOverride

## Finite fixed UTC-minute series for shared calendars. The minute origin
## is chosen by the caller; no timezone, civil-date parsing or persistence
## happens here. An original occurrence ID is its unmodified start.
FixedSeries := {}.{
    Rule : { start : U64, duration : U64, interval_days : U64, count : U64, summary : Str }
    Failure := [InvalidCount, InvalidInterval, InvalidDuration, Overflow, InvalidWindow].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidCount => 0
            InvalidInterval => 1
            InvalidDuration => 2
            Overflow => 3
            InvalidWindow => 4
        }
    }

    ## Full bounded base (COUNT includes DTSTART). The app may compose
    ## exclusions/overrides before projection; no materialized writes.
    occurrences : Rule -> Try(List(OccurrenceOverride.Occurrence), Failure)
    occurrences = |rule| {
        if rule.count < 1 or rule.count > 366 {
            Err(Failure.InvalidCount)
        } else if rule.interval_days < 1 or rule.interval_days > 366 {
            Err(Failure.InvalidInterval)
        } else if rule.duration < 1 or rule.duration > 14 * 1440 {
            Err(Failure.InvalidDuration)
        } else {
            step = rule.interval_days * 1440
            offset = (rule.count - 1) * step
            maximum = 18446744073709551615
            if rule.start > maximum - offset {
                Err(Failure.Overflow)
            } else if rule.duration > maximum - (rule.start + offset) {
                Err(Failure.Overflow)
            } else {
                Ok(List.map_with_index(List.repeat(0.U8, rule.count), |_, i| {
                    minute = rule.start + i * step
                    { recurrence_id: minute, start: minute, duration: rule.duration, summary: rule.summary }
                }))
            }
        }
    }

    ## Apply the already authorized, unique detached changes to the full
    ## base before checking the window. Filtering first loses instances
    ## moved in from outside and treats moved-out originals incorrectly.
    ## No CRDT permission, series-head rebasing or civil date interpretation
    ## happens here; the caller supplies changes for the same series head.
    ProjectionFailure := [Series(Failure), Change([TooMany, InvalidOccurrence, DuplicateIdentity, UnknownIdentity]), InvalidReplacementDuration].{
        is_eq : ProjectionFailure, ProjectionFailure -> Bool
        is_eq = |a, b| match (a, b) {
            (Series(x), Series(y)) => x == y
            (Change(x), Change(y)) => x == y
            (InvalidReplacementDuration, InvalidReplacementDuration) => Bool.True
            _ => Bool.False
        }
    }
    window_with_changes : Rule, List(OccurrenceOverride.Change), U64, U64 -> Try(List(OccurrenceOverride.Occurrence), ProjectionFailure)
    window_with_changes = |rule, changes, from, to| {
        if to <= from {
            Err(ProjectionFailure.Series(Failure.InvalidWindow))
        } else if List.len(changes) > 366 {
            Err(ProjectionFailure.Change(TooMany))
        } else if List.any(changes, |c| match c.action {
            Cancel => Bool.False
            Replace(replacement) => replacement.duration < 1 or replacement.duration > 14 * 1440
        }) {
            Err(ProjectionFailure.InvalidReplacementDuration)
        } else match occurrences(rule) {
            Err(problem) => Err(ProjectionFailure.Series(problem))
            Ok(base) => match OccurrenceOverride.apply(base, changes) {
                Err(problem) => Err(ProjectionFailure.Change(problem))
                Ok(adjusted) => Ok(List.keep_if(adjusted, |o| o.start < to and o.start + o.duration > from))
            }
        }
    }

    ## Return full original occurrences overlapping a half-open window;
    ## not merely those that start in it. The caller clips busy spans
    ## later, retaining the same original IDs in every window.
    window : Rule, U64, U64 -> Try(List(OccurrenceOverride.Occurrence), Failure)
    window = |rule, from, to| {
        if to <= from {
            Err(Failure.InvalidWindow)
        } else match occurrences(rule) {
            Err(problem) => Err(problem)
            Ok(base) => Ok(List.keep_if(base, |o| o.start < to and o.start + o.duration > from))
        }
    }
}
