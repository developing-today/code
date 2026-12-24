## Arithmetic model of an ideal unloaded two-resistor DC divider.
Divider := {}.{
    Millivolts := { numerator : U64, denominator : U64 }.{}
    Failure := [ZeroResistance, Overflow].{}

    ## The output is the voltage across the lower resistor, as a reduced
    ## fraction of a millivolt. Both resistances use the same units.
    unloaded : U64, U64, U64 -> Try(Millivolts, Failure)
    unloaded = |input_mv, upper_r, lower_r| {
        if upper_r == 0 or lower_r == 0 { Err(Failure.ZeroResistance) }
        else if upper_r > 18446744073709551615 - lower_r { Err(Failure.Overflow) }
        else {
            total = upper_r + lower_r
            ratio_divisor = gcd(lower_r, total)
            lower = lower_r / ratio_divisor
            ratio_denominator = total / ratio_divisor
            voltage_divisor = gcd(input_mv, ratio_denominator)
            input = input_mv / voltage_divisor
            denominator = ratio_denominator / voltage_divisor
            if input > 18446744073709551615 / lower { Err(Failure.Overflow) }
            else { Ok({ numerator: input * lower, denominator }) }
        }
    }

    ## Dimensionless reduced transfer ratio `lower_r / (upper_r + lower_r)`.
    ratio : U64, U64 -> Try(Millivolts, Failure)
    ratio = |upper_r, lower_r| {
        if upper_r == 0 or lower_r == 0 { Err(Failure.ZeroResistance) }
        else if upper_r > 18446744073709551615 - lower_r { Err(Failure.Overflow) }
        else {
            total = upper_r + lower_r
            divisor = gcd(lower_r, total)
            Ok({ numerator: lower_r / divisor, denominator: total / divisor })
        }
    }

    ## True when the reduced millivolt fraction is an exact integer.
    is_whole_mv : Millivolts -> Bool
    is_whole_mv = |mv| mv.denominator == 1

    ## Integer floor in millivolts (0 if denominator is 0).
    floor_mv : Millivolts -> U64
    floor_mv = |mv| if mv.denominator == 0 { 0 } else { mv.numerator / mv.denominator }
}

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

expect match Divider.unloaded(5000, 1000, 1000) {
    Ok(mv) => mv.numerator == 2500 and mv.denominator == 1 and Divider.is_whole_mv(mv) and Divider.floor_mv(mv) == 2500
    _ => Bool.False
}

expect match Divider.unloaded(5000, 2000, 1000) {
    Ok(mv) => mv.numerator == 5000 and mv.denominator == 3 and !Divider.is_whole_mv(mv) and Divider.floor_mv(mv) == 1666
    _ => Bool.False
}

expect match Divider.ratio(3000, 1000) {
    Ok(r) => r.numerator == 1 and r.denominator == 4
    _ => Bool.False
}

expect match Divider.ratio(0, 1000) {
    Err(Divider.Failure.ZeroResistance) => Bool.True
    _ => Bool.False
}

expect match Divider.ratio(18446744073709551615, 1) {
    Err(Divider.Failure.Overflow) => Bool.True
    _ => Bool.False
}
