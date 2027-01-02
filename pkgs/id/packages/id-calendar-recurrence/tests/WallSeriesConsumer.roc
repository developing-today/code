import cal.WallSeries
import cal.PinnedZone

WallSeriesConsumer := {}.{}

minute = PinnedZone.local_at
rule : WallSeries.Rule
rule = { local_start: minute(2026,3,7,2,30), zone: "America/New_York", tzdb_version: "2025b", interval_days: 1, count: 3, duration: 30, summary: "Appointment" }

expect match WallSeries.occurrences(rule) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,3,7,7,30), minute(2026,3,9,6,30), minute(2026,3,10,6,30)]
        and List.all(rows, |r| r.recurrence_id == r.start and r.duration == 30)
    Err(_) => Bool.False
}

expect match WallSeries.occurrences({ ..rule, local_start: minute(2026,3,8,2,30), count: 2 }) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,3,8,7,30), minute(2026,3,9,6,30)]
    Err(_) => Bool.False
}

expect match WallSeries.occurrences({ ..rule, local_start: minute(2026,10,31,1,30) }) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,10,31,5,30), minute(2026,11,1,5,30), minute(2026,11,2,6,30)]
    Err(_) => Bool.False
}

expect match WallSeries.occurrences({ ..rule, zone: "Asia/Kathmandu", local_start: minute(2026,11,2,9,15), count: 1 }) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,11,2,3,30)]
    Err(_) => Bool.False
}

expect WallSeries.occurrences({ ..rule, zone: "Not/AZone" }) == Err(WallSeries.Failure.UnknownZone)
expect WallSeries.occurrences({ ..rule, tzdb_version: "2030a" }) == Err(WallSeries.Failure.WrongRules)
expect WallSeries.occurrences({ ..rule, local_start: minute(1900,1,1,0,0) }) == Err(WallSeries.Failure.OutsideProfile)
expect WallSeries.occurrences({ ..rule, count: 0 }) == Err(WallSeries.Failure.InvalidCount)
expect WallSeries.occurrences({ ..rule, interval_days: 0 }) == Err(WallSeries.Failure.InvalidInterval)
expect WallSeries.occurrences({ ..rule, duration: 20161 }) == Err(WallSeries.Failure.InvalidDuration)
expect WallSeries.occurrences({ ..rule, zone: "UTC", local_start: minute(9999,12,31,23,59), count: 2, duration: 1 }) == Err(WallSeries.Failure.OutsideProfile)
expect WallSeries.window(rule, 10, 10) == Err(WallSeries.Failure.InvalidWindow)
expect match WallSeries.window(rule, minute(2026,3,9,6,45), minute(2026,3,9,7,0)) {
    Ok([r]) => r.recurrence_id == minute(2026,3,9,6,30)
    _ => Bool.False
}
