## Pure deterministic frame-time budget and pacing tracker portable across desktop, web, Android, and cloud Roc hosts.
## Tracks target frame budget in microseconds, last frame headroom/overrun, peak duration, and over-budget frame count.
FrameBudget := {}.{
    State : {
        target_us : U64,
        last_frame_us : U64,
        peak_frame_us : U64,
        total_frames : U64,
        over_budget_frames : U64,
    }

    ## Create a frame budget tracker with `target_us > 0` (e.g. `16_667` for 60 fps, `8_333` for 120 fps).
    init : U64 -> Try(State, [InvalidConfig])
    init = |target_us| {
        if target_us == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                target_us: target_us,
                last_frame_us: 0,
                peak_frame_us: 0,
                total_frames: 0,
                over_budget_frames: 0,
            })
        }
    }

    ## Record a completed frame taking `elapsed_us` microseconds.
    record_frame : State, U64 -> State
    record_frame = |state, elapsed_us| {
        next_peak = if elapsed_us > state.peak_frame_us { elapsed_us } else { state.peak_frame_us }
        next_over = if elapsed_us > state.target_us { state.over_budget_frames + 1 } else { state.over_budget_frames }
        {
            target_us: state.target_us,
            last_frame_us: elapsed_us,
            peak_frame_us: next_peak,
            total_frames: state.total_frames + 1,
            over_budget_frames: next_over,
        }
    }

    ## True when the most recent frame exceeded `target_us`.
    is_over_budget : State -> Bool
    is_over_budget = |state| state.last_frame_us > state.target_us

    ## Unused microseconds remaining in the most recent frame (0 if over budget).
    headroom_us : State -> U64
    headroom_us = |state| {
        if state.last_frame_us >= state.target_us { 0 } else { state.target_us - state.last_frame_us }
    }

    ## Microseconds by which the most recent frame exceeded `target_us` (0 if within budget).
    overrun_us : State -> U64
    overrun_us = |state| {
        if state.last_frame_us <= state.target_us { 0 } else { state.last_frame_us - state.target_us }
    }

    ## Clear recorded frame statistics while keeping `target_us`.
    reset_stats : State -> State
    reset_stats = |state| {
        {
            target_us: state.target_us,
            last_frame_us: 0,
            peak_frame_us: 0,
            total_frames: 0,
            over_budget_frames: 0,
        }
    }
}

expect FrameBudget.init(0) == Err(InvalidConfig)
expect {
    match FrameBudget.init(16_667) {
        Ok(b0) => {
            b1 = FrameBudget.record_frame(b0, 12_000)
            b2 = FrameBudget.record_frame(b1, 20_000)
            b3 = FrameBudget.record_frame(b2, 10_000)
            b_reset = FrameBudget.reset_stats(b3)
            FrameBudget.is_over_budget(b1) == Bool.False
                and FrameBudget.headroom_us(b1) == 4_667
                and FrameBudget.overrun_us(b1) == 0
                and FrameBudget.is_over_budget(b2) == Bool.True
                and FrameBudget.headroom_us(b2) == 0
                and FrameBudget.overrun_us(b2) == 3_333
                and b3.peak_frame_us == 20_000
                and b3.total_frames == 3
                and b3.over_budget_frames == 1
                and b_reset.total_frames == 0
                and b_reset.peak_frame_us == 0
                and b_reset.target_us == 16_667
        }
        Err(_) => Bool.False
    }
}
