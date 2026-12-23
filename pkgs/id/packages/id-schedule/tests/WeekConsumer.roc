import schedule.WeekWindow

WeekConsumer := {}.{}

window : WeekWindow.Window
window = { starts: { day: 6, minute: 1380 }, length: 120 }

expect match (WeekWindow.position(window, { day: 6, minute: 1379 }),
    WeekWindow.position(window, { day: 6, minute: 1380 })) {
    (Ok(WeekWindow.Position.Closed(1)), Ok(WeekWindow.Position.Open(120))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.position(window, { day: 0, minute: 0 }),
    WeekWindow.position(window, { day: 0, minute: 59 }),
    WeekWindow.position(window, { day: 0, minute: 60 })) {
    (Ok(WeekWindow.Position.Open(60)), Ok(WeekWindow.Position.Open(1)),
        Ok(WeekWindow.Position.Closed(9960))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.position({ ..window, length: 10080 }, { day: 6, minute: 1379 }),
    WeekWindow.position({ ..window, length: 1 }, { day: 6, minute: 1380 }),
    WeekWindow.position({ ..window, length: 1 }, { day: 6, minute: 1381 })) {
    (Ok(WeekWindow.Position.Always), Ok(WeekWindow.Position.Open(1)),
        Ok(WeekWindow.Position.Closed(10079))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.position({ ..window, starts: { day: 7, minute: 0 } }, { day: 0, minute: 0 }),
    WeekWindow.position({ ..window, length: 0 }, { day: 0, minute: 0 }),
    WeekWindow.position({ ..window, length: 10081 }, { day: 0, minute: 0 }),
    WeekWindow.position({ ..window, length: 10080 }, { day: 0, minute: 1440 })) {
    (Err(WeekWindow.Failure.InvalidStart), Err(WeekWindow.Failure.InvalidLength),
        Err(WeekWindow.Failure.InvalidLength), Err(WeekWindow.Failure.InvalidNow)) => Bool.True
    _ => Bool.False
}

expect match WeekWindow.position({ starts: { day: 2, minute: 500 }, length: 60 }, { day: 2, minute: 525 }) {
    Ok(WeekWindow.Position.Open(35)) => Bool.True
    _ => Bool.False
}

when : U64, U64, U64 -> WeekWindow.Window
when = |day, minute, length| { starts: { day, minute }, length }

expect match (WeekWindow.combined([when(1, 30, 80), when(1, 0, 60)], { day: 1, minute: 45 }),
    WeekWindow.combined([when(1, 60, 30), when(1, 0, 60)], { day: 1, minute: 59 })) {
    (Ok(WeekWindow.Position.Open(65)), Ok(WeekWindow.Position.Open(31))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.combined([when(0, 30, 90), window], { day: 6, minute: 1420 }),
    WeekWindow.combined([when(0, 30, 90), window], { day: 0, minute: 120 })) {
    (Ok(WeekWindow.Position.Open(140)), Ok(WeekWindow.Position.Closed(9900))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.combined([when(0, 50, 5), when(0, 100, 10)], { day: 0, minute: 55 }),
    WeekWindow.combined([when(0, 100, 10), when(0, 50, 5)], { day: 0, minute: 100 })) {
    (Ok(WeekWindow.Position.Closed(45)), Ok(WeekWindow.Position.Open(10))) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.combined([when(0, 0, 5040), when(3, 720, 5040)], { day: 1, minute: 120 }),
    WeekWindow.combined([when(6, 1380, 10080)], { day: 0, minute: 120 })) {
    (Ok(WeekWindow.Position.Always), Ok(WeekWindow.Position.Always)) => Bool.True
    _ => Bool.False
}

expect match (WeekWindow.combined([], { day: 0, minute: 0 }),
    WeekWindow.combined(List.repeat(window, 65), { day: 0, minute: 0 }),
    WeekWindow.combined([window, when(1, 1440, 1)], { day: 0, minute: 0 }),
    WeekWindow.combined([window, when(1, 1, 0)], { day: 0, minute: 0 }),
    WeekWindow.combined([window], { day: 7, minute: 0 })) {
    (Err(WeekWindow.ManyFailure.InvalidCount), Err(WeekWindow.ManyFailure.InvalidCount),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidStart)),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidLength)),
        Err(WeekWindow.ManyFailure.InvalidCurrent)) => Bool.True
    _ => Bool.False
}

# Independently flattened coverage, without calling the single-window helper
# or evaluating the production boundary algorithm.
week_oracle : U64 -> (Bool, U64)
week_oracle = |tick| {
    if tick < 40 { (Bool.True, 40 - tick) }
    else if tick < 2980 { (Bool.False, 2980 - tick) }
    else if tick < 2982 { (Bool.True, 2982 - tick) }
    else if tick < 10070 { (Bool.False, 10070 - tick) }
    else { (Bool.True, 10120 - tick) }
}

expect {
    windows = [when(2, 100, 2), when(0, 25, 15), when(6, 1430, 30),
        when(0, 20, 10), when(0, 20, 10)]
    days = List.map_with_index(List.repeat(Bool.True, 7), |_, index| index)
    minutes = List.map_with_index(List.repeat(Bool.True, 1440), |_, index| index)
    List.all(days, |day| List.all(minutes, |minute| {
        (active, distance) = week_oracle(day * 1440 + minute)
        match WeekWindow.combined(windows, { day, minute }) {
            Ok(WeekWindow.Position.Open(actual)) => active and actual == distance
            Ok(WeekWindow.Position.Closed(actual)) => !active and actual == distance
            _ => Bool.False
        }
    }))
}

expect match WeekWindow.covered_minutes([when(2, 100, 2), when(0, 25, 15),
    when(6, 1430, 30), when(0, 20, 10), when(0, 20, 10)]) {
    Ok(52) => Bool.True
    _ => Bool.False
}

expect {
    separated = List.map_with_index(List.repeat(Bool.True, 64), |_, i| when(0, 1 + i * 2, 1))
    match (WeekWindow.covered_minutes(separated),
        WeekWindow.covered_minutes([when(0, 0, 5040), when(3, 720, 5040)]),
        WeekWindow.covered_minutes([when(6, 1439, 1)])) {
        (Ok(64), Ok(10080), Ok(1)) => Bool.True
        _ => Bool.False
    }
}

expect match (WeekWindow.covered_minutes([]), WeekWindow.covered_minutes([when(0, 0, 0)]),
    WeekWindow.covered_minutes([when(7, 0, 1)])) {
    (Err(WeekWindow.ManyFailure.InvalidCount),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidLength)),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidStart))) => Bool.True
    _ => Bool.False
}

