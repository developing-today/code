import odds.DiceSum

Consumer := {}.{}

expect match DiceSum.distribution(2, 6) {
    Ok(result) => result.minimum == 2 and result.counts == [1, 2, 3, 4, 5, 6, 5, 4, 3, 2, 1]
        and result.total == 36 and DiceSum.count_at(result, 7) == 6 and DiceSum.count_at(result, 1) == 0
        and DiceSum.count_at(result, 13) == 0
    _ => Bool.False
}

expect match (
    DiceSum.distribution(0, 6),
    DiceSum.distribution(16, 1),
    DiceSum.distribution(17, 6),
    DiceSum.distribution(1, 13),
    DiceSum.distribution(1, 0),
) {
    (Ok(zero), Ok(ones), Err(DiceSum.Failure.TooManyDice), Err(DiceSum.Failure.InvalidSides), Err(DiceSum.Failure.InvalidSides)) =>
        zero.minimum == 0 and zero.counts == [1] and zero.total == 1 and ones.minimum == 16 and ones.counts == [1]
    _ => Bool.False
}

expect match DiceSum.distribution(16, 12) {
    Ok(result) => result.minimum == 16 and List.len(result.counts) == 177
        and result.total == 184884258895036416
        and List.fold(result.counts, 0, |sum, n| sum + n) == result.total
        and DiceSum.count_at(result, 16) == 1 and DiceSum.count_at(result, 192) == 1
    _ => Bool.False
}

expect match DiceSum.distribution(3, 6) {
    Err(_) => Bool.False
    Ok(result) => {
        faces = [1.U64, 2, 3, 4, 5, 6]
        List.all(List.map_with_index(List.repeat(Bool.True, 16), |_, i| i + 3), |target| {
            ways = List.fold(faces, 0, |first, a| List.fold(faces, first, |second, b|
                List.fold(faces, second, |count, c| if a + b + c == target { count + 1 } else { count })
            ))
            DiceSum.count_at(result, target) == ways
        })
    }
}

expect match DiceSum.distribution(2, 6) {
    Ok(histogram) =>
        DiceSum.count_between(histogram, 6, 8) == 16 and
        DiceSum.count_between(histogram, 0, 18446744073709551615) == 36 and
        DiceSum.count_between(histogram, 10, 100) == 6 and
        DiceSum.count_between(histogram, 1, 1) == 0 and
        DiceSum.count_between(histogram, 9, 4) == 0
    Err(_) => Bool.False
}

expect match (DiceSum.distribution(0, 6), DiceSum.distribution(16, 12)) {
    (Ok(empty), Ok(large)) =>
        DiceSum.count_between(empty, 0, 0) == 1 and
        DiceSum.count_between(empty, 1, 18446744073709551615) == 0 and
        DiceSum.count_between(large, 16, 192) == large.total and
        DiceSum.count_between(large, 192, 18446744073709551615) == 1
    _ => Bool.False
}

expect match DiceSum.distribution(2, 6) {
    Ok(histogram) => {
        sorted = [
            2.U64, 3, 3, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 6,
            7, 7, 7, 7, 7, 7, 8, 8, 8, 8, 8, 9, 9, 9, 9, 10, 10, 10, 11, 11, 12,
        ]
        List.all(List.map_with_index(sorted, |sum, rank| DiceSum.sum_at_rank(histogram, rank) == Ok(sum)), |case| case)
            and DiceSum.sum_at_rank(histogram, 36) == Err(DiceSum.RankFailure.OutsideDistribution)
    }
    Err(_) => Bool.False
}

expect match (DiceSum.distribution(0, 12), DiceSum.distribution(16, 1)) {
    (Ok(empty), Ok(ones)) => DiceSum.sum_at_rank(empty, 0) == Ok(0)
        and DiceSum.sum_at_rank(ones, 0) == Ok(16)
        and DiceSum.sum_at_rank(ones, 18446744073709551615) == Err(DiceSum.RankFailure.OutsideDistribution)
    _ => Bool.False
}

expect match DiceSum.distribution(16, 12) {
    Ok(histogram) => DiceSum.sum_at_rank(histogram, 0) == Ok(16)
        and DiceSum.sum_at_rank(histogram, histogram.total - 1) == Ok(192)
        and DiceSum.sum_at_rank(histogram, histogram.total) == Err(DiceSum.RankFailure.OutsideDistribution)
    Err(_) => Bool.False
}
