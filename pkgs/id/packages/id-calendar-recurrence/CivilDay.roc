import Ordinal
import Recurrence

## Checked date conversion for external civil-day indexes.
CivilDay := {}.{
    ## Inverse of Recurrence.day_index within Gregorian years 1–9999.
    from_index : U64 -> Try(Recurrence.Date, [Outside])
    from_index = |index| {
        last = Recurrence.day_index({ year: 9999, month: 12, day: 31 }) ?? 0
        if index > last { Err(Outside) } else { Ok(Ordinal.date_at(index)) }
    }
    ## Advance or rewind whole civil days. Reject dates and offsets outside
    ## the supported calendar without negating the minimum signed integer.
    add_days : Recurrence.Date, I64 -> Try(Recurrence.Date, [InvalidDate, Outside])
    add_days = |date, days| match Recurrence.day_index(date) {
        Err(_) => Err(InvalidDate)
        Ok(index) => {
            last = Recurrence.day_index({ year: 9999, month: 12, day: 31 }) ?? 0
            if days < 0 {
                magnitude = I64.to_u64_wrap(-(days + 1)) + 1
                if magnitude > index { Err(Outside) }
                else { Ok(Ordinal.date_at(index - magnitude)) }
            } else {
                magnitude = I64.to_u64_wrap(days)
                if magnitude > last - index { Err(Outside) }
                else { Ok(Ordinal.date_at(index + magnitude)) }
            }
        }
    }

    ## End date minus start date, in civil days, not elapsed hours.
    ## Valid calendar indexes are well below I64 max.
    days_between : Recurrence.Date, Recurrence.Date -> Try(I64, [InvalidDate])
    days_between = |start, finish| match (Recurrence.day_index(start), Recurrence.day_index(finish)) {
        (Ok(first), Ok(last)) => Ok(U64.to_i64_wrap(last) - U64.to_i64_wrap(first))
        _ => Err(InvalidDate)
    }

}
