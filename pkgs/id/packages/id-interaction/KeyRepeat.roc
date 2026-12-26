## Pure deterministic keyboard and D-pad auto-repeat scheduler portable across CLI, desktop, web, and Android Roc hosts.
## Models initial hold delay and steady repeat cadence with exact integer trigger counts per tick.
KeyRepeat := {}.{
    Config : {
        initial_delay_ms : U64,
        repeat_interval_ms : U64,
    }

    State : {
        held : Bool,
        repeating : Bool,
        anchor_ms : U64,
    }

    TickResult : {
        state : State,
        triggers : U64,
    }

    ## Create an auto-repeat configuration with `initial_delay_ms > 0` and `repeat_interval_ms > 0`.
    init : U64, U64 -> Try(Config, [InvalidConfig])
    init = |initial_delay_ms, repeat_interval_ms| {
        if initial_delay_ms == 0 or repeat_interval_ms == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                initial_delay_ms: initial_delay_ms,
                repeat_interval_ms: repeat_interval_ms,
            })
        }
    }

    ## Unpressed idle state.
    idle : State
    idle = {
        held: Bool.False,
        repeating: Bool.False,
        anchor_ms: 0,
    }

    ## True when the key or button is currently held down.
    is_held : State -> Bool
    is_held = |state| state.held

    ## Record a key/button press at `now_ms` (re-pressing an already held key leaves the schedule intact).
    press : State, U64 -> State
    press = |state, now_ms| {
        if state.held {
            state
        } else {
            {
                held: Bool.True,
                repeating: Bool.False,
                anchor_ms: now_ms,
            }
        }
    }

    ## Release the key/button and return to idle.
    release : State -> State
    release = |_state| idle

    ## Advance time to `now_ms`, returning the updated state and exact number of repeat triggers fired.
    tick : Config, State, U64 -> TickResult
    tick = |cfg, state, now_ms| {
        if state.held == Bool.False or now_ms < state.anchor_ms {
            { state: state, triggers: 0 }
        } else if state.repeating == Bool.False {
            elapsed = now_ms - state.anchor_ms
            if elapsed < cfg.initial_delay_ms {
                { state: state, triggers: 0 }
            } else {
                extra = elapsed - cfg.initial_delay_ms
                extra_repeats = extra // cfg.repeat_interval_ms
                total_triggers = 1 + extra_repeats
                next_anchor = state.anchor_ms + cfg.initial_delay_ms + (extra_repeats * cfg.repeat_interval_ms)
                {
                    state: {
                        held: Bool.True,
                        repeating: Bool.True,
                        anchor_ms: next_anchor,
                    },
                    triggers: total_triggers,
                }
            }
        } else {
            elapsed = now_ms - state.anchor_ms
            repeats = elapsed // cfg.repeat_interval_ms
            if repeats == 0 {
                { state: state, triggers: 0 }
            } else {
                {
                    state: {
                        held: Bool.True,
                        repeating: Bool.True,
                        anchor_ms: state.anchor_ms + (repeats * cfg.repeat_interval_ms),
                    },
                    triggers: repeats,
                }
            }
        }
    }
}

expect KeyRepeat.init(0, 50) == Err(InvalidConfig)
expect KeyRepeat.init(300, 0) == Err(InvalidConfig)
expect {
    match KeyRepeat.init(300, 50) {
        Ok(cfg) => {
            s1 = KeyRepeat.press(KeyRepeat.idle, 1000)
            s1_dup = KeyRepeat.press(s1, 1050)
            t0 = KeyRepeat.tick(cfg, s1_dup, 1299)
            t1 = KeyRepeat.tick(cfg, t0.state, 1300)
            t2 = KeyRepeat.tick(cfg, t1.state, 1349)
            t3 = KeyRepeat.tick(cfg, t2.state, 1450)
            released = KeyRepeat.release(t3.state)
            t4 = KeyRepeat.tick(cfg, released, 2000)
            KeyRepeat.is_held(s1) == Bool.True
                and s1_dup.anchor_ms == 1000
                and t0.triggers == 0
                and t1.triggers == 1
                and t1.state.repeating == Bool.True
                and t1.state.anchor_ms == 1300
                and t2.triggers == 0
                and t3.triggers == 3
                and t3.state.anchor_ms == 1450
                and KeyRepeat.is_held(released) == Bool.False
                and t4.triggers == 0
        }
        Err(_) => Bool.False
    }
}
