## Recurring windows on a supplied local civil-minute clock.
WeekWindow := {}.{
    Time := { day : U64, minute : U64 }.{
        is_eq : Time, Time -> Bool
        is_eq = |a, b| a.day == b.day and a.minute == b.minute
    }
    Window := { starts : Time, length : U64 }.{
        is_eq : Window, Window -> Bool
        is_eq = |a, b| a.starts == b.starts and a.length == b.length
    }
    Position := [Open(U64), Closed(U64), Always].{}
    Failure := [InvalidStart, InvalidLength, InvalidNow].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidStart => 0
            InvalidLength => 1
            InvalidNow => 2
        }
    }

    ## Civil-week domain constants shared across window queries and range conversions.
    minutes_per_day : U64
    minutes_per_day = 1440

    minutes_per_week : U64
    minutes_per_week = 10_080

    max_windows : U64
    max_windows = 64

    ## Report whether a local civil time lies within Monday (0)..Sunday (6) and 0..1439.
    is_valid_time : Time -> Bool
    is_valid_time = |time| valid(time)

    ## Convert a valid local civil time into its Monday-origin week minute (0..10_079).
    to_week_minute : Time -> Try(U64, [InvalidTime])
    to_week_minute = |time| {
        if valid(time) { Ok(minute_in_week(time)) }
        else { Err(InvalidTime) }
    }

    ## Convert a Monday-origin week minute (0..10_079) back into day (0..6) and minute (0..1439).
    from_week_minute : U64 -> Try(Time, [OutOfWeek])
    from_week_minute = |minute| {
        if minute >= minutes_per_week { Err(OutOfWeek) }
        else { Ok({ day: minute / minutes_per_day, minute: minute % minutes_per_day }) }
    }

    ## Report whether a resolved position is currently open (either finite Open or Always).
    is_open : Position -> Bool
    is_open = |pos| match pos {
        Position.Open(_) => Bool.True
        Position.Always => Bool.True
        Position.Closed(_) => Bool.False
    }

    ## Report whether a resolved position covers the entire repeating week with no gaps.
    is_always : Position -> Bool
    is_always = |pos| match pos {
        Position.Always => Bool.True
        _ => Bool.False
    }

    ## Monday is day zero; minutes are counted from local midnight.
    ## Countdown values are nominal civil minutes, not elapsed SI time.
    position : Window, Time -> Try(Position, Failure)
    position = |window, now| {
        if !valid(window.starts) { Err(Failure.InvalidStart) }
        else if window.length == 0 or window.length > 10_080 { Err(Failure.InvalidLength) }
        else if !valid(now) { Err(Failure.InvalidNow) }
        else if window.length == 10_080 { Ok(Position.Always) }
        else {
            current = minute_in_week(now)
            start = minute_in_week(window.starts)
            elapsed = (current + 10_080 - start) % 10_080
            if elapsed < window.length { Ok(Position.Open(window.length - elapsed)) }
            else { Ok(Position.Closed(10_080 - elapsed)) }
        }
    }
    ManyFailure := [InvalidCount, InvalidWindow(Failure), InvalidCurrent].{
        is_eq : ManyFailure, ManyFailure -> Bool
        is_eq = |a, b| match a {
            InvalidCount => match b {
                InvalidCount => Bool.True
                _ => Bool.False
            }
            InvalidWindow(left) => match b {
                InvalidWindow(right) => left == right
                _ => Bool.False
            }
            InvalidCurrent => match b {
                InvalidCurrent => Bool.True
                _ => Bool.False
            }
        }
    }

    ## Position in the union of 1–64 windows. Changes at a shared edge
    ## are evaluated only after all simultaneous opens/closes take effect.
    combined : List(Window), Time -> Try(Position, ManyFailure)
    combined = |windows, now| {
        if List.len(windows) == 0 or List.len(windows) > 64 { Err(ManyFailure.InvalidCount) }
        else if !valid(now) { Err(ManyFailure.InvalidCurrent) }
        else if List.any(windows, |window| !valid(window.starts)) { Err(ManyFailure.InvalidWindow(Failure.InvalidStart)) }
        else if List.any(windows, |window| window.length == 0 or window.length > 10_080) {
            Err(ManyFailure.InvalidWindow(Failure.InvalidLength))
        } else { Ok(at_minute(windows, minute_in_week(now))) }
    }

    ## Sum covered civil minutes in one week. Each iteration jumps across
    ## one coverage span; 64 windows supply at most 128 distinct edges.
    covered_minutes : List(Window) -> Try(U64, ManyFailure)
    covered_minutes = |windows| match combined(windows, { day: 0, minute: 0 }) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(covered_between(windows, 0, minutes_per_week))
    }

    ## Sum uncovered (closed) civil minutes in one week as the complement of covered_minutes.
    uncovered_minutes : List(Window) -> Try(U64, ManyFailure)
    uncovered_minutes = |windows| match covered_minutes(windows) {
        Err(reason) => Err(reason)
        Ok(covered) => Ok(minutes_per_week - covered)
    }

    ## Covered civil minutes for each day, in Monday-through-Sunday order.
    ## Midnight boundaries split coverage without adding or losing minutes.
    covered_by_day : List(Window) -> Try(List(U64), ManyFailure)
    covered_by_day = |windows| match combined(windows, { day: 0, minute: 0 }) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.map_with_index(List.repeat(Bool.True, 7), |_, day| {
            start = day * 1440
            covered_between(windows, start, start + 1440)
        }))
    }

    Slot := [Wait(U64), NoSlot].{}
    SlotFailure := [Window(ManyFailure), InvalidDuration].{}

    ## Find the first start in one repeating week that can fit the
    ## requested positive civil-minute length without crossing a closed gap.
    next_slot : List(Window), Time, U64 -> Try(Slot, SlotFailure)
    next_slot = |windows, now, minimum| {
        if minimum == 0 or minimum > 10_080 { Err(SlotFailure.InvalidDuration) }
        else { match combined(windows, now) {
            Err(reason) => Err(SlotFailure.Window(reason))
            Ok(_) => {
                start = minute_in_week(now)
                answer = List.fold_until(List.repeat(Bool.True, 129), (0.U64, Slot.NoSlot), |(offset, _), _| {
                    if offset >= 10_080 { Break((offset, Slot.NoSlot)) }
                    else { match at_minute(windows, (start + offset) % 10_080) {
                        Position.Always => Break((offset, Slot.Wait(offset)))
                        Position.Open(length) => if length >= minimum { Break((offset, Slot.Wait(offset))) }
                            else { Continue((offset + length, Slot.NoSlot)) }
                        Position.Closed(length) => Continue((offset + length, Slot.NoSlot))
                    } }
                })
                (_, result) = answer
                Ok(result)
            }
        } }
    }

    Interval := { start : U64, stop : U64 }.{
        is_eq : Interval, Interval -> Bool
        is_eq = |a, b| a.start == b.start and a.stop == b.stop
    }

    ## Sorted disjoint open intervals in one Monday-origin week.
    ## Split wraparound coverage at minute zero rather than using circular ranges.
    open_ranges : List(Window) -> Try(List(Interval), ManyFailure)
    open_ranges = |windows| match combined(windows, { day: 0, minute: 0 }) {
        Err(reason) => Err(reason)
        Ok(_) => {
            final = List.fold(List.repeat(Bool.True, 129), { cursor: 0.U64, ranges: [] }, |state, _| {
                if state.cursor >= 10_080 { state }
                else {
                    left = 10_080 - state.cursor
                    match at_minute(windows, state.cursor) {
                        Position.Always =>
                            { cursor: 10_080, ranges: List.append(state.ranges, { start: state.cursor, stop: 10_080 }) }
                        Position.Open(length) => {
                            stop = state.cursor + (if length < left { length } else { left })
                            { cursor: stop, ranges: List.append(state.ranges, { start: state.cursor, stop }) }
                        }
                        Position.Closed(length) =>
                            { ..state, cursor: state.cursor + (if length < left { length } else { left }) }
                    }
                }
            })
            Ok(final.ranges)
        }
    }

    ## Closed intervals in one Monday-origin week, as the complement of
    ## open_ranges. Full week coverage has no closed intervals.
    closed_ranges : List(Window) -> Try(List(Interval), ManyFailure)
    closed_ranges = |windows| match open_ranges(windows) {
        Err(reason) => Err(reason)
        Ok(open_intervals) => {
            initial : { cursor : U64, gaps : List(Interval) }
            initial = { cursor: 0, gaps: [] }
            final = List.fold(open_intervals, initial, |state, interval| {
                gaps = if state.cursor < interval.start {
                    List.append(state.gaps, { start: state.cursor, stop: interval.start })
                } else { state.gaps }
                { cursor: interval.stop, gaps }
            })
            if final.cursor < 10_080 {
                Ok(List.append(final.gaps, { start: final.cursor, stop: 10_080 }))
            } else { Ok(final.gaps) }
        }
    }

    Span := { start : U64, length : U64 }.{
        is_eq : Span, Span -> Bool
        is_eq = |a, b| a.start == b.start and a.length == b.length
    }

    ## Return the longest repeating open span, joining across Sunday
    ## midnight. Equal lengths choose the earliest start in the week.
    longest_span : List(Window) -> Try(Span, ManyFailure)
    longest_span = |windows| match open_ranges(windows) {
        Err(reason) => Err(reason)
        Ok(ranges) => Ok(longest_in_ranges(ranges))
    }

    Gap := [NoGap, ClosedSpan(Span)].{}

    ## Return the longest continuous closed span over the repeating week.
    ## Join the week boundary and choose the earliest start on ties.
    longest_gap : List(Window) -> Try(Gap, ManyFailure)
    longest_gap = |windows| match closed_ranges(windows) {
        Err(reason) => Err(reason)
        Ok(ranges) => if List.is_empty(ranges) { Ok(Gap.NoGap) }
            else { Ok(Gap.ClosedSpan(longest_in_ranges(ranges))) }
    }

    ## Advance a valid local civil time forward by `delta_minutes`, wrapping across the week boundary.
    shift_time : Time, U64 -> Try(Time, [InvalidTime])
    shift_time = |time, delta_minutes| {
        if !valid(time) { Err(InvalidTime) }
        else {
            shifted = (minute_in_week(time) + (delta_minutes % minutes_per_week)) % minutes_per_week
            Ok({ day: shifted / minutes_per_day, minute: shifted % minutes_per_day })
        }
    }

    ## Return civil minutes until the next open/closed transition, or Err(NoChange) for Always.
    minutes_until_change : Position -> Try(U64, [NoChange])
    minutes_until_change = |pos| match pos {
        Position.Open(remaining) => Ok(remaining)
        Position.Closed(remaining) => Ok(remaining)
        Position.Always => Err(NoChange)
    }

    ## Report whether the union of windows covers all 10_080 civil minutes of the week.
    is_fully_covered : List(Window) -> Try(Bool, ManyFailure)
    is_fully_covered = |windows| match uncovered_minutes(windows) {
        Err(reason) => Err(reason)
        Ok(uncovered) => Ok(uncovered == 0)
    }
}

longest_in_ranges : List(WeekWindow.Interval) -> WeekWindow.Span
longest_in_ranges = |ranges| {
    best = List.fold(ranges, { start: 0.U64, length: 0.U64 }, |current, range|
        longer_span(current, { start: range.start, length: range.stop - range.start }))
    count = List.len(ranges)
    if count < 2 { best }
    else match (List.first(ranges), List.get(ranges, count - 1)) {
        (Ok(first), Ok(last)) => if first.start == 0 and last.stop == 10_080 {
            longer_span(best, { start: last.start, length: 10_080 - last.start + first.stop })
        } else { best }
        _ => best
    }
}

longer_span : WeekWindow.Span, WeekWindow.Span -> WeekWindow.Span
longer_span = |left, right|
    if right.length > left.length or (right.length == left.length and right.start < left.start) { right } else { left }

covered_between : List(WeekWindow.Window), U64, U64 -> U64
covered_between = |windows, start, stop| {
    final = List.fold(List.repeat(Bool.True, 129), { cursor: start, total: 0.U64 }, |state, _| {
        if state.cursor >= stop { state }
        else {
            left = stop - state.cursor
            match at_minute(windows, state.cursor) {
                WeekWindow.Position.Always => { cursor: stop, total: state.total + left }
                WeekWindow.Position.Open(length) => {
                    step = if length < left { length } else { left }
                    { cursor: state.cursor + step, total: state.total + step }
                }
                WeekWindow.Position.Closed(length) => {
                    step = if length < left { length } else { left }
                    { ..state, cursor: state.cursor + step }
                }
            }
        }
    })
    final.total
}

at_minute : List(WeekWindow.Window), U64 -> WeekWindow.Position
at_minute = |windows, minute| {
    active = any_open(windows, minute)
    next = List.fold(windows, 10_081.U64, |minimum, window| {
        start = minute_in_week(window.starts)
        end = (start + window.length) % 10_080
        opening = change_at(windows, minute, start, active, minimum)
        change_at(windows, minute, end, active, opening)
    })
    if next == 10_081 { WeekWindow.Position.Always }
    else if active { WeekWindow.Position.Open(next) }
    else { WeekWindow.Position.Closed(next) }
}

valid : WeekWindow.Time -> Bool
valid = |time| time.day < 7 and time.minute < 1440

minute_in_week : WeekWindow.Time -> U64
minute_in_week = |time| time.day * 1440 + time.minute

any_open : List(WeekWindow.Window), U64 -> Bool
any_open = |windows, minute| List.any(windows, |window|
    (minute + 10_080 - minute_in_week(window.starts)) % 10_080 < window.length)

change_at : List(WeekWindow.Window), U64, U64, Bool, U64 -> U64
change_at = |windows, minute, edge, active, current_best| {
    raw = (edge + 10_080 - minute) % 10_080
    distance = if raw == 0 { 10_080 } else { raw }
    if distance < current_best and any_open(windows, edge) != active { distance }
    else { current_best }
}

expect WeekWindow.minutes_per_day == 1440
    and WeekWindow.minutes_per_week == 10_080
    and WeekWindow.max_windows == 64

expect WeekWindow.is_valid_time({ day: 0, minute: 0 })
    and WeekWindow.is_valid_time({ day: 6, minute: 1439 })
    and !WeekWindow.is_valid_time({ day: 7, minute: 0 })
    and !WeekWindow.is_valid_time({ day: 0, minute: 1440 })

expect (match WeekWindow.to_week_minute({ day: 0, minute: 0 }) { Ok(got__) => got__ == 0, _ => Bool.False })
    and (match WeekWindow.to_week_minute({ day: 6, minute: 1439 }) { Ok(got__) => got__ == 10_079, _ => Bool.False })
    and (match WeekWindow.to_week_minute({ day: 7, minute: 0 }) { Err(InvalidTime) => Bool.True, _ => Bool.False })

expect (match WeekWindow.from_week_minute(0) { Ok(got__) => got__.day == 0 and got__.minute == 0, _ => Bool.False })
    and (match WeekWindow.from_week_minute(10_079) { Ok(got__) => got__.day == 6 and got__.minute == 1439, _ => Bool.False })
    and (match WeekWindow.from_week_minute(10_080) { Err(OutOfWeek) => Bool.True, _ => Bool.False })

expect WeekWindow.is_open(WeekWindow.Position.Open(30))
    and WeekWindow.is_open(WeekWindow.Position.Always)
    and !WeekWindow.is_open(WeekWindow.Position.Closed(15))
    and WeekWindow.is_always(WeekWindow.Position.Always)
    and !WeekWindow.is_always(WeekWindow.Position.Open(30))

expect (match WeekWindow.uncovered_minutes([{ starts: { day: 0, minute: 0 }, length: 600 }]) { Ok(got__) => got__ == 9_480, _ => Bool.False })
    and (match WeekWindow.uncovered_minutes([{ starts: { day: 0, minute: 0 }, length: 10_080 }]) { Ok(got__) => got__ == 0, _ => Bool.False })
    and (match WeekWindow.uncovered_minutes([]) { Err(WeekWindow.ManyFailure.InvalidCount) => Bool.True, _ => Bool.False })

expect (match WeekWindow.shift_time({ day: 6, minute: 1430 }, 20) { Ok(got__) => got__.day == 0 and got__.minute == 10, _ => Bool.False })
    and (match WeekWindow.shift_time({ day: 7, minute: 0 }, 10) { Err(InvalidTime) => Bool.True, _ => Bool.False })

expect (match WeekWindow.minutes_until_change(WeekWindow.Position.Open(45)) { Ok(got__) => got__ == 45, _ => Bool.False })
    and (match WeekWindow.minutes_until_change(WeekWindow.Position.Closed(15)) { Ok(got__) => got__ == 15, _ => Bool.False })
    and (match WeekWindow.minutes_until_change(WeekWindow.Position.Always) { Err(NoChange) => Bool.True, _ => Bool.False })

expect (match WeekWindow.is_fully_covered([{ starts: { day: 0, minute: 0 }, length: 10_080 }]) { Ok(got__) => got__, _ => Bool.False })
    and (match WeekWindow.is_fully_covered([{ starts: { day: 0, minute: 0 }, length: 600 }]) { Ok(got__) => !got__, _ => Bool.False })
