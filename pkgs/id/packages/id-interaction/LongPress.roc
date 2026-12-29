## Pure deterministic pointer and touch long-press recognizer portable across desktop, web, and Android Roc hosts.
## Pairs an explicit `hold_ms` duration with Manhattan movement slop cancellation so hold gestures behave identically across targets.
LongPress := {}.{
    Status : [Armed, Triggered, Cancelled]

    State : {
        anchor_x : U64,
        anchor_y : U64,
        started_at_ms : U64,
        hold_ms : U64,
        max_slop : U64,
        status : Status,
    }

    ## Arm a long-press gesture at `(anchor_x, anchor_y)` starting at `started_at_ms` with `hold_ms > 0`.
    init : U64, U64, U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |anchor_x, anchor_y, started_at_ms, hold_ms, max_slop| {
        if hold_ms == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                anchor_x: anchor_x,
                anchor_y: anchor_y,
                started_at_ms: started_at_ms,
                hold_ms: hold_ms,
                max_slop: max_slop,
                status: Armed,
            })
        }
    }

    ## Absolute difference between two unsigned coordinates without underflow.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Manhattan (`|dx| + |dy|`) travel distance from the initial anchor.
    manhattan_distance : State, U64, U64 -> U64
    manhattan_distance = |state, x, y| abs_diff(x, state.anchor_x) + abs_diff(y, state.anchor_y)

    ## True once the hold duration elapsed while armed.
    is_triggered : State -> Bool
    is_triggered = |state| state.status == Triggered

    ## True if movement exceeded `max_slop` or `cancel` was called before triggering.
    is_cancelled : State -> Bool
    is_cancelled = |state| state.status == Cancelled

    ## Milliseconds remaining before the long press triggers (`0` once due, triggered, or cancelled).
    remaining_ms : State, U64 -> U64
    remaining_ms = |state, now_ms| {
        if state.status != Armed {
            0
        } else {
            due = state.started_at_ms + state.hold_ms
            if now_ms >= due { 0 } else { due - now_ms }
        }
    }

    ## Update pointer position `(x, y)`; cancels an armed press if travel exceeds `max_slop`.
    move : State, U64, U64 -> State
    move = |state, x, y| {
        if state.status != Armed {
            state
        } else if manhattan_distance(state, x, y) > state.max_slop {
            {
                anchor_x: state.anchor_x,
                anchor_y: state.anchor_y,
                started_at_ms: state.started_at_ms,
                hold_ms: state.hold_ms,
                max_slop: state.max_slop,
                status: Cancelled,
            }
        } else {
            state
        }
    }

    ## Advance clock to `now_ms`; latches `Triggered` once `started_at_ms + hold_ms` is reached while armed.
    tick : State, U64 -> State
    tick = |state, now_ms| {
        if state.status != Armed {
            state
        } else if now_ms >= state.started_at_ms + state.hold_ms {
            {
                anchor_x: state.anchor_x,
                anchor_y: state.anchor_y,
                started_at_ms: state.started_at_ms,
                hold_ms: state.hold_ms,
                max_slop: state.max_slop,
                status: Triggered,
            }
        } else {
            state
        }
    }

    ## Explicitly cancel an armed press (no-op once already triggered or cancelled).
    cancel : State -> State
    cancel = |state| {
        if state.status == Armed {
            {
                anchor_x: state.anchor_x,
                anchor_y: state.anchor_y,
                started_at_ms: state.started_at_ms,
                hold_ms: state.hold_ms,
                max_slop: state.max_slop,
                status: Cancelled,
            }
        } else {
            state
        }
    }
}

expect LongPress.init(100, 200, 1_000, 0, 8) == Err(InvalidConfig)
expect {
    match LongPress.init(100, 200, 1_000, 500, 8) {
        Ok(p0) => {
            p1 = LongPress.move(p0, 104, 204)
            p2 = LongPress.tick(p1, 1_499)
            p3 = LongPress.tick(p2, 1_500)
            p4 = LongPress.cancel(p3)
            moved_too_far = LongPress.move(p0, 105, 204)
            after_late_tick = LongPress.tick(moved_too_far, 2_000)
            LongPress.manhattan_distance(p0, 104, 204) == 8
                and LongPress.remaining_ms(p1, 1_499) == 1
                and LongPress.is_triggered(p2) == Bool.False
                and LongPress.is_triggered(p3) == Bool.True
                and LongPress.remaining_ms(p3, 1_500) == 0
                and LongPress.is_triggered(p4) == Bool.True
                and LongPress.is_cancelled(moved_too_far) == Bool.True
                and LongPress.is_cancelled(after_late_tick) == Bool.True
        }
        Err(_) => Bool.False
    }
}
