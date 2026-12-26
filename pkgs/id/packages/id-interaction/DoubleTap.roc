## Pure deterministic pointer and touch double-tap recognizer portable across desktop, web, and Android Roc hosts.
## Pairs an explicit `max_gap_ms` window with Manhattan `max_slop` proximity so double-tap gestures behave identically across targets.
DoubleTap := {}.{
    Status : [Idle, Armed, Triggered]

    State : {
        max_gap_ms : U64,
        max_slop : U64,
        anchor_x : U64,
        anchor_y : U64,
        last_tap_ms : U64,
        status : Status,
    }

    ## Create a double-tap recognizer with `max_gap_ms > 0` and Manhattan proximity limit `max_slop`.
    init : U64, U64 -> Try(State, [InvalidConfig])
    init = |max_gap_ms, max_slop| {
        if max_gap_ms == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                max_gap_ms: max_gap_ms,
                max_slop: max_slop,
                anchor_x: 0,
                anchor_y: 0,
                last_tap_ms: 0,
                status: Idle,
            })
        }
    }

    ## Absolute difference between two unsigned coordinates without underflow.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Manhattan (`|dx| + |dy|`) distance from the armed tap anchor.
    manhattan_distance : State, U64, U64 -> U64
    manhattan_distance = |state, x, y| abs_diff(x, state.anchor_x) + abs_diff(y, state.anchor_y)

    ## True when a first tap is armed and awaiting a qualifying second tap.
    is_armed : State -> Bool
    is_armed = |state| state.status == Armed

    ## True when the most recent tap completed a qualifying double-tap.
    is_triggered : State -> Bool
    is_triggered = |state| state.status == Triggered

    ## Reset recognizer back to `Idle` while preserving `max_gap_ms` and `max_slop`.
    reset : State -> State
    reset = |state| {
        {
            max_gap_ms: state.max_gap_ms,
            max_slop: state.max_slop,
            anchor_x: 0,
            anchor_y: 0,
            last_tap_ms: 0,
            status: Idle,
        }
    }

    ## Record a tap at `(x, y)` and timestamp `now_ms`.
    ## Triggers if already `Armed` within `max_gap_ms` and `max_slop`; otherwise re-arms at the new tap.
    tap : State, U64, U64, U64 -> State
    tap = |state, x, y, now_ms| {
        within_time = now_ms >= state.last_tap_ms and (now_ms - state.last_tap_ms) <= state.max_gap_ms
        within_slop = manhattan_distance(state, x, y) <= state.max_slop
        if state.status == Armed and within_time and within_slop {
            {
                max_gap_ms: state.max_gap_ms,
                max_slop: state.max_slop,
                anchor_x: x,
                anchor_y: y,
                last_tap_ms: now_ms,
                status: Triggered,
            }
        } else {
            {
                max_gap_ms: state.max_gap_ms,
                max_slop: state.max_slop,
                anchor_x: x,
                anchor_y: y,
                last_tap_ms: now_ms,
                status: Armed,
            }
        }
    }
}

expect DoubleTap.init(0, 12) == Err(InvalidConfig)
expect {
    match DoubleTap.init(300, 12) {
        Ok(d0) => {
            d1 = DoubleTap.tap(d0, 100, 200, 1_000)
            too_late = DoubleTap.tap(d1, 100, 200, 1_301)
            too_far = DoubleTap.tap(d1, 110, 203, 1_200)
            hit = DoubleTap.tap(d1, 106, 206, 1_300)
            after_hit = DoubleTap.tap(hit, 106, 206, 1_350)
            cleared = DoubleTap.reset(hit)
            DoubleTap.is_armed(d1) == Bool.True
                and DoubleTap.is_triggered(too_late) == Bool.False
                and DoubleTap.is_armed(too_late) == Bool.True
                and DoubleTap.is_triggered(too_far) == Bool.False
                and DoubleTap.is_armed(too_far) == Bool.True
                and DoubleTap.is_triggered(hit) == Bool.True
                and DoubleTap.is_armed(after_hit) == Bool.True
                and DoubleTap.is_armed(cleared) == Bool.False
                and DoubleTap.is_triggered(cleared) == Bool.False
        }
        Err(_) => Bool.False
    }
}
