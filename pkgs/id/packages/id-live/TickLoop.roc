import Seed

## Deterministic id.run/v1 lifecycle state machine distinguishing play from next_tick.
TickLoop := {}.{
    RunMode : [Playing, Paused, Ended]
    StepMode : [Init, Play, NextTick]

    State : {
        run_mode : RunMode,
        last_step_mode : StepMode,
        tick : U64,
        seq : U64,
        round : U64,
        rev : U64,
        seed : Seed.State,
        next_tick_assisted : Bool,
        adjusted : Bool,
        offline : Bool,
    }

    ## Start a new run at round 1, tick 0, in Playing mode.
    start : U64, Bool -> State
    start = |seed_u64, offline| {
        run_mode: Playing,
        last_step_mode: Init,
        tick: 0,
        seq: 0,
        round: 1,
        rev: 0,
        seed: Seed.from_u64(seed_u64),
        next_tick_assisted: Bool.False,
        adjusted: Bool.False,
        offline,
    }

    ## Pause an active run. Refuses if already paused or ended.
    pause : State -> Try(State, [AlreadyPaused, AlreadyEnded])
    pause = |state| match state.run_mode {
        Playing => Ok({ ..state, run_mode: Paused, seq: state.seq + 1 })
        Paused => Err(AlreadyPaused)
        Ended => Err(AlreadyEnded)
    }

    ## Resume a paused run into Playing mode. Refuses if already playing or ended.
    resume : State -> Try(State, [NotPaused, AlreadyEnded])
    resume = |state| match state.run_mode {
        Paused => Ok({ ..state, run_mode: Playing, seq: state.seq + 1 })
        Playing => Err(NotPaused)
        Ended => Err(AlreadyEnded)
    }

    ## Advance one continuous play tick. Strictly requires Playing mode.
    step_play : State -> Try(State, [WrongRunMode])
    step_play = |state| match state.run_mode {
        Playing => Ok({
            ..state,
            tick: state.tick + 1,
            seq: state.seq + 1,
            last_step_mode: Play,
        })
        _ => Err(WrongRunMode)
    }

    ## Advance one single-step debugging tick. Requires Paused mode, stays Paused,
    ## and permanently marks next_tick_assisted = Bool.True for trust provenance.
    step_next_tick : State -> Try(State, [WrongRunMode])
    step_next_tick = |state| match state.run_mode {
        Paused => Ok({
            ..state,
            tick: state.tick + 1,
            seq: state.seq + 1,
            last_step_mode: NextTick,
            next_tick_assisted: Bool.True,
        })
        _ => Err(WrongRunMode)
    }

    ## Restart with a new seed: resets tick to 0, advances round, preserves settings rev,
    ## and sets adjusted = Bool.True. Refuses once Ended.
    restart : State, U64 -> Try(State, [AlreadyEnded])
    restart = |state, next_seed| match state.run_mode {
        Ended => Err(AlreadyEnded)
        _ => Ok({
            ..state,
            run_mode: Playing,
            last_step_mode: Init,
            tick: 0,
            seq: state.seq + 1,
            round: state.round + 1,
            seed: Seed.from_u64(next_seed),
            adjusted: Bool.True,
        })
    }

    ## Record a mid-run settings change: increments rev, advances seq, and sets adjusted.
    apply_settings : State -> Try(State, [AlreadyEnded])
    apply_settings = |state| match state.run_mode {
        Ended => Err(AlreadyEnded)
        _ => Ok({
            ..state,
            seq: state.seq + 1,
            rev: state.rev + 1,
            adjusted: Bool.True,
        })
    }

    ## Latch offline provenance when an event is produced without server connectivity.
    mark_offline : State -> State
    mark_offline = |state| match state.run_mode {
        Ended => state
        _ => { ..state, seq: state.seq + 1, offline: Bool.True }
    }

    ## Terminal end transition. No further steps, pauses, settings, or restarts succeed.
    end : State -> Try(State, [AlreadyEnded])
    end = |state| match state.run_mode {
        Ended => Err(AlreadyEnded)
        _ => Ok({ ..state, run_mode: Ended, seq: state.seq + 1 })
    }

    is_paused : State -> Bool
    is_paused = |state| match state.run_mode {
        Paused => Bool.True
        _ => Bool.False
    }

    is_playing : State -> Bool
    is_playing = |state| match state.run_mode {
        Playing => Bool.True
        _ => Bool.False
    }

    is_ended : State -> Bool
    is_ended = |state| match state.run_mode {
        Ended => Bool.True
        _ => Bool.False
    }

    ## Return true while the run has not reached the terminal Ended state.
    is_active : State -> Bool
    is_active = |state| !is_ended(state)

    ## Return true when no single-step assist, mid-run adjustment, or offline provenance is latched.
    is_leaderboard_eligible : State -> Bool
    is_leaderboard_eligible = |state| !state.next_tick_assisted and !state.adjusted and !state.offline

    ## Toggle between Playing and Paused for single-button host pause bindings.
    toggle_pause : State -> Try(State, [AlreadyEnded])
    toggle_pause = |state| match state.run_mode {
        Playing => Ok({ ..state, run_mode: Paused, seq: state.seq + 1 })
        Paused => Ok({ ..state, run_mode: Playing, seq: state.seq + 1 })
        Ended => Err(AlreadyEnded)
    }

    run_mode_label : RunMode -> Str
    run_mode_label = |mode| match mode {
        Playing => "playing"
        Paused => "paused"
        Ended => "ended"
    }

    step_mode_label : StepMode -> Str
    step_mode_label = |mode| match mode {
        Init => "init"
        Play => "play"
        NextTick => "next_tick"
    }

    ## Canonical JSON snapshot of TickLoop state aligned with id.run/v1 metadata.
    encode_state_json : State -> Str
    encode_state_json = |state| {
        paused = if is_paused(state) { "true" } else { "false" }
        assisted = if state.next_tick_assisted { "true" } else { "false" }
        adjusted = if state.adjusted { "true" } else { "false" }
        offline = if state.offline { "true" } else { "false" }
        Str.join_with([
            "{\"run_schema\":\"id.run/v1\"",
            "\"run_mode\":\"${run_mode_label(state.run_mode)}\"",
            "\"paused\":${paused}",
            "\"last_step_mode\":\"${step_mode_label(state.last_step_mode)}\"",
            "\"tick\":${U64.to_str(state.tick)}",
            "\"seq\":${U64.to_str(state.seq)}",
            "\"round\":${U64.to_str(state.round)}",
            "\"rev\":${U64.to_str(state.rev)}",
            "\"seed\":${Seed.encode_json(state.seed)}",
            "\"next_tick_assisted\":${assisted}",
            "\"adjusted\":${adjusted}",
            "\"offline\":${offline}}",
        ], ",")
    }

    ## Canonical id.run/v1 event record for the current state and event kind.
    encode_event_json : State, Str -> Str
    encode_event_json = |state, kind| {
        offline = if state.offline { "true" } else { "false" }
        Str.join_with([
            "{\"schema\":\"id.run/v1\"",
            "\"seq\":${U64.to_str(state.seq)}",
            "\"kind\":${quote_json(kind)}",
            "\"mode\":\"${step_mode_label(state.last_step_mode)}\"",
            "\"tick\":${U64.to_str(state.tick)}",
            "\"round\":${U64.to_str(state.round)}",
            "\"rev\":${U64.to_str(state.rev)}",
            "\"seed\":${U64.to_str(state.seed.initial)}",
            "\"offline\":${offline}}",
        ], ",")
    }

    ## Whether the run has no next_tick assists, runtime adjustments, or offline flag.
    is_unmodified : State -> Bool
    is_unmodified = |state| !state.next_tick_assisted and !state.adjusted and !state.offline

    ## Whether step_play is currently permitted for this state.
    ## Return Bool.True when no next-tick assistance, settings/restart adjustment,
    ## or offline provenance latch has been recorded on the run.
    is_clean_run : State -> Bool
    is_clean_run = |state| !state.next_tick_assisted and !state.adjusted and !state.offline

    can_step_play : State -> Bool
    can_step_play = |state| is_playing(state)

    ## Whether step_next_tick is currently permitted for this state.
    can_step_next_tick : State -> Bool
    can_step_next_tick = |state| is_paused(state)
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

expect {
    s0 = TickLoop.start(7, Bool.False)
    off = TickLoop.start(7, Bool.True)
    TickLoop.is_playing(s0) and
        TickLoop.is_active(s0) and
        !TickLoop.is_ended(s0) and
        TickLoop.is_leaderboard_eligible(s0) and
        !TickLoop.is_leaderboard_eligible(off) and
        match TickLoop.toggle_pause(s0) {
            Err(_) => Bool.False
            Ok(p) =>
                TickLoop.is_paused(p) and
                !TickLoop.is_playing(p) and
                TickLoop.is_active(p) and
                p.seq == 1 and
                match TickLoop.toggle_pause(p) {
                    Err(_) => Bool.False
                    Ok(r) =>
                        TickLoop.is_playing(r) and
                        r.seq == 2 and
                        match TickLoop.end(r) {
                            Err(_) => Bool.False
                            Ok(done) =>
                                TickLoop.is_ended(done) and
                                !TickLoop.is_active(done) and
                                TickLoop.toggle_pause(done) == Err(AlreadyEnded)
                        }
                }
        }
}

expect {
    s0 = TickLoop.start(42.U64, Bool.False)
    TickLoop.is_playing(s0) and
        !TickLoop.is_paused(s0) and
        !TickLoop.is_ended(s0) and
        TickLoop.is_clean_run(s0) and
        TickLoop.can_step_play(s0) and
        !TickLoop.can_step_next_tick(s0)
}

expect {
    s0 = TickLoop.start(7.U64, Bool.False)
    match TickLoop.step_play(s0) {
        Err(_) => Bool.False
        Ok(s1) => match TickLoop.pause(s1) {
            Err(_) => Bool.False
            Ok(s2) => match TickLoop.step_next_tick(s2) {
                Err(_) => Bool.False
                Ok(s3) => {
                    s3.tick == 2 and
                        TickLoop.is_paused(s3) and
                        TickLoop.can_step_next_tick(s3) and
                        !TickLoop.can_step_play(s3) and
                        s3.next_tick_assisted and
                        !TickLoop.is_clean_run(s3)
                }
            }
        }
    }
}

expect {
    s0 = TickLoop.start(9.U64, Bool.False)
    s1 = TickLoop.mark_offline(s0)
    match TickLoop.end(s1) {
        Err(_) => Bool.False
        Ok(s2) => {
            ended_ok = TickLoop.is_ended(s2) and !TickLoop.is_clean_run(s2)
            reject_step = match TickLoop.step_play(s2) {
                Err(WrongRunMode) => Bool.True
                _ => Bool.False
            }
            reject_restart = match TickLoop.restart(s2, 10.U64) {
                Err(AlreadyEnded) => Bool.True
                _ => Bool.False
            }
            ended_ok and reject_step and reject_restart
        }
    }
}

expect {
    s0 = TickLoop.start(100.U64, Bool.False)
    state_json = TickLoop.encode_state_json(s0)
    event_json = TickLoop.encode_event_json(s0, "tick")
    Str.contains(state_json, "\"run_mode\":\"playing\"") and
        Str.contains(event_json, "\"kind\":\"tick\"")
}

expect {
    s0 = TickLoop.start(7, Bool.False)
    off = TickLoop.start(7, Bool.True)
    TickLoop.is_playing(s0) and
        TickLoop.is_active(s0) and
        !TickLoop.is_ended(s0) and
        TickLoop.is_leaderboard_eligible(s0) and
        !TickLoop.is_leaderboard_eligible(off) and
        match TickLoop.toggle_pause(s0) {
            Err(_) => Bool.False
            Ok(p) =>
                TickLoop.is_paused(p) and
                !TickLoop.is_playing(p) and
                TickLoop.is_active(p) and
                p.seq == 1 and
                match TickLoop.toggle_pause(p) {
                    Err(_) => Bool.False
                    Ok(r) =>
                        TickLoop.is_playing(r) and
                        r.seq == 2 and
                        match TickLoop.end(r) {
                            Err(_) => Bool.False
                            Ok(done) =>
                                TickLoop.is_ended(done) and
                                !TickLoop.is_active(done) and
                                TickLoop.toggle_pause(done) == Err(AlreadyEnded)
                        }
                }
        }
}
