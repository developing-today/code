import schedule.Focus
import schedule.WeekWindow

ScheduleEdge1925z := {}.{}

# Focus: break totals, work targets, phase predicates, permille progress, transitions, and block starts.
expect {
    plan : Focus.Plan
    plan = { work_seconds: 20, break_seconds: 5, blocks: 3 }
    match (
        Focus.total_seconds(plan),
        Focus.work_total_seconds(plan),
        Focus.break_total_seconds(plan),
        Focus.elapsed_for_work(plan, 20),
        Focus.elapsed_for_work(plan, 21),
        Focus.elapsed_for_work(plan, 61),
        Focus.block_start_seconds(plan, 1),
        Focus.block_start_seconds(plan, 3),
        Focus.block_start_seconds(plan, 0),
        Focus.block_start_seconds(plan, 4),
    ) {
        (
            Ok(70),
            Ok(60),
            Ok(10),
            Ok(20),
            Ok(26),
            Err(Focus.WorkTargetFailure.BeyondWorkTotal),
            Ok(0),
            Ok(50),
            Err(Focus.BlockFailure.InvalidBlock),
            Err(Focus.BlockFailure.InvalidBlock),
        ) => Bool.True
        _ => Bool.False
    }
}

expect {
    plan : Focus.Plan
    plan = { work_seconds: 20, break_seconds: 5, blocks: 2 }
    match (
        Focus.is_working(plan, 0),
        Focus.is_resting(plan, 20),
        Focus.is_finished(plan, 45),
        Focus.completion_permille(plan, 0),
        Focus.completion_permille(plan, 45),
        Focus.completion_permille(plan, 999),
        Focus.work_completion_permille(plan, 20),
        Focus.work_completion_permille(plan, 25),
        Focus.next_transition_seconds(plan, 5),
        Focus.next_transition_seconds(plan, 22),
        Focus.next_transition_seconds(plan, 45),
    ) {
        (
            Ok(Bool.True),
            Ok(Bool.True),
            Ok(Bool.True),
            Ok(0),
            Ok(1000),
            Ok(1000),
            Ok(500),
            Ok(500),
            Ok(15),
            Ok(3),
            Ok(0),
        ) => Bool.True
        _ => Bool.False
    }
}

# WeekWindow: civil-week constants, minute round-trip, wraparound shifting, and full-week coverage.
expect WeekWindow.minutes_per_day == 1440
    and WeekWindow.minutes_per_week == 10_080
    and WeekWindow.max_windows == 64
    and WeekWindow.is_valid_time({ day: 0, minute: 0 })
    and WeekWindow.is_valid_time({ day: 6, minute: 1439 })
    and !WeekWindow.is_valid_time({ day: 7, minute: 0 })
    and !WeekWindow.is_valid_time({ day: 0, minute: 1440 })

expect match (
    WeekWindow.to_week_minute({ day: 6, minute: 1439 }),
    WeekWindow.to_week_minute({ day: 7, minute: 0 }),
    WeekWindow.from_week_minute(10_079),
    WeekWindow.from_week_minute(10_080),
    WeekWindow.shift_time({ day: 6, minute: 1430 }, 25),
    WeekWindow.shift_time({ day: 7, minute: 0 }, 10),
) {
    (
        Ok(10_079),
        Err(InvalidTime),
        Ok(last_min),
        Err(OutOfWeek),
        Ok(wrapped),
        Err(InvalidTime),
    ) =>
        last_min == { day: 6, minute: 1439 }
            and wrapped == { day: 0, minute: 15 }
    _ => Bool.False
}

# WeekWindow: Sunday-to-Monday wraparound window split across days, complement invariant, and next_slot.
expect {
    overnight : List(WeekWindow.Window)
    overnight = [{ starts: { day: 6, minute: 1380 }, length: 120 }]
    match (
        WeekWindow.covered_minutes(overnight),
        WeekWindow.uncovered_minutes(overnight),
        WeekWindow.covered_by_day(overnight),
        WeekWindow.is_fully_covered(overnight),
        WeekWindow.longest_span(overnight),
        WeekWindow.longest_gap(overnight),
        WeekWindow.next_slot(overnight, { day: 6, minute: 1320 }, 120),
        WeekWindow.next_slot(overnight, { day: 6, minute: 1320 }, 121),
    ) {
        (
            Ok(120),
            Ok(9960),
            Ok([60, 0, 0, 0, 0, 0, 60]),
            Ok(Bool.False),
            Ok(span),
            Ok(WeekWindow.Gap.ClosedSpan(gap)),
            Ok(WeekWindow.Slot.Wait(60)),
            Ok(WeekWindow.Slot.NoSlot),
        ) =>
            span == { start: 10_020, length: 120 }
                and gap == { start: 60, length: 9960 }
        _ => Bool.False
    }
}

# WeekWindow: Always-open coverage reports NoChange for minutes_until_change and NoGap for longest_gap.
expect {
    always_open : List(WeekWindow.Window)
    always_open = [{ starts: { day: 0, minute: 0 }, length: 10_080 }]
    match (
        WeekWindow.combined(always_open, { day: 3, minute: 720 }),
        WeekWindow.is_fully_covered(always_open),
        WeekWindow.longest_gap(always_open),
    ) {
        (Ok(pos), Ok(Bool.True), Ok(WeekWindow.Gap.NoGap)) =>
            WeekWindow.is_always(pos)
                and WeekWindow.is_open(pos)
                and match WeekWindow.minutes_until_change(pos) {
                    Err(NoChange) => Bool.True
                    _ => Bool.False
                }
        _ => Bool.False
    }
}
