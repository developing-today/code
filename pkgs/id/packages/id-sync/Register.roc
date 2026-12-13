import LogicalClock

## Merge a single replicated text field, retaining deletions as stamped tombstones.
Register := {}.{
    Entry := { stamp : LogicalClock.Stamp, content : [Present(Str), Deleted] }.{}

    ## A stamp must identify exactly one write, including a possible deletion.
    merge : Entry, Entry -> Try(Entry, [StampReused])
    merge = |a, b| match LogicalClock.compare(a.stamp, b.stamp) {
        Earlier => Ok(b)
        Later => Ok(a)
        Same => if a.content == b.content { Ok(a) } else { Err(StampReused) }
    }

    ## Incorporate a batch from a peer into the existing field.
    merge_all : Entry, List(Entry) -> Try(Entry, [StampReused])
    merge_all = |current, changes| merge_at(current, changes, 0)
}

merge_at : Register.Entry, List(Register.Entry), U64 -> Try(Register.Entry, [StampReused])
merge_at = |current, changes, index| match List.get(changes, index) {
    Err(_) => Ok(current)
    Ok(change) => match Register.merge(current, change) {
        Err(problem) => Err(problem)
        Ok(next) => merge_at(next, changes, index + 1)
    }
}
