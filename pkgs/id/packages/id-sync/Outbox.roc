## Queue typed writes for bounded replay and trim only a confirmed contiguous prefix.
Outbox := {}.{
    Queue(payload) := { through : U64, pending : List(payload), capacity : U64 }.{
        is_eq : Queue(payload), Queue(payload) -> Bool where [payload.is_eq : payload, payload -> Bool]
        is_eq = |a, b| a.through == b.through and a.pending == b.pending and a.capacity == b.capacity
    }
    Batch(payload) := { first : U64, items : List(payload) }.{}
    Entry(payload) := { sequence : U64, item : payload }.{
        is_eq : Entry(payload), Entry(payload) -> Bool where [payload.is_eq : payload, payload -> Bool]
        is_eq = |a, b| a.sequence == b.sequence and a.item == b.item
    }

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

    ## True when at least one pending item lies beyond `sent_through`.
    has_unsent : Queue(payload), U64 -> Try(Bool, [BeyondTail])
    has_unsent = |queue, sent_through| match unsent_count(queue, sent_through) {
        Ok(count) => Ok(count > 0)
        Err(BeyondTail) => Err(BeyondTail)
    }

    ## Inspect the oldest unacknowledged entry and its sequence number without consuming it.
    peek_oldest : Queue(payload) -> Try(Entry(payload), [Empty, Exhausted])
    peek_oldest = |queue| {
        used = List.len(queue.pending)
        if used == 0 { Err(Empty) }
        else if used > 18446744073709551615 - queue.through { Err(Exhausted) }
        else match List.first(queue.pending) {
            Ok(item) => Ok({ sequence: queue.through + 1, item })
            Err(_) => Err(Empty)
        }
    }

    ## Inspect the newest queued entry and its tail sequence number without consuming it.
    peek_newest : Queue(payload) -> Try(Entry(payload), [Empty, Exhausted])
    peek_newest = |queue| {
        used = List.len(queue.pending)
        if used == 0 { Err(Empty) }
        else if used > 18446744073709551615 - queue.through { Err(Exhausted) }
        else match List.last(queue.pending) {
            Ok(item) => Ok({ sequence: queue.through + used, item })
            Err(_) => Err(Empty)
        }
    }

    ## Atomically append all `items` iff the entire batch fits within `capacity` and U64 sequence space.
    ## On failure, the caller's queue is unchanged and no partial batch is written.
    enqueue_all : Queue(payload), List(payload) -> Try(Queue(payload), [Full, Exhausted])
    enqueue_all = |queue, items| {
        used = List.len(queue.pending)
        add_count = List.len(items)
        if used > queue.capacity or add_count > queue.capacity - used { Err(Full) }
        else if used > 18446744073709551615 - queue.through
            or add_count > (18446744073709551615 - queue.through) - used { Err(Exhausted) }
        else { Ok({ ..queue, pending: List.concat(queue.pending, items) }) }
    }

    ## Acknowledge every currently pending item, advancing `through` to `tail_sequence`.
    acknowledge_all : Queue(payload) -> Try(Queue(payload), [Exhausted])
    acknowledge_all = |queue| match tail_sequence(queue) {
        Ok(tail) => Ok({ ..queue, through: tail, pending: [] })
        Err(Exhausted) => Err(Exhausted)
    }

    ## Adjust configured `capacity` without dropping unsent items.
    resize_capacity : Queue(payload), U64 -> Try(Queue(payload), [BelowPending])
    resize_capacity = |queue, new_capacity| {
        if new_capacity < List.len(queue.pending) { Err(BelowPending) }
        else { Ok({ ..queue, capacity: new_capacity }) }
    }

    ## Sequence number that will be assigned to the next enqueued item (`tail_sequence + 1`).
    next_sequence : Queue(payload) -> Try(U64, [Exhausted])
    next_sequence = |queue| match tail_sequence(queue) {
        Err(Exhausted) => Err(Exhausted)
        Ok(tail) => {
            if tail == 18446744073709551615 { Err(Exhausted) }
            else { Ok(tail + 1) }
        }
    }

    ## Look up a retained pending item by its 1-based sequence number without mutating the queue.
    get_by_sequence : Queue(payload), U64 -> Try(payload, [AlreadyAcknowledged, BeyondTail])
    get_by_sequence = |queue, seq| {
        if seq <= queue.through {
            Err(AlreadyAcknowledged)
        } else {
            index = seq - queue.through - 1
            match List.get(queue.pending, index) {
                Ok(item) => Ok(item)
                Err(_) => Err(BeyondTail)
            }
        }
    }

    ## Count of items sent (`<= sent_through`) but not yet acknowledged (`> queue.through`).
    in_flight_count : Queue(payload), U64 -> Try(U64, [BeyondTail])
    in_flight_count = |queue, sent_through| {
        used = List.len(queue.pending)
        skipped = if sent_through > queue.through { sent_through - queue.through } else { 0 }
        if skipped > used { Err(BeyondTail) }
        else { Ok(skipped) }
    }

    ## True when `count` additional items fit within both `capacity` and U64 sequence space.
    can_enqueue : Queue(payload), U64 -> Bool
    can_enqueue = |queue, count| {
        used = List.len(queue.pending)
        used <= queue.capacity
            and count <= queue.capacity - used
            and used <= 18446744073709551615 - queue.through
            and count <= (18446744073709551615 - queue.through) - used
    }

    ## True when `seq` is currently retained as an unacknowledged pending entry.
    contains_sequence : Queue(payload), U64 -> Bool
    contains_sequence = |queue, seq| {
        seq > queue.through and seq - queue.through <= List.len(queue.pending)
    }

    ## True when `seq` is at or below the cumulative acknowledged watermark `through`.
    is_acknowledged : Queue(payload), U64 -> Bool
    is_acknowledged = |queue, seq| seq <= queue.through

    ## Sequence number of the oldest retained pending entry (`through + 1`).
    oldest_sequence : Queue(payload) -> Try(U64, [Empty, Exhausted])
    oldest_sequence = |queue| {
        used = List.len(queue.pending)
        if used == 0 { Err(Empty) }
        else if used > 18446744073709551615 - queue.through { Err(Exhausted) }
        else { Ok(queue.through + 1) }
    }

    ## Integer percentage (`0..=100`) of configured capacity currently occupied.
    ## Returns `100` when `capacity == 0` or pending items meet/exceed capacity.
    utilization_percent : Queue(payload) -> U64
    utilization_percent = |queue| {
        used = List.len(queue.pending)
        if queue.capacity == 0 or used >= queue.capacity {
            100
        } else if used <= 184467440737095516 {
            (used * 100) / queue.capacity
        } else {
            used / (queue.capacity / 100)
        }
    }

    ## Truncate unacknowledged tail entries after `keep_through` without advancing `through`.
    ## Values at or below `queue.through` clear all pending items; values beyond the tail fail with `BeyondTail`.
    drop_unsent_after : Queue(payload), U64 -> Try(Queue(payload), [BeyondTail])
    drop_unsent_after = |queue, keep_through| {
        used = List.len(queue.pending)
        keep_count = if keep_through > queue.through { keep_through - queue.through } else { 0 }
        if keep_count > used {
            Err(BeyondTail)
        } else {
            Ok({ ..queue, pending: List.take_first(queue.pending, keep_count) })
        }
    }

    ## Number of items carried by a replay batch.
    batch_len : Batch(payload) -> U64
    batch_len = |batch| List.len(batch.items)

    ## Inclusive final sequence number of a replay batch (`first + len - 1`), checking U64 overflow.
    batch_last_sequence : Batch(payload) -> Try(U64, [Empty, Exhausted])
    batch_last_sequence = |batch| {
        count = List.len(batch.items)
        if count == 0 { Err(Empty) }
        else if count - 1 > 18446744073709551615 - batch.first { Err(Exhausted) }
        else { Ok(batch.first + (count - 1)) }
    }

    ## Current cumulative acknowledged watermark (`queue.through`).
    acknowledged_through : Queue(payload) -> U64
    acknowledged_through = |queue| queue.through

    ## True when at least one pending item has been sent (`<= sent_through`) but not yet acknowledged.
    has_in_flight : Queue(payload), U64 -> Try(Bool, [BeyondTail])
    has_in_flight = |queue, sent_through| match in_flight_count(queue, sent_through) {
        Ok(count) => Ok(count > 0)
        Err(BeyondTail) => Err(BeyondTail)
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

expect match Outbox.enqueue_all(Outbox.empty(3), ["x", "y"]) {
    Ok(q) => {
        full = match Outbox.enqueue_all(q, ["z", "w"]) {
            Err(Full) => Bool.True
            _ => Bool.False
        }
        below = match Outbox.resize_capacity(q, 1) {
            Err(BelowPending) => Bool.True
            _ => Bool.False
        }
        oldest = match Outbox.peek_oldest(q) {
            Ok(entry) => entry.sequence == 1 and entry.item == "x"
            Err(_) => Bool.False
        }
        newest = match Outbox.peek_newest(q) {
            Ok(entry) => entry.sequence == 2 and entry.item == "y"
            Err(_) => Bool.False
        }
        Outbox.pending_count(q) == 2
            and oldest
            and newest
            and Outbox.has_unsent(q, 1) == Ok(Bool.True)
            and Outbox.has_unsent(q, 2) == Ok(Bool.False)
            and full
            and below
            and match Outbox.resize_capacity(q, 5) {
                Ok(resized) => Outbox.remaining_capacity(resized) == 3
                Err(_) => Bool.False
            }
            and match Outbox.acknowledge_all(q) {
                Ok(drained) => Outbox.is_empty(drained) and Outbox.tail_sequence(drained) == Ok(2)
                Err(_) => Bool.False
            }
    }
    Err(_) => Bool.False
}
expect {
    empty_q : Outbox.Queue(Str)
    empty_q = Outbox.empty(2)
    oldest = match Outbox.peek_oldest(empty_q) {
        Err(Empty) => Bool.True
        _ => Bool.False
    }
    newest = match Outbox.peek_newest(empty_q) {
        Err(Empty) => Bool.True
        _ => Bool.False
    }
    oldest and newest
}
expect match Outbox.restore(10, ["a", "b"], 3) {
    Ok(q) =>
        Outbox.next_sequence(q) == Ok(13)
            and Outbox.get_by_sequence(q, 10) == Err(AlreadyAcknowledged)
            and Outbox.get_by_sequence(q, 11) == Ok("a")
            and Outbox.get_by_sequence(q, 12) == Ok("b")
            and Outbox.get_by_sequence(q, 13) == Err(BeyondTail)
            and Outbox.in_flight_count(q, 9) == Ok(0)
            and Outbox.in_flight_count(q, 10) == Ok(0)
            and Outbox.in_flight_count(q, 11) == Ok(1)
            and Outbox.in_flight_count(q, 12) == Ok(2)
            and Outbox.in_flight_count(q, 13) == Err(BeyondTail)
            and Outbox.can_enqueue(q, 1)
            and !Outbox.can_enqueue(q, 2)
    Err(_) => Bool.False
}
expect match Outbox.restore(18446744073709551615, [], 4) {
    Ok(q) => Outbox.next_sequence(q) == Err(Exhausted) and !Outbox.can_enqueue(q, 1)
    Err(_) => Bool.False
}
expect match Outbox.restore(10, ["a", "b", "c"], 4) {
    Ok(q) =>
        Outbox.is_acknowledged(q, 10)
            and !Outbox.is_acknowledged(q, 11)
            and !Outbox.contains_sequence(q, 10)
            and Outbox.contains_sequence(q, 11)
            and Outbox.contains_sequence(q, 13)
            and !Outbox.contains_sequence(q, 14)
            and Outbox.oldest_sequence(q) == Ok(11)
            and Outbox.utilization_percent(q) == 75
            and Outbox.utilization_percent(Outbox.empty(0)) == 100
            and match Outbox.drop_unsent_after(q, 11) {
                Ok(trimmed) => Outbox.pending_count(trimmed) == 1 and Outbox.tail_sequence(trimmed) == Ok(11)
                Err(_) => Bool.False
            }
            and match Outbox.drop_unsent_after(q, 10) {
                Ok(cleared) => Outbox.is_empty(cleared) and cleared.through == 10
                Err(_) => Bool.False
            }
            and match Outbox.drop_unsent_after(q, 14) {
                Err(BeyondTail) => Bool.True
                _ => Bool.False
            }
    Err(_) => Bool.False
}
expect {
    empty_q : Outbox.Queue(Str)
    empty_q = Outbox.empty(4)
    Outbox.oldest_sequence(empty_q) == Err(Empty) and Outbox.utilization_percent(empty_q) == 0
}
expect match Outbox.restore(10, ["a", "b", "c"], 4) {
    Ok(q) =>
        Outbox.acknowledged_through(q) == 10
            and Outbox.has_in_flight(q, 10) == Ok(Bool.False)
            and Outbox.has_in_flight(q, 12) == Ok(Bool.True)
            and Outbox.has_in_flight(q, 14) == Err(BeyondTail)
            and match Outbox.replay(q, 2) {
                Ok(batch) => Outbox.batch_len(batch) == 2 and Outbox.batch_last_sequence(batch) == Ok(12)
                Err(_) => Bool.False
            }
            and Outbox.batch_last_sequence({ first: 1, items: [] }) == Err(Empty)
            and Outbox.batch_last_sequence({ first: 18446744073709551615, items: ["a", "b"] }) == Err(Exhausted)
    Err(_) => Bool.False
}