expect {
    per_day_windows : List(WeekWindow.Window)
    per_day_windows = [
        { starts: { day: 6, minute: 1430 }, length: 25 },
        { starts: { day: 0, minute: 8 }, length: 12 },
        { starts: { day: 0, minute: 1438 }, length: 6 },
        { starts: { day: 1, minute: 3 }, length: 3 },
    ]
    match (WeekWindow.covered_by_day(per_day_windows), WeekWindow.covered_minutes(per_day_windows)) {
        (Ok(days), Ok(weekly)) => days == [22, 6, 0, 0, 0, 0, 10]
            and weekly == 38 and List.fold(days, 0.U64, |total, minutes| total + minutes) == weekly
        _ => Bool.False
    }
}

expect match (
    WeekWindow.covered_by_day([{ starts: { day: 3, minute: 401 }, length: 10080 }]),
    WeekWindow.covered_by_day([]),
    WeekWindow.covered_by_day([{ starts: { day: 7, minute: 0 }, length: 1 }]),
) {
    (Ok(full_week), Err(WeekWindow.ManyFailure.InvalidCount),
         Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidStart))) => full_week == List.repeat(1440.U64, 7)
    _ => Bool.False
}

expect match (
    WeekWindow.open_ranges([when(6, 1380, 120), when(0, 60, 30), when(2, 100, 45), when(0, 5, 15)]),
    WeekWindow.open_ranges([when(5, 400, 10080)]),
    WeekWindow.open_ranges([]),
    WeekWindow.open_ranges([when(7, 0, 1)]),
    WeekWindow.open_ranges([when(0, 0, 0)]),
) {
    (Ok(coverage_ranges), Ok(full_week), Err(WeekWindow.ManyFailure.InvalidCount),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidStart)),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidLength))) =>
        List.map(coverage_ranges, |r| (r.start, r.stop)) == [(0, 90), (2980, 3025), (10020, 10080)]
        and List.map(full_week, |r| (r.start, r.stop)) == [(0, 10080)]
    _ => Bool.False
}

