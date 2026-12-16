## Detect repeats, missing events and snapshot boundaries on an ordered stream.
Cursor := {}.{
    ## Sequence zero is the initial position. Only commit Apply after persisting the event.
    inspect : U64, U64 -> [InvalidSequence, Duplicate, Apply(U64), Gap(U64)]
    inspect = |committed, incoming| {
        if incoming == 0 { InvalidSequence }
        else if incoming <= committed { Duplicate }
        else if incoming - committed == 1 { Apply(incoming) }
        else { Gap(committed + 1) }
    }

    ## The server retains every event in (pruned_through, head].
    ## Never silently roll a local cursor back if a peer is behind.
    resume : U64, U64, U64 -> [InvalidBounds, PeerBehind, CaughtUp, Snapshot, ReplayFrom(U64)]
    resume = |committed, pruned_through, head| {
        if pruned_through > head { InvalidBounds }
        else if committed > head { PeerBehind }
        else if committed == head { CaughtUp }
        else if committed < pruned_through { Snapshot }
        else { ReplayFrom(committed + 1) }
    }
}
