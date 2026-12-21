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

    MissingDay := [Reject, LastDay].{}

    ## Shift by signed calendar months without rolling into a different month.
    shift_months : Recurrence.Date, I64, MissingDay -> Try(Recurrence.Date, [InvalidDate, Outside, MissingTargetDay])
    shift_months = |date, months, policy| {
        if !Recurrence.is_valid_date(date) { Err(InvalidDate) }
        else {
            month_index = U64.to_i64_wrap((date.year - 1) * 12 + date.month - 1)
            if months < -month_index or months > 119987 - month_index { Err(Outside) }
            else {
                next_index = I64.to_u64_wrap(month_index + months)
                candidate = { year: next_index / 12 + 1, month: next_index % 12 + 1, day: date.day }
                if Recurrence.is_valid_date(candidate) { Ok(candidate) }
                else { match policy {
                    MissingDay.Reject => Err(MissingTargetDay)
                    MissingDay.LastDay => Ok(last_valid_day(candidate))
                } }
            }
        }
    }

}

last_valid_day : Recurrence.Date -> Recurrence.Date
last_valid_day = |date| if Recurrence.is_valid_date(date) { date }
    else { last_valid_day({ ..date, day: date.day - 1 }) }
