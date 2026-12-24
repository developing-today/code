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

    WeekRange := { first : Recurrence.Date, last : Recurrence.Date }.{}

    ## Inclusive seven-day range. A week crossing either supported
    ## calendar boundary is refused rather than shortened.
    week_range : Recurrence.Date, Recurrence.Weekday -> Try(WeekRange, [InvalidDate, Outside])
    week_range = |date, first_weekday| match Recurrence.day_index(date) {
        Err(_) => Err(InvalidDate)
        Ok(index) => {
            back = (index % 7 + 7 - weekday_index(first_weekday)) % 7
            last_index = Recurrence.day_index({ year: 9999, month: 12, day: 31 }) ?? 0
            if back > index { Err(Outside) }
            else {
                start = index - back
                if last_index - start < 6 { Err(Outside) }
                else { Ok({ first: Ordinal.date_at(start), last: Ordinal.date_at(start + 6) }) }
            }
        }
    }

    MonthGrid := { first : Recurrence.Date, last : Recurrence.Date, weeks : U64 }.{}

    ## Smallest whole-week grid that contains the selected civil month.
    ## The inclusive endpoints may fall in adjacent months.
    month_grid : U64, U64, Recurrence.Weekday -> Try(MonthGrid, [InvalidDate, Outside])
    month_grid = |year, month, first_weekday| {
        start = { year: year, month: month, day: 1 }
        if !Recurrence.is_valid_date(start) { Err(InvalidDate) }
        else {
            finish = last_valid_day({ ..start, day: 31 })
            match (week_range(start, first_weekday), week_range(finish, first_weekday)) {
                (Ok(first_week), Ok(last_week)) => match days_between(first_week.first, last_week.last) {
                    Ok(span) => Ok({ first: first_week.first, last: last_week.last, weeks: I64.to_u64_wrap(span + 1) / 7 })
                    Err(err) => Err(err)
                }
                (Err(err), _) => Err(err)
                (_, Err(err)) => Err(err)
            }
        }
    }

    MonthCell := { date : Recurrence.Date, in_month : Bool }.{}

    ## Calendar cells, left to right and then top to bottom, including
    ## adjacent-month dates needed to fill the first and last rows.
    month_cells : U64, U64, Recurrence.Weekday -> Try(List(MonthCell), [InvalidDate, Outside])
    month_cells = |year, month, first_weekday| match month_grid(year, month, first_weekday) {
        Err(err) => Err(err)
        Ok(grid) => match Recurrence.day_index(grid.first) {
            Err(_) => Err(InvalidDate)
            Ok(first) => Ok(collect_cells(first, grid.weeks * 7, month))
        }
    }

    MonthPosition := { row : U64, column : U64 }.{}

    ## Zero-based position of a valid date in its own month display grid.
    month_position : Recurrence.Date, Recurrence.Weekday -> Try(MonthPosition, [InvalidDate, Outside])
    month_position = |date, first_weekday| {
        if !Recurrence.is_valid_date(date) { Err(InvalidDate) }
        else { match month_grid(date.year, date.month, first_weekday) {
            Err(err) => Err(err)
            Ok(grid) => match days_between(grid.first, date) {
                Err(err) => Err(err)
                Ok(span) => {
                    offset = I64.to_u64_wrap(span)
                    Ok({ row: offset / 7, column: offset % 7 })
                }
            }
        } }
    }

    ## Look up one display cell without building the list of all dates.
    month_cell_at : U64, U64, Recurrence.Weekday, MonthPosition -> Try(MonthCell, [InvalidDate, Outside, InvalidPosition])
    month_cell_at = |year, month, first_weekday, position| match month_grid(year, month, first_weekday) {
        Err(InvalidDate) => Err(InvalidDate)
        Err(Outside) => Err(Outside)
        Ok(grid) => if position.row >= grid.weeks or position.column >= 7 {
            Err(InvalidPosition)
        } else { match Recurrence.day_index(grid.first) {
            Err(_) => Err(InvalidDate)
            Ok(first) => {
                date = Ordinal.date_at(first + position.row * 7 + position.column)
                Ok({ date, in_month: date.month == month })
            }
        } }
    }

    ## Advance by one civil day, rejecting invalid dates and the 9999-12-31 boundary.
    next_day : Recurrence.Date -> Try(Recurrence.Date, [InvalidDate, Outside])
    next_day = |date| add_days(date, 1)

    ## Rewind by one civil day, rejecting invalid dates and the 0001-01-01 boundary.
    prev_day : Recurrence.Date -> Try(Recurrence.Date, [InvalidDate, Outside])
    prev_day = |date| add_days(date, -1)

    ## True when first strictly precedes second in civil calendar order.
    is_before : Recurrence.Date, Recurrence.Date -> Try(Bool, [InvalidDate])
    is_before = |first, second| match days_between(first, second) {
        Err(err) => Err(err)
        Ok(span) => Ok(span > 0)
    }

    ## True when both dates fall in the same seven-day week anchored on first_weekday.
    is_same_week : Recurrence.Date, Recurrence.Date, Recurrence.Weekday -> Try(Bool, [InvalidDate, Outside])
    is_same_week = |first, second, first_weekday| match (week_range(first, first_weekday), week_range(second, first_weekday)) {
        (Ok(left), Ok(right)) => Ok(
            left.first.year == right.first.year
                and left.first.month == right.first.month
                and left.first.day == right.first.day,
        )
        (Err(err), _) => Err(err)
        (_, Err(err)) => Err(err)
    }

}

collect_cells : U64, U64, U64 -> List(CivilDay.MonthCell)
collect_cells = |index, remaining, month| if remaining == 0 { [] }
    else {
        date = Ordinal.date_at(index)
        List.prepend(collect_cells(index + 1, remaining - 1, month), { date, in_month: date.month == month })
    }

last_valid_day : Recurrence.Date -> Recurrence.Date
last_valid_day = |date| if Recurrence.is_valid_date(date) { date }
    else { last_valid_day({ ..date, day: date.day - 1 }) }

weekday_index : Recurrence.Weekday -> U64
weekday_index = |day| match day {
    Recurrence.Weekday.Monday => 0
    Recurrence.Weekday.Tuesday => 1
    Recurrence.Weekday.Wednesday => 2
    Recurrence.Weekday.Thursday => 3
    Recurrence.Weekday.Friday => 4
    Recurrence.Weekday.Saturday => 5
    Recurrence.Weekday.Sunday => 6
}
