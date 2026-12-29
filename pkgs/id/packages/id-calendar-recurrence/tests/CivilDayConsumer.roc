import cal.CivilDay
import cal.Recurrence

CivilDayConsumer := {}.{}

round_trips : Recurrence.Date -> Bool
round_trips = |date| match Recurrence.day_index(date) {
    Err(_) => Bool.False
    Ok(index) => match CivilDay.from_index(index) {
        Err(_) => Bool.False
        Ok(restored) => restored.year == date.year and restored.month == date.month and restored.day == date.day
    }
}

expect List.all([
    { year: 1, month: 1, day: 1 }, { year: 1600, month: 2, day: 29 },
    { year: 1900, month: 3, day: 1 }, { year: 2000, month: 2, day: 29 },
    { year: 2100, month: 3, day: 1 }, { year: 9999, month: 12, day: 31 },
], round_trips)

expect {
    last_index = Recurrence.day_index({ year: 9999, month: 12, day: 31 }) ?? crash "valid last date"
    match (CivilDay.from_index(0), CivilDay.from_index(last_index + 1),
        CivilDay.from_index(18446744073709551615)) {
        (Ok(first), Err(Outside), Err(Outside)) => first.year == 1 and first.month == 1 and first.day == 1
        _ => Bool.False
    }
}

expect match (
    CivilDay.add_days({ year: 2000, month: 3, day: 1 }, -1),
    CivilDay.add_days({ year: 1900, month: 2, day: 28 }, 1),
    CivilDay.add_days({ year: 2026, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 6, day: 15 }, 0),
) {
    (Ok(leap), Ok(common), Ok(new_year), Ok(same)) =>
        leap.month == 2 and leap.day == 29 and common.month == 3 and common.day == 1
        and new_year.year == 2027 and new_year.month == 1 and new_year.day == 1
        and same.year == 2026 and same.month == 6 and same.day == 15
    _ => Bool.False
}

expect match (
    CivilDay.add_days({ year: 1, month: 1, day: 1 }, -1),
    CivilDay.add_days({ year: 9999, month: 12, day: 31 }, 1),
    CivilDay.add_days({ year: 2026, month: 1, day: 1 }, -9223372036854775808),
    CivilDay.add_days({ year: 2026, month: 1, day: 1 }, 9223372036854775807),
    CivilDay.add_days({ year: 1900, month: 2, day: 29 }, 0),
) {
    (Err(Outside), Err(Outside), Err(Outside), Err(Outside), Err(InvalidDate)) => Bool.True
    _ => Bool.False
}

expect match (
    CivilDay.days_between({ year: 2000, month: 2, day: 28 }, { year: 2000, month: 3, day: 1 }),
    CivilDay.days_between({ year: 1900, month: 3, day: 1 }, { year: 1900, month: 2, day: 28 }),
    CivilDay.days_between({ year: 2026, month: 1, day: 1 }, { year: 2026, month: 1, day: 1 }),
    CivilDay.days_between({ year: 1900, month: 2, day: 29 }, { year: 1900, month: 3, day: 1 }),
) {
    (Ok(2), Ok(-1), Ok(0), Err(InvalidDate)) => Bool.True
    _ => Bool.False
}

expect {
    representatives = [
        { year: 1, month: 1, day: 1 }, { year: 1600, month: 2, day: 29 },
        { year: 1900, month: 3, day: 1 }, { year: 2000, month: 2, day: 29 },
        { year: 2100, month: 3, day: 1 }, { year: 9999, month: 12, day: 31 },
    ]
    List.all(representatives, |start| List.all(representatives, |finish| {
        match (CivilDay.days_between(start, finish), CivilDay.days_between(finish, start)) {
            (Ok(delta), Ok(reverse_delta)) => delta == -reverse_delta and match CivilDay.add_days(start, delta) {
                Ok(shifted) => shifted.year == finish.year and shifted.month == finish.month and shifted.day == finish.day
                Err(_) => Bool.False
            }
            _ => Bool.False
        }
    }))
}

