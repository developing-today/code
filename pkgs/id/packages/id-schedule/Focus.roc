## Evaluate a finite focus plan against explicit elapsed seconds.
Focus := {}.{
    Plan := { work_seconds : U64, break_seconds : U64, blocks : U64 }.{
        is_eq : Plan, Plan -> Bool
        is_eq = |a, b| a.work_seconds == b.work_seconds and a.break_seconds == b.break_seconds and a.blocks == b.blocks
    }
    Phase := [Working({ block : U64, remaining : U64 }), Resting({ block : U64, remaining : U64 }), Finished].{}
    Failure := [InvalidWork, InvalidBreak, InvalidBlockCount].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidWork => 0
            InvalidBreak => 1
            InvalidBlockCount => 2
        }
    }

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

    ## Total scheduled break duration across all blocks of a valid focus plan.
    break_total_seconds : Plan -> Try(U64, Failure)
    break_total_seconds = |plan| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(_) => Ok(plan.break_seconds * (plan.blocks - 1))
    }

    WorkTargetFailure := [InvalidPlan(Failure), BeyondWorkTotal].{}

    ## Earliest elapsed second at which the plan reaches the work target.
    ## At a block boundary, stop before the following break.
    elapsed_for_work : Plan, U64 -> Try(U64, WorkTargetFailure)
    elapsed_for_work = |plan, target| match work_total_seconds(plan) {
        Err(reason) => Err(WorkTargetFailure.InvalidPlan(reason))
        Ok(total) => if target > total { Err(WorkTargetFailure.BeyondWorkTotal) }
            else if target == 0 { Ok(0) }
            else { Ok(target + ((target - 1) / plan.work_seconds) * plan.break_seconds) }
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

    SegmentKind := [Work, Break].{}
    Segment := { block : U64, start_seconds : U64, end_seconds : U64, kind : SegmentKind }.{}

    ## Enumerate nonempty half-open work and break intervals from plan start.
    ## A break belongs to the work block preceding it. No trailing break.
    timeline : Plan -> Try(List(Segment), Failure)
    timeline = |plan| match validate_total(plan) {
        Err(reason) => Err(reason)
        Ok(_) => {
            cycle = plan.work_seconds + plan.break_seconds
            per_block = List.map_with_index(List.repeat(Bool.True, plan.blocks), |_, i| {
                block = i + 1
                start_seconds = i * cycle
                work_end = start_seconds + plan.work_seconds
                work : Segment
                work = { block, start_seconds, end_seconds: work_end, kind: SegmentKind.Work }
                if block == plan.blocks or plan.break_seconds == 0 { [work] }
                else {
                    rest : Segment
                    rest = { block, start_seconds: work_end, end_seconds: start_seconds + cycle, kind: SegmentKind.Break }
                    [work, rest]
                }
            })
            Ok(List.fold(per_block, [], |segments, next| List.concat(segments, next)))
        }
    }

    ## Clip finished segments and make the supplied elapsed time zero.
    ## Retain the original block numbers and kinds for a resume preview.
    remaining_timeline : Plan, U64 -> Try(List(Segment), Failure)
    remaining_timeline = |plan, elapsed| match timeline(plan) {
        Err(reason) => Err(reason)
        Ok(segments) => {
            remaining = List.keep_if(segments, |segment| segment.end_seconds > elapsed)
            Ok(List.map(remaining, |segment| {
                start = if segment.start_seconds < elapsed { elapsed } else { segment.start_seconds }
                { ..segment, start_seconds: start - elapsed, end_seconds: segment.end_seconds - elapsed }
            }))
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

    ## True when elapsed time has reached or passed the end of a valid plan.
    is_finished : Plan, U64 -> Try(Bool, Failure)
    is_finished = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => Ok(elapsed >= total)
    }

    ## True when the plan is currently in a working block at the given elapsed second.
    is_working : Plan, U64 -> Try(Bool, Failure)
    is_working = |plan, elapsed| match position(plan, elapsed) {
        Err(err) => Err(err)
        Ok(Phase.Working(_)) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## True when the plan is currently in a break between blocks at the given elapsed second.
    is_resting : Plan, U64 -> Try(Bool, Failure)
    is_resting = |plan, elapsed| match position(plan, elapsed) {
        Err(err) => Err(err)
        Ok(Phase.Resting(_)) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## Overall plan completion in permille (`0..=1000`), clamped at `1000` once finished.
    completion_permille : Plan, U64 -> Try(U64, Failure)
    completion_permille = |plan, elapsed| match validate_total(plan) {
        Err(err) => Err(err)
        Ok(total) => {
            bounded = if elapsed < total { elapsed } else { total }
            Ok((bounded * 1000) / total)
        }
    }

    ## Active work completion in permille (`0..=1000`), excluding break seconds.
    work_completion_permille : Plan, U64 -> Try(U64, Failure)
    work_completion_permille = |plan, elapsed| match progress(plan, elapsed) {
        Err(err) => Err(err)
        Ok(state) => Ok((state.work_elapsed * 1000) / (plan.work_seconds * plan.blocks))
    }

    ## Seconds remaining until the next phase boundary, or zero once finished.
    next_transition_seconds : Plan, U64 -> Try(U64, Failure)
    next_transition_seconds = |plan, elapsed| match position(plan, elapsed) {
        Err(err) => Err(err)
        Ok(Phase.Working(info)) => Ok(info.remaining)
        Ok(Phase.Resting(info)) => Ok(info.remaining)
        Ok(Phase.Finished) => Ok(0)
    }

    BlockFailure := [InvalidPlan(Failure), InvalidBlock].{}

    ## Elapsed second at which 1-indexed `block` begins its working interval.
    block_start_seconds : Plan, U64 -> Try(U64, BlockFailure)
    block_start_seconds = |plan, block| match validate_total(plan) {
        Err(reason) => Err(BlockFailure.InvalidPlan(reason))
        Ok(_) => if block == 0 or block > plan.blocks { Err(BlockFailure.InvalidBlock) }
            else { Ok((block - 1) * (plan.work_seconds + plan.break_seconds)) }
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

expect (match Focus.break_total_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 4 }) { Ok(got__) => got__ == 900, _ => Bool.False })
expect (match Focus.break_total_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 1 }) { Ok(got__) => got__ == 0, _ => Bool.False })
expect (match Focus.break_total_seconds({ work_seconds: 0, break_seconds: 300, blocks: 2 }) { Err(Focus.Failure.InvalidWork) => Bool.True, _ => Bool.False })
expect (match Focus.is_working({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 0) { Ok(Bool.True) => Bool.True, _ => Bool.False })
expect (match Focus.is_resting({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 0) { Ok(Bool.False) => Bool.True, _ => Bool.False })
expect (match Focus.is_working({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1500) { Ok(Bool.False) => Bool.True, _ => Bool.False })
expect (match Focus.is_resting({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1500) { Ok(Bool.True) => Bool.True, _ => Bool.False })
expect (match Focus.is_finished({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3299) { Ok(Bool.False) => Bool.True, _ => Bool.False })
expect (match Focus.is_finished({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3300) { Ok(Bool.True) => Bool.True, _ => Bool.False })
expect (match Focus.is_working({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3300) { Ok(Bool.False) => Bool.True, _ => Bool.False })
expect (match Focus.is_resting({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3300) { Ok(Bool.False) => Bool.True, _ => Bool.False })
expect (match Focus.is_finished({ work_seconds: 1500, break_seconds: 300, blocks: 0 }, 0) { Err(Focus.Failure.InvalidBlockCount) => Bool.True, _ => Bool.False })

expect (match Focus.completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 0) { Ok(got__) => got__ == 0, _ => Bool.False })
expect (match Focus.completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1650) { Ok(got__) => got__ == 500, _ => Bool.False })
expect (match Focus.completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 4000) { Ok(got__) => got__ == 1000, _ => Bool.False })
expect (match Focus.completion_permille({ work_seconds: 0, break_seconds: 300, blocks: 2 }, 10) { Err(Focus.Failure.InvalidWork) => Bool.True, _ => Bool.False })
expect (match Focus.work_completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1500) { Ok(got__) => got__ == 500, _ => Bool.False })
expect (match Focus.work_completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1700) { Ok(got__) => got__ == 500, _ => Bool.False })
expect (match Focus.work_completion_permille({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3300) { Ok(got__) => got__ == 1000, _ => Bool.False })
expect (match Focus.next_transition_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 0) { Ok(got__) => got__ == 1500, _ => Bool.False })
expect (match Focus.next_transition_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 1500) { Ok(got__) => got__ == 300, _ => Bool.False })
expect (match Focus.next_transition_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 2 }, 3300) { Ok(got__) => got__ == 0, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 3 }, 1) { Ok(got__) => got__ == 0, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 3 }, 2) { Ok(got__) => got__ == 1800, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 3 }, 3) { Ok(got__) => got__ == 3600, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 3 }, 0) { Err(Focus.BlockFailure.InvalidBlock) => Bool.True, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 1500, break_seconds: 300, blocks: 3 }, 4) { Err(Focus.BlockFailure.InvalidBlock) => Bool.True, _ => Bool.False })
expect (match Focus.block_start_seconds({ work_seconds: 0, break_seconds: 300, blocks: 3 }, 1) { Err(Focus.BlockFailure.InvalidPlan(Focus.Failure.InvalidWork)) => Bool.True, _ => Bool.False })
