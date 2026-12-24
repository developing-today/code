import Recurrence

## Compose already materialized civil recurrence dates with explicit additions
## and exclusions. This is not an RRULE expander or a wire-format parser.
DateSet := {}.{
    ## Each input is limited to 366 dates. Refuse any invalid date before
    ## returning data. The result is chronological, distinct and exclusion-wins.
    compose : List(Recurrence.Date), List(Recurrence.Date), List(Recurrence.Date) -> Try(List(Recurrence.Date), [TooManyDates, InvalidDate])
    compose = |generated, added, excluded| {
        if List.len(generated) > 366 or List.len(added) > 366 or List.len(excluded) > 366 {
            Err(TooManyDates)
        } else {
            match (items(List.concat(generated, added)), items(excluded)) {
                (Ok(candidates), Ok(refused)) => {
                    kept = List.fold(candidates, [], |ordered, candidate| {
                        if List.any(refused, |entry| entry.index == candidate.index) { ordered }
                        else { insert_date(ordered, candidate, 0) }
                    })
                    Ok(List.map(kept, |entry| entry.date))
                }
                _ => Err(InvalidDate)
            }
        }
    }
    ## Bound the materialized output without changing source validation.
    ## Duplicates and excluded dates do not use the caller's result budget.
    ## There is no partial result on refusal.
    compose_with_limit : List(Recurrence.Date), List(Recurrence.Date), List(Recurrence.Date), U64 ->
        Try(List(Recurrence.Date), [TooManyDates, InvalidDate, OverDateBudget])
    compose_with_limit = |generated, added, excluded, limit| match compose(generated, added, excluded) {
        Err(TooManyDates) => Err(TooManyDates)
        Err(InvalidDate) => Err(InvalidDate)
        Ok(dates) => if List.len(dates) > limit { Err(OverDateBudget) } else { Ok(dates) }
    }

    ## Chronological, distinct union of two civil date lists.
    union : List(Recurrence.Date), List(Recurrence.Date) -> Try(List(Recurrence.Date), [TooManyDates, InvalidDate])
    union = |left, right| compose(left, right, [])

    ## Chronological, distinct set difference (`base` minus `excluded`).
    difference : List(Recurrence.Date), List(Recurrence.Date) -> Try(List(Recurrence.Date), [TooManyDates, InvalidDate])
    difference = |base, excluded| compose(base, [], excluded)

    ## Check whether a validated civil date appears in `dates`; fails closed on any invalid date.
    contains : List(Recurrence.Date), Recurrence.Date -> Try(Bool, [InvalidDate])
    contains = |dates, target| match (items(dates), Recurrence.day_index(target)) {
        (Ok(entries), Ok(target_index)) => Ok(List.any(entries, |entry| entry.index == target_index))
        _ => Err(InvalidDate)
    }

    ## Filter and order distinct valid dates within the inclusive civil range `[start, end]`.
    in_range : List(Recurrence.Date), Recurrence.Date, Recurrence.Date -> Try(List(Recurrence.Date), [InvalidDate, InvertedRange])
    in_range = |dates, start, end| match (Recurrence.day_index(start), Recurrence.day_index(end), items(dates)) {
        (Ok(start_idx), Ok(end_idx), Ok(entries)) => {
            if end_idx < start_idx {
                Err(InvertedRange)
            } else {
                kept = List.fold(entries, [], |ordered, entry| {
                    if entry.index >= start_idx and entry.index <= end_idx {
                        insert_date(ordered, entry, 0)
                    } else {
                        ordered
                    }
                })
                Ok(List.map(kept, |entry| entry.date))
            }
        }
        _ => Err(InvalidDate)
    }

}

DateItem : { date : Recurrence.Date, index : U64 }

items : List(Recurrence.Date) -> Try(List(DateItem), [InvalidDate])
items = |dates| List.fold(dates, Ok([]), |state, date| match state {
    Err(InvalidDate) => Err(InvalidDate)
    Ok(values) => match Recurrence.day_index(date) {
        Ok(index) => Ok(List.append(values, { date, index }))
        Err(_) => Err(InvalidDate)
    }
})

insert_date : List(DateItem), DateItem, U64 -> List(DateItem)
insert_date = |ordered, candidate, at| match List.get(ordered, at) {
    Err(_) => List.append(ordered, candidate)
    Ok(entry) => {
        if candidate.index == entry.index {
            ordered
        } else if candidate.index < entry.index {
            List.concat(List.append(List.take_first(ordered, at), candidate), List.drop_first(ordered, at))
        } else {
            insert_date(ordered, candidate, at + 1)
        }
    }
}

expect {
    jan_one : Recurrence.Date
    jan_one = { year: 2027, month: 1, day: 1 }
    jan_two : Recurrence.Date
    jan_two = { year: 2027, month: 1, day: 2 }
    jan_three : Recurrence.Date
    jan_three = { year: 2027, month: 1, day: 3 }
    match (DateSet.compose_with_limit([jan_three, jan_two, jan_one], [jan_three], [jan_two], 2),
        DateSet.compose_with_limit([jan_three, jan_two, jan_one], [jan_three], [jan_two], 1)) {
        (Ok(result), Err(OverDateBudget)) => List.map(result, |date| date.day) == [1, 3]
        _ => Bool.False
    }
}

expect {
    date : Recurrence.Date
    date = { year: 2027, month: 1, day: 1 }
    match (DateSet.compose_with_limit([date], [date], [date], 0),
        DateSet.compose_with_limit([date], [], [{ year: 2027, month: 2, day: 29 }], 0)) {
        (Ok(filtered), Err(InvalidDate)) => List.is_empty(filtered)
        _ => Bool.False
    }
}
