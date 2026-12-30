## Pure deterministic circular buffer ring-index arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks fixed capacity, head slot, and active length so hosts share identical wrap-around and overwrite-oldest semantics.
RingIndex := {}.{
    State : {
        capacity : U64,
        head : U64,
        len : U64,
    }

    PushResult : {
        state : State,
        slot : U64,
        overwritten : Bool,
    }

    PopResult : {
        state : State,
        slot : U64,
    }

    ## Create an empty ring index with `capacity > 0`.
    init : U64 -> Try(State, [InvalidCapacity])
    init = |capacity| {
        if capacity == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({
                capacity: capacity,
                head: 0,
                len: 0,
            })
        }
    }

    ## True when no slots are occupied.
    is_empty : State -> Bool
    is_empty = |state| state.len == 0

    ## True when all slots are occupied.
    is_full : State -> Bool
    is_full = |state| state.len >= state.capacity

    ## Number of free slots remaining before wrap-around overwrites oldest entries.
    available : State -> U64
    available = |state| {
        if state.len >= state.capacity { 0 } else { state.capacity - state.len }
    }

    ## Reserve the next write slot; when full, overwrites and advances `head`.
    push_slot : State -> PushResult
    push_slot = |state| {
        if state.capacity == 0 {
            { state: state, slot: 0, overwritten: Bool.False }
        } else if state.len < state.capacity {
            slot = (state.head + state.len) % state.capacity
            next_state = {
                capacity: state.capacity,
                head: state.head,
                len: state.len + 1,
            }
            { state: next_state, slot: slot, overwritten: Bool.False }
        } else {
            slot = state.head
            next_head = (state.head + 1) % state.capacity
            next_state = {
                capacity: state.capacity,
                head: next_head,
                len: state.capacity,
            }
            { state: next_state, slot: slot, overwritten: Bool.True }
        }
    }

    ## Consume the oldest occupied slot, or return `Err(Empty)`.
    pop_slot : State -> Try(PopResult, [Empty])
    pop_slot = |state| {
        if state.len == 0 or state.capacity == 0 {
            Err(Empty)
        } else {
            slot = state.head
            next_head = (state.head + 1) % state.capacity
            next_state = {
                capacity: state.capacity,
                head: next_head,
                len: state.len - 1,
            }
            Ok({ state: next_state, slot: slot })
        }
    }

    ## Map a logical index `0..len-1` (oldest-first) to its physical ring slot.
    slot_at : State, U64 -> Try(U64, [OutOfBounds])
    slot_at = |state, logical_index| {
        if logical_index >= state.len or state.capacity == 0 {
            Err(OutOfBounds)
        } else {
            Ok((state.head + logical_index) % state.capacity)
        }
    }

    ## Reset head and length back to an empty ring while preserving capacity.
    clear : State -> State
    clear = |state| {
        {
            capacity: state.capacity,
            head: 0,
            len: 0,
        }
    }
}

expect RingIndex.init(0) == Err(InvalidCapacity)
expect {
    match RingIndex.init(3) {
        Ok(s0) => {
            p1 = RingIndex.push_slot(s0)
            p2 = RingIndex.push_slot(p1.state)
            p3 = RingIndex.push_slot(p2.state)
            p4 = RingIndex.push_slot(p3.state)
            pop_ok = match RingIndex.pop_slot(p4.state) {
                Ok(res) => res.slot == 1 and res.state.head == 2 and res.state.len == 2
                Err(_) => Bool.False
            }
            cleared = RingIndex.clear(p4.state)
            RingIndex.is_empty(s0) == Bool.True
                and p1.slot == 0
                and p1.overwritten == Bool.False
                and p2.slot == 1
                and p3.slot == 2
                and RingIndex.is_full(p3.state) == Bool.True
                and RingIndex.available(p3.state) == 0
                and p4.slot == 0
                and p4.overwritten == Bool.True
                and RingIndex.slot_at(p4.state, 0) == Ok(1)
                and RingIndex.slot_at(p4.state, 2) == Ok(0)
                and RingIndex.slot_at(p4.state, 3) == Err(OutOfBounds)
                and pop_ok
                and RingIndex.pop_slot(cleared) == Err(Empty)
                and RingIndex.available(cleared) == 3
        }
        Err(_) => Bool.False
    }
}
