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
}
