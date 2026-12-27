import Recurrence

## Converts a previously validated civil day ordinal into its date.
Ordinal := {}.{
    date_at : U64 -> Recurrence.Date
    date_at = |index| {
        year = year_at(index, 1, 10000)
        month = month_at(index, year, 1)
        first = known_index({ year, month, day: 1 })
        { year, month, day: index - first + 1 }
    }
}

known_index : Recurrence.Date -> U64
known_index = |date| Recurrence.day_index(date) ?? 0

year_at : U64, U64, U64 -> U64
year_at = |index, lo, hi| {
    if hi - lo <= 1 {
        lo
    } else {
        mid = lo + (hi - lo) / 2
        first = known_index({ year: mid, month: 1, day: 1 })
        if first > index { year_at(index, lo, mid) } else { year_at(index, mid, hi) }
    }
}

month_at : U64, U64, U64 -> U64
month_at = |index, year, month| {
    if month == 12 {
        month
    } else if known_index({ year, month: month + 1, day: 1 }) > index {
        month
    } else {
        month_at(index, year, month + 1)
    }
}

