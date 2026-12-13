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
}
