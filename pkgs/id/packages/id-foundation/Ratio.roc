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
