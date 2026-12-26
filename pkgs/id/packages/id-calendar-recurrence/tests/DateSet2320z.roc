import cal.DateSet
import cal.Recurrence

## Public package regression tests for `cal.DateSet`.
DateSet2320z := {}.{}

d : U64, U64, U64 -> Recurrence.Date
d = |year, month, day| { year, month, day }

days : List(Recurrence.Date) -> List((U64, U64, U64))
days = |dates| List.map(dates, |entry| (entry.year, entry.month, entry.day))

## Union sorts chronologically and deduplicates across leap-year boundaries.
expect {
    left = [d(2028, 3, 1), d(2028, 2, 28), d(2028, 2, 29)]
    right = [d(2028, 2, 29), d(2027, 12, 31)]
    match DateSet.union(left, right) {
        Ok(merged) => days(merged) == [(2027, 12, 31), (2028, 2, 28), (2028, 2, 29), (2028, 3, 1)]
        Err(_) => Bool.False
    }
}

## Difference removes excluded dates and leaves remaining dates sorted and distinct.
expect {
    base = [d(2027, 5, 10), d(2027, 5, 2), d(2027, 5, 10), d(2027, 5, 6)]
    excluded = [d(2027, 5, 6), d(2027, 5, 9)]
    match DateSet.difference(base, excluded) {
        Ok(kept) => days(kept) == [(2027, 5, 2), (2027, 5, 10)]
        Err(_) => Bool.False
    }
}

## Exclusion-wins semantics in compose and exact budget enforcement in compose_with_limit.
expect {
    gen = [d(2027, 7, 4), d(2027, 7, 1)]
    added = [d(2027, 7, 2), d(2027, 7, 4)]
    excluded = [d(2027, 7, 2)]
    match (
        DateSet.compose(gen, added, excluded),
        DateSet.compose_with_limit(gen, added, excluded, 2),
        DateSet.compose_with_limit(gen, added, excluded, 1),
    ) {
        (Ok(composed), Ok(within), Err(OverDateBudget)) =>
            days(composed) == [(2027, 7, 1), (2027, 7, 4)]
                and days(within) == [(2027, 7, 1), (2027, 7, 4)]
        _ => Bool.False
    }
}

## `contains` validates both the list and target date (failing closed on invalid civil dates).
expect {
    dates = [d(2027, 4, 15), d(2027, 4, 30)]
    match (
        DateSet.contains(dates, d(2027, 4, 15)),
        DateSet.contains(dates, d(2027, 4, 16)),
        DateSet.contains(dates, d(2027, 4, 31)),
        DateSet.contains([d(2027, 2, 29)], d(2027, 4, 15)),
    ) {
        (Ok(has_hit), Ok(has_miss), Err(InvalidDate), Err(InvalidDate)) =>
            has_hit and !has_miss
        _ => Bool.False
    }
}

## `in_range` filters inclusively, sorts/deduplicates, and refuses inverted or invalid ranges.
expect {
    pool = [d(2027, 6, 20), d(2027, 6, 1), d(2027, 6, 10), d(2027, 6, 10), d(2027, 6, 30)]
    match (
        DateSet.in_range(pool, d(2027, 6, 10), d(2027, 6, 20)),
        DateSet.in_range(pool, d(2027, 6, 20), d(2027, 6, 10)),
        DateSet.in_range(pool, d(2027, 6, 1), d(2027, 6, 31)),
    ) {
        (Ok(sliced), Err(InvertedRange), Err(InvalidDate)) =>
            days(sliced) == [(2027, 6, 10), (2027, 6, 20)]
        _ => Bool.False
    }
}
