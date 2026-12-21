import cal.CivilDay
import cal.Recurrence

CivilDayConsumer := {}.{}

round_trips : Recurrence.Date -> Bool
round_trips = |date| match Recurrence.day_index(date) {
    Err(_) => Bool.False
    Ok(index) => match CivilDay.from_index(index) {
        Err(_) => Bool.False
        Ok(restored) => restored.year == date.year and restored.month == date.month and restored.day == date.day
    }
}

expect List.all([
    { year: 1, month: 1, day: 1 }, { year: 1600, month: 2, day: 29 },
    { year: 1900, month: 3, day: 1 }, { year: 2000, month: 2, day: 29 },
    { year: 2100, month: 3, day: 1 }, { year: 9999, month: 12, day: 31 },
], round_trips)

expect {
    last_index = Recurrence.day_index({ year: 9999, month: 12, day: 31 }) ?? crash "valid last date"
    match (CivilDay.from_index(0), CivilDay.from_index(last_index + 1),
        CivilDay.from_index(18446744073709551615)) {
        (Ok(first), Err(Outside), Err(Outside)) => first.year == 1 and first.month == 1 and first.day == 1
        _ => Bool.False
    }
}
