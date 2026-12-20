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
