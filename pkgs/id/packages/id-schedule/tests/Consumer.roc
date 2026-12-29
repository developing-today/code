import schedule.RateBucket
import schedule.TimeWindow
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

focus_segment_matches : Focus.Plan, Focus.Segment -> Bool
focus_segment_matches = |spec, part| {
    duration = part.end_seconds - part.start_seconds
    match (part.kind, Focus.position(spec, part.start_seconds), Focus.position(spec, part.end_seconds - 1)) {
        (Focus.SegmentKind.Work, Ok(Focus.Phase.Working(a)), Ok(Focus.Phase.Working(b))) =>
            a.block == part.block and b.block == part.block and a.remaining == duration and b.remaining == 1
        (Focus.SegmentKind.Break, Ok(Focus.Phase.Resting(a)), Ok(Focus.Phase.Resting(b))) =>
            a.block == part.block and b.block == part.block and a.remaining == duration and b.remaining == 1
        _ => Bool.False
    }
}

expect {
    timeline_plan : Focus.Plan
    timeline_plan = { work_seconds: 10, break_seconds: 4, blocks: 2 }
    match Focus.timeline(timeline_plan) {
        Ok(segments) => List.all(segments, |seg| focus_segment_matches(timeline_plan, seg))
            and List.map(segments, |seg| (seg.block, seg.start_seconds, seg.end_seconds)) == [(1, 0, 10), (1, 10, 14), (2, 14, 24)]
        _ => Bool.False
    }
}

