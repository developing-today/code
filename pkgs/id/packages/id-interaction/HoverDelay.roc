## Pure deterministic tooltip and popover hover open/close delay state machine portable across CLI, desktop, web, and Android Roc hosts.
## Prevents hover flicker by debouncing pointer enter/leave transitions with bounded open and close delays.
HoverDelay := {}.{
    Config : {
        open_delay_ms : U64,
        close_delay_ms : U64,
    }

    Phase : [Hidden, PendingOpen, Visible, PendingClose]

    State : {
        phase : Phase,
        entered_phase_ms : U64,
    }

    max_delay_ms : U64
    max_delay_ms = 60000

    ## Create a hover delay configuration (`0..=60000` ms for open and close; `0` means immediate transition).
    init : U64, U64 -> Try(Config, [InvalidDelay])
    init = |open_delay_ms, close_delay_ms| {
        if open_delay_ms > max_delay_ms or close_delay_ms > max_delay_ms {
            Err(InvalidDelay)
        } else {
            Ok({
                open_delay_ms: open_delay_ms,
                close_delay_ms: close_delay_ms,
            })
        }
    }

    ## Initial hidden hover state.
    idle : State
    idle = {
        phase: Hidden,
        entered_phase_ms: 0,
    }

    ## True when the overlay should currently be rendered (`Visible` or `PendingClose`).
    is_visible : State -> Bool
    is_visible = |state| {
        match state.phase {
            Visible => Bool.True
            PendingClose => Bool.True
            Hidden => Bool.False
            PendingOpen => Bool.False
        }
    }

    ## True when waiting for `open_delay_ms` to elapse before showing.
    is_pending_open : State -> Bool
    is_pending_open = |state| {
        match state.phase {
            PendingOpen => Bool.True
            _ => Bool.False
        }
    }

    ## True when waiting for `close_delay_ms` to elapse before hiding.
    is_pending_close : State -> Bool
    is_pending_close = |state| {
        match state.phase {
            PendingClose => Bool.True
            _ => Bool.False
        }
    }

    ## Handle pointer entering the target or overlay at `now_ms`.
    pointer_enter : Config, State, U64 -> State
    pointer_enter = |cfg, state, now_ms| {
        match state.phase {
            Hidden => {
                if cfg.open_delay_ms == 0 {
                    { phase: Visible, entered_phase_ms: now_ms }
                } else {
                    { phase: PendingOpen, entered_phase_ms: now_ms }
                }
            }
            PendingClose => { phase: Visible, entered_phase_ms: now_ms }
            PendingOpen => state
            Visible => state
        }
    }

    ## Handle pointer leaving the target and overlay at `now_ms`.
    pointer_leave : Config, State, U64 -> State
    pointer_leave = |cfg, state, now_ms| {
        match state.phase {
            Visible => {
                if cfg.close_delay_ms == 0 {
                    { phase: Hidden, entered_phase_ms: now_ms }
                } else {
                    { phase: PendingClose, entered_phase_ms: now_ms }
                }
            }
            PendingOpen => { phase: Hidden, entered_phase_ms: now_ms }
            PendingClose => state
            Hidden => state
        }
    }

    ## Advance time to `now_ms`, promoting pending open/close transitions once their delay elapses.
    tick : Config, State, U64 -> State
    tick = |cfg, state, now_ms| {
        elapsed = if now_ms >= state.entered_phase_ms { now_ms - state.entered_phase_ms } else { 0 }
        match state.phase {
            PendingOpen => {
                if elapsed >= cfg.open_delay_ms {
                    { phase: Visible, entered_phase_ms: now_ms }
                } else {
                    state
                }
            }
            PendingClose => {
                if elapsed >= cfg.close_delay_ms {
                    { phase: Hidden, entered_phase_ms: now_ms }
                } else {
                    state
                }
            }
            Hidden => state
            Visible => state
        }
    }

    ## Immediately hide the overlay (for example on Escape key or focus loss).
    dismiss : State, U64 -> State
    dismiss = |_state, now_ms| { phase: Hidden, entered_phase_ms: now_ms }
}

expect HoverDelay.init(60001, 100) == Err(InvalidDelay)
expect HoverDelay.init(100, 60001) == Err(InvalidDelay)
expect HoverDelay.is_visible(HoverDelay.idle) == Bool.False
expect {
    match HoverDelay.init(300, 150) {
        Ok(cfg) => {
            s1 = HoverDelay.pointer_enter(cfg, HoverDelay.idle, 1000)
            s2 = HoverDelay.tick(cfg, s1, 1299)
            s3 = HoverDelay.tick(cfg, s2, 1300)
            s4 = HoverDelay.pointer_leave(cfg, s3, 2000)
            s5 = HoverDelay.pointer_enter(cfg, s4, 2100) # cancels pending close
            s6 = HoverDelay.pointer_leave(cfg, s5, 3000)
            s7 = HoverDelay.tick(cfg, s6, 3150)
            s8 = HoverDelay.pointer_leave(cfg, HoverDelay.pointer_enter(cfg, HoverDelay.idle, 4000), 4050)
            HoverDelay.is_pending_open(s1) == Bool.True
                and HoverDelay.is_visible(s2) == Bool.False
                and HoverDelay.is_visible(s3) == Bool.True
                and HoverDelay.is_pending_close(s4) == Bool.True
                and HoverDelay.is_visible(s4) == Bool.True
                and HoverDelay.is_visible(s5) == Bool.True
                and HoverDelay.is_pending_close(s5) == Bool.False
                and HoverDelay.is_visible(s7) == Bool.False
                and HoverDelay.is_visible(s8) == Bool.False
                and HoverDelay.is_pending_open(s8) == Bool.False
        }
        Err(_) => Bool.False
    }
}
expect {
    match HoverDelay.init(0, 0) {
        Ok(instant) => {
            shown = HoverDelay.pointer_enter(instant, HoverDelay.idle, 50)
            hidden = HoverDelay.pointer_leave(instant, shown, 60)
            dismissed = HoverDelay.dismiss(shown, 70)
            HoverDelay.is_visible(shown) == Bool.True
                and HoverDelay.is_visible(hidden) == Bool.False
                and HoverDelay.is_visible(dismissed) == Bool.False
        }
        Err(_) => Bool.False
    }
}
