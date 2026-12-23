## Recurring windows on a supplied local civil-minute clock.
WeekWindow := {}.{
    Time := { day : U64, minute : U64 }.{}
    Window := { starts : Time, length : U64 }.{}
    Position := [Open(U64), Closed(U64), Always].{}
    Failure := [InvalidStart, InvalidLength, InvalidNow].{}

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
    ManyFailure := [InvalidCount, InvalidWindow(Failure), InvalidCurrent].{}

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
        Ok(_) => Ok(covered_between(windows, 0, 10_080))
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

    Range := { start : U64, stop : U64 }.{}

    ## Sorted disjoint open intervals in one Monday-origin week.
    ## Split wraparound coverage at minute zero rather than using circular ranges.
    open_ranges : List(Window) -> Try(List(Range), ManyFailure)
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
    closed_ranges : List(Window) -> Try(List(Range), ManyFailure)
    closed_ranges = |windows| match open_ranges(windows) {
        Err(reason) => Err(reason)
        Ok(open_intervals) => {
            initial : { cursor : U64, gaps : List(Range) }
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

    Span := { start : U64, length : U64 }.{}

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
}

longest_in_ranges : List(WeekWindow.Range) -> WeekWindow.Span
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
