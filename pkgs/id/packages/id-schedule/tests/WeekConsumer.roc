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

expect match (
    WeekWindow.is_open(window, { day: 6, minute: 1380 }),
    WeekWindow.is_open(window, { day: 0, minute: 60 }),
    WeekWindow.is_open({ ..window, length: 10080 }, { day: 3, minute: 10 }),
    WeekWindow.any_is_open([when(0, 50, 5), when(0, 100, 10)], { day: 0, minute: 52 }),
    WeekWindow.any_is_open([when(0, 50, 5), when(0, 100, 10)], { day: 0, minute: 55 }),
) {
    (Ok(Bool.True), Ok(Bool.False), Ok(Bool.True), Ok(Bool.True), Ok(Bool.False)) => Bool.True
    _ => Bool.False
}

expect match (
    WeekWindow.advance({ day: 6, minute: 1380 }, 120),
    WeekWindow.advance({ day: 2, minute: 100 }, 10080),
    WeekWindow.advance({ day: 7, minute: 0 }, 10),
    WeekWindow.window_end(window),
    WeekWindow.window_end({ starts: { day: 1, minute: 60 }, length: 90 }),
    WeekWindow.window_end({ starts: { day: 1, minute: 60 }, length: 0 }),
) {
    (Ok(t1), Ok(t2), Err(WeekWindow.Failure.InvalidNow), Ok(e1), Ok(e2), Err(WeekWindow.Failure.InvalidLength)) =>
        t1.day == 0 and t1.minute == 60
            and t2.day == 2 and t2.minute == 100
            and e1.day == 0 and e1.minute == 60
            and e2.day == 1 and e2.minute == 150
    _ => Bool.False
}

expect match (
    WeekWindow.total_open_minutes([window]),
    WeekWindow.total_open_minutes([when(1, 30, 80), when(1, 0, 60)]),
    WeekWindow.total_open_minutes([when(0, 0, 5040), when(3, 720, 5040)]),
    WeekWindow.total_open_minutes([when(0, 50, 5), when(0, 100, 10)]),
    WeekWindow.total_open_minutes([when(0, 30, 90), window]),
    WeekWindow.total_open_minutes([]),
    WeekWindow.total_open_minutes([when(1, 0, 0)]),
) {
    (Ok(120), Ok(110), Ok(10080), Ok(15), Ok(180),
        Err(WeekWindow.ManyFailure.InvalidCount),
        Err(WeekWindow.ManyFailure.InvalidWindow(WeekWindow.Failure.InvalidLength))) => Bool.True
    _ => Bool.False
}
