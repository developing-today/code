import runtime.Request
import runtime.Backoff
import runtime.Debounce
import runtime.Agenda
import runtime.History
import runtime.RateLimit
import runtime.CircuitBreaker
import runtime.Lease
import runtime.RetryBudget
import runtime.Semaphore
import runtime.SlidingWindow
import runtime.HealthGate
import runtime.TimeoutBudget
import runtime.Cooldown
import runtime.HeartbeatWatch
import runtime.HedgeTimer
import runtime.ConcurrencyCap
import runtime.DeadLetterCap
import runtime.WarmupRamp
import runtime.BatchFlush
import runtime.IdleTimeout
import runtime.ThrottleGate
import runtime.DrainGate
import runtime.BulkheadPool
import runtime.CircuitWindow
import runtime.EpochBarrier

Consumer := {}.{}

# Oracle: latest-start-wins. Stale replies cannot consume the live ticket.
expect match Request.begin(Request.initial) {
    Err(_) => Bool.False
    Ok(first) => match Request.begin(first) {
        Err(_) => Bool.False
        Ok(second) => {
            stale = Request.complete(second, first.ticket)
            live = Request.complete(stale.state, second.ticket)
            duplicate = Request.complete(live.state, second.ticket)
            cancelled = Request.complete(Request.cancel(second), second.ticket)
            !stale.accepted and live.accepted and !duplicate.accepted and !cancelled.accepted
        }
    }
}

expect match Request.begin({ ticket: 18446744073709551615, active: Bool.False }) {
    Err(Request.Failure.Exhausted) => Bool.True
    Ok(_) => Bool.False
}

# Oracle: min(initial * 2^used, ceiling), then no retry after the budget.
policy : Backoff.Policy
policy = { initial: 5, ceiling: 19, retries: 4 }
expect match (Backoff.next(policy, 0), Backoff.next(policy, 1), Backoff.next(policy, 2)) {
    (Backoff.Decision.Wait(5), Backoff.Decision.Wait(10), Backoff.Decision.Wait(19)) => Bool.True
    _ => Bool.False
}
expect match Backoff.next(policy, 4) {
    Backoff.Decision.Stop => Bool.True
    _ => Bool.False
}
expect match Backoff.next({ initial: 1, ceiling: 18446744073709551615, retries: 999 }, 500) {
    Backoff.Decision.Wait(18446744073709551615) => Bool.True
    _ => Bool.False
}

# Oracle: no release before the most recent trailing edge, and exactly one at or after it.
deadline : U64 -> Bool
deadline = |delay| {
    armed = Debounce.arm(17, delay)
    early = Debounce.poll(armed, 16 + delay)
    due = Debounce.poll(early.state, 17 + delay)
    late = Debounce.poll(due.state, 18 + delay)
    !early.fire and due.fire and !late.fire
}
expect List.all([0, 1, 2, 15, 16, 17, 10000], deadline)
expect match Debounce.remaining(Debounce.arm(10, 40), 35) {
    In(15) => Bool.True
    _ => Bool.False
}
expect Debounce.deadline(Debounce.arm(10, 40)) == Ok(50)
expect Debounce.deadline(Debounce.idle) == Err(Idle)
expect {
    flushed = Debounce.flush(Debounce.arm(10, 40))
    flushed.fire and !Debounce.is_armed(flushed.state)
}
expect {
    kept = Debounce.arm_unless_armed(Debounce.arm(10, 40), 25, 40)
    Debounce.deadline(kept) == Ok(50)
}

# Oracle: stable partition by deadline after replacement and cancellation.
jobs : List(Agenda.Job)
jobs = List.fold([
    { key: "save", due: 1, payload: "old" },
    { key: "sync", due: 4, payload: "b" },
    { key: "report", due: 2, payload: "c" },
    { key: "save", due: 3, payload: "new" },
    { key: "discard", due: 0, payload: "e" },
], [], Agenda.schedule)
pending : List(Agenda.Job)
pending = Agenda.cancel(jobs, "discard")
batch : Agenda.Batch
batch = Agenda.drain(pending, 3)
expect match Agenda.wake(pending) {
    At(2) => Bool.True
    _ => Bool.False
}
expect List.map(batch.ready, |job| job.payload) == ["c", "new"]
expect List.map(batch.pending, |job| job.key) == ["sync"]
expect List.is_empty(Agenda.drain(batch.pending, 3).ready)

# Oracle: bounded linear edit history, cursor moves are inverses when possible.
edits : History.State
edits = List.fold(["b", "c", "d"], History.start("a", 2), History.push)
rewound : History.State
rewound = History.undo(edits)
expect History.undo(History.undo(rewound)).current == "b"
expect History.redo(History.push(rewound, "c")).current == "d"
expect History.redo(History.push(rewound, "branch")).current == "branch"

