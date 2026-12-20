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

    ## Find the longest gap-free prefix after a saved cursor. Only pass
    ## sequence IDs whose corresponding records the caller has verified.
    ## Unordered input, duplicate IDs and past sequences do not advance it
    ## through a gap. This is a pure count, not storage or authentication.
    contiguous_through : U64, List(U64) -> U64
    contiguous_through = |committed, sequences| {
        known = Dict.from_list(List.map(sequences, |sequence| (sequence, Bool.True)))
        advance(committed, known)
    }

    ## Advance only inside a caller-selected replay window. Pass verified
    ## sequence IDs, not untrusted advertisements. A bound at or behind the
    ## saved cursor cannot move it backwards.
    contiguous_in_window : U64, U64, List(U64) -> U64
    contiguous_in_window = |committed, through, sequences| {
        if through <= committed {
            committed
        } else {
            relevant = List.keep_if(sequences, |sequence| sequence > committed and sequence <= through)
            contiguous_through(committed, relevant)
        }
    }

    advance : U64, Dict(U64, Bool) -> U64
    advance = |committed, known| {
        if committed == 18446744073709551615 { committed }
        else {
            next = committed + 1
            if Dict.contains(known, next) { advance(next, known) } else { committed }
        }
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

    ## A bounded inclusive window of retained events to fetch next.
    ## A zero budget refuses replay only, without concealing a peer that
    ## needs a snapshot or other state. This does not advance the cursor.
    replay_window : U64, U64, U64, U64 -> [InvalidBounds, PeerBehind, CaughtUp, Snapshot, EmptyBudget, Replay({ first : U64, last : U64 })]
    replay_window = |committed, pruned_through, head, limit| match resume(committed, pruned_through, head) {
        InvalidBounds => InvalidBounds
        PeerBehind => PeerBehind
        CaughtUp => CaughtUp
        Snapshot => Snapshot
        ReplayFrom(first) => {
            if limit == 0 {
                EmptyBudget
            } else {
                remaining = head - committed
                count = if limit < remaining { limit } else { remaining }
                Replay({ first, last: committed + count })
            }
        }
    }

    ## Number of events behind `head`, saturating at zero when `committed >= head`.
    lag : U64, U64 -> U64
    lag = |committed, head| if committed >= head { 0 } else { head - committed }

    ## True when `committed` fell behind `pruned_through` under valid bounds.
    needs_snapshot : U64, U64, U64 -> Bool
    needs_snapshot = |committed, pruned_through, head| match resume(committed, pruned_through, head) {
        Snapshot => Bool.True
        _ => Bool.False
    }

    ## True when `committed == head` under valid bounds (`pruned_through <= head`).
    is_caught_up : U64, U64, U64 -> Bool
    is_caught_up = |committed, pruned_through, head| match resume(committed, pruned_through, head) {
        CaughtUp => Bool.True
        _ => Bool.False
    }

    ## Count of missing events strictly between `committed` and `incoming` (0 when no gap).
    missing_before : U64, U64 -> U64
    missing_before = |committed, incoming| {
        if incoming <= committed { 0 }
        else { incoming - committed - 1 }
    }
}

expect Cursor.inspect(0, 0) == InvalidSequence
expect Cursor.inspect(5, 5) == Duplicate
expect Cursor.inspect(5, 6) == Apply(6)
expect Cursor.inspect(5, 9) == Gap(6)
expect Cursor.missing_before(5, 5) == 0
expect Cursor.missing_before(5, 6) == 0
expect Cursor.missing_before(5, 9) == 3
expect Cursor.missing_before(0, 18446744073709551615) == 18446744073709551614
expect Cursor.lag(4, 10) == 6
expect Cursor.lag(10, 10) == 0
expect Cursor.lag(12, 10) == 0
expect Cursor.needs_snapshot(2, 5, 10) == Bool.True
expect Cursor.needs_snapshot(5, 5, 10) == Bool.False
expect Cursor.needs_snapshot(2, 12, 10) == Bool.False
expect Cursor.is_caught_up(10, 5, 10) == Bool.True
expect Cursor.is_caught_up(9, 5, 10) == Bool.False
expect Cursor.is_caught_up(10, 11, 10) == Bool.False
expect Cursor.contiguous_through(2, [5, 3, 4, 3, 1]) == 5
expect Cursor.contiguous_in_window(2, 4, [5, 3, 4]) == 4
expect Cursor.replay_window(5, 5, 10, 3) == Replay({ first: 6, last: 8 })
expect Cursor.replay_window(5, 5, 10, 0) == EmptyBudget
