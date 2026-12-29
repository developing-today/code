import Ratio

## Accumulate and combine count, total and extrema with checked arithmetic.
Summary := {}.{
    Stats := { count : U64, total : U64, low : U64, high : U64 }.{}

    one : U64 -> Stats
    one = |value| { count: 1, total: value, low: value, high: value }

    combine : Stats, Stats -> Try(Stats, [Overflow])
    combine = |a, b| {
        if a.total > 18446744073709551615 - b.total or a.count > 18446744073709551615 - b.count {
            Err(Overflow)
        } else {
            Ok({
                count: a.count + b.count,
                total: a.total + b.total,
                low: if a.low < b.low { a.low } else { b.low },
                high: if a.high > b.high { a.high } else { b.high },
            })
        }
    }

    collect : List(U64) -> Try(Stats, [Empty, Overflow])
    collect = |values| {
        match List.first(values) {
            Err(_) => Err(Empty)
            Ok(value) => {
                match List.fold(List.drop_first(values, 1), Ok(one(value)), add) {
                    Ok(stats) => Ok(stats)
                    Err(_) => Err(Overflow)
                }
            }
        }
    }

    mean : Stats -> Try(U64, [ZeroDenominator])
    mean = |stats| Ratio.nearest(stats.total, stats.count)

    ## Append a single sample to existing stats with checked arithmetic.
    push : Stats, U64 -> Try(Stats, [Overflow])
    push = |stats, value| combine(stats, one(value))

    ## Difference between high and low extrema (0 if high < low).
    span : Stats -> U64
    span = |stats| if stats.high >= stats.low { stats.high - stats.low } else { 0 }

    ## Overflow-safe integer midpoint between low and high extrema.
    midpoint : Stats -> U64
    midpoint = |stats| {
        if stats.high >= stats.low {
            stats.low + (stats.high - stats.low) / 2
        } else {
            stats.high + (stats.low - stats.high) / 2
        }
    }

    ## True when all observed samples share the same value (low == high).
    is_uniform : Stats -> Bool
    is_uniform = |stats| stats.low == stats.high

    ## True when value lies inclusively within [stats.low, stats.high].
    contains : Stats, U64 -> Bool
    contains = |stats, value| value >= stats.low and value <= stats.high

    ## True when stats represent a single observed sample (count == 1).
    is_single : Stats -> Bool
    is_single = |stats| stats.count == 1

    ## Floor integer mean (`total / count`), returning ZeroDenominator when count == 0.
    mean_floor : Stats -> Try(U64, [ZeroDenominator])
    mean_floor = |stats| if stats.count == 0 { Err(ZeroDenominator) } else { Ok(stats.total / stats.count) }

    ## Clamp `value` inclusively to the observed [low, high] extrema.
    clamp : Stats, U64 -> U64
    clamp = |stats, value| {
        if value < stats.low {
            stats.low
        } else if value > stats.high {
            stats.high
        } else {
            value
        }
    }

    ## True when the observed [low, high] extrema of `a` and `b` overlap.
    overlaps : Stats, Stats -> Bool
    overlaps = |a, b| a.low <= b.high and b.low <= a.high
}

add : Try(Summary.Stats, [Overflow]), U64 -> Try(Summary.Stats, [Overflow])
add = |acc, value| match acc {
    Err(_) => Err(Overflow)
    Ok(stats) => Summary.combine(stats, Summary.one(value))
}

expect {
    single = Summary.one(42)
    Summary.span(single) == 0
    and Summary.midpoint(single) == 42
    and Summary.is_uniform(single)
    and Summary.contains(single, 42)
    and !Summary.contains(single, 41)
}

expect match Summary.push(Summary.one(10), 20) {
    Ok(stats) =>
        Summary.span(stats) == 10
        and Summary.midpoint(stats) == 15
        and !Summary.is_uniform(stats)
        and Summary.contains(stats, 10)
        and Summary.contains(stats, 15)
        and Summary.contains(stats, 20)
        and !Summary.contains(stats, 21)
    Err(_) => Bool.False
}

expect match Summary.push(Summary.one(18446744073709551615), 1) {
    Err(Overflow) => Bool.True
    Ok(_) => Bool.False
}

expect match Summary.collect([18446744073709551614, 18446744073709551615]) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

expect match Summary.collect([100, 100, 100]) {
    Ok(stats) => Summary.is_uniform(stats) and Summary.span(stats) == 0 and Summary.midpoint(stats) == 100
    Err(_) => Bool.False
}
expect {
    single = Summary.one(42)
    Summary.is_single(single)
    and Summary.clamp(single, 10) == 42
    and Summary.clamp(single, 99) == 42
    and (match Summary.mean_floor(single) {
        Ok(value) => value == 42
        Err(_) => Bool.False
    })
}

expect match Summary.collect([10, 15, 21]) {
    Ok(stats) =>
        !Summary.is_single(stats)
        and Summary.clamp(stats, 5) == 10
        and Summary.clamp(stats, 16) == 16
        and Summary.clamp(stats, 50) == 21
        and (match Summary.mean_floor(stats) {
            Ok(value) => value == 15
            Err(_) => Bool.False
        })
    Err(_) => Bool.False
}

expect match Summary.mean_floor({ count: 0, total: 0, low: 0, high: 0 }) {
    Err(ZeroDenominator) => Bool.True
    Ok(_) => Bool.False
}

expect match (Summary.collect([10, 20]), Summary.collect([20, 30]), Summary.collect([25, 35])) {
    (Ok(a), Ok(b), Ok(c)) =>
        Summary.overlaps(a, b)
        and Summary.overlaps(b, c)
        and !Summary.overlaps(a, c)
    _ => Bool.False
}
