## Allocate indivisible units in proportion to integer weights.
Batch := {}.{
    Failure := [TooManyParts, NoPositiveWeight, Overflow].{}

    ## Returns one allocation per weight, in the same order. Tied
    ## remainders favor earlier entries. A zero weight receives zero.
    allocate : List(U64), U64 -> Try(List(U64), Failure)
    allocate = |weights, units| {
        if List.len(weights) > 64 { Err(Failure.TooManyParts) }
        else { match total(weights) {
            Err(reason) => Err(reason)
            Ok(0) => Err(Failure.NoPositiveWeight)
            Ok(sum) =>
                if units != 0 and List.any(weights, |weight| weight > 18446744073709551615 / units) {
                    Err(Failure.Overflow)
                } else {
                    shares = List.map_with_index(weights, |weight, index| {
                        product = weight * units
                        { index, whole: product / sum, remainder: product % sum }
                    })
                    missing = units - List.fold(shares, 0, |allocated, share| allocated + share.whole)
                    ranked = List.sort_with(shares, by_remainder)
                    awarded = List.map_with_index(ranked, |share, rank| {
                        whole = if rank < missing { share.whole + 1 } else { share.whole }
                        { index: share.index, whole }
                    })
                    original_order = List.sort_with(awarded, |a, b| compare_index(a.index, b.index))
                    Ok(List.map(original_order, |share| share.whole))
                }
        } }
    }

    ## Reduce all weights by their greatest common divisor first. This
    ## preserves quotas and ties but may avoid an intermediate overflow.
    allocate_reduced : List(U64), U64 -> Try(List(U64), Failure)
    allocate_reduced = |weights, units| {
        if List.len(weights) > 64 { Err(Failure.TooManyParts) }
        else {
            factor = List.fold(weights, 0.U64, common_divisor)
            if factor == 0 { Err(Failure.NoPositiveWeight) }
            else { allocate(List.map(weights, |weight| weight / factor), units) }
        }
    }
}

common_divisor : U64, U64 -> U64
common_divisor = |a, b| if b == 0 { a } else { common_divisor(b, a % b) }

total : List(U64) -> Try(U64, Batch.Failure)
total = |weights| List.fold_until(weights, Ok(0), |running, weight| match running {
    Err(reason) => Break(Err(reason))
    Ok(sum) =>
        if weight > 18446744073709551615 - sum { Break(Err(Batch.Failure.Overflow)) }
        else { Continue(Ok(sum + weight)) }
})

by_remainder : { index : U64, whole : U64, remainder : U64 },
    { index : U64, whole : U64, remainder : U64 } -> [Before, Same, After]
by_remainder = |a, b| {
    if a.remainder > b.remainder { Before }
    else if a.remainder < b.remainder { After }
    else { compare_index(a.index, b.index) }
}

compare_index : U64, U64 -> [Before, Same, After]
compare_index = |a, b| if a < b { Before } else if a > b { After } else { Same }
