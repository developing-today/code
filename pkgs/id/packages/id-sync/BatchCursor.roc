## Pure deterministic bounded sync batch pagination cursor portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks total items, consumed offset, batch size, and completed batch count without side effects.
BatchCursor := {}.{
    State : {
        total_items : U64,
        batch_size : U64,
        offset : U64,
        batches_done : U64,
    }

    ## Create a batch cursor for `total_items` using `batch_size > 0`.
    init : U64, U64 -> Try(State, [InvalidConfig])
    init = |total_items, batch_size| {
        if batch_size == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                total_items: total_items,
                batch_size: batch_size,
                offset: 0,
                batches_done: 0,
            })
        }
    }

    ## Items remaining to be fetched.
    remaining_items : State -> U64
    remaining_items = |state| {
        if state.offset >= state.total_items { 0 } else { state.total_items - state.offset }
    }

    ## True when all items have been consumed.
    is_complete : State -> Bool
    is_complete = |state| state.offset >= state.total_items

    ## Recommended item count to request in the next batch (0 when complete).
    next_limit : State -> U64
    next_limit = |state| {
        rem = remaining_items(state)
        if rem > state.batch_size { state.batch_size } else { rem }
    }

    ## Advance the cursor by `delivered` items (clamped to `total_items`) and increment batch count when `delivered > 0`.
    advance : State, U64 -> State
    advance = |state, delivered| {
        if delivered == 0 or is_complete(state) {
            state
        } else {
            raw_next = state.offset + delivered
            clamped = if raw_next > state.total_items { state.total_items } else { raw_next }
            {
                total_items: state.total_items,
                batch_size: state.batch_size,
                offset: clamped,
                batches_done: state.batches_done + 1,
            }
        }
    }

    ## Reset offset and completed batch count back to the beginning.
    reset : State -> State
    reset = |state| {
        {
            total_items: state.total_items,
            batch_size: state.batch_size,
            offset: 0,
            batches_done: 0,
        }
    }
}

expect BatchCursor.init(100, 0) == Err(InvalidConfig)
expect {
    match BatchCursor.init(25, 10) {
        Ok(c0) => {
            c1 = BatchCursor.advance(c0, 10)
            c2 = BatchCursor.advance(c1, 10)
            c3 = BatchCursor.advance(c2, 10)
            c_reset = BatchCursor.reset(c3)
            BatchCursor.next_limit(c0) == 10
                and BatchCursor.remaining_items(c0) == 25
                and BatchCursor.is_complete(c0) == Bool.False
                and c1.offset == 10
                and c1.batches_done == 1
                and BatchCursor.next_limit(c2) == 5
                and c3.offset == 25
                and c3.batches_done == 3
                and BatchCursor.is_complete(c3) == Bool.True
                and BatchCursor.next_limit(c3) == 0
                and c_reset.offset == 0
                and c_reset.batches_done == 0
        }
        Err(_) => Bool.False
    }
}
