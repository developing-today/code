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

    ## Reset a running clock to a new host timestamp after suspension, discarding
    ## fractional carry so backgrounded time is never replayed.
    resume : Clock, U64 -> Clock
    resume = |_, now_ms| start(now_ms)

    ## Return integer floor milliseconds per tick for a valid rate in 1..=1000 Hz.
    step_ms : U64 -> Try(U64, [InvalidRate])
    step_ms = |hz| {
        if hz == 0 or hz > 1000 { Err(InvalidRate) }
        else { Ok(1000 / hz) }
    }

    ## Return true when a planned frame requires simulation work or snapshot publication.
    has_work : Plan -> Bool
    has_work = |p| p.steps > 0 or p.publish

    ## Return true when a planned frame dropped simulation ticks or skipped publications.
    did_drop : Plan -> Bool
    did_drop = |p| p.dropped > 0 or p.skipped > 0
}

expect Frame.step_ms(0) == Err(InvalidRate) and
    Frame.step_ms(1001) == Err(InvalidRate) and
    Frame.step_ms(25) == Ok(40) and
    Frame.step_ms(60) == Ok(16) and
    Frame.step_ms(1000) == Ok(1)

expect match Frame.plan(Frame.start(100), 105, 60, 20, 4) {
    Err(_) => Bool.False
    Ok(idle_plan) => {
        resumed = Frame.resume(idle_plan.clock, 9000)
        match Frame.plan(resumed, 9250, 60, 20, 4) {
            Err(_) => Bool.False
            Ok(stalled) =>
                !Frame.has_work(idle_plan) and
                !Frame.did_drop(idle_plan) and
                resumed.last_ms == 9000 and
                resumed.simulation == 0 and
                resumed.publication == 0 and
                Frame.has_work(stalled) and
                Frame.did_drop(stalled)
        }
    }
}
