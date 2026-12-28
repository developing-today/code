## Pure deterministic multi-step wizard / onboarding flow state machine portable across CLI, desktop, web, and Android Roc hosts.
## Tracks zero-based `current` step, `furthest` unlocked step, navigation guards, and integer basis-point progress (`0..10_000`).
StepFlow := {}.{
    State : {
        total : U64,
        current : U64,
        furthest : U64,
    }

    ## Create a step flow with `total > 0`, starting at step `0`.
    init : U64 -> Try(State, [EmptyFlow])
    init = |total| {
        if total == 0 {
            Err(EmptyFlow)
        } else {
            Ok({ total: total, current: 0, furthest: 0 })
        }
    }

    ## True when on the first step (`current == 0`).
    is_first : State -> Bool
    is_first = |state| state.current == 0

    ## True when on the final step (`current + 1 >= total`).
    is_last : State -> Bool
    is_last = |state| state.current + 1 >= state.total

    ## True when jumping directly to `index` is allowed (already reached or next step).
    can_jump_to : State, U64 -> Bool
    can_jump_to = |state, index| index < state.total and index <= state.furthest

    ## Advance by one step (clamped at the final step), updating `furthest`.
    next : State -> State
    next = |state| {
        if is_last(state) {
            state
        } else {
            nxt = state.current + 1
            hi = if nxt > state.furthest { nxt } else { state.furthest }
            { total: state.total, current: nxt, furthest: hi }
        }
    }

    ## Move back by one step (clamped at step `0`), preserving `furthest`.
    prev : State -> State
    prev = |state| {
        if state.current == 0 {
            state
        } else {
            { total: state.total, current: state.current - 1, furthest: state.furthest }
        }
    }

    ## Jump to a previously unlocked step; returns `Err(StepLocked)` otherwise.
    jump_to : State, U64 -> Try(State, [StepLocked])
    jump_to = |state, index| {
        if can_jump_to(state, index) {
            Ok({ total: state.total, current: index, furthest: state.furthest })
        } else {
            Err(StepLocked)
        }
    }

    ## Completion progress in basis points (`0..10_000`, based on 1-indexed current step / total).
    progress_bps : State -> U64
    progress_bps = |state| {
        if state.total == 0 {
            0
        } else {
            ((state.current + 1) * 10_000) // state.total
        }
    }

    ## Compact 1-based step indicator (e.g. `"2 / 4"`).
    format_step : State -> Str
    format_step = |state| {
        Str.join_with([(state.current + 1).to_str(), "/", state.total.to_str()], " ")
    }
}

expect StepFlow.init(0) == Err(EmptyFlow)
expect StepFlow.init(4) == Ok({ total: 4, current: 0, furthest: 0 })
expect {
    match StepFlow.init(4) {
        Ok(s0) => {
            s1 = StepFlow.next(s0)
            s2 = StepFlow.next(s1)
            s_back = StepFlow.prev(s2)
            StepFlow.is_first(s0) == Bool.True
                and StepFlow.is_last(s2) == Bool.False
                and s_back.current == 1
                and s_back.furthest == 2
                and StepFlow.jump_to(s_back, 2) == Ok({ total: 4, current: 2, furthest: 2 })
                and StepFlow.jump_to(s_back, 3) == Err(StepLocked)
                and StepFlow.progress_bps(s_back) == 5_000
                and StepFlow.format_step(s_back) == "2 / 4"
        }
        Err(_) => Bool.False
    }
}
