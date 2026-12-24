## Compare, reduce and round unsigned fractions without overflowing cross products.
Ratio := {}.{
    Fraction := { numerator : U64, denominator : U64 }.{}

    reduce : U64, U64 -> Try(Fraction, [ZeroDenominator])
    reduce = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            divisor = gcd(a, b)
            Ok({ numerator: a / divisor, denominator: b / divisor })
        }
    }

    compare : U64, U64, U64, U64 -> Try([Less, Equal, Greater], [ZeroDenominator])
    compare = |a, b, c, d| {
        if b == 0 or d == 0 { Err(ZeroDenominator) }
        else { Ok(compare_valid(a, b, c, d)) }
    }

    nearest : U64, U64 -> Try(U64, [ZeroDenominator])
    nearest = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            quotient = a / b
            remainder = a % b
            if remainder >= b - remainder { Ok(quotient + 1) } else { Ok(quotient) }
        }
    }

    ## Floor division `a / b`, failing cleanly on a zero denominator.
    floor : U64, U64 -> Try(U64, [ZeroDenominator])
    floor = |a, b| if b == 0 { Err(ZeroDenominator) } else { Ok(a / b) }

    ## Ceiling division of `a / b` without overflowing `a + b - 1`.
    ceil : U64, U64 -> Try(U64, [ZeroDenominator])
    ceil = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            quotient = a / b
            if a % b == 0 { Ok(quotient) } else { Ok(quotient + 1) }
        }
    }

    ## Exact fraction equality without overflowing cross products.
    is_equal : U64, U64, U64, U64 -> Try(Bool, [ZeroDenominator])
    is_equal = |a, b, c, d| match compare(a, b, c, d) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Equal) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## Reciprocal of a fraction in lowest terms; fails when numerator is zero.
    invert : Fraction -> Try(Fraction, [ZeroDenominator])
    invert = |fraction| reduce(fraction.denominator, fraction.numerator)

    ## True when the fraction's numerator is zero.
    is_zero : Fraction -> Bool
    is_zero = |fraction| fraction.numerator == 0

    ## True when the fraction has a nonzero denominator and divides evenly.
    is_whole : Fraction -> Try(Bool, [ZeroDenominator])
    is_whole = |fraction| {
        if fraction.denominator == 0 { Err(ZeroDenominator) }
        else { Ok(fraction.numerator % fraction.denominator == 0) }
    }

    ## Return the smaller of two fractions without overflowing cross products (left wins ties).
    min : Fraction, Fraction -> Try(Fraction, [ZeroDenominator])
    min = |left, right| match compare(left.numerator, left.denominator, right.numerator, right.denominator) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Greater) => Ok(right)
        Ok(_) => Ok(left)
    }

    ## Return the larger of two fractions without overflowing cross products (left wins ties).
    max : Fraction, Fraction -> Try(Fraction, [ZeroDenominator])
    max = |left, right| match compare(left.numerator, left.denominator, right.numerator, right.denominator) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Less) => Ok(right)
        Ok(_) => Ok(left)
    }
}

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

# Inverting positive remainders reverses order. Swap operands at the same
# time so the comparison direction stays unchanged. Both divisors shrink.
compare_valid : U64, U64, U64, U64 -> [Less, Equal, Greater]
compare_valid = |a, b, c, d| {
    left = a / b
    right = c / d
    if left < right { Less }
    else if left > right { Greater }
    else {
        x = a % b
        y = c % d
        if x == 0 and y == 0 { Equal }
        else if x == 0 { Less }
        else if y == 0 { Greater }
        else { compare_valid(d, y, b, x) }
    }
}

expect Ratio.floor(7, 3) == Ok(2)
expect Ratio.floor(6, 3) == Ok(2)
expect Ratio.floor(7, 0) == Err(ZeroDenominator)
expect Ratio.ceil(7, 3) == Ok(3)
expect Ratio.ceil(6, 3) == Ok(2)
expect Ratio.ceil(0, 5) == Ok(0)
expect Ratio.ceil(18446744073709551615, 2) == Ok(9223372036854775808)
expect Ratio.ceil(7, 0) == Err(ZeroDenominator)
expect Ratio.is_equal(2, 4, 3, 6) == Ok(Bool.True)
expect Ratio.is_equal(2, 4, 3, 5) == Ok(Bool.False)
expect Ratio.is_equal(1, 0, 1, 2) == Err(ZeroDenominator)
expect match Ratio.invert({ numerator: 6, denominator: 9 }) {
    Ok(fraction) => fraction.numerator == 3 and fraction.denominator == 2
    Err(_) => Bool.False
}
expect match Ratio.invert({ numerator: 0, denominator: 5 }) {
    Err(ZeroDenominator) => Bool.True
    Ok(_) => Bool.False
}

expect Ratio.is_zero({ numerator: 0, denominator: 5 }) == Bool.True
expect Ratio.is_zero({ numerator: 1, denominator: 5 }) == Bool.False
expect Ratio.is_whole({ numerator: 6, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_whole({ numerator: 7, denominator: 3 }) == Ok(Bool.False)
expect Ratio.is_whole({ numerator: 0, denominator: 0 }) == Err(ZeroDenominator)
expect match Ratio.min({ numerator: 2, denominator: 3 }, { numerator: 3, denominator: 5 }) {
    Ok(fraction) => fraction.numerator == 3 and fraction.denominator == 5
    Err(_) => Bool.False
}
expect match Ratio.max({ numerator: 2, denominator: 3 }, { numerator: 3, denominator: 5 }) {
    Ok(fraction) => fraction.numerator == 2 and fraction.denominator == 3
    Err(_) => Bool.False
}
expect match Ratio.min({ numerator: 1, denominator: 0 }, { numerator: 1, denominator: 2 }) {
    Err(ZeroDenominator) => Bool.True
    Ok(_) => Bool.False
}
