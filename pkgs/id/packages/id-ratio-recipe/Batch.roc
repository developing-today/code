## Allocate indivisible units in proportion to integer weights.
Batch := {}.{
    Failure := [TooManyParts, NoPositiveWeight, Overflow].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| match (a, b) {
            (TooManyParts, TooManyParts) => Bool.True
            (NoPositiveWeight, NoPositiveWeight) => Bool.True
            (Overflow, Overflow) => Bool.True
            _ => Bool.False
        }
    }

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

    ## Checked sum of a bounded weight list, rejecting empty, all-zero, or overflowing inputs.
    weight_sum : List(U64) -> Try(U64, Failure)
    weight_sum = |weights| {
        if List.len(weights) > 64 { Err(Failure.TooManyParts) }
        else { match total(weights) {
            Err(reason) => Err(reason)
            Ok(0) => Err(Failure.NoPositiveWeight)
            Ok(sum) => Ok(sum)
        } }
    }

    ## Divide every weight by the list's greatest common divisor while preserving part order.
    reduce_weights : List(U64) -> Try(List(U64), Failure)
    reduce_weights = |weights| {
        if List.len(weights) > 64 { Err(Failure.TooManyParts) }
        else {
            factor = List.fold(weights, 0.U64, common_divisor)
            if factor == 0 { Err(Failure.NoPositiveWeight) }
            else { Ok(List.map(weights, |weight| weight / factor)) }
        }
    }

    ## Count how many entries in a weight list are strictly positive.
    active_parts : List(U64) -> U64
    active_parts = |weights| List.fold(weights, 0.U64, |count, weight| if weight > 0 { count + 1 } else { count })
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

expect Batch.allocate([1, 1, 1], 10) == Ok([4, 3, 3])
expect Batch.allocate([0, 2, 3], 10) == Ok([0, 4, 6])
expect Batch.allocate([1, 2], 0) == Ok([0, 0])
expect Batch.allocate([], 10) == Err(Batch.Failure.NoPositiveWeight)
expect Batch.allocate([0, 0], 10) == Err(Batch.Failure.NoPositiveWeight)
expect Batch.allocate(List.repeat(1.U64, 65), 10) == Err(Batch.Failure.TooManyParts)
expect Batch.allocate([18446744073709551615, 1], 10) == Err(Batch.Failure.Overflow)
expect Batch.allocate_reduced([6, 9, 15], 10) == Ok([2, 3, 5])
expect Batch.weight_sum([2, 0, 5]) == Ok(7)
expect Batch.weight_sum([0, 0]) == Err(Batch.Failure.NoPositiveWeight)
expect Batch.weight_sum([18446744073709551615, 1]) == Err(Batch.Failure.Overflow)
expect Batch.weight_sum(List.repeat(1.U64, 65)) == Err(Batch.Failure.TooManyParts)
expect Batch.reduce_weights([6, 0, 9, 15]) == Ok([2, 0, 3, 5])
expect Batch.reduce_weights([0, 0]) == Err(Batch.Failure.NoPositiveWeight)
expect Batch.reduce_weights(List.repeat(1.U64, 65)) == Err(Batch.Failure.TooManyParts)
expect Batch.active_parts([0, 4, 0, 2, 1]) == 3
expect Batch.active_parts([0, 0]) == 0

expect Batch.Failure.Overflow != Batch.Failure.NoPositiveWeight
