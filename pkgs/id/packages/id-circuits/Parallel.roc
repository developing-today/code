## Two-branch ideal resistance arithmetic in whole ohm inputs.
Parallel := {}.{
    Ohms := { numerator : U64, denominator : U64 }.{}
    Failure := [Overflow].{}

    ## Return a reduced exact fraction. A zero-ohm branch shorts the pair
    ## in this ideal model; the equivalent is then zero over one.
    equivalent : U64, U64 -> Try(Ohms, Failure)
    equivalent = |first, second| {
        if first == 0 or second == 0 { Ok({ numerator: 0, denominator: 1 }) }
        else {
            a = U64.to_u128(first)
            b = U64.to_u128(second)
            product = a * b
            sum = a + b
            divisor = gcd(product, sum)
            n = product / divisor
            d = sum / divisor
            maximum = 18_446_744_073_709_551_615.U128
            if n > maximum or d > maximum { Err(Failure.Overflow) }
            else { Ok({ numerator: U128.to_u64_wrap(n), denominator: U128.to_u64_wrap(d) }) }
        }
    }
}

gcd : U128, U128 -> U128
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }
