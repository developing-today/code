## Schedule, replace and cancel keyed work with deterministic dispatch order.
Agenda := {}.{
    Job := { key : Str, due : U64, payload : Str }.{
        is_eq : Job, Job -> Bool
        is_eq = |a, b| a.key == b.key and a.due == b.due and a.payload == b.payload
    }
    Batch := { ready : List(Job), pending : List(Job) }.{
        is_eq : Batch, Batch -> Bool
        is_eq = |a, b| a.ready == b.ready and a.pending == b.pending
    }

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

    ## Whether a pending job is currently scheduled under `key`.
    has_key : List(Job), Str -> Bool
    has_key = |jobs, key| List.fold(jobs, Bool.False, |seen, job|
        if seen { Bool.True } else { job.key == key })

    ## Look up the pending job scheduled under `key`.
    find : List(Job), Str -> Try(Job, [NotFound])
    find = |jobs, key| List.fold_until(jobs, Err(NotFound), |acc, job|
        if job.key == key { Break(Ok(job)) } else { Continue(acc) })

    ## Count jobs due at or before `now` without allocating drain batches.
    due_count : List(Job), U64 -> U64
    due_count = |jobs, now| List.fold(jobs, 0, |count, job|
        if job.due <= now { count + 1 } else { count })

    ## Relative wait duration from `now` until the earliest deadline.
    next_delay : List(Job), U64 -> [Idle, ReadyNow, Wait(U64)]
    next_delay = |jobs, now| match Agenda.wake(jobs) {
        Idle => Idle
        At(deadline) => if deadline <= now { ReadyNow } else { Wait(deadline - now) }
    }

    ## True when at least one job is due at or before `now`.
    has_due : List(Job), U64 -> Bool
    has_due = |jobs, now| List.fold(jobs, Bool.False, |seen, job|
        if seen { Bool.True } else { job.due <= now })

    ## Count jobs scheduled strictly after `now` without allocating drain batches.
    pending_count : List(Job), U64 -> U64
    pending_count = |jobs, now| List.fold(jobs, 0, |count, job|
        if job.due > now { count + 1 } else { count })

    ## Update the deadline of an existing keyed job while preserving its payload.
    ## Returns `jobs` unchanged when `key` is not scheduled.
    reschedule : List(Job), Str, U64 -> List(Job)
    reschedule = |jobs, key, new_due| match Agenda.find(jobs, key) {
        Err(_) => jobs
        Ok(job) => Agenda.schedule(jobs, { key: job.key, due: new_due, payload: job.payload })
    }

    ## Schedule `job` only when no pending job already uses `job.key`.
    schedule_if_absent : List(Job), Job -> List(Job)
    schedule_if_absent = |jobs, job| if Agenda.has_key(jobs, job.key) { jobs } else { List.append(jobs, job) }
}

expect Agenda.has_key([{ key: "sync", due: 10, payload: "p" }], "sync") == Bool.True
expect Agenda.has_key([{ key: "sync", due: 10, payload: "p" }], "other") == Bool.False
expect (match Agenda.find([{ key: "sync", due: 10, payload: "p" }], "sync") { Ok(got__) => got__.key == "sync" and got__.due == 10 and got__.payload == "p", _ => Bool.False })
expect (match Agenda.find([], "sync") { Err(NotFound) => Bool.True, _ => Bool.False })
expect Agenda.due_count([{ key: "a", due: 5, payload: "" }, { key: "b", due: 12, payload: "" }], 5) == 1
expect Agenda.next_delay([], 10) == Idle
expect Agenda.next_delay([{ key: "a", due: 5, payload: "" }], 10) == ReadyNow
expect Agenda.next_delay([{ key: "a", due: 25, payload: "" }, { key: "b", due: 18, payload: "" }], 10) == Wait(8)
expect Agenda.has_due([{ key: "a", due: 5, payload: "" }, { key: "b", due: 12, payload: "" }], 5) == Bool.True
expect Agenda.has_due([{ key: "a", due: 8, payload: "" }], 5) == Bool.False
expect Agenda.has_due([], 5) == Bool.False
expect Agenda.pending_count([{ key: "a", due: 5, payload: "" }, { key: "b", due: 12, payload: "" }], 5) == 1
expect Agenda.pending_count([], 5) == 0
expect (match Agenda.find(Agenda.reschedule([{ key: "sync", due: 10, payload: "p" }], "sync", 25), "sync") {
    Ok(got__) => got__.due == 25 and got__.payload == "p"
    _ => Bool.False
})
expect Agenda.reschedule([{ key: "sync", due: 10, payload: "p" }], "missing", 25) == [{ key: "sync", due: 10, payload: "p" }]
expect Agenda.schedule_if_absent([{ key: "sync", due: 10, payload: "first" }], { key: "sync", due: 20, payload: "second" }) == [{ key: "sync", due: 10, payload: "first" }]
expect List.len(Agenda.schedule_if_absent([{ key: "sync", due: 10, payload: "first" }], { key: "flush", due: 20, payload: "second" })) == 2
