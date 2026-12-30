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

    ## Exact reduced equivalent resistance for two identical parallel branches.
    symmetric_equivalent : U64 -> Ohms
    symmetric_equivalent = |ohms| {
        if ohms == 0 { { numerator: 0, denominator: 1 } }
        else if ohms % 2 == 0 { { numerator: ohms / 2, denominator: 1 } }
        else { { numerator: ohms, denominator: 2 } }
    }

    ## Return Bool.True iff the equivalent resistance is an ideal short (0 ohms).
    is_short : Ohms -> Bool
    is_short = |ohms| ohms.numerator == 0

    ## Return Bool.True iff the reduced fraction represents a whole number of ohms.
    is_whole : Ohms -> Bool
    is_whole = |ohms| ohms.denominator == 1

    ## Floor whole-ohm lower bound of an Ohms fraction.
    floor_ohms : Ohms -> U64
    floor_ohms = |ohms| if ohms.denominator == 0 { 0 } else { ohms.numerator / ohms.denominator }

    ## Ceiling whole-ohm upper bound of an Ohms fraction, widened to avoid U64 overflow.
    ceil_ohms : Ohms -> U64
    ceil_ohms = |ohms| {
        if ohms.denominator == 0 { 0 }
        else {
            n = U64.to_u128(ohms.numerator)
            d = U64.to_u128(ohms.denominator)
            U128.to_u64_wrap((n + d - 1) / d)
        }
    }
}

gcd : U128, U128 -> U128
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

expect match Parallel.equivalent(6, 3) {
    Ok(eq) => eq.numerator == 2 and eq.denominator == 1 and Parallel.is_whole(eq) and !Parallel.is_short(eq)
    Err(_) => Bool.False
}

expect match Parallel.equivalent(3, 5) {
    Ok(eq) =>
        eq.numerator == 15
            and eq.denominator == 8
            and !Parallel.is_whole(eq)
            and Parallel.floor_ohms(eq) == 1
            and Parallel.ceil_ohms(eq) == 2
    Err(_) => Bool.False
}

expect match Parallel.equivalent(0, 100) {
    Ok(eq) => eq.numerator == 0 and eq.denominator == 1 and Parallel.is_short(eq) and Parallel.is_whole(eq)
    Err(_) => Bool.False
}

expect match Parallel.equivalent(100, 0) {
    Ok(eq) => eq.numerator == 0 and eq.denominator == 1 and Parallel.is_short(eq)
    Err(_) => Bool.False
}

expect match Parallel.equivalent(18_446_744_073_709_551_615, 18_446_744_073_709_551_614) {
    Err(Parallel.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect {
    even = Parallel.symmetric_equivalent(100)
    odd = Parallel.symmetric_equivalent(7)
    short = Parallel.symmetric_equivalent(0)
    even.numerator == 50
        and even.denominator == 1
        and Parallel.is_whole(even)
        and odd.numerator == 7
        and odd.denominator == 2
        and !Parallel.is_whole(odd)
        and Parallel.floor_ohms(odd) == 3
        and Parallel.ceil_ohms(odd) == 4
        and Parallel.is_short(short)
        and Parallel.floor_ohms(short) == 0
        and Parallel.ceil_ohms(short) == 0
}
