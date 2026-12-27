# Strictly additive TimeWindow, WeekWindow, and Focus progress tests for id-schedule (Refs #5199).
import schedule.Focus
import schedule.TimeWindow
import schedule.WeekWindow

TimeWeekFocus0716z := {}.{}

# TimeWindow validation, half-open membership, overlap, intersection, and symmetric gap.
expect {
    TimeWindow.MINUTES_PER_DAY == 1440
        and match (
            TimeWindow.create(0, 1440),
            TimeWindow.create(600, 600),
            TimeWindow.create(600, 1441),
        ) {
            (Ok(full), Err(InvalidOrder), Err(OutOfDayBounds)) =>
                TimeWindow.duration_min(full) == 1440
                    and TimeWindow.contains_minute(full, 0)
                    and TimeWindow.contains_minute(full, 1439)
                    and !TimeWindow.contains_minute(full, 1440)
            _ => Bool.False
        }
}

expect {
    morning = { start_min: 540.U64, end_min: 660.U64 }
    mid = { start_min: 600.U64, end_min: 720.U64 }
    adjacent = { start_min: 660.U64, end_min: 720.U64 }
    evening = { start_min: 900.U64, end_min: 960.U64 }
    TimeWindow.overlaps(morning, mid)
        and !TimeWindow.overlaps(morning, adjacent)
        and TimeWindow.intersection(morning, mid) == Ok({ start_min: 600, end_min: 660 })
        and TimeWindow.intersection(morning, adjacent) == Err(Disjoint)
        and TimeWindow.gap_min(morning, mid) == 0
        and TimeWindow.gap_min(morning, adjacent) == 0
        and TimeWindow.gap_min(morning, evening) == 240
        and TimeWindow.gap_min(evening, morning) == 240
}

# WeekWindow week-minute round-trips, Always/Open/Closed positions, and failure validation.
expect {
    match (
        WeekWindow.to_week_minute({ day: 0, minute: 0 }),
        WeekWindow.to_week_minute({ day: 6, minute: 1439 }),
        WeekWindow.from_week_minute(0),
        WeekWindow.from_week_minute(10_079),
        WeekWindow.from_week_minute(10_080),
    ) {
        (Ok(0), Ok(10_079), Ok(start), Ok(end), Err(OutOfWeek)) =>
            start.day == 0 and start.minute == 0 and end.day == 6 and end.minute == 1439
        _ => Bool.False
    }
}

expect {
    always_win : WeekWindow.Window
    always_win = { starts: { day: 0, minute: 0 }, length: 10_080 }
    day_win : WeekWindow.Window
    day_win = { starts: { day: 0, minute: 540 }, length: 60 }
    match (
        WeekWindow.position(always_win, { day: 3, minute: 720 }),
        WeekWindow.position(day_win, { day: 0, minute: 550 }),
        WeekWindow.position(day_win, { day: 0, minute: 500 }),
        WeekWindow.position({ starts: { day: 7, minute: 0 }, length: 60 }, { day: 0, minute: 0 }),
        WeekWindow.position({ starts: { day: 0, minute: 0 }, length: 0 }, { day: 0, minute: 0 }),
    ) {
        (
            Ok(pos_always),
            Ok(pos_open),
            Ok(pos_closed),
            Err(WeekWindow.Failure.InvalidStart),
            Err(WeekWindow.Failure.InvalidLength),
        ) =>
            WeekWindow.is_always(pos_always)
                and WeekWindow.is_open(pos_always)
                and WeekWindow.is_open(pos_open)
                and !WeekWindow.is_always(pos_open)
                and !WeekWindow.is_open(pos_closed)
        _ => Bool.False
    }
}

# Focus progress clamping, remaining_seconds, and invalid plan error checks.
expect {
    plan : Focus.Plan
    plan = { work_seconds: 25, break_seconds: 5, blocks: 2 }
    match (
        Focus.progress(plan, 0),
        Focus.progress(plan, 25),
        Focus.progress(plan, 28),
        Focus.progress(plan, 999),
        Focus.remaining_seconds(plan, 10),
        Focus.remaining_seconds(plan, 55),
        Focus.total_seconds({ work_seconds: 0, break_seconds: 5, blocks: 2 }),
        Focus.total_seconds({ work_seconds: 25, break_seconds: 5, blocks: 0 }),
    ) {
        (
            Ok(p0),
            Ok(p25),
            Ok(p28),
            Ok(p_end),
            Ok(45),
            Ok(0),
            Err(Focus.Failure.InvalidWork),
            Err(Focus.Failure.InvalidBlockCount),
        ) =>
            p0.work_elapsed == 0
                and p0.completed_blocks == 0
                and p0.remaining == 55
                and p25.work_elapsed == 25
                and p25.break_elapsed == 0
                and p25.completed_blocks == 1
                and p28.work_elapsed == 25
                and p28.break_elapsed == 3
                and p_end.work_elapsed == 50
                and p_end.break_elapsed == 5
                and p_end.completed_blocks == 2
                and p_end.remaining == 0
        _ => Bool.False
    }
}
