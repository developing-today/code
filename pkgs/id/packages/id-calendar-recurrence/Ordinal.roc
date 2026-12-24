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

    ## Maximum valid civil day ordinal (9999-12-31).
    max_index : U64
    max_index = known_index({ year: 9999, month: 12, day: 31 })

    ## Check whether a civil day ordinal lies within 0001-01-01..=9999-12-31.
    is_valid_index : U64 -> Bool
    is_valid_index = |index| index <= max_index

    ## Convert a civil day ordinal into its date, rejecting out-of-range ordinals.
    checked_date_at : U64 -> Try(Recurrence.Date, [Outside])
    checked_date_at = |index| {
        if is_valid_index(index) {
            Ok(date_at(index))
        } else {
            Err(Outside)
        }
    }

    ## Convert a civil date into its zero-based ordinal, rejecting invalid dates.
    from_date : Recurrence.Date -> Try(U64, [InvalidDate])
    from_date = |date| match Recurrence.day_index(date) {
        Ok(index) => Ok(index)
        Err(_) => Err(InvalidDate)
    }

    ## Return the zero-based civil day ordinal of January 1 for a valid year (1..=9999).
    year_start : U64 -> Try(U64, [InvalidYear])
    year_start = |year| {
        if year == 0 or year > 9999 {
            Err(InvalidYear)
        } else {
            Ok(known_index({ year, month: 1, day: 1 }))
        }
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

expect {
    epoch = Ordinal.date_at(0)
    epoch.year == 1
        and epoch.month == 1
        and epoch.day == 1
        and Ordinal.max_index == 3652058
        and Ordinal.is_valid_index(0)
        and Ordinal.is_valid_index(Ordinal.max_index)
        and !Ordinal.is_valid_index(Ordinal.max_index + 1)
}

expect {
    last_ok = match Ordinal.checked_date_at(Ordinal.max_index) {
        Ok(d) => d.year == 9999 and d.month == 12 and d.day == 31
        Err(_) => Bool.False
    }
    outside_err = match Ordinal.checked_date_at(Ordinal.max_index + 1) {
        Err(Outside) => Bool.True
        _ => Bool.False
    }
    last_ok and outside_err
}

expect {
    leap_rt = match Ordinal.from_date({ year: 2024, month: 2, day: 29 }) {
        Ok(idx) => {
            d = Ordinal.date_at(idx)
            d.year == 2024 and d.month == 2 and d.day == 29
        }
        Err(_) => Bool.False
    }
    non_leap_rt = match Ordinal.from_date({ year: 2100, month: 2, day: 28 }) {
        Ok(idx) => {
            d = Ordinal.date_at(idx)
            d.year == 2100 and d.month == 2 and d.day == 28
        }
        Err(_) => Bool.False
    }
    bad_leap = match Ordinal.from_date({ year: 2100, month: 2, day: 29 }) {
        Err(InvalidDate) => Bool.True
        _ => Bool.False
    }
    leap_rt and non_leap_rt and bad_leap
}

expect {
    y1 = Ordinal.year_start(1) == Ok(0)
    y0 = Ordinal.year_start(0) == Err(InvalidYear)
    y10000 = Ordinal.year_start(10000) == Err(InvalidYear)
    spans = match (Ordinal.year_start(2023), Ordinal.year_start(2024), Ordinal.year_start(2025)) {
        (Ok(a), Ok(b), Ok(c)) => (b - a) == 365 and (c - b) == 366
        _ => Bool.False
    }
    y1 and y0 and y10000 and spans
}
