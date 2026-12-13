## Queue typed writes for bounded replay and trim only a confirmed contiguous prefix.
Outbox := {}.{
    Queue(payload) := { through : U64, pending : List(payload), capacity : U64 }.{}
    Batch(payload) := { first : U64, items : List(payload) }.{}

    ## Pending items have contiguous sequence numbers starting after through.
    restore : U64, List(payload), U64 -> Try(Queue(payload), [Full, Exhausted])
    restore = |through, pending, capacity| {
        if List.len(pending) > capacity { Err(Full) }
        else if List.len(pending) > 18446744073709551615 - through { Err(Exhausted) }
        else { Ok({ through, pending, capacity }) }
    }

    ## Preserve the caller's existing queue on failure. Never evict unsent data.
    enqueue : Queue(payload), payload -> Try(Queue(payload), [Full, Exhausted])
    enqueue = |queue, item| {
        if List.len(queue.pending) >= queue.capacity { Err(Full) }
        else if List.len(queue.pending) >= 18446744073709551615 - queue.through { Err(Exhausted) }
        else { Ok({ ..queue, pending: List.append(queue.pending, item) }) }
    }

    ## Reading does not consume items. Resending the same batch preserves its IDs.
    replay : Queue(payload), U64 -> Try(Batch(payload), [Empty, ZeroLimit, Exhausted])
    replay = |queue, limit| {
        if limit == 0 { Err(ZeroLimit) }
        else if List.len(queue.pending) == 0 { Err(Empty) }
        else if List.len(queue.pending) > 18446744073709551615 - queue.through { Err(Exhausted) }
        else { Ok({ first: queue.through + 1, items: List.take_first(queue.pending, limit) }) }
    }

    ## Only pass a cumulative receipt for this queue and stream.
    acknowledge : Queue(payload), U64 -> Try(Queue(payload), [BeyondTail])
    acknowledge = |queue, confirmed| {
        if confirmed <= queue.through { Ok(queue) }
        else if confirmed - queue.through > List.len(queue.pending) { Err(BeyondTail) }
        else {
            rest = List.drop_first(queue.pending, confirmed - queue.through)
            Ok({ ..queue, through: confirmed, pending: rest })
        }
    }
}
