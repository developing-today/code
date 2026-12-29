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

    ## True when the fraction has a nonzero denominator and is strictly less than one.
    is_proper : Fraction -> Try(Bool, [ZeroDenominator])
    is_proper = |fraction| {
        if fraction.denominator == 0 { Err(ZeroDenominator) }
        else { Ok(fraction.numerator < fraction.denominator) }
    }

    ## True when `low <= value <= high` without overflowing cross products.
    is_between : Fraction, Fraction, Fraction -> Try(Bool, [ZeroDenominator, InvertedBounds])
    is_between = |value, low, high| match compare(low.numerator, low.denominator, high.numerator, high.denominator) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Greater) => Err(InvertedBounds)
        Ok(_) => match compare(value.numerator, value.denominator, low.numerator, low.denominator) {
            Err(ZeroDenominator) => Err(ZeroDenominator)
            Ok(Less) => Ok(Bool.False)
            Ok(_) => match compare(value.numerator, value.denominator, high.numerator, high.denominator) {
                Err(ZeroDenominator) => Err(ZeroDenominator)
                Ok(Greater) => Ok(Bool.False)
                Ok(_) => Ok(Bool.True)
            }
        }
    }

    ## Clamp `value` to the closed interval `[low, high]` without overflowing cross products.
    clamp : Fraction, Fraction, Fraction -> Try(Fraction, [ZeroDenominator, InvertedBounds])
    clamp = |value, low, high| match compare(low.numerator, low.denominator, high.numerator, high.denominator) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Greater) => Err(InvertedBounds)
        Ok(_) => match compare(value.numerator, value.denominator, low.numerator, low.denominator) {
            Err(ZeroDenominator) => Err(ZeroDenominator)
            Ok(Less) => Ok(low)
            Ok(_) => match compare(value.numerator, value.denominator, high.numerator, high.denominator) {
                Err(ZeroDenominator) => Err(ZeroDenominator)
                Ok(Greater) => Ok(high)
                Ok(_) => Ok(value)
            }
        }
    }

    ## Split a fraction into its integer floor `whole` and reduced proper `remainder`.
    whole_and_remainder : Fraction -> Try({ whole : U64, remainder : Fraction }, [ZeroDenominator])
    whole_and_remainder = |fraction| {
        if fraction.denominator == 0 {
            Err(ZeroDenominator)
        } else {
            whole = fraction.numerator / fraction.denominator
            rem_num = fraction.numerator % fraction.denominator
            match reduce(rem_num, fraction.denominator) {
                Err(ZeroDenominator) => Err(ZeroDenominator)
                Ok(remainder) => Ok({ whole, remainder })
            }
        }
    }

    ## Construct the exact fraction `n / 1` for a whole number.
    from_whole : U64 -> Fraction
    from_whole = |n| { numerator: n, denominator: 1 }

    ## True when the fraction has a nonzero denominator and is already in lowest terms.
    is_reduced : Fraction -> Try(Bool, [ZeroDenominator])
    is_reduced = |fraction| {
        if fraction.denominator == 0 { Err(ZeroDenominator) }
        else { Ok(gcd(fraction.numerator, fraction.denominator) == 1) }
    }

    ## Compare two `Fraction` values directly without overflowing cross products.
    compare_fractions : Fraction, Fraction -> Try([Less, Equal, Greater], [ZeroDenominator])
    compare_fractions = |left, right| compare(left.numerator, left.denominator, right.numerator, right.denominator)

    ## Compute `floor(numerator * factor / denominator)` without overflowing intermediate products.
    scale_floor : Fraction, U64 -> Try(U64, [ZeroDenominator, Overflow])
    scale_floor = |fraction, factor| {
        if fraction.denominator == 0 {
            Err(ZeroDenominator)
        } else {
            q0 = fraction.numerator / fraction.denominator
            r0 = fraction.numerator % fraction.denominator
            if factor > 0 and q0 > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                base_q = q0 * factor
                rem_q = mul_div_rem_loop(fraction.denominator, factor, 0, r0, 0, 0)
                if rem_q > 18446744073709551615 - base_q {
                    Err(Overflow)
                } else {
                    Ok(base_q + rem_q)
                }
            }
        }
    }

    ## Compute the floor percentage `floor(100 * numerator / denominator)` without intermediate overflow.
    percent_floor : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    percent_floor = |fraction| scale_floor(fraction, 100)

    ## Compute the floor basis points `floor(10_000 * numerator / denominator)` without intermediate overflow.
    basis_points_floor : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    basis_points_floor = |fraction| scale_floor(fraction, 10000)

    ## True when the fraction has a nonzero denominator and equals `1`.
    is_unit : Fraction -> Try(Bool, [ZeroDenominator])
    is_unit = |fraction| {
        if fraction.denominator == 0 { Err(ZeroDenominator) }
        else { Ok(fraction.numerator == fraction.denominator) }
    }

    ## Reduced complement `1 - fraction` for fractions at most `1`.
    complement : Fraction -> Try(Fraction, [ZeroDenominator, ExceedsOne])
    complement = |fraction| {
        if fraction.denominator == 0 {
            Err(ZeroDenominator)
        } else if fraction.numerator > fraction.denominator {
            Err(ExceedsOne)
        } else {
            reduce(fraction.denominator - fraction.numerator, fraction.denominator)
        }
    }

    ## True when the fraction has a nonzero denominator and is greater than or equal to one.
    is_improper : Fraction -> Try(Bool, [ZeroDenominator])
    is_improper = |fraction| {
        if fraction.denominator == 0 { Err(ZeroDenominator) }
        else { Ok(fraction.numerator >= fraction.denominator) }
    }

    ## Compute the floor permille `floor(1000 * numerator / denominator)` without intermediate overflow.
    permille_floor : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    permille_floor = |fraction| scale_floor(fraction, 1000)

    ## True when `left < right` without overflowing cross products.
    is_less : Fraction, Fraction -> Try(Bool, [ZeroDenominator])
    is_less = |left, right| match compare_fractions(left, right) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Less) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## True when `left > right` without overflowing cross products.
    is_greater : Fraction, Fraction -> Try(Bool, [ZeroDenominator])
    is_greater = |left, right| match compare_fractions(left, right) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Greater) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## True when `left <= right` without overflowing cross products.
    is_less_or_equal : Fraction, Fraction -> Try(Bool, [ZeroDenominator])
    is_less_or_equal = |left, right| match compare_fractions(left, right) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Greater) => Ok(Bool.False)
        Ok(_) => Ok(Bool.True)
    }

    ## True when `left >= right` without overflowing cross products.
    is_greater_or_equal : Fraction, Fraction -> Try(Bool, [ZeroDenominator])
    is_greater_or_equal = |left, right| match compare_fractions(left, right) {
        Err(ZeroDenominator) => Err(ZeroDenominator)
        Ok(Less) => Ok(Bool.False)
        Ok(_) => Ok(Bool.True)
    }

    ## Compute `ceil(numerator * factor / denominator)` without overflowing intermediate products.
    scale_ceil : Fraction, U64 -> Try(U64, [ZeroDenominator, Overflow])
    scale_ceil = |fraction, factor| {
        if fraction.denominator == 0 {
            Err(ZeroDenominator)
        } else {
            q0 = fraction.numerator / fraction.denominator
            r0 = fraction.numerator % fraction.denominator
            if factor > 0 and q0 > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                base_q = q0 * factor
                rem = mul_div_rem_pair(fraction.denominator, factor, 0, r0, 0, 0)
                if rem.q > 18446744073709551615 - base_q {
                    Err(Overflow)
                } else {
                    floored = base_q + rem.q
                    if rem.r == 0 {
                        Ok(floored)
                    } else if floored == 18446744073709551615 {
                        Err(Overflow)
                    } else {
                        Ok(floored + 1)
                    }
                }
            }
        }
    }

    ## Compute the ceiling percentage `ceil(100 * numerator / denominator)` without intermediate overflow.
    percent_ceil : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    percent_ceil = |fraction| scale_ceil(fraction, 100)

    ## Compute `nearest(numerator * factor / denominator)` (half-up) without overflowing intermediate products.
    scale_nearest : Fraction, U64 -> Try(U64, [ZeroDenominator, Overflow])
    scale_nearest = |fraction, factor| {
        if fraction.denominator == 0 {
            Err(ZeroDenominator)
        } else {
            q0 = fraction.numerator / fraction.denominator
            r0 = fraction.numerator % fraction.denominator
            if factor > 0 and q0 > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                base_q = q0 * factor
                rem = mul_div_rem_pair(fraction.denominator, factor, 0, r0, 0, 0)
                if rem.q > 18446744073709551615 - base_q {
                    Err(Overflow)
                } else {
                    floored = base_q + rem.q
                    if rem.r >= fraction.denominator - rem.r {
                        if floored == 18446744073709551615 {
                            Err(Overflow)
                        } else {
                            Ok(floored + 1)
                        }
                    } else {
                        Ok(floored)
                    }
                }
            }
        }
    }

    ## Compute the nearest percentage `nearest(100 * numerator / denominator)` without intermediate overflow.
    percent_nearest : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    percent_nearest = |fraction| scale_nearest(fraction, 100)

    ## Compute the ceiling permille `ceil(1000 * numerator / denominator)` without intermediate overflow.
    permille_ceil : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    permille_ceil = |fraction| scale_ceil(fraction, 1000)

    ## Compute the ceiling basis points `ceil(10_000 * numerator / denominator)` without intermediate overflow.
    basis_points_ceil : Fraction -> Try(U64, [ZeroDenominator, Overflow])
    basis_points_ceil = |fraction| scale_ceil(fraction, 10000)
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