# Exhaustively check all short traces for capacities zero through three.
bounded : History.State, U64 -> Bool
bounded = |state, depth| {
    if List.len(state.past) + List.len(state.future) > state.capacity {
        Bool.False
    } else if depth == 0 { Bool.True }
    else {
        bounded(History.undo(state), depth - 1) and
            bounded(History.redo(state), depth - 1) and
            bounded(History.push(state, "X"), depth - 1) and
            bounded(History.push(state, "Y"), depth - 1)
    }
}
expect List.all([0, 1, 2, 3], |capacity| bounded(History.start("", capacity), 4))

# Oracle: Backoff remaining budget and saturating total_wait sum.
expect Backoff.remaining(policy, 0) == 4
expect Backoff.remaining(policy, 3) == 1
expect Backoff.remaining(policy, 4) == 0
expect Backoff.remaining(policy, 99) == 0
expect Backoff.total_wait(policy) == 53
expect Backoff.total_wait({ initial: 5, ceiling: 19, retries: 0 }) == 0
expect Backoff.total_wait({ initial: 18446744073709551615, ceiling: 18446744073709551615, retries: 4 }) == 18446744073709551615

# Oracle: History can_undo, can_redo, and clear preserve current snapshot and capacity.
expect !History.can_undo(History.start("a", 2))
expect !History.can_redo(History.start("a", 2))
expect History.can_undo(rewound) and History.can_redo(rewound)
cleared : History.State
cleared = History.clear(rewound)
expect cleared.current == rewound.current and cleared.capacity == rewound.capacity
expect !History.can_undo(cleared) and !History.can_redo(cleared)

## RateLimit: a full bucket allows a burst, then asks the caller to wait.
expect {
    match RateLimit.init(2, 1, 0) {
        Err(_) => Bool.False
        Ok(full) => match RateLimit.try_take(full, 2, 0) {
            Err(_) => Bool.False
            Ok(burst) => burst.allowed and RateLimit.available(burst.bucket, 0) == 0 and RateLimit.wait_ms(burst.bucket, 1, 0) == Ok(1000)
        }
    }
}

## A breaker starts closed; a vacant lease is expired and has no time left.
expect match CircuitBreaker.init({ failure_threshold: 2, success_threshold: 1, cooldown_ms: 1000, half_open_max_probes: 1 }) {
    Ok(breaker) => CircuitBreaker.is_closed(breaker)
    Err(_) => Bool.False
}
expect Lease.is_expired(Lease.vacant, 0) and Lease.remaining_ms(Lease.vacant, 100) == 0

## RetryBudget, Semaphore: one public behaviour each, through the package.
expect RetryBudget.new(0, 0, 2000, 2) == Err(InvalidWindow)
expect Semaphore.init(0) == Err(InvalidCapacity)

## SlidingWindow: one public behaviour each, through the package.
expect SlidingWindow.init(0, 1000, 0) == Err(InvalidLimit)

## HealthGate, TimeoutBudget: one public behaviour each, through the package.
expect HealthGate.init(0, 2, 5_000, 100) == Err(InvalidThreshold)
expect TimeoutBudget.init(0, 1_000) == Err(InvalidBudget)

## Cooldown, HeartbeatWatch: one public behaviour each, through the package.
expect Cooldown.init(0) == Err(InvalidInterval)
expect HeartbeatWatch.init(0, 5_000, 100) == Err(InvalidConfig)

## HeartbeatWatch.health_at replaces id-sync's retired PeerHeartbeat (#32030).
expect {
    match HeartbeatWatch.init(1_000, 3_000, 0) {
        Ok(w) => HeartbeatWatch.health_at(w, 500) == Alive and HeartbeatWatch.health_at(w, 1_500) == Suspect and HeartbeatWatch.health_at(w, 3_000) == Dead
        Err(_) => Bool.False
    }
}

expect HedgeTimer.init(100, 0, 1_000) == Err(InvalidConfig)

expect ConcurrencyCap.init(5, 4, 1, 5_000) == Err(InvalidConfig)

expect DeadLetterCap.init(2, 0) == Err(InvalidConfig)

expect WarmupRamp.init(0, 1000, 50, 10) == Err(InvalidConfig)

expect BatchFlush.init(10, 0) == Err(InvalidPolicy)

## IdleTimeout: one public behaviour each, through the package.
expect IdleTimeout.init(0, 0) == Err(InvalidConfig)

## ThrottleGate: one public behaviour each, through the package.
expect ThrottleGate.init(0) == Err(InvalidInterval)

## DrainGate: one public behaviour each, through the package.
expect DrainGate.init(0) == Err(InvalidCapacity)

## BulkheadPool, CircuitWindow, EpochBarrier: one public behaviour each, through the package.
expect BulkheadPool.init(0, 4) == Err(InvalidCapacity)
expect CircuitWindow.init(0, 1, 1) == Err(InvalidConfig)
expect EpochBarrier.init(1, 0) == Err(InvalidQuorum)
