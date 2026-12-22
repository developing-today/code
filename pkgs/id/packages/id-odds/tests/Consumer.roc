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
        List.all(List.map_with_index(sorted, |sum, rank| rank_is(histogram, rank, sum)), |case| case)
            and rank_is_outside(histogram, 36)
    }
    Err(_) => Bool.False
}

expect match (DiceSum.distribution(0, 12), DiceSum.distribution(16, 1)) {
    (Ok(empty), Ok(ones)) => rank_is(empty, 0, 0)
        and rank_is(ones, 0, 16)
        and rank_is_outside(ones, 18446744073709551615)
    _ => Bool.False
}

expect match DiceSum.distribution(16, 12) {
    Ok(histogram) => rank_is(histogram, 0, 16)
        and rank_is(histogram, histogram.total - 1, 192)
        and rank_is_outside(histogram, histogram.total)
    Err(_) => Bool.False
}

rank_is : DiceSum.Distribution, U64, U64 -> Bool
rank_is = |histogram, rank, expected| match DiceSum.sum_at_rank(histogram, rank) {
    Ok(sum) => sum == expected
    Err(_) => Bool.False
}

rank_is_outside : DiceSum.Distribution, U64 -> Bool
rank_is_outside = |histogram, rank| match DiceSum.sum_at_rank(histogram, rank) {
    Err(DiceSum.RankFailure.OutsideDistribution) => Bool.True
    _ => Bool.False
}

expect match (
    DiceSum.distribution(2, 6),
    DiceSum.distribution(1, 6),
    DiceSum.distribution(0, 6),
    DiceSum.distribution(3, 6),
) {
    (Ok(pair_roll), Ok(single_roll), Ok(no_roll), Ok(triple_roll)) => {
        pair_peak = DiceSum.modal_sums(pair_roll)
        single_peak = DiceSum.modal_sums(single_roll)
        empty_peak = DiceSum.modal_sums(no_roll)
        triple_peak = DiceSum.modal_sums(triple_roll)
        pair_peak.ways_per_sum == 6 and pair_peak.sums == [7]
            and single_peak.ways_per_sum == 1 and single_peak.sums == [1, 2, 3, 4, 5, 6]
            and empty_peak.ways_per_sum == 1 and empty_peak.sums == [0]
            and triple_peak.ways_per_sum == 27 and triple_peak.sums == [10, 11]
    }
    _ => Bool.False
}

expect {
    List.all([2.U64, 3, 4, 7, 8, 15, 16], |dice_count|
        List.all([2.U64, 3, 4, 6, 10, 12], |face_count|
            match DiceSum.distribution(dice_count, face_count) {
                Err(_) => Bool.False
                Ok(histogram) => {
                    twice_center = dice_count * (face_count + 1)
                    center_floor = twice_center / 2
                    central_sums = if twice_center % 2 == 0 { [center_floor] }
                        else { [center_floor, center_floor + 1] }
                    found_peak = DiceSum.modal_sums(histogram)
                    found_peak.sums == central_sums and found_peak.ways_per_sum > 0
                        and List.all(central_sums, |central_sum|
                            DiceSum.count_at(histogram, central_sum) == found_peak.ways_per_sum)
                        and List.all(histogram.counts, |ways| ways <= found_peak.ways_per_sum)
                }
            }))
}
