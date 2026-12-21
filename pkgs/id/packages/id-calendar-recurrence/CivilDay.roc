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
}
