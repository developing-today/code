import circuits.Divider
import circuits.Series
import circuits.Parallel

Consumer := {}.{}

expect match (
    Divider.unloaded(9000, 10000, 10000),
    Divider.unloaded(1000, 2, 1),
    Divider.unloaded(0, 2, 1),
    Divider.unloaded(18446744073709551615, 1, 1),
) {
    (Ok(half), Ok(third), Ok(zero), Ok(large)) =>
        half.numerator == 4500 and half.denominator == 1
        and third.numerator == 1000 and third.denominator == 3
        and zero.numerator == 0 and zero.denominator == 1
        and large.numerator == 18446744073709551615 and large.denominator == 2
    _ => Bool.False
}

expect match (
    Divider.unloaded(9000, 0, 1),
    Divider.unloaded(9000, 1, 0),
    Divider.unloaded(1, 18446744073709551615, 1),
    Divider.unloaded(18446744073709551615, 1, 3),
) {
    (Err(Divider.Failure.ZeroResistance), Err(Divider.Failure.ZeroResistance),
        Err(Divider.Failure.Overflow), Err(Divider.Failure.Overflow)) => Bool.True
    _ => Bool.False
}

expect {
    values = [1, 2, 3, 7, 10, 100, 10000]
    List.all(values, |upper| List.all(values, |lower|
        match Divider.unloaded(9000, upper, lower) {
            Ok(fraction) => fraction.numerator * (upper + lower) == 9000 * lower * fraction.denominator
            _ => Bool.False
        }
    ))
}

expect match (Series.resistance([2, 0, 3]), Series.current(12, [2, 0, 3]), Series.current(0, [5])) {
    (Ok(5), Ok(fraction), Ok(zero)) =>
        fraction.whole_microamps == 2 and fraction.remainder == 2 and fraction.denominator == 5
        and zero.whole_microamps == 0 and zero.remainder == 0 and zero.denominator == 5
    _ => Bool.False
}

expect match (
    Series.resistance([]),
    Series.resistance(List.repeat(1, 65)),
    Series.resistance([18_446_744_073_709_551_615, 1]),
    Series.current(0, [0, 0]),
) {
    (Err(Series.Failure.Empty), Err(Series.Failure.TooManyResistors),
     Err(Series.Failure.Overflow), Err(Series.Failure.ZeroResistance)) => Bool.True
    _ => Bool.False
}

expect match (Series.resistance(List.repeat(1, 64)), Series.current(18_446_744_073_709_551_615, [1])) {
    (Ok(64), Ok(exact)) =>
        exact.whole_microamps == 18_446_744_073_709_551_615 and exact.remainder == 0 and exact.denominator == 1
    _ => Bool.False
}

expect match Series.voltage_drops(12, [2, 0, 3]) {
    Ok([first_drop, zero_drop, last_drop]) =>
        first_drop.whole_microvolts == 4 and first_drop.remainder == 4 and first_drop.denominator == 5
        and zero_drop.whole_microvolts == 0 and zero_drop.remainder == 0
        and last_drop.whole_microvolts == 7 and last_drop.remainder == 1 and last_drop.denominator == 5
    _ => Bool.False
}

expect match (
    Series.voltage_drops(18446744073709551615, [18446744073709551615]),
    Series.voltage_drops(1, [0, 0]),
    Series.voltage_drops(1, []),
    Series.voltage_drops(1, [18446744073709551615, 1]),
) {
    (Ok([whole_drop]), Err(Series.Failure.ZeroResistance), Err(Series.Failure.Empty), Err(Series.Failure.Overflow)) =>
        whole_drop.whole_microvolts == 18446744073709551615 and whole_drop.remainder == 0
    _ => Bool.False
}

## Every ideal drop shares the total resistance denominator.
## Sum the fractions exactly, including the largest supported input.
voltage_conserved : U64, U64, U64, U64 -> Bool
voltage_conserved = |source, a, b, c| {
    total = a + b + c
    wide_total = U64.to_u128(total)
    match Series.voltage_drops(source, [a, b, c]) {
        Err(Series.Failure.ZeroResistance) => total == 0
        Err(_) => Bool.False
        Ok(drops) => List.len(drops) == 3 and total > 0
            and List.all(drops, |row| row.denominator == total and row.remainder < total)
            and List.fold(drops, 0.U128, |sum, row|
                sum + U64.to_u128(row.whole_microvolts) * wide_total + U64.to_u128(row.remainder))
                == U64.to_u128(source) * wide_total
    }
}

expect List.all([0.U64, 1, 9876543, 18446744073709551615], |source|
    List.all([0.U64, 1, 2, 17, 10000], |a|
        List.all([0.U64, 1, 2, 17, 10000], |b|
            List.all([0.U64, 1, 2, 17, 10000], |c| voltage_conserved(source, a, b, c)))))

expect match (
    Parallel.equivalent(6, 9),
    Parallel.equivalent(9, 6),
    Parallel.equivalent(3, 6),
    Parallel.equivalent(0, 0),
    Parallel.equivalent(9, 0),
) {
    (Ok(forward), Ok(swapped), Ok(whole), Ok(both_zero), Ok(one_zero)) =>
        forward.numerator == 18 and forward.denominator == 5
        and swapped.numerator == 18 and swapped.denominator == 5
        and whole.numerator == 2 and whole.denominator == 1
        and both_zero.numerator == 0 and both_zero.denominator == 1
        and one_zero.numerator == 0 and one_zero.denominator == 1
    _ => Bool.False
}

expect {
    parallel_max = 18_446_744_073_709_551_615.U64
    match (Parallel.equivalent(parallel_max, parallel_max), Parallel.equivalent(parallel_max, parallel_max - 1)) {
        (Ok(equal_pair), Err(Parallel.Failure.Overflow)) =>
            equal_pair.numerator == parallel_max and equal_pair.denominator == 2
        _ => Bool.False
    }
}
