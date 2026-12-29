## Pure deterministic pointer and touch drag hysteresis recognizer portable across desktop, web, and Android Roc hosts.
## Uses unsigned `U64` coordinates and sticky threshold latching so touch slop behaves identically across platforms.
DragThreshold := {}.{
    State : {
        anchor_x : U64,
        anchor_y : U64,
        slop : U64,
        active : Bool,
    }

    ## Start tracking a potential drag from `(anchor_x, anchor_y)` with Manhattan slop threshold `slop`.
    ## A `slop` of `0` activates immediately.
    init : U64, U64, U64 -> State
    init = |anchor_x, anchor_y, slop| {
        {
            anchor_x: anchor_x,
            anchor_y: anchor_y,
            slop: slop,
            active: slop == 0,
        }
    }

    ## Absolute difference between two unsigned coordinates without underflow.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Manhattan (`|dx| + |dy|`) distance from the anchor point.
    manhattan_distance : State, U64, U64 -> U64
    manhattan_distance = |state, x, y| abs_diff(x, state.anchor_x) + abs_diff(y, state.anchor_y)

    ## Chebyshev (`max(|dx|, |dy|)`) distance from the anchor point.
    chebyshev_distance : State, U64, U64 -> U64
    chebyshev_distance = |state, x, y| {
        dx = abs_diff(x, state.anchor_x)
        dy = abs_diff(y, state.anchor_y)
        if dx >= dy { dx } else { dy }
    }

    ## True once the drag threshold has been crossed.
    is_dragging : State -> Bool
    is_dragging = |state| state.active

    ## Advance drag recognition with pointer position `(x, y)`; once active, remains latched until `reset`.
    update : State, U64, U64 -> State
    update = |state, x, y| {
        if state.active {
            state
        } else if manhattan_distance(state, x, y) >= state.slop {
            {
                anchor_x: state.anchor_x,
                anchor_y: state.anchor_y,
                slop: state.slop,
                active: Bool.True,
            }
        } else {
            state
        }
    }

    ## Reset to a new anchor point while preserving `slop`.
    reset : State, U64, U64 -> State
    reset = |state, anchor_x, anchor_y| init(anchor_x, anchor_y, state.slop)
}

expect DragThreshold.abs_diff(100, 96) == 4
expect DragThreshold.abs_diff(96, 100) == 4
expect DragThreshold.is_dragging(DragThreshold.init(100, 200, 0)) == Bool.True
expect {
    s0 = DragThreshold.init(100, 200, 8)
    s1 = DragThreshold.update(s0, 104, 197)
    s2 = DragThreshold.update(s1, 105, 197)
    s3 = DragThreshold.update(s2, 100, 200)
    s4 = DragThreshold.reset(s3, 50, 60)
    DragThreshold.manhattan_distance(s0, 104, 197) == 7
        and DragThreshold.chebyshev_distance(s0, 104, 197) == 4
        and DragThreshold.is_dragging(s0) == Bool.False
        and DragThreshold.is_dragging(s1) == Bool.False
        and DragThreshold.is_dragging(s2) == Bool.True
        and DragThreshold.is_dragging(s3) == Bool.True
        and DragThreshold.is_dragging(s4) == Bool.False
        and s4.anchor_x == 50
        and s4.anchor_y == 60
        and s4.slop == 8
}