mul_div_rem_loop : U64, U64, U64, U64, U64, U64 -> U64
mul_div_rem_loop = |denom, factor, cur_q, cur_r, acc_q, acc_r| {
    if factor == 0 {
        acc_q
    } else {
        next_acc_r = if factor % 2 == 1 {
            if cur_r >= denom - acc_r { cur_r - (denom - acc_r) } else { acc_r + cur_r }
        } else {
            acc_r
        }
        next_acc_q = if factor % 2 == 1 {
            carry = if cur_r >= denom - acc_r { 1 } else { 0 }
            acc_q + cur_q + carry
        } else {
            acc_q
        }
        next_factor = factor / 2
        if next_factor == 0 {
            next_acc_q
        } else {
            dcarry = if cur_r >= denom - cur_r { 1 } else { 0 }
            next_cur_r = if cur_r >= denom - cur_r { cur_r - (denom - cur_r) } else { cur_r + cur_r }
            next_cur_q = cur_q + cur_q + dcarry
            mul_div_rem_loop(denom, next_factor, next_cur_q, next_cur_r, next_acc_q, next_acc_r)
        }
    }
}

mul_div_rem_pair : U64, U64, U64, U64, U64, U64 -> { q : U64, r : U64 }
mul_div_rem_pair = |denom, factor, cur_q, cur_r, acc_q, acc_r| {
    if factor == 0 {
        { q: acc_q, r: acc_r }
    } else {
        next_acc_r = if factor % 2 == 1 {
            if cur_r >= denom - acc_r { cur_r - (denom - acc_r) } else { acc_r + cur_r }
        } else {
            acc_r
        }
        next_acc_q = if factor % 2 == 1 {
            carry = if cur_r >= denom - acc_r { 1 } else { 0 }
            acc_q + cur_q + carry
        } else {
            acc_q
        }
        next_factor = factor / 2
        if next_factor == 0 {
            { q: next_acc_q, r: next_acc_r }
        } else {
            dcarry = if cur_r >= denom - cur_r { 1 } else { 0 }
            next_cur_r = if cur_r >= denom - cur_r { cur_r - (denom - cur_r) } else { cur_r + cur_r }
            next_cur_q = cur_q + cur_q + dcarry
            mul_div_rem_pair(denom, next_factor, next_cur_q, next_cur_r, next_acc_q, next_acc_r)
        }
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

expect Ratio.is_proper({ numerator: 2, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_proper({ numerator: 3, denominator: 3 }) == Ok(Bool.False)
expect Ratio.is_proper({ numerator: 4, denominator: 3 }) == Ok(Bool.False)
expect Ratio.is_proper({ numerator: 0, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.is_between({ numerator: 1, denominator: 2 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_between({ numerator: 1, denominator: 4 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) == Ok(Bool.False)
expect Ratio.is_between({ numerator: 1, denominator: 2 }, { numerator: 2, denominator: 3 }, { numerator: 1, denominator: 3 }) == Err(InvertedBounds)
expect Ratio.is_between({ numerator: 1, denominator: 0 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) == Err(ZeroDenominator)
expect match Ratio.clamp({ numerator: 1, denominator: 4 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) {
    Ok(fraction) => fraction.numerator == 1 and fraction.denominator == 3
    Err(_) => Bool.False
}
expect match Ratio.clamp({ numerator: 5, denominator: 6 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) {
    Ok(fraction) => fraction.numerator == 2 and fraction.denominator == 3
    Err(_) => Bool.False
}
expect match Ratio.clamp({ numerator: 1, denominator: 2 }, { numerator: 1, denominator: 3 }, { numerator: 2, denominator: 3 }) {
    Ok(fraction) => fraction.numerator == 1 and fraction.denominator == 2
    Err(_) => Bool.False
}
expect match Ratio.clamp({ numerator: 1, denominator: 2 }, { numerator: 2, denominator: 3 }, { numerator: 1, denominator: 3 }) {
    Err(InvertedBounds) => Bool.True
    _ => Bool.False
}
expect match Ratio.whole_and_remainder({ numerator: 14, denominator: 6 }) {
    Ok(parts) => parts.whole == 2 and parts.remainder.numerator == 1 and parts.remainder.denominator == 3
    Err(_) => Bool.False
}
expect match Ratio.whole_and_remainder({ numerator: 6, denominator: 3 }) {
    Ok(parts) => parts.whole == 2 and parts.remainder.numerator == 0 and parts.remainder.denominator == 1
    Err(_) => Bool.False
}
expect match Ratio.whole_and_remainder({ numerator: 1, denominator: 0 }) {
    Err(ZeroDenominator) => Bool.True
    Ok(_) => Bool.False
}
expect {
    w = Ratio.from_whole(7)
    w.numerator == 7 and w.denominator == 1
}
expect Ratio.is_reduced({ numerator: 2, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_reduced({ numerator: 4, denominator: 6 }) == Ok(Bool.False)
expect Ratio.is_reduced({ numerator: 0, denominator: 1 }) == Ok(Bool.True)
expect Ratio.is_reduced({ numerator: 0, denominator: 5 }) == Ok(Bool.False)
expect Ratio.is_reduced({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.compare_fractions({ numerator: 1, denominator: 3 }, { numerator: 2, denominator: 5 }) == Ok(Less)
expect Ratio.compare_fractions({ numerator: 2, denominator: 4 }, { numerator: 3, denominator: 6 }) == Ok(Equal)
expect Ratio.scale_floor({ numerator: 2, denominator: 3 }, 100) == Ok(66)
expect Ratio.scale_floor({ numerator: 18446744073709551615, denominator: 18446744073709551615 }, 100) == Ok(100)
expect Ratio.scale_floor({ numerator: 18446744073709551614, denominator: 18446744073709551615 }, 100) == Ok(99)
expect Ratio.scale_floor({ numerator: 18446744073709551615, denominator: 1 }, 2) == Err(Overflow)
expect Ratio.scale_floor({ numerator: 1, denominator: 0 }, 10) == Err(ZeroDenominator)
expect Ratio.percent_floor({ numerator: 3, denominator: 4 }) == Ok(75)
expect Ratio.percent_floor({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)

expect Ratio.basis_points_floor({ numerator: 3, denominator: 4 }) == Ok(7500)
expect Ratio.basis_points_floor({ numerator: 18446744073709551615, denominator: 18446744073709551615 }) == Ok(10000)
expect Ratio.basis_points_floor({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.is_unit({ numerator: 5, denominator: 5 }) == Ok(Bool.True)
expect Ratio.is_unit({ numerator: 4, denominator: 5 }) == Ok(Bool.False)
expect Ratio.is_unit({ numerator: 0, denominator: 0 }) == Err(ZeroDenominator)
expect match Ratio.complement({ numerator: 2, denominator: 6 }) {
    Ok(fraction) => fraction.numerator == 2 and fraction.denominator == 3
    Err(_) => Bool.False
}
expect match Ratio.complement({ numerator: 5, denominator: 5 }) {
    Ok(fraction) => fraction.numerator == 0 and fraction.denominator == 1
    Err(_) => Bool.False
}
expect match Ratio.complement({ numerator: 0, denominator: 5 }) {
    Ok(fraction) => fraction.numerator == 1 and fraction.denominator == 1
    Err(_) => Bool.False
}
expect match Ratio.complement({ numerator: 6, denominator: 5 }) {
    Err(ExceedsOne) => Bool.True
    _ => Bool.False
}
expect match Ratio.complement({ numerator: 1, denominator: 0 }) {
    Err(ZeroDenominator) => Bool.True
    _ => Bool.False
}

expect Ratio.is_improper({ numerator: 3, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_improper({ numerator: 4, denominator: 3 }) == Ok(Bool.True)
expect Ratio.is_improper({ numerator: 2, denominator: 3 }) == Ok(Bool.False)
expect Ratio.is_improper({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.permille_floor({ numerator: 3, denominator: 4 }) == Ok(750)
expect Ratio.permille_floor({ numerator: 18446744073709551615, denominator: 18446744073709551615 }) == Ok(1000)
expect Ratio.permille_floor({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.is_less({ numerator: 1, denominator: 3 }, { numerator: 2, denominator: 5 }) == Ok(Bool.True)
expect Ratio.is_less({ numerator: 2, denominator: 4 }, { numerator: 1, denominator: 2 }) == Ok(Bool.False)
expect Ratio.is_greater({ numerator: 2, denominator: 3 }, { numerator: 3, denominator: 5 }) == Ok(Bool.True)
expect Ratio.is_greater({ numerator: 1, denominator: 0 }, { numerator: 1, denominator: 2 }) == Err(ZeroDenominator)

expect Ratio.is_less_or_equal({ numerator: 1, denominator: 3 }, { numerator: 2, denominator: 5 }) == Ok(Bool.True)
expect Ratio.is_less_or_equal({ numerator: 2, denominator: 4 }, { numerator: 1, denominator: 2 }) == Ok(Bool.True)
expect Ratio.is_less_or_equal({ numerator: 2, denominator: 3 }, { numerator: 3, denominator: 5 }) == Ok(Bool.False)
expect Ratio.is_less_or_equal({ numerator: 1, denominator: 0 }, { numerator: 1, denominator: 2 }) == Err(ZeroDenominator)
expect Ratio.is_greater_or_equal({ numerator: 2, denominator: 3 }, { numerator: 3, denominator: 5 }) == Ok(Bool.True)
expect Ratio.is_greater_or_equal({ numerator: 2, denominator: 4 }, { numerator: 1, denominator: 2 }) == Ok(Bool.True)
expect Ratio.is_greater_or_equal({ numerator: 1, denominator: 3 }, { numerator: 2, denominator: 5 }) == Ok(Bool.False)
expect Ratio.is_greater_or_equal({ numerator: 1, denominator: 2 }, { numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.scale_ceil({ numerator: 2, denominator: 3 }, 100) == Ok(67)
expect Ratio.scale_ceil({ numerator: 3, denominator: 4 }, 100) == Ok(75)
expect Ratio.scale_ceil({ numerator: 1, denominator: 3 }, 0) == Ok(0)
expect Ratio.scale_ceil({ numerator: 18446744073709551614, denominator: 18446744073709551615 }, 100) == Ok(100)
expect Ratio.scale_ceil({ numerator: 18446744073709551615, denominator: 1 }, 2) == Err(Overflow)
expect Ratio.scale_ceil({ numerator: 1, denominator: 0 }, 10) == Err(ZeroDenominator)
expect Ratio.percent_ceil({ numerator: 2, denominator: 3 }) == Ok(67)
expect Ratio.percent_ceil({ numerator: 3, denominator: 4 }) == Ok(75)
expect Ratio.percent_ceil({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.scale_nearest({ numerator: 2, denominator: 3 }, 100) == Ok(67)
expect Ratio.scale_nearest({ numerator: 1, denominator: 3 }, 100) == Ok(33)
expect Ratio.scale_nearest({ numerator: 1, denominator: 2 }, 3) == Ok(2)
expect Ratio.scale_nearest({ numerator: 1, denominator: 3 }, 0) == Ok(0)
expect Ratio.scale_nearest({ numerator: 18446744073709551614, denominator: 18446744073709551615 }, 100) == Ok(100)
expect Ratio.scale_nearest({ numerator: 18446744073709551615, denominator: 1 }, 2) == Err(Overflow)
expect Ratio.scale_nearest({ numerator: 1, denominator: 0 }, 10) == Err(ZeroDenominator)
expect Ratio.percent_nearest({ numerator: 2, denominator: 3 }) == Ok(67)
expect Ratio.percent_nearest({ numerator: 1, denominator: 3 }) == Ok(33)
expect Ratio.percent_nearest({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.permille_ceil({ numerator: 2, denominator: 3 }) == Ok(667)
expect Ratio.permille_ceil({ numerator: 3, denominator: 4 }) == Ok(750)
expect Ratio.permille_ceil({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
expect Ratio.basis_points_ceil({ numerator: 2, denominator: 3 }) == Ok(6667)
expect Ratio.basis_points_ceil({ numerator: 3, denominator: 4 }) == Ok(7500)
expect Ratio.basis_points_ceil({ numerator: 1, denominator: 0 }) == Err(ZeroDenominator)
