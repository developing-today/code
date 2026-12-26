## Pure deterministic bulkhead isolation pool portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks bounded concurrent active slots and a bounded wait queue so hosts share identical admission, promotion, and shedding rules.
BulkheadPool := {}.{
    Ticket : [Active, Queued]

    State : {
        max_active : U64,
        max_queued : U64,
        active : U64,
        queued : U64,
    }

    AcquireResult : {
        state : State,
        ticket : Ticket,
    }

    ReleaseResult : {
        state : State,
        promoted : Bool,
    }

    ## Create an empty bulkhead pool with `max_active > 0` and optional `max_queued >= 0`.
    init : U64, U64 -> Try(State, [InvalidCapacity])
    init = |max_active, max_queued| {
        if max_active == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({
                max_active: max_active,
                max_queued: max_queued,
                active: 0,
                queued: 0,
            })
        }
    }

    ## Remaining immediate execution slots before new callers enter the queue.
    available_active : State -> U64
    available_active = |state| {
        if state.active >= state.max_active { 0 } else { state.max_active - state.active }
    }

    ## Remaining wait-queue slots before new callers are rejected.
    available_queue : State -> U64
    available_queue = |state| {
        if state.queued >= state.max_queued { 0 } else { state.max_queued - state.queued }
    }

    ## True when both active execution slots and wait queue are full.
    is_saturated : State -> Bool
    is_saturated = |state| state.active >= state.max_active and state.queued >= state.max_queued

    ## Request admission: immediately grants `Active`, else enqueues as `Queued`, or rejects when saturated.
    acquire : State -> Try(AcquireResult, [Rejected])
    acquire = |state| {
        if state.active < state.max_active {
            next = {
                max_active: state.max_active,
                max_queued: state.max_queued,
                active: state.active + 1,
                queued: state.queued,
            }
            Ok({ state: next, ticket: Active })
        } else if state.queued < state.max_queued {
            next = {
                max_active: state.max_active,
                max_queued: state.max_queued,
                active: state.active,
                queued: state.queued + 1,
            }
            Ok({ state: next, ticket: Queued })
        } else {
            Err(Rejected)
        }
    }

    ## Release one active slot, immediately promoting a queued caller if one is waiting.
    release_active : State -> Try(ReleaseResult, [NoActive])
    release_active = |state| {
        if state.active == 0 {
            Err(NoActive)
        } else if state.queued > 0 {
            next = {
                max_active: state.max_active,
                max_queued: state.max_queued,
                active: state.active,
                queued: state.queued - 1,
            }
            Ok({ state: next, promoted: Bool.True })
        } else {
            next = {
                max_active: state.max_active,
                max_queued: state.max_queued,
                active: state.active - 1,
                queued: 0,
            }
            Ok({ state: next, promoted: Bool.False })
        }
    }

    ## Remove one waiting caller from the queue (for caller timeout or cancellation).
    cancel_queued : State -> Try(State, [NoQueued])
    cancel_queued = |state| {
        if state.queued == 0 {
            Err(NoQueued)
        } else {
            Ok({
                max_active: state.max_active,
                max_queued: state.max_queued,
                active: state.active,
                queued: state.queued - 1,
            })
        }
    }
}

expect BulkheadPool.init(0, 4) == Err(InvalidCapacity)
expect {
    match BulkheadPool.init(2, 1) {
        Ok(s0) => {
            match BulkheadPool.acquire(s0) {
                Ok(a1) => {
                    match BulkheadPool.acquire(a1.state) {
                        Ok(a2) => {
                            match BulkheadPool.acquire(a2.state) {
                                Ok(q1) => {
                                    rejected_ok = BulkheadPool.acquire(q1.state) == Err(Rejected)
                                    sat_ok = BulkheadPool.is_saturated(q1.state) == Bool.True
                                    rel_ok = match BulkheadPool.release_active(q1.state) {
                                        Ok(r1) => {
                                            r1.promoted == Bool.True
                                                and r1.state.active == 2
                                                and r1.state.queued == 0
                                                and BulkheadPool.cancel_queued(r1.state) == Err(NoQueued)
                                                and match BulkheadPool.release_active(r1.state) {
                                                    Ok(r2) => r2.promoted == Bool.False and r2.state.active == 1
                                                    Err(_) => Bool.False
                                                }
                                        }
                                        Err(_) => Bool.False
                                    }
                                    cancel_ok = match BulkheadPool.cancel_queued(q1.state) {
                                        Ok(c1) => c1.queued == 0 and BulkheadPool.available_queue(c1) == 1
                                        Err(_) => Bool.False
                                    }
                                    a1.ticket == Active
                                        and a2.ticket == Active
                                        and q1.ticket == Queued
                                        and BulkheadPool.available_active(a2.state) == 0
                                        and BulkheadPool.release_active(s0) == Err(NoActive)
                                        and rejected_ok
                                        and sat_ok
                                        and rel_ok
                                        and cancel_ok
                                }
                                Err(_) => Bool.False
                            }
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
