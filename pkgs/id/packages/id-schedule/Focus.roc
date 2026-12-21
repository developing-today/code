## Evaluate a finite focus plan against explicit elapsed seconds.
Focus := {}.{
    Plan := { work_seconds : U64, break_seconds : U64, blocks : U64 }.{}
    Phase := [Working({ block : U64, remaining : U64 }), Resting({ block : U64, remaining : U64 }), Finished].{}
    Failure := [InvalidWork, InvalidBreak, InvalidBlockCount].{}

    ## Total duration of a valid focus plan in seconds, excluding any break
    ## after the final block.
    total_seconds : Plan -> Try(U64, Failure)
    total_seconds = |plan| validate_total(plan)

    ## Total active work duration across all blocks of a valid focus plan.
    work_total_seconds : Plan -> Try(U64, Failure)
    work_total_seconds = |plan| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(_) => Ok(plan.work_seconds * plan.blocks)
    }

    ## Seconds remaining until Finished, or zero once elapsed reaches the end.
    remaining_seconds : Plan, U64 -> Try(U64, Failure)
    remaining_seconds = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => if elapsed >= total { Ok(0) } else { Ok(total - elapsed) }
    }

    Progress := { work_elapsed : U64, break_elapsed : U64, completed_blocks : U64, remaining : U64 }.{}

    ## Totals for a supplied elapsed time, clamped at the end of the plan.
    ## A block counts as complete as soon as its working interval ends.
    progress : Plan, U64 -> Try(Progress, Failure)
    progress = |plan, elapsed| match validate_total(plan) {
        Err(reason) => Err(reason)
        Ok(total) => {
            bounded = if elapsed < total { elapsed } else { total }
            cycle = plan.work_seconds + plan.break_seconds
            whole = bounded / cycle
            partial = bounded % cycle
            worked_partial = if partial < plan.work_seconds { partial } else { plan.work_seconds }
            work_elapsed = whole * plan.work_seconds + worked_partial
            completed_blocks = whole + (if partial >= plan.work_seconds { 1 } else { 0 })
            Ok({ work_elapsed, break_elapsed: bounded - work_elapsed, completed_blocks, remaining: total - bounded })
        }
    }

    ## Blocks are numbered from one. There is never a break after the final
    ## block. A zero-second break goes directly to the next block.
    position : Plan, U64 -> Try(Phase, Failure)
    position = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) =>
            if elapsed >= total { Ok(Phase.Finished) }
            else {
                cycle = plan.work_seconds + plan.break_seconds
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

validate_total : Focus.Plan -> Try(U64, Focus.Failure)
validate_total = |plan|
    if plan.work_seconds == 0 or plan.work_seconds > 86_400 { Err(Focus.Failure.InvalidWork) }
    else if plan.break_seconds > 86_400 { Err(Focus.Failure.InvalidBreak) }
    else if plan.blocks == 0 or plan.blocks > 31 { Err(Focus.Failure.InvalidBlockCount) }
    else {
        cycle = plan.work_seconds + plan.break_seconds
        Ok(cycle * (plan.blocks - 1) + plan.work_seconds)
    }
