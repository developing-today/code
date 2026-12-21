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
}

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }
