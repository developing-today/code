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