expect {
    timeline_max : Focus.Plan
    timeline_max = { work_seconds: 86_400, break_seconds: 86_400, blocks: 31 }
    match (Focus.timeline(timeline_max), Focus.timeline({ ..timeline_max, break_seconds: 0 }),
        Focus.timeline({ ..timeline_max, work_seconds: 0 }), Focus.total_seconds(timeline_max)) {
        (Ok(full_timeline), Ok(work_only), Err(Focus.Failure.InvalidWork), Ok(total)) =>
            List.len(full_timeline) == 61 and List.len(work_only) == 31
            and List.all(full_timeline, |seg| focus_segment_matches(timeline_max, seg))
            and match List.get(full_timeline, 60) {
                Ok(last_seg) => last_seg.block == 31 and last_seg.end_seconds == total
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect {
    resume_plan : Focus.Plan
    resume_plan = { blocks: 3, work_seconds: 10, break_seconds: 3 }
    match (
        Focus.remaining_timeline(resume_plan, 11),
        Focus.remaining_timeline(resume_plan, 26),
        Focus.remaining_timeline(resume_plan, 36),
        Focus.remaining_timeline(resume_plan, 18446744073709551615),
    ) {
        (Ok([
            { block: 1, start_seconds: 0, end_seconds: 2, kind: Focus.SegmentKind.Break },
            { block: 2, start_seconds: 2, end_seconds: 12, kind: Focus.SegmentKind.Work },
            { block: 2, start_seconds: 12, end_seconds: 15, kind: Focus.SegmentKind.Break },
            { block: 3, start_seconds: 15, end_seconds: 25, kind: Focus.SegmentKind.Work },
        ]), Ok([{ block: 3, start_seconds: 0, end_seconds: 10, kind: Focus.SegmentKind.Work }]),
            Ok([]), Ok([])) => Bool.True
        _ => Bool.False
    }
}

expect {
    target_plan : Focus.Plan
    target_plan = { work_seconds: 10, break_seconds: 4, blocks: 2 }
    match (
        Focus.elapsed_for_work(target_plan, 0),
        Focus.elapsed_for_work(target_plan, 10),
        Focus.elapsed_for_work(target_plan, 11),
        Focus.elapsed_for_work(target_plan, 20),
        Focus.elapsed_for_work(target_plan, 21),
        Focus.elapsed_for_work({ ..target_plan, work_seconds: 0 }, 0),
    ) {
        (Ok(0), Ok(10), Ok(15), Ok(24), Err(Focus.WorkTargetFailure.BeyondWorkTotal),
            Err(Focus.WorkTargetFailure.InvalidPlan(Focus.Failure.InvalidWork))) => Bool.True
        _ => Bool.False
    }
}

expect {
    List.all([0.U64, 1, 4, 9], |pause| {
        inverse_plan : Focus.Plan
        inverse_plan = { work_seconds: 5, break_seconds: pause, blocks: 3 }
        expected_targets = List.map_with_index(List.repeat(Bool.True, 15), |_, i| i + 1)
        List.all(expected_targets, |target| match Focus.elapsed_for_work(inverse_plan, target) {
            Ok(elapsed) => match (Focus.progress(inverse_plan, elapsed), Focus.progress(inverse_plan, elapsed - 1)) {
                (Ok(reached), Ok(before)) => reached.work_elapsed == target and before.work_elapsed == target - 1
                _ => Bool.False
            }
            _ => Bool.False
        })
    })
}

expect {
    List.all([0.U64, 1, 4, 9], |rest_duration| {
        replay_plan : Focus.Plan
        replay_plan = { work_seconds: 5, break_seconds: rest_duration, blocks: 3 }
        finish_at = 15 + rest_duration * 2
        clock = List.map_with_index(List.repeat(Bool.True, finish_at + 1), |_, second| second)
        List.all(clock, |resume_at| match Focus.remaining_timeline(replay_plan, resume_at) {
            Ok(parts) =>
                List.all(parts, |part| part.start_seconds < part.end_seconds
                    and part.end_seconds <= finish_at - resume_at)
                    and List.all(List.keep_if(clock, |point| point >= resume_at), |point| {
                        offset = point - resume_at
                        active = List.keep_if(parts, |part| part.start_seconds <= offset and offset < part.end_seconds)
                        match (Focus.position(replay_plan, point), active) {
                            (Ok(Focus.Phase.Working(work)), [{ block, end_seconds, kind: Focus.SegmentKind.Work, .. }]) =>
                                block == work.block and end_seconds - offset == work.remaining
                            (Ok(Focus.Phase.Resting(rest)), [{ block, end_seconds, kind: Focus.SegmentKind.Break, .. }]) =>
                                block == rest.block and end_seconds - offset == rest.remaining
                            (Ok(Focus.Phase.Finished), []) => Bool.True
                            _ => Bool.False
                        }
                    })
            _ => Bool.False
        })
    })
}

expect {
    ceiling_plan : Focus.Plan
    ceiling_plan = { work_seconds: 86_400, break_seconds: 86_400, blocks: 31 }

    focus_totals(ceiling_plan, 5_097_600) == (2_592_000, 2_505_600, 30, 172_800)
        and focus_totals(ceiling_plan, 5_184_000) == (2_592_000, 2_592_000, 30, 86_400)
        and focus_totals(ceiling_plan, 5_270_399) == (2_678_399, 2_592_000, 30, 1)
        and focus_totals(ceiling_plan, 5_270_400) == (2_678_400, 2_592_000, 31, 0)
        and focus_totals(ceiling_plan, 18446744073709551615) == (2_678_400, 2_592_000, 31, 0)
        and match (
            Focus.elapsed_for_work(ceiling_plan, 2_592_000),
            Focus.elapsed_for_work(ceiling_plan, 2_592_001),
            Focus.elapsed_for_work(ceiling_plan, 2_678_400),
            Focus.elapsed_for_work(ceiling_plan, 2_678_401),
        ) {
            (Ok(5_097_600), Ok(5_184_001), Ok(5_270_400), Err(Focus.WorkTargetFailure.BeyondWorkTotal)) => Bool.True
            _ => Bool.False
        }
}

expect RateBucket.make(3, 1, 0, 0) == Err(InvalidConfig)
# Daily windows are half-open, including the end of the day.
expect match TimeWindow.create(1439, 1440) {
    Ok(window) => TimeWindow.contains_minute(window, 1439) and !TimeWindow.contains_minute(window, 1440)
    Err(_) => Bool.False
}
