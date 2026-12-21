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

    ## Fold one more sample into an existing summary with checked arithmetic.
    append : Stats, U64 -> Try(Stats, [Overflow])
    append = |stats, value| combine(stats, one(value))

    ## Difference between the highest and lowest observed sample.
    spread : Stats -> U64
    spread = |stats| if stats.high >= stats.low { stats.high - stats.low } else { 0 }

    ## Return Bool.True when the summary covers exactly one sample.
    is_single : Stats -> Bool
    is_single = |stats| stats.count == 1

    ## Return Bool.True when all observed samples share the same value.
    is_constant : Stats -> Bool
    is_constant = |stats| stats.low == stats.high
}

add : Try(Summary.Stats, [Overflow]), U64 -> Try(Summary.Stats, [Overflow])
add = |acc, value| match acc {
    Err(_) => Err(Overflow)
    Ok(stats) => Summary.combine(stats, Summary.one(value))
}

expect {
    single = Summary.one(42)
    Summary.is_single(single) == Bool.True
        and Summary.is_constant(single) == Bool.True
        and Summary.spread(single) == 0
}

expect {
    match Summary.collect([10, 20, 30]) {
        Ok(stats) =>
            stats.count == 3
                and stats.total == 60
                and stats.low == 10
                and stats.high == 30
                and Summary.spread(stats) == 20
                and Summary.is_single(stats) == Bool.False
                and Summary.is_constant(stats) == Bool.False
                and Summary.mean(stats) == Ok(20)
        Err(_) => Bool.False
    }
}

expect {
    match Summary.append(Summary.one(5), 5) {
        Ok(stats) =>
            stats.count == 2
                and stats.total == 10
                and Summary.is_constant(stats) == Bool.True
                and Summary.spread(stats) == 0
        Err(_) => Bool.False
    }
}

expect Summary.collect([]) == Err(Empty)
expect Summary.append(Summary.one(18446744073709551615), 1) == Err(Overflow)
