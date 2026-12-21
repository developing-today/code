## Evaluate a finite focus plan against explicit elapsed seconds.
Focus := {}.{
    Plan := { work_seconds : U64, break_seconds : U64, blocks : U64 }.{}
    Phase := [Working({ block : U64, remaining : U64 }), Resting({ block : U64, remaining : U64 }), Finished].{}
    Failure := [InvalidWork, InvalidBreak, InvalidBlockCount].{}

    ## Blocks are numbered from one. There is never a break after the final
    ## block. A zero-second break goes directly to the next block.
    position : Plan, U64 -> Try(Phase, Failure)
    position = |plan, elapsed| {
        if plan.work_seconds == 0 or plan.work_seconds > 86_400 { Err(Failure.InvalidWork) }
        else if plan.break_seconds > 86_400 { Err(Failure.InvalidBreak) }
        else if plan.blocks == 0 or plan.blocks > 31 { Err(Failure.InvalidBlockCount) }
        else {
            cycle = plan.work_seconds + plan.break_seconds
            total = cycle * (plan.blocks - 1) + plan.work_seconds
            if elapsed >= total { Ok(Phase.Finished) }
            else {
                block = elapsed / cycle + 1
                within = elapsed % cycle
                if within < plan.work_seconds {
                    Ok(Phase.Working({ block, remaining: plan.work_seconds - within }))
                } else {
                    Ok(Phase.Resting({ block, remaining: cycle - within }))
                }
            }
        }
    }
}
