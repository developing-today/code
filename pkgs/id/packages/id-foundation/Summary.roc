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
}

add : Try(Summary.Stats, [Overflow]), U64 -> Try(Summary.Stats, [Overflow])
add = |acc, value| match acc {
    Err(_) => Err(Overflow)
    Ok(stats) => Summary.combine(stats, Summary.one(value))
}
