import runtime.Request
import runtime.Backoff
import runtime.Debounce
import runtime.Agenda
import runtime.History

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
expect {
    armed = Debounce.arm(10, 40)
    disarmed = Debounce.cancel(armed)
    !Debounce.is_armed(Debounce.idle) and
        Debounce.is_armed(armed) and
        !Debounce.is_armed(disarmed) and
        !Debounce.is_due(armed, 9) and
        !Debounce.is_due(armed, 49) and
        Debounce.is_due(armed, 50) and
        !Debounce.is_due(disarmed, 100)
}
expect match (Debounce.deadline(Debounce.idle), Debounce.deadline(Debounce.arm(10, 40)), Debounce.deadline(Debounce.arm(18446744073709551610, 20))) {
    (Idle, At(50), At(18446744073709551615)) => Bool.True
    _ => Bool.False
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

# Oracle: remaining, exhausted, and O(log ceiling) saturating total_wait match Backoff.next.
expect Backoff.remaining(policy, 0) == 4
expect Backoff.remaining(policy, 3) == 1
expect Backoff.remaining(policy, 4) == 0
expect Backoff.remaining(policy, 99) == 0
expect !Backoff.exhausted(policy, 3)
expect Backoff.exhausted(policy, 4)
expect Backoff.total_wait(policy) == 53
expect Backoff.total_wait({ initial: 25, ceiling: 19, retries: 3 }) == 57
expect Backoff.total_wait({ initial: 0, ceiling: 100, retries: 10 }) == 0
expect Backoff.total_wait({ initial: 10, ceiling: 0, retries: 10 }) == 0
expect Backoff.total_wait({ initial: 10, ceiling: 100, retries: 0 }) == 0
expect Backoff.total_wait({ initial: 1, ceiling: 18446744073709551615, retries: 18446744073709551615 }) == 18446744073709551615
