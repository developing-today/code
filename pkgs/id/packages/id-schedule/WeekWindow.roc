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
        } else {
            minute = minute_in_week(now)
            active = any_open(windows, minute)
            next = List.fold(windows, 10_081.U64, |minimum, window| {
                start = minute_in_week(window.starts)
                end = (start + window.length) % 10_080
                opening = change_at(windows, minute, start, active, minimum)
                change_at(windows, minute, end, active, opening)
            })
            if next == 10_081 { Ok(Position.Always) }
            else if active { Ok(Position.Open(next)) }
            else { Ok(Position.Closed(next)) }
        }
    }

    ## Convenience predicate for whether a single window is open at now.
    is_open : Window, Time -> Try(Bool, Failure)
    is_open = |window, now| match position(window, now) {
        Ok(Position.Open(_)) => Ok(Bool.True)
        Ok(Position.Always) => Ok(Bool.True)
        Ok(Position.Closed(_)) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## Convenience predicate for whether any window in a validated list is open at now.
    any_is_open : List(Window), Time -> Try(Bool, ManyFailure)
    any_is_open = |windows, now| match combined(windows, now) {
        Ok(Position.Open(_)) => Ok(Bool.True)
        Ok(Position.Always) => Ok(Bool.True)
        Ok(Position.Closed(_)) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## Advance a valid civil-week Time forward by minutes modulo one week (10,080 minutes).
    advance : Time, U64 -> Try(Time, Failure)
    advance = |time, minutes| {
        if !valid(time) { Err(Failure.InvalidNow) }
        else {
            total = (minute_in_week(time) + (minutes % 10_080)) % 10_080
            Ok({ day: total / 1440, minute: total % 1440 })
        }
    }

    ## Return the civil-week closing boundary Time for a valid window.
    window_end : Window -> Try(Time, Failure)
    window_end = |window| {
        if !valid(window.starts) { Err(Failure.InvalidStart) }
        else if window.length == 0 or window.length > 10_080 { Err(Failure.InvalidLength) }
        else { advance(window.starts, window.length) }
    }

    ## Exact union duration in civil minutes (0..10,080) across 1–64 validated windows.
    total_open_minutes : List(Window) -> Try(U64, ManyFailure)
    total_open_minutes = |windows| {
        if List.len(windows) == 0 or List.len(windows) > 64 { Err(ManyFailure.InvalidCount) }
        else if List.any(windows, |window| !valid(window.starts)) { Err(ManyFailure.InvalidWindow(Failure.InvalidStart)) }
        else if List.any(windows, |window| window.length == 0 or window.length > 10_080) {
            Err(ManyFailure.InvalidWindow(Failure.InvalidLength))
        } else {
            spans = sort_spans(expand_spans(windows))
            Ok(merge_span_sum(spans, 0, Bool.False, 0, 0, 0))
        }
    }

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

Span : { start : U64, end : U64 }

expand_spans : List(WeekWindow.Window) -> List(Span)
expand_spans = |windows| List.fold(windows, [], |acc, window| {
    if window.length == 10_080 {
        List.append(acc, { start: 0, end: 10_080 })
    } else {
        s = minute_in_week(window.starts)
        e = s + window.length
        if e <= 10_080 {
            List.append(acc, { start: s, end: e })
        } else {
            List.concat(acc, [{ start: s, end: 10_080 }, { start: 0, end: e - 10_080 }])
        }
    }
})

sort_spans : List(Span) -> List(Span)
sort_spans = |spans| List.fold(spans, [], |sorted, span| insert_span(sorted, span, 0, List.len(sorted)))

insert_span : List(Span), Span, U64, U64 -> List(Span)
insert_span = |sorted, span, idx, n| {
    if idx >= n {
        List.append(sorted, span)
    } else {
        head = List.get(sorted, idx) ?? span
        if span.start < head.start or (span.start == head.start and span.end < head.end) {
            List.concat(List.take_first(sorted, idx), List.concat([span], List.drop_first(sorted, idx)))
        } else {
            insert_span(sorted, span, idx + 1, n)
        }
    }
}

merge_span_sum : List(Span), U64, Bool, U64, U64, U64 -> U64
merge_span_sum = |spans, idx, has_cur, cur_start, cur_end, total| {
    if idx >= List.len(spans) {
        if has_cur { total + (cur_end - cur_start) } else { total }
    } else {
        span = List.get(spans, idx) ?? { start: 0, end: 0 }
        if !has_cur {
            merge_span_sum(spans, idx + 1, Bool.True, span.start, span.end, total)
        } else if span.start <= cur_end {
            next_end = if span.end > cur_end { span.end } else { cur_end }
            merge_span_sum(spans, idx + 1, Bool.True, cur_start, next_end, total)
        } else {
            merge_span_sum(spans, idx + 1, Bool.True, span.start, span.end, total + (cur_end - cur_start))
        }
    }
}
