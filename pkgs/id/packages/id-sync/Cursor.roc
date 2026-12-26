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

    ## Number of unseen events between `committed` and `head` (saturates at 0).
    lag : U64, U64 -> U64
    lag = |committed, head| if head > committed { head - committed } else { 0 }

    ## True when the local cursor has reached or passed `head`.
    is_caught_up : U64, U64 -> Bool
    is_caught_up = |committed, head| committed >= head

    ## True when resuming from `committed` requires a snapshot before replay.
    needs_snapshot : U64, U64, U64 -> Bool
    needs_snapshot = |committed, pruned_through, head| match resume(committed, pruned_through, head) {
        Snapshot => Bool.True
        _ => Bool.False
    }

    ## Inclusive event count in a replay window `{ first, last }` (0 if inverted).
    window_len : { first : U64, last : U64 } -> U64
    window_len = |window| if window.last < window.first { 0 } else { window.last - window.first + 1 }

    ## Next sequence ID expected after `committed`, saturating at `U64` max.
    next_expected : U64 -> U64
    next_expected = |committed| if committed == 18446744073709551615 { committed } else { committed + 1 }

    ## True when `sequence` lies within the inclusive window `[first, last]`.
    is_in_window : U64, { first : U64, last : U64 } -> Bool
    is_in_window = |sequence, window| window.first <= window.last and sequence >= window.first and sequence <= window.last

    ## Ceiling number of replay pages of size `limit` required to reach `head`.
    ## Returns `0` when already caught up or when `limit == 0`.
    replay_pages : U64, U64, U64 -> U64
    replay_pages = |committed, head, limit| {
        remaining = lag(committed, head)
        if remaining == 0 or limit == 0 {
            0
        } else {
            ((remaining - 1) / limit) + 1
        }
    }

    ## Advance `committed` to `incoming` only when `incoming` is the immediate next sequence ID.
    advance_if_next : U64, U64 -> U64
    advance_if_next = |committed, incoming| match inspect(committed, incoming) {
        Apply(next) => next
        _ => committed
    }

    ## Events still remaining up to `head` after applying an inclusive replay window.
    remaining_after_window : U64, { first : U64, last : U64 } -> U64
    remaining_after_window = |head, window| {
        if window.last < window.first {
            head
        } else if head > window.last {
            head - window.last
        } else {
            0
        }
    }

    ## Count of retained events in `(pruned_through, head]`, saturating at 0.
    retained_count : U64, U64 -> U64
    retained_count = |pruned_through, head| if head > pruned_through { head - pruned_through } else { 0 }

    ## True when a positive sequence ID falls at or behind `pruned_through`.
    is_pruned : U64, U64 -> Bool
    is_pruned = |sequence, pruned_through| sequence > 0 and sequence <= pruned_through

    ## Number of strictly missing sequence IDs between `committed` and `incoming`.
    gap_size : U64, U64 -> U64
    gap_size = |committed, incoming| {
        if incoming > committed and incoming - committed > 1 {
            incoming - committed - 1
        } else {
            0
        }
    }

    ## Overflow-safe `0..=1000` permille sync progress of `committed` toward `head`.
    sync_progress_permille : U64, U64 -> U64
    sync_progress_permille = |committed, head| {
        if committed >= head {
            1000
        } else if committed <= 18446744073709551 {
            (committed * 1000) / head
        } else {
            raw = committed / (head / 1000)
            ## The rounded denominator can produce 1000 before committed reaches head.
            if raw >= 1000 { 999 } else { raw }
        }
    }

    ## Clamp an inclusive replay window so `last` never exceeds `head`.
    ## Returns an empty inverted window `{ first: 1, last: 0 }` when no sequences remain in range.
    clamp_window : U64, { first : U64, last : U64 } -> { first : U64, last : U64 }
    clamp_window = |head, window| {
        if window.last < window.first or head < window.first {
            { first: 1, last: 0 }
        } else if window.last > head {
            { first: window.first, last: head }
        } else {
            window
        }
    }

    ## True when `(pruned_through, head)` forms a valid non-inverted retention interval.
    is_valid_bounds : U64, U64 -> Bool
    is_valid_bounds = |pruned_through, head| pruned_through <= head

    ## True when resuming from `committed` can replay retained events without a snapshot.
    can_replay : U64, U64, U64 -> Bool
    can_replay = |committed, pruned_through, head| match resume(committed, pruned_through, head) {
        ReplayFrom(_) => Bool.True
        _ => Bool.False
    }

    ## True when an inclusive replay window contains zero sequence IDs.
    is_window_empty : { first : U64, last : U64 } -> Bool
    is_window_empty = |window| window.last < window.first

    ## Shift a non-empty inclusive window forward by `delta` with U64 saturation; empty stays empty.
    shift_window : { first : U64, last : U64 }, U64 -> { first : U64, last : U64 }
    shift_window = |window, delta| {
        if window.last < window.first {
            window
        } else {
            next_first = if window.first > 18446744073709551615 - delta { 18446744073709551615 } else { window.first + delta }
            next_last = if window.last > 18446744073709551615 - delta { 18446744073709551615 } else { window.last + delta }
            { first: next_first, last: next_last }
        }
    }

    ## True when `committed` is strictly ahead of `head` (peer behind local cursor).
    is_ahead_of : U64, U64 -> Bool
    is_ahead_of = |committed, head| committed > head

    ## True when `(pruned_through, head]` is valid and `sequence` lies inside it.
    is_retained : U64, U64, U64 -> Bool
    is_retained = |sequence, pruned_through, head| pruned_through <= head and sequence > pruned_through and sequence <= head

    ## True when two inclusive replay windows are both non-empty and share at least one sequence ID.
    windows_overlap : { first : U64, last : U64 }, { first : U64, last : U64 } -> Bool
    windows_overlap = |a, b| {
        if a.last < a.first or b.last < b.first {
            Bool.False
        } else {
            a.first <= b.last and b.first <= a.last
        }
    }

    ## Inclusive intersection of two replay windows, or `{ first: 1, last: 0 }` when disjoint/empty.
    intersect_windows : { first : U64, last : U64 }, { first : U64, last : U64 } -> { first : U64, last : U64 }
    intersect_windows = |a, b| {
        if !windows_overlap(a, b) {
            { first: 1, last: 0 }
        } else {
            start = if a.first > b.first { a.first } else { b.first }
            end = if a.last < b.last { a.last } else { b.last }
            { first: start, last: end }
        }
    }

    ## True when `incoming` is a positive sequence ID already at or behind `committed`.
    is_duplicate : U64, U64 -> Bool
    is_duplicate = |committed, incoming| match inspect(committed, incoming) {
        Duplicate => Bool.True
        _ => Bool.False
    }

    ## True when `incoming` skips at least one sequence ID ahead of `committed`.
    is_gap : U64, U64 -> Bool
    is_gap = |committed, incoming| match inspect(committed, incoming) {
        Gap(_) => Bool.True
        _ => Bool.False
    }

    ## Smallest inclusive bounding window covering both replay windows.
    ## Returns the non-empty window if only one is non-empty, or `{ first: 1, last: 0 }` if both are empty.
    merge_windows : { first : U64, last : U64 }, { first : U64, last : U64 } -> { first : U64, last : U64 }
    merge_windows = |a, b| {
        a_empty = a.last < a.first
        b_empty = b.last < b.first
        if a_empty and b_empty {
            { first: 1, last: 0 }
        } else if a_empty {
            b
        } else if b_empty {
            a
        } else {
            start = if a.first < b.first { a.first } else { b.first }
            end = if a.last > b.last { a.last } else { b.last }
            { first: start, last: end }
        }
    }

    ## Split an inclusive replay window into a leading chunk of at most `limit` events (`head`)
    ## and the remaining suffix (`tail`), without overflowing near `U64` max.
    split_window : { first : U64, last : U64 }, U64 -> { head : { first : U64, last : U64 }, tail : { first : U64, last : U64 } }
    split_window = |window, limit| {
        if window.last < window.first or limit == 0 {
            { head: { first: 1, last: 0 }, tail: window }
        } else {
            span = window.last - window.first
            if limit - 1 >= span {
                { head: window, tail: { first: 1, last: 0 } }
            } else {
                head_last = window.first + (limit - 1)
                { head: { first: window.first, last: head_last }, tail: { first: head_last + 1, last: window.last } }
            }
        }
    }
}