expect {
    range_cap_slots = List.repeat(Bool.True, 64)
    reversed_range_cap_windows = List.map_with_index(range_cap_slots, |_, i| {
        start = (63 - i) * 157 + 1
        when(start / 1440, start % 1440, 3)
    })
    independently_ordered_ranges = List.map_with_index(range_cap_slots, |_, i| (i * 157 + 1, i * 157 + 4))
    match (
        WeekWindow.open_ranges(reversed_range_cap_windows),
        WeekWindow.covered_minutes(reversed_range_cap_windows),
        WeekWindow.open_ranges(List.append(reversed_range_cap_windows, when(0, 0, 1))),
    ) {
        (Ok(capped_ranges), Ok(192), Err(WeekWindow.ManyFailure.InvalidCount)) =>
            List.map(capped_ranges, |r| (r.start, r.stop)) == independently_ordered_ranges
        _ => Bool.False
    }
}

expect {
    next_slot_windows = [when(0, 100, 60), when(0, 200, 80)]
    match (
        WeekWindow.next_slot(next_slot_windows, { day: 0, minute: 150 }, 10),
        WeekWindow.next_slot(next_slot_windows, { day: 0, minute: 150 }, 11),
        WeekWindow.next_slot(next_slot_windows, { day: 0, minute: 150 }, 81),
        WeekWindow.next_slot([when(6, 1380, 120)], { day: 6, minute: 1430 }, 60),
        WeekWindow.next_slot([when(6, 1380, 120)], { day: 6, minute: 1430 }, 80),
    ) {
        (Ok(WeekWindow.Slot.Wait(0)), Ok(WeekWindow.Slot.Wait(50)), Ok(WeekWindow.Slot.NoSlot),
            Ok(WeekWindow.Slot.Wait(0)), Ok(WeekWindow.Slot.Wait(10030))) => Bool.True
        _ => Bool.False
    }
}

expect match (
    WeekWindow.next_slot([when(3, 10, 10080)], { day: 5, minute: 3 }, 10080),
    WeekWindow.next_slot([when(3, 10, 10080)], { day: 5, minute: 3 }, 0),
    WeekWindow.next_slot([when(3, 10, 10080)], { day: 7, minute: 0 }, 1),
) {
    (Ok(WeekWindow.Slot.Wait(0)), Err(WeekWindow.SlotFailure.InvalidDuration),
        Err(WeekWindow.SlotFailure.Window(WeekWindow.ManyFailure.InvalidCurrent))) => Bool.True
    _ => Bool.False
}

slot_oracle_open : U64 -> Bool
slot_oracle_open = |minute| minute >= 10077 or minute < 4 or (minute >= 9 and minute < 13)

slot_oracle_wait : U64, U64 -> U64
slot_oracle_wait = |start, minimum| {
    trial_offsets = List.map_with_index(List.repeat(Bool.True, 10080), |_, i| i)
    List.fold_until(trial_offsets, 10080.U64, |acc, offset| {
        fits = List.all(List.map_with_index(List.repeat(Bool.True, minimum), |_, i|
            slot_oracle_open((start + offset + i) % 10080)), |is_open| is_open)
        if fits { Break(offset) } else { Continue(acc) }
    })
}

expect {
    oracle_windows = [when(0, 9, 4), when(0, 2, 2), when(6, 1437, 5)]
    slot_origins = [10076.U64, 10077, 10079, 0, 1, 3, 4, 8, 9, 12, 13]
    List.all(slot_origins, |start| List.all([1.U64, 2, 4, 5, 7, 8], |minimum| {
        expected_wait = slot_oracle_wait(start, minimum)
        match WeekWindow.next_slot(oracle_windows, { day: start / 1440, minute: start % 1440 }, minimum) {
            Ok(WeekWindow.Slot.Wait(actual_wait)) => expected_wait == actual_wait
            Ok(WeekWindow.Slot.NoSlot) => expected_wait == 10080
            Err(_) => Bool.False
        }
    }))
}

expect match (
    WeekWindow.closed_ranges([
        { starts: { day: 6, minute: 1430 }, length: 20 },
        { starts: { day: 0, minute: 30 }, length: 10 },
        { starts: { day: 0, minute: 40 }, length: 10 },
    ]),
    WeekWindow.closed_ranges([{ starts: { day: 3, minute: 31 }, length: 10_080 }]),
    WeekWindow.closed_ranges([{ starts: { day: 0, minute: 1 }, length: 1 }]),
    WeekWindow.closed_ranges([]),
) {
    (Ok(wrapped_gaps), Ok([]), Ok(linear_gaps), Err(WeekWindow.ManyFailure.InvalidCount)) =>
        List.map(wrapped_gaps, |gap| (gap.start, gap.stop)) == [(10, 30), (50, 10_070)]
            and List.map(linear_gaps, |gap| (gap.start, gap.stop)) == [(0, 1), (2, 10_080)]
    _ => Bool.False
}

