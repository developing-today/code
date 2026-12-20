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
}

valid : WeekWindow.Time -> Bool
valid = |time| time.day < 7 and time.minute < 1440

minute_in_week : WeekWindow.Time -> U64
minute_in_week = |time| time.day * 1440 + time.minute
