## Coalesce bursts into a single trailing-edge action using a host-supplied monotonic clock.
Debounce := {}.{
    State := [Idle, Armed(U64, U64)].{}
    Poll := { state : State, fire : Bool }.{}

    ## Initial disarmed debounce state.
    idle : State
    idle = State.Idle

    ## Replace any earlier schedule. The caller keeps the latest input in its model.
    arm : U64, U64 -> State
    arm = |now, delay| State.Armed(now, delay)

    ## Cancel any pending debounce schedule without firing.
    cancel : State -> State
    cancel = |_| State.Idle

    ## True when a trailing-edge timer is currently armed.
    is_armed : State -> Bool
    is_armed = |state| match state {
        State.Idle => Bool.False
        State.Armed(_, _) => Bool.True
    }

    ## Non-mutating check matching `poll`: true when armed and the delay has elapsed.
    is_due : State, U64 -> Bool
    is_due = |state, now| match state {
        State.Idle => Bool.False
        State.Armed(started, delay) => now >= started and now - started >= delay
    }

    ## An early or old callback cannot release a newer action prematurely.
    poll : State, U64 -> Poll
    poll = |state, now| match state {
        State.Idle => { state, fire: Bool.False }
        State.Armed(started, delay) => {
            if now < started { { state, fire: Bool.False } }
            else if now - started < delay { { state, fire: Bool.False } }
            else { { state: State.Idle, fire: Bool.True } }
        }
    }

    ## Remaining time for hosts that use one-shot timers instead of polling.
    remaining : State, U64 -> [Idle, In(U64)]
    remaining = |state, now| match state {
        State.Idle => Idle
        State.Armed(started, delay) => {
            elapsed = if now < started { 0 } else { now - started }
            if elapsed >= delay { In(0) } else { In(delay - elapsed) }
        }
    }
}

expect !Debounce.is_armed(Debounce.idle) and !Debounce.is_due(Debounce.idle, 100)

expect {
    armed = Debounce.arm(50, 25)
    cancelled = Debounce.cancel(armed)
    Debounce.is_armed(armed)
        and !Debounce.is_due(armed, 40)
        and !Debounce.is_due(armed, 74)
        and Debounce.is_due(armed, 75)
        and !Debounce.is_armed(cancelled)
        and !Debounce.is_due(cancelled, 100)
}

expect {
    armed = Debounce.arm(50, 25)
    before = Debounce.poll(armed, 74)
    at = Debounce.poll(before.state, 75)
    after = Debounce.poll(at.state, 90)
    !before.fire and at.fire and !after.fire and !Debounce.is_armed(at.state)
}