expect Cursor.lag(3, 10) == 7
expect Cursor.lag(10, 10) == 0
expect Cursor.lag(12, 10) == 0
expect Cursor.is_caught_up(10, 10)
expect Cursor.is_caught_up(12, 10)
expect !Cursor.is_caught_up(9, 10)
expect Cursor.needs_snapshot(2, 5, 10)
expect !Cursor.needs_snapshot(5, 5, 10)
expect !Cursor.needs_snapshot(2, 12, 10)
expect Cursor.window_len({ first: 4, last: 7 }) == 4
expect Cursor.window_len({ first: 4, last: 4 }) == 1
expect Cursor.window_len({ first: 8, last: 4 }) == 0
expect Cursor.next_expected(0) == 1
expect Cursor.next_expected(18446744073709551615) == 18446744073709551615
expect Cursor.is_in_window(5, { first: 4, last: 7 })
expect !Cursor.is_in_window(3, { first: 4, last: 7 })
expect !Cursor.is_in_window(5, { first: 8, last: 4 })
expect Cursor.replay_pages(3, 10, 3) == 3
expect Cursor.replay_pages(4, 10, 3) == 2
expect Cursor.replay_pages(10, 10, 3) == 0
expect Cursor.replay_pages(3, 10, 0) == 0

expect Cursor.advance_if_next(4, 5) == 5
expect Cursor.advance_if_next(4, 4) == 4
expect Cursor.advance_if_next(4, 7) == 4
expect Cursor.advance_if_next(4, 0) == 4
expect Cursor.remaining_after_window(10, { first: 4, last: 7 }) == 3
expect Cursor.remaining_after_window(10, { first: 8, last: 10 }) == 0
expect Cursor.remaining_after_window(10, { first: 8, last: 4 }) == 10
expect Cursor.retained_count(5, 12) == 7
expect Cursor.retained_count(12, 12) == 0
expect Cursor.retained_count(15, 12) == 0
expect Cursor.is_pruned(3, 5)
expect Cursor.is_pruned(5, 5)
expect !Cursor.is_pruned(0, 5)
expect !Cursor.is_pruned(6, 5)

