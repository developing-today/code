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

    ## Whether the run is currently in Playing mode.
    is_playing : State -> Bool
    is_playing = |state| match state.run_mode {
        Playing => Bool.True
        _ => Bool.False
    }

    ## Whether the run has reached the terminal Ended mode.
    is_ended : State -> Bool
    is_ended = |state| match state.run_mode {
        Ended => Bool.True
        _ => Bool.False
    }

    ## Whether the run has no next_tick assists, runtime adjustments, or offline flag.
    is_unmodified : State -> Bool
    is_unmodified = |state| !state.next_tick_assisted and !state.adjusted and !state.offline

    ## Whether step_play is currently permitted for this state.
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
