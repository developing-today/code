## Exact integer core for the level-0 four-function calculator.
## Inputs and results are restricted to +/- 1,000,000,000. Widening
## intermediate results is unnecessary: the largest permitted operand
## product is 10^18, which fits I64. Division truncates toward zero.
## The core has no platform imports, state, effects, or memoization.

Arithmetic := {}.{
    ## Maximum inclusive operand and result magnitude (1,000,000,000).
    max_magnitude : I64
    max_magnitude = 1000000000

    ## Minimum inclusive operand and result value (-1,000,000,000).
    min_value : I64
    min_value = 0 - 1000000000

    ## True when value lies within [min_value, max_magnitude].
    is_within_range : I64 -> Bool
    is_within_range = |value| within_range(value)

    Operation := [Add, Subtract, Multiply, Divide].{}

    ArithmeticError := [DivisionByZero, OutOfRange].{}
    eval : Operation, I64, I64 -> Try(I64, ArithmeticError)
    eval = |op, left, right| {
        if !within_range(left) or !within_range(right) {
            Err(OutOfRange)
        } else {
            match op {
                Add => bounded(left + right)
                Subtract => bounded(left - right)
                Multiply => bounded(left * right)
                Divide => {
                    if right == 0 {
                        Err(DivisionByZero)
                    } else {
                        numerator = if left < 0 { 0 - left } else { left }
                        denominator = if right < 0 { 0 - right } else { right }
                        quotient = numerator / denominator
                        if (left < 0) != (right < 0) { Ok(0 - quotient) } else { Ok(quotient) }
                    }
                }
            }
        }
    }

    ## Exact quotient for callers that need to keep fractional precision.
    ## The sign lives on the numerator; denominator is positive and reduced.
    ## This is independent of eval(Divide), which still truncates to an integer.
    divide_exact : I64, I64 -> Try({ numerator : I64, denominator : U64 }, ArithmeticError)
    divide_exact = |left, right| {
        if !within_range(left) or !within_range(right) {
            Err(OutOfRange)
        } else if right == 0 {
            Err(DivisionByZero)
        } else {
            numerator = magnitude(left)
            denominator = magnitude(right)
            divisor = gcd(numerator, denominator)
            reduced = (numerator / divisor).to_i64_wrap()
            signed = if (left < 0) != (right < 0) { 0 - reduced } else { reduced }
            Ok({ numerator: signed, denominator: denominator / divisor })
        }
    }

    ## Checked negation within [min_value, max_magnitude].
    negate : I64 -> Try(I64, ArithmeticError)
    negate = |value| if !within_range(value) { Err(OutOfRange) } else { Ok(0 - value) }

    ## Checked absolute value within [min_value, max_magnitude].
    abs : I64 -> Try(I64, ArithmeticError)
    abs = |value| {
        if !within_range(value) {
            Err(OutOfRange)
        } else if value < 0 {
            Ok(0 - value)
        } else {
            Ok(value)
        }
    }

    ## Truncating integer division returning both quotient and remainder such that
    ## `left == quotient * right + remainder` and `remainder` carries the sign of `left`.
    div_rem : I64, I64 -> Try({ quotient : I64, remainder : I64 }, ArithmeticError)
    div_rem = |left, right| {
        if !within_range(left) or !within_range(right) {
            Err(OutOfRange)
        } else if right == 0 {
            Err(DivisionByZero)
        } else {
            numerator = if left < 0 { 0 - left } else { left }
            denominator = if right < 0 { 0 - right } else { right }
            q_mag = numerator / denominator
            r_mag = numerator % denominator
            quotient = if (left < 0) != (right < 0) { 0 - q_mag } else { q_mag }
            remainder = if left < 0 { 0 - r_mag } else { r_mag }
            Ok({ quotient, remainder })
        }
    }

    ## Clamp any integer into [min_value, max_magnitude].
    clamp : I64 -> I64
    clamp = |value| {
        if value < min_value {
            min_value
        } else if value > max_magnitude {
            max_magnitude
        } else {
            value
        }
    }

    ## Sign of value as -1, 0, or 1.
    sign : I64 -> I64
    sign = |value| {
        if value < 0 {
            0 - 1
        } else if value > 0 {
            1
        } else {
            0
        }
    }

    ## True when value is zero.
    is_zero : I64 -> Bool
    is_zero = |value| value == 0

    ## Checked square within [min_value, max_magnitude].
    square : I64 -> Try(I64, ArithmeticError)
    square = |value| eval(Multiply, value, value)
}

# The callers above have already applied the signed operand bound.
magnitude : I64 -> U64
magnitude = |value| if value < 0 { (0 - value).to_u64_wrap() } else { value.to_u64_wrap() }

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

within_range : I64 -> Bool
within_range = |value| value >= Arithmetic.min_value and value <= Arithmetic.max_magnitude

bounded : I64 -> Try(I64, Arithmetic.ArithmeticError)
bounded = |value| if within_range(value) { Ok(value) } else { Err(OutOfRange) }

expect match Arithmetic.eval(Add, 9, 4) {
    Ok(13) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Subtract, 4, 9) {
    Ok(value) => value == (0 - 5)
    _ => Bool.False
}

expect match Arithmetic.eval(Multiply, 0 - 6, 7) {
    Ok(value) => value == (0 - 42)
    _ => Bool.False
}

expect match Arithmetic.eval(Divide, 0 - 7, 3) {
    Ok(value) => value == (0 - 2)
    _ => Bool.False
}

expect match Arithmetic.eval(Divide, 7, 0 - 3) {
    Ok(value) => value == (0 - 2)
    _ => Bool.False
}

expect match Arithmetic.eval(Divide, 0 - 7, 0 - 3) {
    Ok(2) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Divide, 0, 0) {
    Err(DivisionByZero) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Add, 1000000001, 0) {
    Err(OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Subtract, 0 - 1000000000, 1) {
    Err(OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Multiply, 1000000000, 1000000000) {
    Err(OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(Add, 999999999, 1) {
    Ok(1000000000) => Bool.True
    _ => Bool.False
}

expect Arithmetic.is_within_range(Arithmetic.max_magnitude) and
    Arithmetic.is_within_range(Arithmetic.min_value) and
    !Arithmetic.is_within_range(1000000001)

expect match Arithmetic.negate(0 - 42) {
    Ok(42) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.abs(0 - 42) {
    Ok(42) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.div_rem(0 - 7, 3) {
    Ok({ quotient, remainder }) => quotient == (0 - 2) and remainder == (0 - 1)
    _ => Bool.False
}

expect Arithmetic.clamp(1000000005) == Arithmetic.max_magnitude and
    Arithmetic.clamp(0 - 1000000005) == Arithmetic.min_value and
    Arithmetic.clamp(42) == 42

expect Arithmetic.sign(0 - 9) == (0 - 1) and
    Arithmetic.sign(0) == 0 and
    Arithmetic.sign(9) == 1

expect Arithmetic.is_zero(0) and !Arithmetic.is_zero(1) and !Arithmetic.is_zero(0 - 1)

expect match Arithmetic.square(0 - 12) {
    Ok(144) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.square(100000) {
    Err(OutOfRange) => Bool.True
    _ => Bool.False
}
