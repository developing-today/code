## Pure deterministic two-bucket approximate sliding-window rate limiter portable across CLI, desktop, web, Android, and cloud hosts.
## Uses integer interpolation between the previous and current fixed windows with explicit `now_ms` clocks.
SlidingWindow := {}.{
    State := {
        limit : U64,
        window_ms : U64,
        window_start_ms : U64,
        prev_count : U64,
        curr_count : U64,
    }.{}

    ## Create an empty sliding-window counter starting at `now_ms`.
    init : U64, U64, U64 -> Try(State, [InvalidLimit, InvalidWindow])
    init = |limit, window_ms, now_ms| {
        if limit == 0 {
            Err(InvalidLimit)
        } else if window_ms == 0 {
            Err(InvalidWindow)
        } else {
            Ok({
                limit: limit,
                window_ms: window_ms,
                window_start_ms: now_ms,
                prev_count: 0,
                curr_count: 0,
            })
        }
    }

    ## Advance window boundaries to `now_ms` without mutating counts on backward clock skew.
    advance : State, U64 -> State
    advance = |state, now_ms| {
        if now_ms < state.window_start_ms + state.window_ms {
            state
        } else {
            elapsed = now_ms - state.window_start_ms
            steps = elapsed // state.window_ms
            new_start = state.window_start_ms + (steps * state.window_ms)
            if steps == 1 {
                {
                    limit: state.limit,
                    window_ms: state.window_ms,
                    window_start_ms: new_start,
                    prev_count: state.curr_count,
                    curr_count: 0,
                }
            } else {
                {
                    limit: state.limit,
                    window_ms: state.window_ms,
                    window_start_ms: new_start,
                    prev_count: 0,
                    curr_count: 0,
                }
            }
        }
    }

    ## Weighted integer request count over the trailing `window_ms` at `now_ms`.
    effective_count : State, U64 -> U64
    effective_count = |state, now_ms| {
        s = advance(state, now_ms)
        into_window = if now_ms <= s.window_start_ms { 0 } else { now_ms - s.window_start_ms }
        clamped_into = if into_window >= s.window_ms { s.window_ms } else { into_window }
        prev_weight = s.window_ms - clamped_into
        weighted_prev = (s.prev_count * prev_weight) // s.window_ms
        weighted_prev + s.curr_count
    }

    ## Remaining headroom before `limit` is reached at `now_ms`.
    remaining : State, U64 -> U64
    remaining = |state, now_ms| {
        used = effective_count(state, now_ms)
        if used >= state.limit { 0 } else { state.limit - used }
    }

    ## True when no additional event can be recorded at `now_ms`.
    is_limited : State, U64 -> Bool
    is_limited = |state, now_ms| remaining(state, now_ms) == 0

    ## Record `weight` events (`weight >= 1`) at `now_ms`, returning `Err(RateLimited)` if it would exceed `limit`.
    try_record : State, U64, U64 -> Try(State, [InvalidWeight, RateLimited])
    try_record = |state, weight, now_ms| {
        if weight == 0 {
            Err(InvalidWeight)
        } else {
            s = advance(state, now_ms)
            used = effective_count(s, now_ms)
            if used + weight > s.limit {
                Err(RateLimited)
            } else {
                Ok({
                    limit: s.limit,
                    window_ms: s.window_ms,
                    window_start_ms: s.window_start_ms,
                    prev_count: s.prev_count,
                    curr_count: s.curr_count + weight,
                })
            }
        }
    }

    ## Milliseconds remaining in the current window bucket (upper bound until previous bucket fully decays).
    window_remaining_ms : State, U64 -> U64
    window_remaining_ms = |state, now_ms| {
        s = advance(state, now_ms)
        end_ms = s.window_start_ms + s.window_ms
        if now_ms >= end_ms { 0 } else { end_ms - now_ms }
    }
}

expect SlidingWindow.init(0, 1000, 0) == Err(InvalidLimit)
expect SlidingWindow.init(10, 0, 0) == Err(InvalidWindow)
expect SlidingWindow.init(10, 1000, 500) == Ok({ limit: 10, window_ms: 1000, window_start_ms: 500, prev_count: 0, curr_count: 0 })
expect SlidingWindow.try_record({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 0 }, 0, 100) == Err(InvalidWeight)
expect SlidingWindow.try_record({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 4 }, 6, 100) == Ok({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 10 })
expect SlidingWindow.try_record({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 10 }, 1, 200) == Err(RateLimited)
expect SlidingWindow.effective_count({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 8 }, 1500) == 4
expect SlidingWindow.effective_count({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 8 }, 2500) == 0
expect SlidingWindow.remaining({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 8 }, 1500) == 6
expect SlidingWindow.is_limited({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 10 }, 1000) == Bool.true
expect SlidingWindow.is_limited({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 10 }, 1500) == Bool.false
expect SlidingWindow.window_remaining_ms({ limit: 10, window_ms: 1000, window_start_ms: 0, prev_count: 0, curr_count: 2 }, 350) == 650
