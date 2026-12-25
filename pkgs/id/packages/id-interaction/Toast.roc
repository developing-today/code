## Platform-neutral bounded notification toast queue with severity levels and monotonic expiry.
Toast := {}.{
    Severity := [Info, Success, Warning, Error].{}

    Item := {
        id : U64,
        severity : [Info, Success, Warning, Error],
        message : Str,
        expires_at_ms : U64,
    }.{}

    Queue := {
        items : List(Item),
        capacity : U64,
        next_id : U64,
    }.{}

    u64_max : U64
    u64_max = 18446744073709551615

    ## Initialize an empty toast queue with positive `capacity`.
    init : U64 -> Try(Queue, [InvalidCapacity])
    init = |capacity| {
        if capacity == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({
                items: [],
                capacity,
                next_id: 1,
            })
        }
    }

    ## Push a new toast at `now_ms` with `ttl_ms` (0 means sticky / no auto-expiry).
    ## Drops the oldest toast when the queue is already at `capacity`.
    push : Queue, [Info, Success, Warning, Error], Str, U64, U64 -> Try(Queue, [EmptyMessage, Exhausted])
    push = |queue, severity, raw_message, now_ms, ttl_ms| {
        message = Str.trim(raw_message)
        if Str.is_empty(message) {
            Err(EmptyMessage)
        } else if queue.next_id == 0 {
            Err(Exhausted)
        } else {
            expires = if ttl_ms == 0 { 0 } else { add_sat(now_ms, ttl_ms) }
            item = {
                id: queue.next_id,
                severity,
                message,
                expires_at_ms: expires,
            }
            trimmed =
                if List.len(queue.items) >= queue.capacity {
                    List.drop_first(queue.items, (List.len(queue.items) - queue.capacity) + 1)
                } else {
                    queue.items
                }
            next_id = if queue.next_id == u64_max { 0 } else { queue.next_id + 1 }
            Ok({
                items: List.append(trimmed, item),
                capacity: queue.capacity,
                next_id,
            })
        }
    }

    ## Dismiss a single toast by `id`.
    dismiss : Queue, U64 -> Queue
    dismiss = |queue, id| {
        {
            items: List.keep_if(queue.items, |it| it.id != id),
            capacity: queue.capacity,
            next_id: queue.next_id,
        }
    }

    ## Dismiss all active toasts while keeping `capacity` and monotonic `next_id`.
    dismiss_all : Queue -> Queue
    dismiss_all = |queue| {
        {
            items: [],
            capacity: queue.capacity,
            next_id: queue.next_id,
        }
    }

    ## Remove all non-sticky toasts whose `expires_at_ms <= now_ms`.
    prune_expired : Queue, U64 -> Queue
    prune_expired = |queue, now_ms| {
        kept = List.keep_if(queue.items, |it| {
            it.expires_at_ms == 0 or it.expires_at_ms > now_ms
        })
        {
            items: kept,
            capacity: queue.capacity,
            next_id: queue.next_id,
        }
    }

    ## Number of currently active toasts.
    count : Queue -> U64
    count = |queue| List.len(queue.items)

    ## True when no toasts are active.
    is_empty : Queue -> Bool
    is_empty = |queue| List.is_empty(queue.items)

    ## True when any active toast has `severity`.
    has_severity : Queue, [Info, Success, Warning, Error] -> Bool
    has_severity = |queue, severity| List.any(queue.items, |it| it.severity == severity)

    ## Earliest auto-expiry deadline across active non-sticky toasts, or `Err(NoneScheduled)`.
    next_expiry_ms : Queue -> Try(U64, [NoneScheduled])
    next_expiry_ms = |queue| {
        List.walk(queue.items, Err(NoneScheduled), |acc, it| {
            if it.expires_at_ms == 0 {
                acc
            } else {
                match acc {
                    Err(_) => Ok(it.expires_at_ms)
                    Ok(best) => if it.expires_at_ms < best { Ok(it.expires_at_ms) } else { Ok(best) }
                }
            }
        })
    }

    add_sat : U64, U64 -> U64
    add_sat = |a, b| if a > u64_max - b { u64_max } else { a + b }
}

expect Toast.init(0) == Err(InvalidCapacity)
expect {
    match Toast.init(2) {
        Err(_) => Bool.False
        Ok(q0) => {
            empty_err = Toast.push(q0, Info, "   ", 100, 1000)
            match Toast.push(q0, Info, "Saved", 100, 1000) {
                Err(_) => Bool.False
                Ok(q1) => {
                    match Toast.push(q1, Error, "Offline", 200, 0) {
                        Err(_) => Bool.False
                        Ok(q2) => {
                            match Toast.push(q2, Success, "Synced", 300, 500) {
                                Err(_) => Bool.False
                                Ok(q3) => {
                                    q4 = Toast.prune_expired(q3, 800)
                                    q5 = Toast.dismiss(q4, 2)
                                    empty_err == Err(EmptyMessage)
                                        and Toast.count(q3) == 2
                                        and Toast.has_severity(q3, Error) == Bool.True
                                        and Toast.has_severity(q3, Info) == Bool.False
                                        and Toast.next_expiry_ms(q3) == Ok(800)
                                        and Toast.count(q4) == 1
                                        and Toast.next_expiry_ms(q4) == Err(NoneScheduled)
                                        and Toast.is_empty(q5) == Bool.True
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
