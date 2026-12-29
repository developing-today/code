## Pure deterministic integer-math momentum scroll step integrator portable across desktop, web, Android, and terminal Roc hosts.
## Advances scroll position with directional velocity, linear deceleration friction, and clamped bounds without float drift.
KineticScroll := {}.{
    Direction : [Forward, Backward]

    State : {
        position : U64,
        max_position : U64,
        speed : U64,
        direction : Direction,
        friction : U64,
    }

    ## Create a scroll state with `position <= max_position` and `friction > 0`.
    init : U64, U64, U64 -> Try(State, [InvalidScroll])
    init = |position, max_position, friction| {
        if position > max_position or friction == 0 {
            Err(InvalidScroll)
        } else {
            Ok({
                position: position,
                max_position: max_position,
                speed: 0,
                direction: Forward,
                friction: friction,
            })
        }
    }

    ## True when scroll momentum has settled to zero.
    is_resting : State -> Bool
    is_resting = |state| state.speed == 0

    ## Apply an initial fling impulse in `direction` at `speed` units per step.
    fling : State, Direction, U64 -> State
    fling = |state, direction, speed| {
        {
            position: state.position,
            max_position: state.max_position,
            speed: speed,
            direction: direction,
            friction: state.friction,
        }
    }

    ## Immediately halt momentum at the current position.
    stop : State -> State
    stop = |state| {
        {
            position: state.position,
            max_position: state.max_position,
            speed: 0,
            direction: state.direction,
            friction: state.friction,
        }
    }

    ## Advance one discrete tick: move by `speed`, clamp at `[0, max_position]`, and decelerate by `friction`.
    step : State -> State
    step = |state| {
        if state.speed == 0 {
            state
        } else {
            match state.direction {
                Forward => {
                    next_pos = if state.position + state.speed >= state.max_position {
                        state.max_position
                    } else {
                        state.position + state.speed
                    }
                    hit_edge = next_pos >= state.max_position
                    next_speed = if hit_edge or state.speed <= state.friction {
                        0
                    } else {
                        state.speed - state.friction
                    }
                    {
                        position: next_pos,
                        max_position: state.max_position,
                        speed: next_speed,
                        direction: Forward,
                        friction: state.friction,
                    }
                }
                Backward => {
                    next_pos = if state.speed >= state.position {
                        0
                    } else {
                        state.position - state.speed
                    }
                    hit_edge = next_pos == 0
                    next_speed = if hit_edge or state.speed <= state.friction {
                        0
                    } else {
                        state.speed - state.friction
                    }
                    {
                        position: next_pos,
                        max_position: state.max_position,
                        speed: next_speed,
                        direction: Backward,
                        friction: state.friction,
                    }
                }
            }
        }
    }
}

expect KineticScroll.init(110, 100, 5) == Err(InvalidScroll)
expect KineticScroll.init(10, 100, 0) == Err(InvalidScroll)
expect {
    match KineticScroll.init(10, 100, 15) {
        Ok(s0) => {
            f0 = KineticScroll.fling(s0, Forward, 35)
            f1 = KineticScroll.step(f0)
            f2 = KineticScroll.step(f1)
            f3 = KineticScroll.step(f2)
            back0 = KineticScroll.fling(f3, Backward, 120)
            back1 = KineticScroll.step(back0)
            halted = KineticScroll.stop(f1)
            KineticScroll.is_resting(s0) == Bool.True
                and f1.position == 45
                and f1.speed == 20
                and f2.position == 65
                and f2.speed == 5
                and f3.position == 70
                and f3.speed == 0
                and KineticScroll.is_resting(f3) == Bool.True
                and back1.position == 0
                and back1.speed == 0
                and KineticScroll.is_resting(halted) == Bool.True
        }
        Err(_) => Bool.False
    }
}
