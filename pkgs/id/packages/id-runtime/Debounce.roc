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

    ## Saturating monotonic timestamp at which an armed debounce becomes due.
    deadline : State -> Try(U64, [Idle])
    deadline = |state| match state {
        State.Idle => Err(Idle)
        State.Armed(started, delay) => {
            if started > 18446744073709551615 - delay { Ok(18446744073709551615) }
            else { Ok(started + delay) }
        }
    }

    ## Immediately fire and disarm if armed, or stay idle without firing.
    flush : State -> Poll
    flush = |state| match state {
        State.Idle => { state: State.Idle, fire: Bool.False }
        State.Armed(_, _) => { state: State.Idle, fire: Bool.True }
    }

    ## Arm with `(now, delay)` only when currently idle, preserving an existing
    ## schedule so continuous input bursts still fire at a bounded cadence.
    arm_unless_armed : State, U64, U64 -> State
    arm_unless_armed = |state, now, delay| match state {
        State.Idle => State.Armed(now, delay)
        State.Armed(_, _) => state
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

expect Debounce.deadline(Debounce.idle) == Err(Idle)
expect Debounce.deadline(Debounce.arm(50, 25)) == Ok(75)
expect Debounce.deadline(Debounce.arm(18446744073709551610, 25)) == Ok(18446744073709551615)

expect {
    idle_flush = Debounce.flush(Debounce.idle)
    armed_flush = Debounce.flush(Debounce.arm(50, 25))
    !idle_flush.fire and !Debounce.is_armed(idle_flush.state)
        and armed_flush.fire and !Debounce.is_armed(armed_flush.state)
}

expect {
    first = Debounce.arm_unless_armed(Debounce.idle, 10, 30)
    second = Debounce.arm_unless_armed(first, 25, 30)
    Debounce.deadline(second) == Ok(40)
}
