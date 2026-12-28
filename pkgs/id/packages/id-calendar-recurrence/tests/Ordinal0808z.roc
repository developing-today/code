import cal.CivilDay
import cal.Recurrence

Ordinal0808z := {}.{}

# Check the same ordinal limits through the public date API.
expect match (
    Recurrence.day_index({ year: 1, month: 1, day: 1 }),
    Recurrence.day_index({ year: 9999, month: 12, day: 31 }),
    CivilDay.from_index(0),
    CivilDay.from_index(3652058),
    CivilDay.from_index(3652059),
) {
    (Ok(0), Ok(3652058), Ok({ year: 1, month: 1, day: 1 }),
        Ok({ year: 9999, month: 12, day: 31 }), Err(Outside)) => Bool.True
    _ => Bool.False
}

# A Gregorian cycle spans exactly 146097 days, including 97 leap days.
expect List.all([0, 58, 59, 365, 146096], |index| match (
    CivilDay.from_index(index),
    CivilDay.from_index(index + 146097),
) {
    (Ok(first), Ok(later)) =>
        later.year == first.year + 400 and later.month == first.month and later.day == first.day
            and Recurrence.day_index(first) == Ok(index)
            and Recurrence.day_index(later) == Ok(index + 146097)
    _ => Bool.False
})
