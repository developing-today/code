import circuits.Divider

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
