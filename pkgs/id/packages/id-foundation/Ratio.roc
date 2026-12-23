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

    ## Overflow-free exact equality check between a/b and c/d.
    equal : U64, U64, U64, U64 -> Try(Bool, [ZeroDenominator])
    equal = |a, b, c, d| {
        match compare(a, b, c, d) {
            Err(ZeroDenominator) => Err(ZeroDenominator)
            Ok(Equal) => Ok(Bool.True)
            Ok(_) => Ok(Bool.False)
        }
    }

    ## Exact integer floor division a / b.
    floor : U64, U64 -> Try(U64, [ZeroDenominator])
    floor = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            Ok(a / b)
        }
    }

    ## Overflow-free integer ceiling division ceil(a / b).
    ceil : U64, U64 -> Try(U64, [ZeroDenominator])
    ceil = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            quotient = a / b
            if a % b == 0 { Ok(quotient) } else { Ok(quotient + 1) }
        }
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

    ## Reciprocal of a fraction; fails with `ZeroNumerator` when numerator is 0.
    invert : Fraction -> Try(Fraction, [ZeroNumerator])
    invert = |fraction| {
        if fraction.numerator == 0 {
            Err(ZeroNumerator)
        } else {
            Ok({ numerator: fraction.denominator, denominator: fraction.numerator })
        }
    }

    ## Compute nearest(a * 100 / b) (half-up) without intermediate U64 overflow.
    percent_nearest : U64, U64 -> Try(U64, [ZeroDenominator, Overflow])
    percent_nearest = |a, b| {
        if b == 0 {
            Err(ZeroDenominator)
        } else {
            whole_q = a / b
            if whole_q > 18446744073709551615 / 100 {
                Err(Overflow)
            } else {
                whole_pct = whole_q * 100
                scaled_rem = mul_mod_div(a % b, 100, b)
                frac_pct = if scaled_rem.rem >= b - scaled_rem.rem {
                    scaled_rem.quot + 1
                } else {
                    scaled_rem.quot
                }
                if whole_pct > 18446744073709551615 - frac_pct {
                    Err(Overflow)
                } else {
                    Ok(whole_pct + frac_pct)
                }
            }
        }
    }
}

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

# Overflow-free addition modulo `b` for 0 <= x < b and 0 <= y < b.
add_mod : U64, U64, U64 -> { carry : U64, rem : U64 }
add_mod = |x, y, b| {
    if x >= b - y {
        { carry: 1, rem: x - (b - y) }
    } else {
        { carry: 0, rem: x + y }
    }
}

# Compute (r * k) / b and (r * k) % b for 0 <= r < b without overflowing U64.
mul_mod_div : U64, U64, U64 -> { quot : U64, rem : U64 }
mul_mod_div = |r, k, b| {
    if k == 0 or r == 0 {
        { quot: 0, rem: 0 }
    } else {
        half = mul_mod_div(r, k / 2, b)
        doubled = add_mod(half.rem, half.rem, b)
        even_q = half.quot * 2 + doubled.carry
        if k % 2 == 0 {
            { quot: even_q, rem: doubled.rem }
        } else {
            added = add_mod(doubled.rem, r, b)
            { quot: even_q + added.carry, rem: added.rem }
        }
    }
}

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

expect Ratio.equal(2, 4, 3, 6) == Ok(Bool.True)
expect Ratio.equal(2, 5, 3, 7) == Ok(Bool.False)
expect Ratio.equal(1, 0, 1, 1) == Err(ZeroDenominator)
expect Ratio.floor(7, 3) == Ok(2)
expect Ratio.floor(7, 0) == Err(ZeroDenominator)
expect Ratio.ceil(0, 3) == Ok(0)
expect Ratio.ceil(6, 3) == Ok(2)
expect Ratio.ceil(7, 3) == Ok(3)
expect Ratio.ceil(18446744073709551615, 2) == Ok(9223372036854775808)
expect Ratio.ceil(18446744073709551615, 1) == Ok(18446744073709551615)
expect Ratio.ceil(1, 0) == Err(ZeroDenominator)
expect match Ratio.invert({ numerator: 3, denominator: 5 }) {
    Ok(f) => f.numerator == 5 and f.denominator == 3
    Err(_) => Bool.False
}
expect Ratio.invert({ numerator: 0, denominator: 5 }) == Err(ZeroNumerator)
expect Ratio.percent_nearest(1, 2) == Ok(50)
expect Ratio.percent_nearest(1, 3) == Ok(33)
expect Ratio.percent_nearest(2, 3) == Ok(67)
expect Ratio.percent_nearest(1, 200) == Ok(1)
expect Ratio.percent_nearest(18446744073709551614, 18446744073709551615) == Ok(100)
expect Ratio.percent_nearest(18446744073709551615, 1) == Err(Overflow)
expect Ratio.percent_nearest(1, 0) == Err(ZeroDenominator)