expect Cursor.gap_size(4, 5) == 0
expect Cursor.gap_size(4, 4) == 0
expect Cursor.gap_size(4, 0) == 0
expect Cursor.gap_size(4, 8) == 3
expect Cursor.sync_progress_permille(0, 0) == 1000
expect Cursor.sync_progress_permille(10, 10) == 1000
expect Cursor.sync_progress_permille(12, 10) == 1000
expect Cursor.sync_progress_permille(1, 4) == 250
## Oracle: strict progress below the head must never report the completed value.
expect Cursor.sync_progress_permille(18446744073709551614, 18446744073709551615) == 999
expect {
    clamped = Cursor.clamp_window(6, { first: 4, last: 10 })
    unchanged = Cursor.clamp_window(12, { first: 4, last: 10 })
    empty = Cursor.clamp_window(3, { first: 4, last: 10 })
    clamped.first == 4 and clamped.last == 6
        and unchanged.first == 4 and unchanged.last == 10
        and Cursor.window_len(empty) == 0
}

expect Cursor.is_valid_bounds(5, 10)
expect Cursor.is_valid_bounds(10, 10)
expect !Cursor.is_valid_bounds(11, 10)
expect Cursor.can_replay(5, 5, 10)
expect !Cursor.can_replay(2, 5, 10)
expect !Cursor.can_replay(10, 5, 10)
expect !Cursor.can_replay(5, 12, 10)
expect Cursor.is_window_empty({ first: 5, last: 4 })
expect !Cursor.is_window_empty({ first: 5, last: 5 })
expect {
    shifted = Cursor.shift_window({ first: 4, last: 7 }, 3)
    empty = Cursor.shift_window({ first: 8, last: 4 }, 3)
    sat = Cursor.shift_window({ first: 18446744073709551610, last: 18446744073709551612 }, 10)
    shifted.first == 7 and shifted.last == 10
        and Cursor.is_window_empty(empty)
        and sat.first == 18446744073709551615 and sat.last == 18446744073709551615
}

