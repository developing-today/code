import schedule.Focus

Consumer := {}.{}

status : Try(Focus.Phase, Focus.Failure) -> (U64, U64, U64)
status = |result| match result {
    Ok(Focus.Phase.Working(p)) => (1, p.block, p.remaining)
    Ok(Focus.Phase.Resting(p)) => (2, p.block, p.remaining)
    Ok(Focus.Phase.Finished) => (3, 0, 0)
    Err(_) => (0, 0, 0)
}

expect {
    plan = { work_seconds: 25, break_seconds: 5, blocks: 2 }
    times : List(U64)
    times = [0, 24, 25, 29, 30, 54, 55, 60, 18_446_744_073_709_551_615]
    List.map(times, |t| status(Focus.position(plan, t))) ==
        [(1, 1, 25), (1, 1, 1), (2, 1, 5), (2, 1, 1), (1, 2, 25), (1, 2, 1), (3, 0, 0), (3, 0, 0), (3, 0, 0)]
}

expect
    status(Focus.position({ work_seconds: 9, break_seconds: 0, blocks: 2 }, 9)) == (1, 2, 9)
    and status(Focus.position({ work_seconds: 9, break_seconds: 7, blocks: 1 }, 9)) == (3, 0, 0)

expect match (
    Focus.position({ work_seconds: 0, break_seconds: 2, blocks: 1 }, 0),
    Focus.position({ work_seconds: 86_401, break_seconds: 2, blocks: 1 }, 0),
    Focus.position({ work_seconds: 2, break_seconds: 86_401, blocks: 1 }, 0),
    Focus.position({ work_seconds: 2, break_seconds: 2, blocks: 0 }, 0),
    Focus.position({ work_seconds: 2, break_seconds: 2, blocks: 32 }, 0),
) {
    (Err(Focus.Failure.InvalidWork), Err(Focus.Failure.InvalidWork), Err(Focus.Failure.InvalidBreak), Err(Focus.Failure.InvalidBlockCount), Err(Focus.Failure.InvalidBlockCount)) => Bool.True
    _ => Bool.False
}

expect {
    plan = { work_seconds: 86_400, break_seconds: 86_400, blocks: 31 }
    status(Focus.position(plan, 5_270_399)) == (1, 31, 1)
    and status(Focus.position(plan, 5_270_400)) == (3, 0, 0)
}

expect {
    plan = { work_seconds: 25, break_seconds: 5, blocks: 2 }
    max_plan = { work_seconds: 86_400, break_seconds: 86_400, blocks: 31 }
    match (
        Focus.total_seconds(plan),
        Focus.work_total_seconds(plan),
        Focus.remaining_seconds(plan, 0),
        Focus.remaining_seconds(plan, 30),
        Focus.remaining_seconds(plan, 55),
        Focus.remaining_seconds(plan, 18_446_744_073_709_551_615),
        Focus.total_seconds(max_plan),
        Focus.total_seconds({ work_seconds: 0, break_seconds: 5, blocks: 1 }),
    ) {
        (Ok(55), Ok(50), Ok(55), Ok(25), Ok(0), Ok(0), Ok(5_270_400), Err(Focus.Failure.InvalidWork)) => Bool.True
        _ => Bool.False
    }
}

focus_totals : Focus.Plan, U64 -> (U64, U64, U64, U64)
focus_totals = |plan, seconds| match Focus.progress(plan, seconds) {
    Ok(progress) => (progress.work_elapsed, progress.break_elapsed, progress.completed_blocks, progress.remaining)
    Err(_) => (999, 999, 999, 999)
}

expect {
    summary_plan : Focus.Plan
    summary_plan = { work_seconds: 10, break_seconds: 4, blocks: 2 }
    List.map([0.U64, 9, 10, 13, 14, 23, 24, 18446744073709551615], |seconds| focus_totals(summary_plan, seconds))
        == [(0, 0, 0, 24), (9, 0, 0, 15), (10, 0, 1, 14), (10, 3, 1, 11), (10, 4, 1, 10),
            (19, 4, 1, 1), (20, 4, 2, 0), (20, 4, 2, 0)]
}

expect {
    summary_zero : Focus.Plan
    summary_zero = { work_seconds: 10, break_seconds: 0, blocks: 2 }
    focus_totals(summary_zero, 10) == (10, 0, 1, 10)
        and focus_totals(summary_zero, 20) == (20, 0, 2, 0)
        and match Focus.progress({ ..summary_zero, blocks: 0 }, 0) {
            Err(Focus.Failure.InvalidBlockCount) => Bool.True
            _ => Bool.False
        }
}
