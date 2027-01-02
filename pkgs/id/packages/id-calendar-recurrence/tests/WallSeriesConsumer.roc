import cal.WallSeries
import cal.PinnedZone
import cal.OccurrenceOverride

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

# Golden named-zone recurrence set: generated spring-gap occurrence is
# absent, an explicit gap RDATE uses the old offset; duplicate values
# collapse, EXDATE takes priority and can exclude DTSTART.
expect match WallSeries.date_set(rule, [minute(2026,3,8,2,30),minute(2026,3,9,2,30),minute(2026,3,8,3,30),minute(2026,3,11,2,30)], [rule.local_start,minute(2026,3,11,2,30),minute(2026,3,11,2,30)]) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,3,8,7,30),minute(2026,3,9,6,30),minute(2026,3,10,6,30)]
        and List.all(rows, |r| r.start == r.recurrence_id and r.duration == 30 and r.summary == rule.summary)
    Err(_) => Bool.False
}

expect match WallSeries.date_set({ ..rule, local_start: minute(2026,10,31,1,30) }, [minute(2026,11,1,1,30)], [minute(2026,11,1,1,30)]) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,10,31,5,30),minute(2026,11,2,6,30)]
    Err(_) => Bool.False
}

# Replacement binds to original UTC identity even if the moved time now
# coincides with another retained RDATE or rule occurrence.
expect match WallSeries.date_set(rule, [minute(2026,3,8,2,30)], [rule.local_start]) {
    Err(_) => Bool.False
    Ok(base) => {
        gap = minute(2026,3,8,7,30)
        monday = minute(2026,3,9,6,30)
        match OccurrenceOverride.apply(base, [{recurrence_id:gap,action:Replace({start:monday,duration:45,summary:"Moved"})}]) {
            Ok(rows) => List.map(rows, |row| {id:row.recurrence_id,start:row.start}) ==
                [{id:gap,start:monday},{id:monday,start:monday},{id:minute(2026,3,10,6,30),start:minute(2026,3,10,6,30)}]
                and (List.get(rows,0) ?? {recurrence_id:0,start:0,duration:0,summary:""}).duration == 45
            Err(_) => Bool.False
        }
    }
}

expect match WallSeries.date_set(rule, [minute(1900,1,1,0,0)], []) {
    Err(DateOutsideProfile) => Bool.True
    _ => Bool.False
}
expect match WallSeries.date_set(rule, [], List.repeat(rule.local_start,367)) {
    Err(TooManyDates) => Bool.True
    _ => Bool.False
}
expect match WallSeries.date_set({ ..rule, zone:"UTC", count:366 }, [minute(2028,1,1,0,0)], [rule.local_start]) {
    Err(TooManyDates) => Bool.True
    _ => Bool.False
}

# Half-hour spring gap: generated invalid local time is skipped before
# COUNT, while the explicit gap uses the old standard offset.
lord_howe = { ..rule, zone: "Australia/Lord_Howe", local_start: minute(2026,10,3,2,15) }
expect match WallSeries.occurrences(lord_howe) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,10,2,15,45),minute(2026,10,4,15,15),minute(2026,10,5,15,15)]
    Err(_) => Bool.False
}
expect match WallSeries.date_set(lord_howe, [minute(2026,10,4,2,15)], [lord_howe.local_start]) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,10,3,15,45),minute(2026,10,4,15,15),minute(2026,10,5,15,15)]
    Err(_) => Bool.False
}
expect match WallSeries.occurrences({ ..lord_howe, local_start:minute(2026,4,4,1,45) }) {
    Ok(rows) => List.map(rows, |r| r.start) == [minute(2026,4,3,14,45),minute(2026,4,4,14,45),minute(2026,4,5,15,15)]
    Err(_) => Bool.False
}
