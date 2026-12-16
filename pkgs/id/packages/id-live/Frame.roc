## Schedule drift-free fixed updates and independently paced snapshot publication from elapsed milliseconds.
Frame := {}.{
    Batch := { steps : U64, dropped : U64, carry : U64 }.{}
    Clock := { last_ms : U64, simulation : U64, publication : U64 }.{}
    Plan := { clock : Clock, steps : U64, dropped : U64, publish : Bool, skipped : U64 }.{}

    ## Carry is thousandths of one tick, independent of the selected rate.
    advance : U64, U64, U64, U64 -> Try(Batch, [InvalidRate, InvalidCarry])
    advance = |hz, budget, carry, elapsed_ms| {
        if hz == 0 or hz > 1000 { Err(InvalidRate) }
        else if carry > 999 { Err(InvalidCarry) }
        else {
            # Split before multiplying. At 1000 Hz due is exactly elapsed_ms.
            part = (elapsed_ms % 1000) * hz + carry
            due = (elapsed_ms / 1000) * hz + part / 1000
            steps = if due > budget { budget } else { due }
            Ok({ steps, dropped: due - steps, carry: part % 1000 })
        }
    }

    ## Start or resume without paying for time spent suspended.
    start : U64 -> Clock
    start = |now_ms| { last_ms: now_ms, simulation: 0, publication: 0 }

    ## Render once per host callback. Publish the latest state at most once per callback.
    plan : Clock, U64, U64, U64, U64 -> Try(Plan, [InvalidRate, InvalidCarry, ReversedTime])
    plan = |clock, now_ms, simulation_hz, publication_hz, budget| {
        if now_ms < clock.last_ms { Err(ReversedTime) }
        else {
            elapsed = now_ms - clock.last_ms
            match advance(simulation_hz, budget, clock.simulation, elapsed) {
                Err(InvalidRate) => Err(InvalidRate)
                Err(InvalidCarry) => Err(InvalidCarry)
                Ok(ticks) => match advance(publication_hz, 1, clock.publication, elapsed) {
                    Err(InvalidRate) => Err(InvalidRate)
                    Err(InvalidCarry) => Err(InvalidCarry)
                    Ok(sends) => Ok({
                        clock: { last_ms: now_ms, simulation: ticks.carry, publication: sends.carry },
                        steps: ticks.steps,
                        dropped: ticks.dropped,
                        publish: sends.steps == 1,
                        skipped: sends.dropped,
                    })
                }
            }
        }
    }
}
