## Exact integer core for the level-0 four-function calculator.
## Inputs and results are restricted to +/- 1,000,000,000. Widening
## intermediate results is unnecessary: the largest permitted operand
## product is 10^18, which fits I64. Division truncates toward zero.
## The core has no platform imports, state, effects, or memoization.

Arithmetic := {}.{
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
}

# The callers above have already applied the signed operand bound.
magnitude : I64 -> U64
magnitude = |value| if value < 0 { (0 - value).to_u64_wrap() } else { value.to_u64_wrap() }

gcd : U64, U64 -> U64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

within_range : I64 -> Bool
within_range = |value| value >= (0 - 1000000000) and value <= 1000000000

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
