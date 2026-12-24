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

    ## Create an empty outbox starting at sequence watermark `0`.
    empty : U64 -> Queue(payload)
    empty = |capacity| { through: 0, pending: [], capacity }

    ## Number of unacknowledged items retained in the queue.
    pending_count : Queue(payload) -> U64
    pending_count = |queue| List.len(queue.pending)

    ## Whether the queue holds zero unacknowledged items.
    is_empty : Queue(payload) -> Bool
    is_empty = |queue| List.len(queue.pending) == 0

    ## Whether the queue has reached or exceeded its configured capacity.
    is_full : Queue(payload) -> Bool
    is_full = |queue| List.len(queue.pending) >= queue.capacity

    ## Number of additional items that can be enqueued before hitting `Full`.
    remaining_capacity : Queue(payload) -> U64
    remaining_capacity = |queue| {
        used = List.len(queue.pending)
        if queue.capacity > used { queue.capacity - used } else { 0 }
    }

    ## Highest sequence number currently queued (`through + pending_count`).
    tail_sequence : Queue(payload) -> Try(U64, [Exhausted])
    tail_sequence = |queue| {
        used = List.len(queue.pending)
        if used > 18446744073709551615 - queue.through { Err(Exhausted) }
        else { Ok(queue.through + used) }
    }

    ## Count of pending items after the caller's local `sent_through` watermark.
    unsent_count : Queue(payload), U64 -> Try(U64, [BeyondTail])
    unsent_count = |queue, sent_through| {
        used = List.len(queue.pending)
        skipped = if sent_through > queue.through { sent_through - queue.through } else { 0 }
        if skipped > used { Err(BeyondTail) }
        else { Ok(used - skipped) }
    }
}

expect {
    q0 : Outbox.Queue(Str)
    q0 = Outbox.empty(2)
    Outbox.is_empty(q0)
        and !Outbox.is_full(q0)
        and Outbox.pending_count(q0) == 0
        and Outbox.remaining_capacity(q0) == 2
        and Outbox.tail_sequence(q0) == Ok(0)
        and Outbox.unsent_count(q0, 0) == Ok(0)
}
expect match Outbox.restore(10, ["a", "b"], 2) {
    Ok(q) =>
        !Outbox.is_empty(q)
            and Outbox.is_full(q)
            and Outbox.pending_count(q) == 2
            and Outbox.remaining_capacity(q) == 0
            and Outbox.tail_sequence(q) == Ok(12)
            and Outbox.unsent_count(q, 10) == Ok(2)
            and Outbox.unsent_count(q, 11) == Ok(1)
            and Outbox.unsent_count(q, 12) == Ok(0)
            and Outbox.unsent_count(q, 13) == Err(BeyondTail)
    Err(_) => Bool.False
}
