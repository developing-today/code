## Pure deterministic count-and-age batch flusher portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks pending item count and first-enqueue timestamp to trigger flushes on either capacity or max age.
BatchFlush := {}.{
    Policy : {
        max_items : U64,
        max_age_ms : U64,
    }

    State : {
        pending : U64,
        opened_at_ms : U64,
        has_open : Bool,
    }

    ## Create a batch flush policy with `max_items > 0` and `max_age_ms > 0`.
    init : U64, U64 -> Try(Policy, [InvalidPolicy])
    init = |max_items, max_age_ms| {
        if max_items == 0 or max_age_ms == 0 {
            Err(InvalidPolicy)
        } else {
            Ok({
                max_items: max_items,
                max_age_ms: max_age_ms,
            })
        }
    }

    ## Empty batch state with no open window.
    empty : State
    empty = {
        pending: 0,
        opened_at_ms: 0,
        has_open: Bool.False,
    }

    ## Add `count` items at `now_ms`. Zero-count enqueues leave state unchanged.
    enqueue : State, U64, U64 -> State
    enqueue = |state, count, now_ms| {
        if count == 0 {
            state
        } else if state.has_open {
            {
                pending: state.pending + count,
                opened_at_ms: state.opened_at_ms,
                has_open: Bool.True,
            }
        } else {
            {
                pending: count,
                opened_at_ms: now_ms,
                has_open: Bool.True,
            }
        }
    }

    ## Elapsed age in milliseconds since the current batch opened (saturating at `0`).
    age_ms : State, U64 -> U64
    age_ms = |state, now_ms| {
        if state.has_open and now_ms >= state.opened_at_ms {
            now_ms - state.opened_at_ms
        } else {
            0
        }
    }

    ## True when the batch has pending items and meets either `max_items` or `max_age_ms`.
    should_flush : Policy, State, U64 -> Bool
    should_flush = |policy, state, now_ms| {
        if state.pending == 0 {
            Bool.False
        } else {
            state.pending >= policy.max_items or age_ms(state, now_ms) >= policy.max_age_ms
        }
    }

    ## Reset batch state after draining pending items.
    flush : State -> State
    flush = |_| empty
}

expect BatchFlush.init(0, 1000) == Err(InvalidPolicy)
expect BatchFlush.init(10, 0) == Err(InvalidPolicy)
expect {
    match BatchFlush.init(5, 1000) {
        Ok(policy) => {
            s0 = BatchFlush.empty
            s1 = BatchFlush.enqueue(s0, 0, 100)
            s2 = BatchFlush.enqueue(s1, 2, 100)
            s3 = BatchFlush.enqueue(s2, 3, 400)
            s4 = BatchFlush.flush(s3)
            BatchFlush.should_flush(policy, s1, 5000) == Bool.False
                and BatchFlush.should_flush(policy, s2, 500) == Bool.False
                and BatchFlush.age_ms(s2, 500) == 400
                and BatchFlush.should_flush(policy, s2, 1100) == Bool.True
                and BatchFlush.should_flush(policy, s3, 400) == Bool.True
                and s4 == BatchFlush.empty
        }
        Err(_) => Bool.False
    }
}
