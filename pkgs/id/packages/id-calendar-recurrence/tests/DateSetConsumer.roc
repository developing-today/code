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