expect Cursor.is_ahead_of(12, 10)
expect !Cursor.is_ahead_of(10, 10)
expect !Cursor.is_ahead_of(9, 10)
expect Cursor.is_retained(6, 5, 10)
expect Cursor.is_retained(10, 5, 10)
expect !Cursor.is_retained(5, 5, 10)
expect !Cursor.is_retained(11, 5, 10)
expect !Cursor.is_retained(8, 12, 10)
expect Cursor.windows_overlap({ first: 4, last: 7 }, { first: 7, last: 10 })
expect !Cursor.windows_overlap({ first: 4, last: 6 }, { first: 7, last: 10 })
expect !Cursor.windows_overlap({ first: 8, last: 4 }, { first: 4, last: 10 })
expect {
    hit = Cursor.intersect_windows({ first: 4, last: 9 }, { first: 6, last: 12 })
    touch = Cursor.intersect_windows({ first: 4, last: 7 }, { first: 7, last: 10 })
    miss = Cursor.intersect_windows({ first: 4, last: 6 }, { first: 7, last: 10 })
    hit.first == 6 and hit.last == 9
        and touch.first == 7 and touch.last == 7
        and Cursor.is_window_empty(miss)
}
expect Cursor.is_duplicate(5, 5)
expect Cursor.is_duplicate(5, 3)
expect !Cursor.is_duplicate(5, 0)
expect !Cursor.is_duplicate(5, 6)
expect Cursor.is_gap(5, 7)
expect !Cursor.is_gap(5, 6)
expect !Cursor.is_gap(5, 5)
expect !Cursor.is_gap(5, 0)
expect {
    merged = Cursor.merge_windows({ first: 4, last: 7 }, { first: 10, last: 12 })
    left_only = Cursor.merge_windows({ first: 4, last: 7 }, { first: 9, last: 5 })
    both_empty = Cursor.merge_windows({ first: 8, last: 4 }, { first: 9, last: 5 })
    merged.first == 4 and merged.last == 12
        and left_only.first == 4 and left_only.last == 7
        and Cursor.is_window_empty(both_empty)
}
expect {
    split = Cursor.split_window({ first: 4, last: 10 }, 3)
    whole = Cursor.split_window({ first: 4, last: 6 }, 5)
    zero = Cursor.split_window({ first: 4, last: 6 }, 0)
    near_max = Cursor.split_window({ first: 18446744073709551613, last: 18446744073709551615 }, 2)
    split.head.first == 4 and split.head.last == 6
        and split.tail.first == 7 and split.tail.last == 10
        and whole.head.first == 4 and whole.head.last == 6
        and Cursor.is_window_empty(whole.tail)
        and Cursor.is_window_empty(zero.head)
        and zero.tail.first == 4 and zero.tail.last == 6
        and near_max.head.first == 18446744073709551613 and near_max.head.last == 18446744073709551614
        and near_max.tail.first == 18446744073709551615 and near_max.tail.last == 18446744073709551615
}
