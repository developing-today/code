## Split elapsed time into a bounded batch of simulation ticks and a fractional remainder.
StepClock := {}.{
    Batch := { steps : U64, dropped : U64, carry : U64 }.{}

    ## Use one integer time unit throughout. Start with carry 0.
    advance : U64, U64, U64, U64 -> Try(Batch, [ZeroPeriod, InvalidCarry])
    advance = |period, budget, carry, elapsed| {
        if period == 0 {
            Err(ZeroPeriod)
        } else if carry >= period {
            Err(InvalidCarry)
        } else {
            # Avoid overflowing carry + elapsed, even for full-range timestamps.
            whole = elapsed / period
            part = elapsed % period
            gap = period - carry
            due = if part >= gap { whole + 1 } else { whole }
            rest = if part >= gap { part - gap } else { carry + part }
            steps = if due > budget { budget } else { due }
            Ok({ steps, dropped: due - steps, carry: rest })
        }
    }
}
