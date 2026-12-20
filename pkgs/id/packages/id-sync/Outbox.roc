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

    ## Page a retained queue using the caller's local send cursor,
    ## without acknowledging anything. After a reconnect use replay
    ## unless the host can establish which page to resume.
    replay_after : Queue(payload), U64, U64 -> Try(Batch(payload), [Empty, ZeroLimit, Exhausted, BeyondTail])
    replay_after = |queue, sent_through, limit| {
        pending_count = List.len(queue.pending)
        if limit == 0 { Err(ZeroLimit) }
        else if pending_count > 18446744073709551615 - queue.through { Err(Exhausted) }
        else {
            skipped = if sent_through > queue.through { sent_through - queue.through } else { 0 }
            if skipped > pending_count { Err(BeyondTail) }
            else if skipped == pending_count { Err(Empty) }
            else {
                remaining = List.drop_first(queue.pending, skipped)
                Ok({ first: queue.through + skipped + 1, items: List.take_first(remaining, limit) })
            }
        }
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

    ## Apply a verified cumulative receipt no farther than the caller's
    ## actual sent watermark. Preserve previously acknowledged duplicates.
    ## This does not authenticate receipts or mutate a persisted queue.
    acknowledge_sent : Queue(payload), U64, U64 -> Try(Queue(payload), [BeyondSent, BeyondTail])
    acknowledge_sent = |queue, sent_through, confirmed| {
        if confirmed <= queue.through { Ok(queue) }
        else if confirmed > sent_through { Err(BeyondSent) }
        else match acknowledge(queue, confirmed) {
            Ok(next) => Ok(next)
            Err(BeyondTail) => Err(BeyondTail)
        }
    }

    ## Create an empty queue starting at acknowledged sequence `through` with `capacity`.
    empty : U64, U64 -> Queue(payload)
    empty = |through, capacity| { through, pending: [], capacity }

    ## Number of unacknowledged items currently buffered in the queue.
    pending_count : Queue(payload) -> U64
    pending_count = |queue| List.len(queue.pending)

    ## True when the queue has no pending unacknowledged items.
    is_empty : Queue(payload) -> Bool
    is_empty = |queue| List.is_empty(queue.pending)

    ## True when pending items have reached or exceeded configured capacity.
    is_full : Queue(payload) -> Bool
    is_full = |queue| List.len(queue.pending) >= queue.capacity

    ## Remaining free slots before `enqueue` returns `Err(Full)`.
    available_capacity : Queue(payload) -> U64
    available_capacity = |queue| {
        len = List.len(queue.pending)
        if len >= queue.capacity { 0 } else { queue.capacity - len }
    }

    ## Highest sequence number currently in the queue (returns `Ok(through)` when empty).
    tail : Queue(payload) -> Try(U64, [Exhausted])
    tail = |queue| {
        len = List.len(queue.pending)
        if len > 18446744073709551615 - queue.through { Err(Exhausted) }
        else { Ok(queue.through + len) }
    }

    ## Inclusive last sequence number in a replayed batch, useful as `sent_through`.
    batch_last : Batch(payload) -> Try(U64, [Empty, Exhausted])
    batch_last = |batch| {
        len = List.len(batch.items)
        if len == 0 { Err(Empty) }
        else if len - 1 > 18446744073709551615 - batch.first { Err(Exhausted) }
        else { Ok(batch.first + (len - 1)) }
    }
}

expect {
    q0 : Outbox.Queue(Str)
    q0 = Outbox.empty(10, 2)
    Outbox.is_empty(q0) and Outbox.pending_count(q0) == 0 and Outbox.available_capacity(q0) == 2 and Outbox.tail(q0) == Ok(10)
}
expect {
    q0 : Outbox.Queue(Str)
    q0 = Outbox.empty(10, 2)
    match Outbox.enqueue(q0, "a") {
        Ok(q1) => match Outbox.enqueue(q1, "b") {
            Ok(q2) => Outbox.is_full(q2) and Outbox.available_capacity(q2) == 0 and Outbox.tail(q2) == Ok(12)
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}
expect Outbox.batch_last({ first: 11, items: ["a", "b"] }) == Ok(12)
expect Outbox.batch_last({ first: 11, items: [] }) == Err(Empty)
expect Outbox.batch_last({ first: 18446744073709551615, items: ["a"] }) == Ok(18446744073709551615)
expect Outbox.batch_last({ first: 18446744073709551615, items: ["a", "b"] }) == Err(Exhausted)
