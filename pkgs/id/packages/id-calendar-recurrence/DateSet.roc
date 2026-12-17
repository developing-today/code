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
