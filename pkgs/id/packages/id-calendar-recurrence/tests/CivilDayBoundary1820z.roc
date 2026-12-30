import cal.CivilDay
import cal.Recurrence

CivilDayBoundary1820z := {}.{}

# Century leap-year rules: 1600 and 2000 are leap years; 1700, 1800, 1900, 2100 are common years.
expect match (
    Recurrence.day_index({ year: 1600, month: 2, day: 29 }),
    Recurrence.day_index({ year: 2000, month: 2, day: 29 }),
    Recurrence.day_index({ year: 1700, month: 2, day: 29 }),
    Recurrence.day_index({ year: 1800, month: 2, day: 29 }),
    Recurrence.day_index({ year: 1900, month: 2, day: 29 }),
    Recurrence.day_index({ year: 2100, month: 2, day: 29 }),
) {
    (Ok(_), Ok(_), Err(_), Err(_), Err(_), Err(_)) => Bool.True
    _ => Bool.False
}

# add_days across leap days, non-leap centuries, and year rollovers.
expect match (
    CivilDay.add_days({ year: 2000, month: 2, day: 28 }, 1),
    CivilDay.add_days({ year: 2000, month: 2, day: 28 }, 2),
    CivilDay.add_days({ year: 1900, month: 2, day: 28 }, 1),
    CivilDay.add_days({ year: 2025, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 1, day: 1 }, -1),
    CivilDay.add_days({ year: 2026, month: 12, day: 26 }, 0),
) {
    (Ok(d1), Ok(d2), Ok(d3), Ok(d4), Ok(d5), Ok(d6)) =>
        d1.year == 2000 and d1.month == 2 and d1.day == 29
            and d2.year == 2000 and d2.month == 3 and d2.day == 1
            and d3.year == 1900 and d3.month == 3 and d3.day == 1
            and d4.year == 2026 and d4.month == 1 and d4.day == 1
            and d5.year == 2025 and d5.month == 12 and d5.day == 31
            and d6.year == 2026 and d6.month == 12 and d6.day == 26
    _ => Bool.False
}

# days_between exact leap-year vs. common-year spans and antisymmetry.
expect match (
    CivilDay.days_between({ year: 2024, month: 1, day: 1 }, { year: 2025, month: 1, day: 1 }),
    CivilDay.days_between({ year: 2025, month: 1, day: 1 }, { year: 2024, month: 1, day: 1 }),
    CivilDay.days_between({ year: 2025, month: 1, day: 1 }, { year: 2026, month: 1, day: 1 }),
    CivilDay.days_between({ year: 2026, month: 12, day: 26 }, { year: 2026, month: 12, day: 26 }),
) {
    (Ok(366), Ok(-366), Ok(365), Ok(0)) => Bool.True
    _ => Bool.False
}

# Domain bounds reject dates before 0001-01-01 or after 9999-12-31.
expect match (
    CivilDay.add_days({ year: 1, month: 1, day: 1 }, -1),
    CivilDay.add_days({ year: 9999, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 12, day: 26 }, 9223372036854775807),
    CivilDay.add_days({ year: 2026, month: 12, day: 26 }, -9223372036854775808),
) {
    (Err(Outside), Err(Outside), Err(Outside), Err(Outside)) => Bool.True
    _ => Bool.False
}

# Index round-trip at domain extrema and modern civil dates.
expect List.all([
    { year: 1, month: 1, day: 1 },
    { year: 1970, month: 1, day: 1 },
    { year: 2024, month: 2, day: 29 },
    { year: 2026, month: 12, day: 26 },
    { year: 9999, month: 12, day: 31 },
], |date| match Recurrence.day_index(date) {
    Err(_) => Bool.False
    Ok(idx) => match CivilDay.from_index(idx) {
        Ok(back) => back.year == date.year and back.month == date.month and back.day == date.day
        Err(_) => Bool.False
    }
})
