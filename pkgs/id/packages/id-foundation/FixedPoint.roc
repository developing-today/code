## Pure deterministic unsigned fixed-point arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Represents values as `scaled / scale` (`scale > 0`) so metrics, budgets, and layout ratios avoid IEEE-754 float drift.
FixedPoint := {}.{
    Value : {
        scaled : U64,
        scale : U64,
    }

    ## Construct a fixed-point value with `scale > 0`.
    init : U64, U64 -> Try(Value, [InvalidScale])
    init = |scaled, scale| {
        if scale == 0 {
            Err(InvalidScale)
        } else {
            Ok({ scaled: scaled, scale: scale })
        }
    }

    ## Lift a whole integer into a fixed-point value at `scale > 0`.
    from_whole : U64, U64 -> Try(Value, [InvalidScale])
    from_whole = |whole, scale| {
        if scale == 0 {
            Err(InvalidScale)
        } else {
            Ok({ scaled: whole * scale, scale: scale })
        }
    }

    ## Integer quotient (`scaled // scale`).
    whole_part : Value -> U64
    whole_part = |value| {
        if value.scale == 0 { 0 } else { value.scaled // value.scale }
    }

    ## Fractional remainder (`scaled % scale`).
    frac_part : Value -> U64
    frac_part = |value| {
        if value.scale == 0 { 0 } else { value.scaled % value.scale }
    }

    ## Add two fixed-point values sharing the same `scale`.
    add : Value, Value -> Try(Value, [InvalidScale, ScaleMismatch])
    add = |a, b| {
        if a.scale == 0 or b.scale == 0 {
            Err(InvalidScale)
        } else if a.scale != b.scale {
            Err(ScaleMismatch)
        } else {
            Ok({ scaled: a.scaled + b.scaled, scale: a.scale })
        }
    }

    ## Subtract `b` from `a` when both share `scale`, returning `Err(Underflow)` if `b > a`.
    sub : Value, Value -> Try(Value, [InvalidScale, ScaleMismatch, Underflow])
    sub = |a, b| {
        if a.scale == 0 or b.scale == 0 {
            Err(InvalidScale)
        } else if a.scale != b.scale {
            Err(ScaleMismatch)
        } else if b.scaled > a.scaled {
            Err(Underflow)
        } else {
            Ok({ scaled: a.scaled - b.scaled, scale: a.scale })
        }
    }

    ## Multiply a fixed-point value by an unsigned integer factor while preserving `scale`.
    mul_int : Value, U64 -> Try(Value, [InvalidScale])
    mul_int = |value, factor| {
        if value.scale == 0 {
            Err(InvalidScale)
        } else {
            Ok({ scaled: value.scaled * factor, scale: value.scale })
        }
    }

    ## Divide a fixed-point value by `divisor > 0` (truncating toward zero in scaled units).
    div_int : Value, U64 -> Try(Value, [InvalidScale, DivisionByZero])
    div_int = |value, divisor| {
        if value.scale == 0 {
            Err(InvalidScale)
        } else if divisor == 0 {
            Err(DivisionByZero)
        } else {
            Ok({ scaled: value.scaled // divisor, scale: value.scale })
        }
    }

    ## Increase precision by multiplying both `scaled` and `scale` by `factor > 0`.
    rescale_up : Value, U64 -> Try(Value, [InvalidScale])
    rescale_up = |value, factor| {
        if value.scale == 0 or factor == 0 {
            Err(InvalidScale)
        } else {
            Ok({ scaled: value.scaled * factor, scale: value.scale * factor })
        }
    }
}

expect FixedPoint.init(100, 0) == Err(InvalidScale)
expect FixedPoint.from_whole(5, 0) == Err(InvalidScale)
expect {
    match FixedPoint.init(1250, 100) {
        Ok(a) => {
            match FixedPoint.from_whole(3, 100) {
                Ok(b) => {
                    sum_ok = match FixedPoint.add(a, b) {
                        Ok(s) => s.scaled == 1550 and FixedPoint.whole_part(s) == 15 and FixedPoint.frac_part(s) == 50
                        Err(_) => Bool.False
                    }
                    diff_ok = match FixedPoint.sub(a, b) {
                        Ok(d) => d.scaled == 950 and FixedPoint.whole_part(d) == 9 and FixedPoint.frac_part(d) == 50
                        Err(_) => Bool.False
                    }
                    underflow_ok = FixedPoint.sub(b, a) == Err(Underflow)
                    mul_ok = FixedPoint.mul_int(a, 2) == Ok({ scaled: 2500, scale: 100 })
                    div_ok = FixedPoint.div_int(a, 5) == Ok({ scaled: 250, scale: 100 })
                    div_zero_ok = FixedPoint.div_int(a, 0) == Err(DivisionByZero)
                    rescale_ok = FixedPoint.rescale_up(a, 10) == Ok({ scaled: 12500, scale: 1000 })
                    mismatch_ok = match FixedPoint.init(50, 10) {
                        Ok(c) => FixedPoint.add(a, c) == Err(ScaleMismatch)
                        Err(_) => Bool.False
                    }
                    FixedPoint.whole_part(a) == 12
                        and FixedPoint.frac_part(a) == 50
                        and sum_ok
                        and diff_ok
                        and underflow_ok
                        and mul_ok
                        and div_ok
                        and div_zero_ok
                        and rescale_ok
                        and mismatch_ok
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
