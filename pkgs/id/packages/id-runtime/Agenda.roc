## Schedule, replace and cancel keyed work with deterministic dispatch order.
Agenda := {}.{
    Job := { key : Str, due : U64, payload : Str }.{}
    Batch := { ready : List(Job), pending : List(Job) }.{}

    ## A new job replaces any pending job under its key and moves to the back.
    schedule : List(Job), Job -> List(Job)
    schedule = |jobs, job| List.append(cancel(jobs, job.key), job)

    cancel : List(Job), Str -> List(Job)
    cancel = |jobs, key| List.keep_if(jobs, |job| job.key != key)

    ## Dispatch in insertion order. Keep only pending jobs in the next state.
    drain : List(Job), U64 -> Batch
    drain = |jobs, now| {
        ready: List.keep_if(jobs, |job| job.due <= now),
        pending: List.keep_if(jobs, |job| job.due > now),
    }

    ## Earliest absolute deadline, so a host can sleep between wake-ups.
    wake : List(Job) -> [Idle, At(U64)]
    wake = |jobs| match List.first(jobs) {
        Err(_) => Idle
        Ok(first) => At(List.fold(jobs, first.due, |best, job|
            if job.due < best { job.due } else { best }))
    }

    ## True when no jobs are scheduled.
    is_empty : List(Job) -> Bool
    is_empty = |jobs| List.is_empty(jobs)

    ## Total number of scheduled jobs awaiting dispatch.
    pending_count : List(Job) -> U64
    pending_count = |jobs| List.len(jobs)

    ## True when a job with the given key is currently scheduled.
    has_key : List(Job), Str -> Bool
    has_key = |jobs, key| List.any(jobs, |job| job.key == key)

    ## Number of jobs whose deadline is at or before `now`.
    ready_count : List(Job), U64 -> U64
    ready_count = |jobs, now| List.len(List.keep_if(jobs, |job| job.due <= now))

    ## True when at least one job is ready to dispatch at `now`.
    has_ready : List(Job), U64 -> Bool
    has_ready = |jobs, now| List.any(jobs, |job| job.due <= now)
}

# Unit expectations for Agenda scheduling, replacement, drain, wake, and queries.
expect {
    j1 = { key: "sync", due: 50, payload: "first" }
    j2 = { key: "ping", due: 20, payload: "hb" }
    j1_replaced = { key: "sync", due: 30, payload: "second" }
    q0 = Agenda.schedule([], j1)
    q1 = Agenda.schedule(q0, j2)
    q2 = Agenda.schedule(q1, j1_replaced)
    batch = Agenda.drain(q2, 25)
    after_cancel = Agenda.cancel(q2, "ping")

    Agenda.is_empty([]) == Bool.True and
        Agenda.wake([]) == Idle and
        Agenda.pending_count(q2) == 2 and
        Agenda.has_key(q2, "sync") == Bool.True and
        Agenda.has_key(q2, "missing") == Bool.False and
        Agenda.wake(q2) == At(20) and
        Agenda.ready_count(q2, 25) == 1 and
        Agenda.has_ready(q2, 10) == Bool.False and
        Agenda.has_ready(q2, 20) == Bool.True and
        List.len(batch.ready) == 1 and
        List.len(batch.pending) == 1 and
        Agenda.has_key(after_cancel, "ping") == Bool.False
}
