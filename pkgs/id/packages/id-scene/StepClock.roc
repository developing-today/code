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

    Cursor := { sampled_at : U64, carry : U64 }.{}
    Observation := { cursor : Cursor, batch : Batch }.{}

    ## Anchor the first sample from a caller's monotonic clock.
    start_at : U64 -> Cursor
    start_at = |sampled_at| { sampled_at, carry: 0 }

    ## Use samples from one clock and unit. Refuse a sample older than the
    ## previous one rather than treating a clock reset as a huge time step.
    observe : U64, U64, Cursor, U64 -> Try(Observation, [ZeroPeriod, InvalidCarry, TimeWentBackwards])
    observe = |period, budget, cursor, sampled_at| {
        if sampled_at < cursor.sampled_at {
            Err(TimeWentBackwards)
        } else match advance(period, budget, cursor.carry, sampled_at - cursor.sampled_at) {
            Err(ZeroPeriod) => Err(ZeroPeriod)
            Err(InvalidCarry) => Err(InvalidCarry)
            Ok(batch) => Ok({ cursor: { sampled_at, carry: batch.carry }, batch })
        }
    }
}
