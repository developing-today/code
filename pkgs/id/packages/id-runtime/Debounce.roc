## Coalesce bursts into a single trailing-edge action using a host-supplied monotonic clock.
Debounce := {}.{
    State := [Idle, Armed(U64, U64)].{}
    Poll := { state : State, fire : Bool }.{}

    ## Replace any earlier schedule. The caller keeps the latest input in its model.
    arm : U64, U64 -> State
    arm = |now, delay| State.Armed(now, delay)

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
