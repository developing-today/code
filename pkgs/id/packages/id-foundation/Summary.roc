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

    ## Append one sample to existing statistics with checked arithmetic.
    push : Stats, U64 -> Try(Stats, [Overflow])
    push = |stats, value| combine(stats, one(value))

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

    ## Observed spread (high - low), saturating at 0 if high < low.
    span : Stats -> U64
    span = |stats| if stats.high >= stats.low { stats.high - stats.low } else { 0 }

    ## True when value falls within the observed inclusive [low, high] bounds.
    contains : Stats, U64 -> Bool
    contains = |stats, value| value >= stats.low and value <= stats.high

    mean : Stats -> Try(U64, [ZeroDenominator])
    mean = |stats| Ratio.nearest(stats.total, stats.count)

    ## Exact integer floor mean (total / count).
    mean_floor : Stats -> Try(U64, [ZeroDenominator])
    mean_floor = |stats| {
        if stats.count == 0 {
            Err(ZeroDenominator)
        } else {
            Ok(stats.total / stats.count)
        }
    }

    ## Overflow-free integer ceiling mean ceil(total / count).
    mean_ceil : Stats -> Try(U64, [ZeroDenominator])
    mean_ceil = |stats| {
        if stats.count == 0 {
            Err(ZeroDenominator)
        } else {
            quotient = stats.total / stats.count
            if stats.total % stats.count == 0 { Ok(quotient) } else { Ok(quotient + 1) }
        }
    }
}

add : Try(Summary.Stats, [Overflow]), U64 -> Try(Summary.Stats, [Overflow])
add = |acc, value| match acc {
    Err(_) => Err(Overflow)
    Ok(stats) => Summary.combine(stats, Summary.one(value))
}

expect match Summary.push(Summary.one(10), 25) {
    Ok(stats) =>
        stats.count == 2 and stats.total == 35 and stats.low == 10 and stats.high == 25 and
        Summary.span(stats) == 15 and Summary.contains(stats, 10) and Summary.contains(stats, 25) and
        !Summary.contains(stats, 9) and !Summary.contains(stats, 26) and
        Summary.mean_floor(stats) == Ok(17) and Summary.mean_ceil(stats) == Ok(18)
    Err(_) => Bool.False
}
expect Summary.push(Summary.one(18446744073709551615), 1) == Err(Overflow)
expect Summary.span(Summary.one(7)) == 0
expect Summary.mean_floor({ count: 0, total: 0, low: 0, high: 0 }) == Err(ZeroDenominator)
expect Summary.mean_ceil({ count: 0, total: 0, low: 0, high: 0 }) == Err(ZeroDenominator)
expect Summary.mean_ceil({ count: 2, total: 18446744073709551615, low: 0, high: 18446744073709551615 }) == Ok(9223372036854775808)
