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

}
