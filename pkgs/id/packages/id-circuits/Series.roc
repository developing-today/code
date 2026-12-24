## Ideal series circuit arithmetic, independent of physical ratings.
Series := {}.{
    Failure := [Empty, TooManyResistors, Overflow, ZeroResistance].{}
    Current := { whole_microamps : U64, remainder : U64, denominator : U64 }.{}

    ## Sum one to 64 ideal nonnegative resistances, in whole ohms.
    resistance : List(U64) -> Try(U64, Failure)
    resistance = |ohms| {
        len = List.len(ohms)
        if len == 0 { Err(Failure.Empty) }
        else if len > 64 { Err(Failure.TooManyResistors) }
        else {
            List.fold_until(ohms, Ok(0.U64), |acc, r| match acc {
                Err(reason) => Break(Err(reason))
                Ok(sum) =>
                    if r > 18_446_744_073_709_551_615 - sum { Break(Err(Failure.Overflow)) }
                    else { Continue(Ok(sum + r)) }
            })
        }
    }

    ## Microvolts divided by whole ohms gives microamps. The
    ## non-reduced remainder/denominator preserves exact fractions.
    current : U64, List(U64) -> Try(Current, Failure)
    current = |microvolts, ohms| match resistance(ohms) {
        Err(reason) => Err(reason)
        Ok(0) => Err(Failure.ZeroResistance)
        Ok(total) => Ok({
            whole_microamps: microvolts / total,
            remainder: microvolts % total,
            denominator: total,
        })
    }
    Drop := { whole_microvolts : U64, remainder : U64, denominator : U64 }.{}

    ## Exact ideal DC drop across each resistor, in input order.
    ## Widen the product before division; both outputs fit U64 because
    ## each resistance is at most total and the remainder is below total.
    voltage_drops : U64, List(U64) -> Try(List(Drop), Failure)
    voltage_drops = |microvolts, ohms| match resistance(ohms) {
        Err(reason) => Err(reason)
        Ok(0) => Err(Failure.ZeroResistance)
        Ok(total) => {
            wide_total = U64.to_u128(total)
            Ok(List.map(ohms, |resistor| {
                scaled = U64.to_u128(microvolts) * U64.to_u128(resistor)
                { whole_microvolts: U128.to_u64_wrap(scaled / wide_total),
                    remainder: U128.to_u64_wrap(scaled % wide_total), denominator: total }
            }))
        }
    }

    ## Total resistance of count identical ideal resistors in series (1..=64).
    uniform_resistance : U64, U64 -> Try(U64, Failure)
    uniform_resistance = |ohms, count| {
        if count == 0 { Err(Failure.Empty) }
        else if count > 64 { Err(Failure.TooManyResistors) }
        else {
            wide = U64.to_u128(ohms) * U64.to_u128(count)
            if wide > 18_446_744_073_709_551_615.U128 { Err(Failure.Overflow) }
            else { Ok(U128.to_u64_wrap(wide)) }
        }
    }

    ## Return Bool.True iff the series current has no fractional remainder.
    current_is_exact : Current -> Bool
    current_is_exact = |value| value.remainder == 0

    ## Return Bool.True iff the voltage drop has no fractional remainder.
    drop_is_exact : Drop -> Bool
    drop_is_exact = |value| value.remainder == 0
}

expect match Series.resistance([100, 220, 330]) {
    Ok(total) => total == 650
    Err(_) => Bool.False
}

expect match Series.resistance([]) {
    Err(Series.Failure.Empty) => Bool.True
    _ => Bool.False
}

expect match Series.resistance(List.repeat(1.U64, 65)) {
    Err(Series.Failure.TooManyResistors) => Bool.True
    _ => Bool.False
}

expect match Series.resistance([18_446_744_073_709_551_615, 1]) {
    Err(Series.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect match Series.current(1000, [0, 0]) {
    Err(Series.Failure.ZeroResistance) => Bool.True
    _ => Bool.False
}

expect match Series.current(1000, [100, 150]) {
    Ok(c) => c.whole_microamps == 4 and c.remainder == 0 and c.denominator == 250 and Series.current_is_exact(c)
    Err(_) => Bool.False
}

expect match Series.current(10, [3]) {
    Ok(c) => c.whole_microamps == 3 and c.remainder == 1 and c.denominator == 3 and !Series.current_is_exact(c)
    Err(_) => Bool.False
}

expect match Series.voltage_drops(1000, [100, 300]) {
    Ok([first, second]) =>
        first.whole_microvolts == 250
            and Series.drop_is_exact(first)
            and second.whole_microvolts == 750
            and Series.drop_is_exact(second)
    _ => Bool.False
}

expect match Series.voltage_drops(10, [1, 2]) {
    Ok([first, second]) =>
        first.whole_microvolts == 3
            and first.remainder == 1
            and first.denominator == 3
            and !Series.drop_is_exact(first)
            and second.whole_microvolts == 6
            and second.remainder == 2
            and second.denominator == 3
            and !Series.drop_is_exact(second)
    _ => Bool.False
}

expect match Series.uniform_resistance(470, 4) {
    Ok(total) => total == 1880
    Err(_) => Bool.False
}

expect match Series.uniform_resistance(100, 0) {
    Err(Series.Failure.Empty) => Bool.True
    _ => Bool.False
}

expect match Series.uniform_resistance(100, 65) {
    Err(Series.Failure.TooManyResistors) => Bool.True
    _ => Bool.False
}

expect match Series.uniform_resistance(10_000_000_000_000_000_000, 2) {
    Err(Series.Failure.Overflow) => Bool.True
    _ => Bool.False
}