expect match (
    CivilDay.shift_months({ year: 2000, month: 1, day: 31 }, 1, CivilDay.MissingDay.LastDay),
    CivilDay.shift_months({ year: 1900, month: 3, day: 31 }, -1, CivilDay.MissingDay.LastDay),
    CivilDay.shift_months({ year: 2026, month: 1, day: 31 }, 1, CivilDay.MissingDay.Reject),
    CivilDay.shift_months({ year: 2026, month: 12, day: 15 }, 1, CivilDay.MissingDay.Reject),
) {
    (Ok(leap), Ok(common), Err(MissingTargetDay), Ok(next_year)) =>
        leap.month == 2 and leap.day == 29 and common.month == 2 and common.day == 28
        and next_year.year == 2027 and next_year.month == 1 and next_year.day == 15
    _ => Bool.False
}

expect match (
    CivilDay.shift_months({ year: 1, month: 1, day: 1 }, 119987, CivilDay.MissingDay.Reject),
    CivilDay.shift_months({ year: 1, month: 1, day: 1 }, -9223372036854775808, CivilDay.MissingDay.LastDay),
    CivilDay.shift_months({ year: 9999, month: 12, day: 31 }, 9223372036854775807, CivilDay.MissingDay.LastDay),
    CivilDay.shift_months({ year: 2026, month: 0, day: 1 }, 0, CivilDay.MissingDay.LastDay),
) {
    (Ok(ceiling), Err(Outside), Err(Outside), Err(InvalidDate)) =>
        ceiling.year == 9999 and ceiling.month == 12 and ceiling.day == 1
    _ => Bool.False
}

gregorian_month_length : U64, U64 -> U64
gregorian_month_length = |year, month| match month {
    2 =>
        if year % 400 == 0 or (year % 4 == 0 and year % 100 != 0) { 29 } else { 28 }
    4 | 6 | 9 | 11 => 30
    _ => 31
}

