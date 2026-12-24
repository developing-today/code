import cal.DateSet
import cal.Recurrence

DateSetConsumer := {}.{}

days : List(Recurrence.Date) -> List(U64)
days = |dates| List.map(dates, |date| Recurrence.day_index(date) ?? 0)

jan : U64, U64 -> Recurrence.Date
jan = |year, day| { year, month: 1, day }

expect match DateSet.compose([jan(2028, 3), jan(2028, 1), jan(2028, 3)], [jan(2028, 2), jan(2028, 1)], [jan(2028, 3)]) {
    Ok(dates) => days(dates) == days([jan(2028, 1), jan(2028, 2)])
    _ => Bool.False
}

expect match DateSet.compose([jan(2028, 2)], [jan(2027, 31), jan(2028, 1)], [jan(2028, 2), jan(2028, 1), jan(2028, 1)]) {
    Ok(dates) => days(dates) == days([jan(2027, 31)])
    _ => Bool.False
}

expect match DateSet.compose([], [], [jan(2028, 1)]) {
    Ok(dates) => List.is_empty(dates)
    _ => Bool.False
}

expect match DateSet.compose([jan(2028, 1)], [], [{ year: 1900, month: 2, day: 29 }]) {
    Err(InvalidDate) => Bool.True
    _ => Bool.False
}

expect {
    repeated = List.repeat(jan(2028, 1), 366)
    boundary = match DateSet.compose(repeated, [], []) {
        Ok(dates) => List.len(dates) == 1
        _ => Bool.False
    }
    over = match DateSet.compose([], List.append(repeated, jan(2028, 1)), []) {
        Err(TooManyDates) => Bool.True
        _ => Bool.False
    }
    boundary and over
}

mask_has : U64, U64 -> Bool
mask_has = |mask, bit| U64.bitwise_and(mask, bit) != 0

date_domain : List({ bit : U64, date : Recurrence.Date })
date_domain = [
    { bit: 1, date: { year: 2027, month: 12, day: 31 } },
    { bit: 2, date: jan(2028, 1) },
    { bit: 4, date: jan(2028, 2) },
]

civil_keys : List(Recurrence.Date) -> List(U64)
civil_keys = |dates| List.map(dates, |date| date.year * 10000 + date.month * 100 + date.day)

bounded_model_case : U64, U64, U64 -> Bool
bounded_model_case = |generated_mask, addition_mask, exclusion_mask| {
    generated = List.map(List.keep_if(List.fold(date_domain, [], |backward, row| List.concat([row], backward)), |row| mask_has(generated_mask, row.bit)), |row| row.date)
    added = List.map(List.keep_if(date_domain, |row| mask_has(addition_mask, row.bit)), |row| row.date)
    excluded = List.map(List.keep_if(date_domain, |row| mask_has(exclusion_mask, row.bit)), |row| row.date)
    source = List.concat(generated, generated)
    expected = civil_keys(List.map(List.keep_if(date_domain, |row|
        (mask_has(generated_mask, row.bit) or mask_has(addition_mask, row.bit))
            and !mask_has(exclusion_mask, row.bit)), |row| row.date))
    List.all([0, 1, 2, 3], |limit| match DateSet.compose_with_limit(source, added, excluded, limit) {
        Ok(composed) => List.len(expected) <= limit and civil_keys(composed) == expected
        Err(OverDateBudget) => List.len(expected) > limit
        Err(_) => Bool.False
    })
}

expect {
    masks = [0.U64, 1, 2, 3, 4, 5, 6, 7]
    List.all(masks, |generated_mask| List.all(masks, |addition_mask|
        List.all(masks, |exclusion_mask| bounded_model_case(generated_mask, addition_mask, exclusion_mask))))
}

expect match (
    DateSet.union([jan(2028, 3), jan(2028, 1)], [jan(2028, 2), jan(2028, 1)]),
    DateSet.difference([jan(2028, 1), jan(2028, 2), jan(2028, 3)], [jan(2028, 2)]),
) {
    (Ok(u), Ok(d)) => days(u) == days([jan(2028, 1), jan(2028, 2), jan(2028, 3)]) and
        days(d) == days([jan(2028, 1), jan(2028, 3)])
    _ => Bool.False
}

expect match (
    DateSet.contains([jan(2028, 1), jan(2028, 3)], jan(2028, 3)),
    DateSet.contains([jan(2028, 1), jan(2028, 3)], jan(2028, 2)),
    DateSet.contains([jan(2028, 1)], { year: 2027, month: 2, day: 29 }),
) {
    (Ok(Bool.True), Ok(Bool.False), Err(InvalidDate)) => Bool.True
    _ => Bool.False
}

expect match (
    DateSet.in_range([jan(2028, 4), jan(2028, 2), jan(2028, 2), jan(2028, 1)], jan(2028, 2), jan(2028, 3)),
    DateSet.in_range([jan(2028, 1)], jan(2028, 5), jan(2028, 2)),
) {
    (Ok(window), Err(InvertedRange)) => days(window) == days([jan(2028, 2)])
    _ => Bool.False
}
