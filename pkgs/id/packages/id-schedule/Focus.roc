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

    ## Total scheduled break duration across all gaps between blocks of a valid focus plan.
    break_total_seconds : Plan -> Try(U64, Failure)
    break_total_seconds = |plan| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(_) => Ok(plan.break_seconds * (plan.blocks - 1))
    }

    ## Return true when the plan passes work, break, and block-count validation.
    is_valid : Plan -> Bool
    is_valid = |plan| match validate_total(plan) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Return true once elapsed reaches or exceeds the total duration of a valid plan.
    is_finished : Plan, U64 -> Try(Bool, Failure)
    is_finished = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => Ok(elapsed >= total)
    }

    ## Whole-percent completion [0, 100] across the total plan duration.
    elapsed_percent : Plan, U64 -> Try(U64, Failure)
    elapsed_percent = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => if elapsed >= total { Ok(100) } else { Ok((elapsed * 100) / total) }
    }

    ## Count of work blocks completely finished at elapsed seconds (0..=plan.blocks).
    completed_blocks : Plan, U64 -> Try(U64, Failure)
    completed_blocks = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) =>
            if elapsed >= total { Ok(plan.blocks) }
            else {
                cycle = plan.work_seconds + plan.break_seconds
                full_cycles = elapsed / cycle
                within = elapsed % cycle
                if within >= plan.work_seconds { Ok(full_cycles + 1) } else { Ok(full_cycles) }
            }
    }

    ## Seconds remaining until Finished, or zero once elapsed reaches the end.
    remaining_seconds : Plan, U64 -> Try(U64, Failure)
    remaining_seconds = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => if elapsed >= total { Ok(0) } else { Ok(total - elapsed) }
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

expect {
    valid = { work_seconds: 25, break_seconds: 5, blocks: 3 }
    invalid = { work_seconds: 0, break_seconds: 5, blocks: 3 }
    Focus.is_valid(valid) and !Focus.is_valid(invalid)
}

expect {
    plan = { work_seconds: 25, break_seconds: 5, blocks: 3 }
    match (
        Focus.total_seconds(plan),
        Focus.work_total_seconds(plan),
        Focus.break_total_seconds(plan),
    ) {
        (Ok(85), Ok(75), Ok(10)) => Bool.True
        _ => Bool.False
    }
}

expect {
    plan = { work_seconds: 25, break_seconds: 5, blocks: 2 }
    match (
        Focus.is_finished(plan, 54),
        Focus.is_finished(plan, 55),
        Focus.elapsed_percent(plan, 0),
        Focus.elapsed_percent(plan, 55),
        Focus.completed_blocks(plan, 24),
        Focus.completed_blocks(plan, 25),
        Focus.completed_blocks(plan, 55),
    ) {
        (Ok(Bool.False), Ok(Bool.True), Ok(0), Ok(100), Ok(0), Ok(1), Ok(2)) => Bool.True
        _ => Bool.False
    }
}
