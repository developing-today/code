## Schedule, replace and cancel keyed work with deterministic dispatch order.
Agenda := {}.{
    Job := { key : Str, due : U64, payload : Str }.{}
    Batch := { ready : List(Job), pending : List(Job) }.{}

    ## A new job replaces any pending job under its key and moves to the back.
    schedule : List(Job), Job -> List(Job)
    schedule = |jobs, job| List.append(cancel(jobs, job.key), job)

    cancel : List(Job), Str -> List(Job)
    cancel = |jobs, key| List.keep_if(jobs, |job| job.key != key)

    ## True when a job with the given key is currently scheduled.
    has_key : List(Job), Str -> Bool
    has_key = |jobs, key| !List.is_empty(List.keep_if(jobs, |job| job.key == key))

    ## Look up the scheduled job for a key without removing it.
    get : List(Job), Str -> Try(Job, [NotFound])
    get = |jobs, key| match List.first(List.keep_if(jobs, |job| job.key == key)) {
        Ok(job) => Ok(job)
        Err(_) => Err(NotFound)
    }

    ## Look up the absolute deadline for a scheduled key.
    next_due : List(Job), Str -> Try(U64, [NotFound])
    next_due = |jobs, key| match get(jobs, key) {
        Ok(job) => Ok(job.due)
        Err(NotFound) => Err(NotFound)
    }

    ## Count how many jobs are due at or before `now` without allocating a batch.
    ready_count : List(Job), U64 -> U64
    ready_count = |jobs, now| List.fold(jobs, 0, |count, job| if job.due <= now { count + 1 } else { count })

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
}

expect {
    empty : List(Agenda.Job)
    empty = []
    !Agenda.has_key(empty, "sync")
        and Agenda.ready_count(empty, 100) == 0
        and match Agenda.wake(empty) {
            Idle => Bool.True
            At(_) => Bool.False
        }
}

expect {
    q = []
        |> Agenda.schedule({ key: "save", due: 10, payload: "v1" })
        |> Agenda.schedule({ key: "sync", due: 25, payload: "s1" })
        |> Agenda.schedule({ key: "save", due: 15, payload: "v2" })
    Agenda.has_key(q, "save")
        and !Agenda.has_key(q, "missing")
        and Agenda.ready_count(q, 14) == 0
        and Agenda.ready_count(q, 15) == 1
        and Agenda.ready_count(q, 25) == 2
        and match Agenda.get(q, "save") {
            Ok(job) => job.due == 15 and job.payload == "v2"
            Err(_) => Bool.False
        }
        and match Agenda.next_due(q, "sync") {
            Ok(due) => due == 25
            Err(_) => Bool.False
        }
        and match Agenda.next_due(q, "missing") {
            Err(NotFound) => Bool.True
            Ok(_) => Bool.False
        }
}
