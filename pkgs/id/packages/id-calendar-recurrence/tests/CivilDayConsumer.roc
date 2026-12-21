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

expect match (
    CivilDay.add_days({ year: 2000, month: 3, day: 1 }, -1),
    CivilDay.add_days({ year: 1900, month: 2, day: 28 }, 1),
    CivilDay.add_days({ year: 2026, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 6, day: 15 }, 0),
) {
    (Ok(leap), Ok(common), Ok(new_year), Ok(same)) =>
        leap.month == 2 and leap.day == 29 and common.month == 3 and common.day == 1
        and new_year.year == 2027 and new_year.month == 1 and new_year.day == 1
        and same.year == 2026 and same.month == 6 and same.day == 15
    _ => Bool.False
}

expect match (
    CivilDay.add_days({ year: 1, month: 1, day: 1 }, -1),
    CivilDay.add_days({ year: 9999, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 1, day: 1 }, -9223372036854775808),
    CivilDay.add_days({ year: 2026, month: 1, day: 1 }, 9223372036854775807),
    CivilDay.add_days({ year: 1900, month: 2, day: 29 }, 0),
) {
    (Err(Outside), Err(Outside), Err(Outside), Err(Outside), Err(InvalidDate)) => Bool.True
    _ => Bool.False
}