month_projection_matches : U64, U64 -> Bool
month_projection_matches = |year, month| {
    jan_first = { year, month: 1, day: 31 }
    dec_last = { year, month: 12, day: 31 }
    target = U64.to_i64_wrap(month)
    expected_day = gregorian_month_length(year, month)
    match (
        CivilDay.shift_months(jan_first, target - 1, CivilDay.MissingDay.LastDay),
        CivilDay.shift_months(dec_last, target - 12, CivilDay.MissingDay.LastDay),
    ) {
        (Ok(forward), Ok(reverse)) =>
            forward.year == year and forward.month == month and forward.day == expected_day
            and reverse.year == year and reverse.month == month and reverse.day == expected_day
            and match CivilDay.shift_months(jan_first, target - 1, CivilDay.MissingDay.Reject) {
                Ok(unchanged_day) => expected_day == 31
                    and unchanged_day.year == year and unchanged_day.month == month and unchanged_day.day == 31
                Err(MissingTargetDay) => expected_day < 31
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect {
    cycle = List.map_with_index(List.repeat(Bool.True, 400), |_, at| 2000 + at)
    months = [1.U64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    List.all(cycle, |year| List.all(months, |month| month_projection_matches(year, month)))
}

expect {
    new_year = { year: 2024, month: 1, day: 1 }
    match (
        CivilDay.week_range(new_year, Recurrence.Weekday.Monday),
        CivilDay.week_range(new_year, Recurrence.Weekday.Sunday),
    ) {
        (Ok(monday), Ok(sunday)) =>
            monday.first.year == 2024 and monday.first.month == 1 and monday.first.day == 1
            and monday.last.day == 7
            and sunday.first.year == 2023 and sunday.first.month == 12 and sunday.first.day == 31
            and sunday.last.year == 2024 and sunday.last.month == 1 and sunday.last.day == 6
        _ => Bool.False
    }
}

expect match (
    CivilDay.week_range({ year: 1, month: 1, day: 1 }, Recurrence.Weekday.Monday),
    CivilDay.week_range({ year: 1, month: 1, day: 1 }, Recurrence.Weekday.Sunday),
    CivilDay.week_range({ year: 9999, month: 12, day: 31 }, Recurrence.Weekday.Monday),
    CivilDay.week_range({ year: 1900, month: 2, day: 29 }, Recurrence.Weekday.Friday),
) {
    (Ok(first_week), Err(Outside), Err(Outside), Err(InvalidDate)) =>
        first_week.first.day == 1 and first_week.last.day == 7
    _ => Bool.False
}

expect match (
    CivilDay.month_grid(2021, 2, Recurrence.Weekday.Monday),
    CivilDay.month_grid(2024, 2, Recurrence.Weekday.Sunday),
    CivilDay.month_grid(2020, 8, Recurrence.Weekday.Monday),
) {
    (Ok(four), Ok(five), Ok(six)) =>
        four.weeks == 4 and four.first.month == 2 and four.first.day == 1
        and four.last.month == 2 and four.last.day == 28
        and five.weeks == 5 and five.first.month == 1 and five.first.day == 28
        and five.last.month == 3 and five.last.day == 2
        and six.weeks == 6 and six.first.month == 7 and six.first.day == 27
        and six.last.month == 9 and six.last.day == 6
    _ => Bool.False
}

expect match (
    CivilDay.month_grid(1, 1, Recurrence.Weekday.Sunday),
    CivilDay.month_grid(9999, 12, Recurrence.Weekday.Monday),
    CivilDay.month_grid(2024, 13, Recurrence.Weekday.Monday),
) {
    (Err(Outside), Err(Outside), Err(InvalidDate)) => Bool.True
    _ => Bool.False
}

expect match CivilDay.month_cells(2024, 2, Recurrence.Weekday.Sunday) {
    Ok(cells) => {
        counts = List.fold(cells, { total: 0.U64, inside: 0.U64 }, |acc, cell|
            { total: acc.total + 1, inside: acc.inside + (if cell.in_month { 1 } else { 0 }) })
        match (List.get(cells, 0), List.get(cells, 4), List.get(cells, 32), List.get(cells, 34)) {
            (Ok(first), Ok(feb_one), Ok(feb_end), Ok(last)) =>
                counts.total == 35 and counts.inside == 29
                and first.date.month == 1 and first.date.day == 28 and !first.in_month
                and feb_one.date.day == 1 and feb_one.in_month
                and feb_end.date.day == 29 and feb_end.in_month
                and last.date.month == 3 and last.date.day == 2 and !last.in_month
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect match (
    CivilDay.month_cells(2021, 2, Recurrence.Weekday.Monday),
    CivilDay.month_cells(1, 1, Recurrence.Weekday.Sunday),
    CivilDay.month_cells(2024, 0, Recurrence.Weekday.Monday),
) {
    (Ok(cells), Err(Outside), Err(InvalidDate)) =>
        List.fold(cells, 0.U64, |n, _| n + 1) == 28
        and List.all(cells, |cell| cell.in_month)
    _ => Bool.False
}

expect match (
    CivilDay.month_position({ year: 2024, month: 2, day: 29 }, Recurrence.Weekday.Sunday),
    CivilDay.month_position({ year: 2024, month: 2, day: 29 }, Recurrence.Weekday.Monday),
    CivilDay.month_position({ year: 2020, month: 8, day: 31 }, Recurrence.Weekday.Monday),
) {
    (Ok(sunday), Ok(monday), Ok(sixth)) =>
        sunday.row == 4 and sunday.column == 4
        and monday.row == 4 and monday.column == 3
        and sixth.row == 5 and sixth.column == 0
    _ => Bool.False
}

expect match (
    CivilDay.month_position({ year: 2021, month: 2, day: 29 }, Recurrence.Weekday.Monday),
    CivilDay.month_position({ year: 9999, month: 12, day: 1 }, Recurrence.Weekday.Monday),
) {
    (Err(InvalidDate), Err(Outside)) => Bool.True
    _ => Bool.False
}

month_position_agrees_with_cells : U64, U64, Recurrence.Weekday, List(U64) -> Bool
month_position_agrees_with_cells = |year, month, week_start, days|
    match CivilDay.month_cells(year, month, week_start) {
        Err(_) => Bool.False
        Ok(cells) => List.all(days, |day| {
            date = { year: year, month: month, day: day }
            if !Recurrence.is_valid_date(date) { Bool.True }
            else { match CivilDay.month_position(date, week_start) {
                Err(_) => Bool.False
                Ok(pos) => pos.column < 7 and pos.row < 6 and match List.get(cells, pos.row * 7 + pos.column) {
                    Err(_) => Bool.False
                    Ok(cell) => cell.in_month and cell.date.year == year and cell.date.month == month and cell.date.day == day
                }
            } }
        })
    }

expect {
    years = [4.U64, 100, 400, 1582, 1900, 2000, 2024, 9996]
    months = [1.U64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    days = [1.U64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31]
    starts = [Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday,
        Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday, Recurrence.Weekday.Saturday, Recurrence.Weekday.Sunday]
    List.all(years, |year| List.all(months, |month| List.all(starts, |week_start|
        month_position_agrees_with_cells(year, month, week_start, days))))
}

expect {
    sunday = Recurrence.Weekday.Sunday
    match (
        CivilDay.month_cell_at(2024, 2, sunday, { row: 0, column: 0 }),
        CivilDay.month_cell_at(2024, 2, sunday, { row: 4, column: 4 }),
        CivilDay.month_cell_at(2024, 2, sunday, { row: 4, column: 6 }),
    ) {
        (Ok(left), Ok(leap), Ok(right)) =>
            left.date.month == 1 and left.date.day == 28 and !left.in_month
            and leap.date.month == 2 and leap.date.day == 29 and leap.in_month
            and right.date.month == 3 and right.date.day == 2 and !right.in_month
        _ => Bool.False
    }
}

expect {
    monday = Recurrence.Weekday.Monday
    match (
        CivilDay.month_cell_at(2021, 2, monday, { row: 4, column: 0 }),
        CivilDay.month_cell_at(2021, 2, monday, { row: 0, column: 7 }),
        CivilDay.month_cell_at(2021, 0, monday, { row: 0, column: 0 }),
        CivilDay.month_cell_at(9999, 12, monday, { row: 0, column: 0 }),
    ) {
        (Err(InvalidPosition), Err(InvalidPosition), Err(InvalidDate), Err(Outside)) => Bool.True
        _ => Bool.False
    }
}

direct_cell_lookup_agrees_with_grid : U64, U64, Recurrence.Weekday -> Bool
direct_cell_lookup_agrees_with_grid = |year, month, first_weekday|
    match CivilDay.month_cells(year, month, first_weekday) {
        Err(_) => Bool.False
        Ok(cells) => {
            checked = List.fold(cells, { index: 0.U64, ok: Bool.True }, |acc, expected| {
                position = { row: acc.index / 7, column: acc.index % 7 }
                equal = match CivilDay.month_cell_at(year, month, first_weekday, position) {
                    Ok(actual) => actual.date.year == expected.date.year and actual.date.month == expected.date.month
                        and actual.date.day == expected.date.day and actual.in_month == expected.in_month
                    Err(_) => Bool.False
                }
                { index: acc.index + 1, ok: acc.ok and equal }
            })
            checked.ok and checked.index >= 28 and checked.index <= 42
        }
    }

expect {
    years = [4.U64, 100, 400, 1900, 2000, 2024]
    months = [1.U64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    starts = [Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday,
        Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday, Recurrence.Weekday.Saturday, Recurrence.Weekday.Sunday]
    List.all(years, |year| List.all(months, |month| List.all(starts, |start|
        direct_cell_lookup_agrees_with_grid(year, month, start))))
}

expect match CivilDay.next_day({ year: 2024, month: 2, day: 28 }) {
    Ok(d) => d.year == 2024 and d.month == 2 and d.day == 29
    Err(_) => Bool.False
}

expect match CivilDay.prev_day({ year: 2024, month: 3, day: 1 }) {
    Ok(d) => d.year == 2024 and d.month == 2 and d.day == 29
    Err(_) => Bool.False
}

expect match CivilDay.prev_day({ year: 1, month: 1, day: 1 }) {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect match CivilDay.next_day({ year: 9999, month: 12, day: 31 }) {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect match CivilDay.is_before({ year: 2026, month: 12, day: 21 }, { year: 2026, month: 12, day: 22 }) {
    Ok(result) => result
    Err(_) => Bool.False
}

expect match CivilDay.is_before({ year: 2026, month: 12, day: 22 }, { year: 2026, month: 12, day: 22 }) {
    Ok(result) => !result
    Err(_) => Bool.False
}

expect {
    # 2024-01-07 is Sunday; 2024-01-08 is Monday.
    sun = { year: 2024, month: 1, day: 7 }
    mon = { year: 2024, month: 1, day: 8 }
    mon_anchored = match CivilDay.is_same_week(sun, mon, Recurrence.Weekday.Monday) {
        Ok(same) => !same
        Err(_) => Bool.False
    }
    sun_anchored = match CivilDay.is_same_week(sun, mon, Recurrence.Weekday.Sunday) {
        Ok(same) => same
        Err(_) => Bool.False
    }
    mon_anchored and sun_anchored
}
