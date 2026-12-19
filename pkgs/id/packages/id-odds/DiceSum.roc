## Exact counts for sums of independent fair dice, with no sampling.
DiceSum := {}.{
    Distribution := { minimum : U64, counts : List(U64), total : U64 }.{}
    Failure := [TooManyDice, InvalidSides].{}

    ## Up to 16 identical dice, 1–12 faces each. Counts are ordered by
    ## increasing sum. Zero dice have one outcome with sum zero.
    distribution : U64, U64 -> Try(Distribution, Failure)
    distribution = |dice, sides| {
        if dice > 16 { Err(Failure.TooManyDice) }
        else if sides == 0 or sides > 12 { Err(Failure.InvalidSides) }
        else {
            final = List.fold(List.repeat(Bool.True, dice), { counts: [1], total: 1 }, |state, _|
                { counts: convolve(state.counts, sides), total: state.total * sides }
            )
            Ok({ minimum: dice, counts: final.counts, total: final.total })
        }
    }

    count_at : Distribution, U64 -> U64
    count_at = |result, target| {
        if target < result.minimum { 0 }
        else { List.get(result.counts, target - result.minimum) ?? 0 }
    }
}

convolve : List(U64), U64 -> List(U64)
convolve = |counts, sides| {
    faces = List.repeat(Bool.True, sides)
    width = List.len(counts) + sides - 1
    List.map_with_index(List.repeat(Bool.True, width), |_, offset| {
        List.fold_with_index(faces, 0, |sum, _, face| {
            ways = if face > offset { 0 } else { List.get(counts, offset - face) ?? 0 }
            sum + ways
        })
    })
}
