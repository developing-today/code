## Track held buttons and latch presses and releases until the next simulation tick.
Controls := {}.{
    State := { held : U64, pressed : U64, released : U64 }.{}
    Axis := { x : I64, y : I64 }.{}

    left : U64
    left = 1
    right : U64
    right = 2
    up : U64
    up = 4
    down : U64
    down = 8
    primary : U64
    primary = 16
    secondary : U64
    secondary = 32
    auxiliary : U64
    auxiliary = 64
    menu : U64
    menu = 128

    initial : State
    initial = { held: 0, pressed: 0, released: 0 }

    valid : U64 -> Bool
    valid = |mask| mask < 256

    ## Query one button. Unknown or combined button identifiers never match.
    is_down : U64, U64 -> Bool
    is_down = |mask, bit| {
        if valid(mask) and is_button(bit) { present(mask, bit) }
        else { Bool.False }
    }

    ## Screen coordinates. Opposing directions cancel on each axis independently.
    axis : U64 -> Axis
    axis = |mask| {
        x: direction(is_down(mask, left), is_down(mask, right)),
        y: direction(is_down(mask, up), is_down(mask, down)),
    }

    ## A complete new mask replaces held. An invalid sample leaves all input unchanged.
    sample : State, U64 -> State
    sample = |state, mask| {
        if !valid(mask) or mask == state.held { state }
        else if !valid(state.held) or !valid(state.pressed) or !valid(state.released) { state }
        else { edges(state, mask, 1) }
    }

    ## Event adapters may deliver repeated key-down notifications.
    press : State, U64 -> State
    press = |state, bit| {
        if !valid(state.held) or !is_button(bit) { state }
        else if present(state.held, bit) { state }
        else { sample(state, state.held + bit) }
    }

    release : State, U64 -> State
    release = |state, bit| {
        if !is_down(state.held, bit) { state }
        else { sample(state, state.held - bit) }
    }

    ## Clear edges after a simulated tick, even when rendering once for several ticks.
    consume : State -> State
    consume = |state| { held: state.held, pressed: 0, released: 0 }

    ## On blur, cancellation or peer loss, release held buttons and discard pending presses.
    blur : State -> State
    blur = |state| {
        cleared = sample(state, 0)
        { held: 0, pressed: 0, released: cleared.released }
    }

    ## Query whether a single button transitioned to pressed since the last consume.
    was_pressed : State, U64 -> Bool
    was_pressed = |state, bit| is_down(state.pressed, bit)

    ## Query whether a single button transitioned to released since the last consume.
    was_released : State, U64 -> Bool
    was_released = |state, bit| is_down(state.released, bit)

    ## Return true when a valid button mask has at least one button held.
    any_down : U64 -> Bool
    any_down = |mask| valid(mask) and mask != 0

    ## Return true when either pressed or released edges are latched for the next tick.
    has_edges : State -> Bool
    has_edges = |state| (valid(state.pressed) and state.pressed != 0) or (valid(state.released) and state.released != 0)

    ## Return true when no buttons are held and no edges are pending.
    is_idle : State -> Bool
    is_idle = |state| state.held == 0 and state.pressed == 0 and state.released == 0
}

direction : Bool, Bool -> I64
direction = |negative, positive| {
    if negative == positive { 0 } else if positive { 1 } else { -1 }
}

is_button : U64 -> Bool
is_button = |bit| {
    bit == 1 or bit == 2 or bit == 4 or bit == 8 or bit == 16 or bit == 32 or bit == 64 or bit == 128
}

present : U64, U64 -> Bool
present = |mask, bit| (mask / bit) % 2 == 1

# Add a bit at most once. A quick tap between ticks leaves both edges set.
edges : Controls.State, U64, U64 -> Controls.State
edges = |state, mask, bit| {
    if bit > 128 {
        { ..state, held: mask }
    } else {
        was = present(state.held, bit)
        now = present(mask, bit)
        next = if was == now { state }
        else if now {
            if present(state.pressed, bit) { state }
            else { { ..state, pressed: state.pressed + bit } }
        } else {
            if present(state.released, bit) { state }
            else { { ..state, released: state.released + bit } }
        }
        edges(next, mask, bit * 2)
    }
}

expect Controls.is_idle(Controls.initial) and
    !Controls.has_edges(Controls.initial) and
    !Controls.any_down(0) and
    !Controls.any_down(256) and
    Controls.any_down(Controls.primary)

expect {
    pressed = Controls.press(Controls.initial, Controls.primary)
    tapped = Controls.release(pressed, Controls.primary)
    consumed = Controls.consume(tapped)
    blurred = Controls.blur(Controls.press(Controls.initial, Controls.up))
    Controls.was_pressed(tapped, Controls.primary) and
        Controls.was_released(tapped, Controls.primary) and
        Controls.has_edges(tapped) and
        !Controls.is_idle(tapped) and
        Controls.is_idle(consumed) and
        !Controls.was_pressed(blurred, Controls.up) and
        Controls.was_released(blurred, Controls.up)
}
