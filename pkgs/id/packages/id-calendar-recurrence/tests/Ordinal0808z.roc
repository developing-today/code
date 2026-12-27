import cal.Ordinal
import cal.Recurrence

Ordinal0808z := {}.{}

# Domain extrema: 0001-01-01 == 0 and 9999-12-31 == max_index (3652058).
expect Ordinal.max_index == 3652058
    and Ordinal.is_valid_index(0)
    and Ordinal.is_valid_index(Ordinal.max_index)
    and !Ordinal.is_valid_index(Ordinal.max_index + 1)
    and Ordinal.checked_date_at(0) == Ok({ year: 1, month: 1, day: 1 })
    and Ordinal.checked_date_at(Ordinal.max_index) == Ok({ year: 9999, month: 12, day: 31 })
    and Ordinal.checked_date_at(Ordinal.max_index + 1) == Err(Outside)

# from_date rejects invalid months, zero days, and non-leap century Feb 29 dates.
expect match (
    Ordinal.from_date({ year: 0, month: 1, day: 1 }),
    Ordinal.from_date({ year: 2026, month: 0, day: 10 }),
    Ordinal.from_date({ year: 2026, month: 13, day: 1 }),
    Ordinal.from_date({ year: 2026, month: 4, day: 31 }),
    Ordinal.from_date({ year: 1900, month: 2, day: 29 }),
    Ordinal.from_date({ year: 2100, month: 2, day: 29 }),
) {
    (
        Err(InvalidDate),
        Err(InvalidDate),
        Err(InvalidDate),
        Err(InvalidDate),
        Err(InvalidDate),
        Err(InvalidDate),
    ) => Bool.True
    _ => Bool.False
}

# Round-trip across leap centuries, non-leap centuries, and year-end transitions.
expect List.all([
    { year: 1600, month: 2, day: 29 },
    { year: 1900, month: 2, day: 28 },
    { year: 1900, month: 3, day: 1 },
    { year: 2000, month: 2, day: 29 },
    { year: 2026, month: 12, day: 27 },
    { year: 2100, month: 2, day: 28 },
    { year: 9999, month: 12, day: 31 },
], |date| match (Ordinal.from_date(date), Recurrence.day_index(date)) {
    (Ok(idx), Ok(rec_idx)) =>
        idx == rec_idx
            and Ordinal.checked_date_at(idx) == Ok(date)
            and Ordinal.date_at(idx) == date
    _ => Bool.False
})

# year_start bounds and exact 365 vs 366 day spans across Gregorian century rules.
expect match (
    Ordinal.year_start(0),
    Ordinal.year_start(10000),
    Ordinal.year_start(1900),
    Ordinal.year_start(1901),
    Ordinal.year_start(2000),
    Ordinal.year_start(2001),
    Ordinal.year_start(9999),
) {
    (Err(InvalidYear), Err(InvalidYear), Ok(y1900), Ok(y1901), Ok(y2000), Ok(y2001), Ok(y9999)) =>
        (y1901 - y1900) == 365
            and (y2001 - y2000) == 366
            and (Ordinal.max_index - y9999) == 364
    _ => Bool.False
}