expect {
    weekend : WeekWindow.Window
    weekend = { starts: { day: 6, minute: 1430 }, length: 20 }
    match (
        WeekWindow.longest_span([weekend, { starts: { day: 2, minute: 20 }, length: 15 }]),
        WeekWindow.longest_span([weekend, { starts: { day: 2, minute: 20 }, length: 20 }]),
        WeekWindow.longest_span([{ starts: { day: 3, minute: 31 }, length: 10_080 }]),
        WeekWindow.longest_span([{ starts: { day: 7, minute: 0 }, length: 1 }]),
    ) {
        (Ok({ start: 10_070, length: 20 }), Ok({ start: 2900, length: 20 }),
            Ok({ start: 0, length: 10_080 }),
            Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidStart))) => Bool.True
        _ => Bool.False
    }
}

minute_walk_span : List(WeekWindow.Window), Bool -> (U64, U64)
minute_walk_span = |windows, want_open| {
    slots = List.repeat(Bool.True, 20_160)
    result = List.fold_with_index(slots, { run_start: 0.U64, run_length: 0.U64, best_start: 0.U64, best_length: 0.U64 },
        |state, _, index| {
            minute = index % 10_080
            covered = List.any(windows, |candidate_window| {
                from = candidate_window.starts.day * 1440 + candidate_window.starts.minute
                if minute >= from { minute - from < candidate_window.length }
                else { (10_080 - from) + minute < candidate_window.length }
            })
            if covered != want_open { { ..state, run_length: 0 } }
            else {
                run_start = if state.run_length == 0 { minute } else { state.run_start }
                next_length = state.run_length + 1
                if next_length == 10_080 {
                    { run_start, run_length: next_length, best_start: 0, best_length: 10_080 }
                } else if next_length > 10_080 {
                    { ..state, run_length: next_length }
                } else if next_length > state.best_length or
                    (next_length == state.best_length and run_start < state.best_start) {
                    { run_start, run_length: next_length, best_start: run_start, best_length: next_length }
                } else { { ..state, run_start, run_length: next_length } }
            }
        })
    (result.best_start, result.best_length)
}

expect {
    minute_walk_cases = [
        [when(0, 0, 1)],
        [when(6, 1439, 2), when(2, 0, 2)],
        [when(6, 1435, 20), when(0, 14, 10), when(0, 23, 1)],
        [when(0, 0, 5040), when(3, 720, 5040)],
        [when(3, 720, 5039), when(0, 0, 5039)],
        [when(2, 43, 10), when(0, 11, 10), when(2, 43, 10)],
    ]
    List.all(minute_walk_cases, |windows| match WeekWindow.longest_span(windows) {
        Ok(span) => (span.start, span.length) == minute_walk_span(windows, Bool.True)
        _ => Bool.False
    })
}

expect match (
    WeekWindow.longest_gap([when(1, 0, 60)]),
    WeekWindow.longest_gap([when(0, 0, 60), when(3, 720, 60)]),
    WeekWindow.longest_gap([when(0, 0, 5040), when(3, 720, 5040)]),
    WeekWindow.longest_gap([]),
) {
    (Ok(WeekWindow.Gap.ClosedSpan(wrapped_gap)), Ok(WeekWindow.Gap.ClosedSpan(tied_gap)),
        Ok(WeekWindow.Gap.NoGap), Err(WeekWindow.ManyFailure.InvalidCount)) =>
            wrapped_gap.start == 1500 and wrapped_gap.length == 10020
                and tied_gap.start == 60 and tied_gap.length == 4980
    _ => Bool.False
}

expect {
    gap_cases = [
        [when(0, 0, 1)],
        [when(0, 1, 1)],
        [when(6, 1439, 2), when(2, 0, 2)],
        [when(1, 0, 60)],
        [when(0, 0, 60), when(3, 720, 60)],
        [when(0, 0, 5040), when(3, 720, 5040)],
        [when(0, 0, 5039), when(3, 720, 5039)],
        [when(6, 1430, 20), when(0, 30, 10), when(0, 40, 10), when(0, 40, 10)],
    ]
    List.all(gap_cases, |open_windows| {
        (expected_start, expected_length) = minute_walk_span(open_windows, Bool.False)
        match WeekWindow.longest_gap(open_windows) {
            Ok(WeekWindow.Gap.NoGap) => expected_length == 0
            Ok(WeekWindow.Gap.ClosedSpan(found_gap)) =>
                expected_length > 0 and found_gap.start == expected_start and found_gap.length == expected_length
            _ => Bool.False
        }
    })
}
