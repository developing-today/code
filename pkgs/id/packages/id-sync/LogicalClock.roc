## Timestamp local events and order concurrent writers without consulting wall time.
LogicalClock := {}.{
    Stamp := { tick : U64, writer : U64 }.{
        is_eq : Stamp, Stamp -> Bool
        is_eq = |a, b| a.tick == b.tick and a.writer == b.writer
    }

    ## Issue a local event, preserving the writer ID.
    advance : Stamp -> Try(Stamp, [Exhausted])
    advance = |local| {
        if local.tick == 18446744073709551615 {
            Err(Exhausted)
        } else {
            Ok({ ..local, tick: local.tick + 1 })
        }
    }

    ## Return an inclusive stamp range without allocating one row per tick.
    ## The caller owns this clock and commits the last stamp only after its
    ## batch commits; this does not coordinate more than one writer.
    reserve : Stamp, U64 -> Try({ first : Stamp, last : Stamp }, [EmptyBatch, Exhausted])
    reserve = |local, count| {
        if count == 0 { Err(EmptyBatch) }
        else if count > 18446744073709551615 - local.tick { Err(Exhausted) }
        else {
            Ok({ first: { ..local, tick: local.tick + 1 }, last: { ..local, tick: local.tick + count } })
        }
    }

    ## Timestamp a receive event strictly after both input stamps.
    receive : Stamp, Stamp -> Try(Stamp, [Exhausted])
    receive = |local, remote| {
        highest = if remote.tick > local.tick { remote.tick } else { local.tick }
        advance({ tick: highest, writer: local.writer })
    }

    ## Initial stamp for a writer before its first local event.
    zero : U64 -> Stamp
    zero = |writer| { tick: 0, writer }

    ## A total order for resolution. Writer ID only breaks equal-tick ties.
    compare : Stamp, Stamp -> [Earlier, Same, Later]
    compare = |a, b| {
        if a.tick < b.tick { Earlier }
        else if a.tick > b.tick { Later }
        else if a.writer < b.writer { Earlier }
        else if a.writer > b.writer { Later }
        else { Same }
    }

    ## True when `a` strictly precedes `b` under the total order.
    is_before : Stamp, Stamp -> Bool
    is_before = |a, b| compare(a, b) == Earlier

    ## True when `a` strictly follows `b` under the total order.
    is_after : Stamp, Stamp -> Bool
    is_after = |a, b| compare(a, b) == Later

    ## Return the greater of two stamps under the total order.
    max : Stamp, Stamp -> Stamp
    max = |a, b| match compare(a, b) {
        Earlier => b
        Same => a
        Later => a
    }

    ## Return the lesser of two stamps under the total order.
    min : Stamp, Stamp -> Stamp
    min = |a, b| match compare(a, b) {
        Earlier => a
        Same => a
        Later => b
    }

    ## True when both stamps were issued by the same writer ID.
    same_writer : Stamp, Stamp -> Bool
    same_writer = |a, b| a.writer == b.writer

    ## True when the stamp has not advanced past tick 0.
    is_zero : Stamp -> Bool
    is_zero = |stamp| stamp.tick == 0

    ## Absolute tick distance between two stamps.
    tick_delta : Stamp, Stamp -> U64
    tick_delta = |a, b| if a.tick >= b.tick { a.tick - b.tick } else { b.tick - a.tick }

    ## Observe a remote stamp without issuing a new local event.
    ## Preserves `local.writer` and adopts the greater tick.
    merge : Stamp, Stamp -> Stamp
    merge = |local, remote| {
        highest = if remote.tick > local.tick { remote.tick } else { local.tick }
        { ..local, tick: highest }
    }

    ## Timestamp a batch receive strictly after `local` and every stamp in `remotes`.
    receive_all : Stamp, List(Stamp) -> Try(Stamp, [Exhausted])
    receive_all = |local, remotes| {
        highest = List.fold(remotes, local.tick, |best, stamp| if stamp.tick > best { stamp.tick } else { best })
        advance({ tick: highest, writer: local.writer })
    }

    ## Return the greatest stamp across `seed` and `stamps` under the total order.
    max_all : Stamp, List(Stamp) -> Stamp
    max_all = |seed, stamps| List.fold(stamps, seed, |best, stamp| max(best, stamp))

    ## Return the least stamp across `seed` and `stamps` under the total order.
    min_all : Stamp, List(Stamp) -> Stamp
    min_all = |seed, stamps| List.fold(stamps, seed, |best, stamp| min(best, stamp))

    ## True when two stamps share the same tick from distinct writers.
    is_concurrent_tick : Stamp, Stamp -> Bool
    is_concurrent_tick = |a, b| a.tick == b.tick and a.writer != b.writer

    ## Number of ticks remaining before `stamp` reaches `U64` exhaustion.
    remaining_ticks : Stamp -> U64
    remaining_ticks = |stamp| 18446744073709551615 - stamp.tick

    ## O(1) pre-flight check matching `reserve`: true when `count > 0` and
    ## `local.tick + count` does not overflow `U64`.
    can_reserve : Stamp, U64 -> Bool
    can_reserve = |local, count| count > 0 and count <= 18446744073709551615 - local.tick

    ## Observe a batch of remote stamps without issuing a new local event.
    ## Preserves `local.writer` and adopts the highest tick seen.
    merge_all : Stamp, List(Stamp) -> Stamp
    merge_all = |local, remotes| {
        highest = List.fold(remotes, local.tick, |best, stamp| if stamp.tick > best { stamp.tick } else { best })
        { ..local, tick: highest }
    }

    ## Clamp `stamp` into `[low, high]` under the total `compare` order.
    ## If `low` strictly follows `high`, returns `low`.
    clamp : Stamp, Stamp, Stamp -> Stamp
    clamp = |stamp, low, high| {
        if is_after(low, high) { low }
        else if is_before(stamp, low) { low }
        else if is_after(stamp, high) { high }
        else { stamp }
    }

    ## True when `stamp` falls within the inclusive `[low, high]` range under `compare`.
    ## Returns `Bool.False` when `low` strictly follows `high`.
    is_between : Stamp, Stamp, Stamp -> Bool
    is_between = |stamp, low, high| {
        !is_after(low, high) and !is_before(stamp, low) and !is_after(stamp, high)
    }

    ## True when `stamp.tick` has reached `U64` max and `advance` would return `Err(Exhausted)`.
    is_exhausted : Stamp -> Bool
    is_exhausted = |stamp| stamp.tick == 18446744073709551615

    ## Return a copy of `stamp` carrying `writer` while preserving `stamp.tick`.
    with_writer : Stamp, U64 -> Stamp
    with_writer = |stamp, writer| { ..stamp, writer }

    ## Advance `stamp.tick` by one, saturating at `U64` max instead of failing.
    advance_saturating : Stamp -> Stamp
    advance_saturating = |local| {
        if local.tick == 18446744073709551615 { local }
        else { { ..local, tick: local.tick + 1 } }
    }

    ## Advance `local.tick` by `delta`, preserving `local.writer` and failing on U64 overflow.
    advance_by : Stamp, U64 -> Try(Stamp, [Exhausted])
    advance_by = |local, delta| {
        if delta > 18446744073709551615 - local.tick {
            Err(Exhausted)
        } else {
            Ok({ ..local, tick: local.tick + delta })
        }
    }

    ## Advance `local.tick` by `delta`, saturating at U64 max instead of failing.
    advance_by_saturating : Stamp, U64 -> Stamp
    advance_by_saturating = |local, delta| {
        if delta > 18446744073709551615 - local.tick {
            { ..local, tick: 18446744073709551615 }
        } else {
            { ..local, tick: local.tick + delta }
        }
    }

    ## True when `a` precedes or equals `b` under the total order.
    precedes_or_equal : Stamp, Stamp -> Bool
    precedes_or_equal = |a, b| compare(a, b) != Later

    ## True when `a` follows or equals `b` under the total order.
    follows_or_equal : Stamp, Stamp -> Bool
    follows_or_equal = |a, b| compare(a, b) != Earlier

    ## Return the greatest stamp in a non-empty list, or `Err(Empty)` when empty.
    latest_of : List(Stamp) -> Try(Stamp, [Empty])
    latest_of = |stamps| match List.get(stamps, 0) {
        Err(_) => Err(Empty)
        Ok(first) => Ok(max_all(first, stamps))
    }

    ## Return the least stamp in a non-empty list, or `Err(Empty)` when empty.
    earliest_of : List(Stamp) -> Try(Stamp, [Empty])
    earliest_of = |stamps| match List.get(stamps, 0) {
        Err(_) => Err(Empty)
        Ok(first) => Ok(min_all(first, stamps))
    }

    ## Return both the earliest and latest stamps in a non-empty list in one pass.
    span : List(Stamp) -> Try({ earliest : Stamp, latest : Stamp }, [Empty])
    span = |stamps| match List.get(stamps, 0) {
        Err(_) => Err(Empty)
        Ok(first) => Ok(List.fold(stamps, { earliest: first, latest: first }, |acc, stamp| {
            earliest: min(acc.earliest, stamp),
            latest: max(acc.latest, stamp),
        }))
    }

    ## Subtract `delta` from `local.tick`, saturating at 0 while preserving `local.writer`.
    retreat_saturating : Stamp, U64 -> Stamp
    retreat_saturating = |local, delta| {
        if delta >= local.tick { { ..local, tick: 0 } }
        else { { ..local, tick: local.tick - delta } }
    }

    ## True when both stamps carry the same tick regardless of writer ID.
    has_same_tick : Stamp, Stamp -> Bool
    has_same_tick = |a, b| a.tick == b.tick

    ## Observe a remote stamp and advance by one, saturating at U64 max instead of failing.
    receive_saturating : Stamp, Stamp -> Stamp
    receive_saturating = |local, remote| advance_saturating(merge(local, remote))

    ## Construct a `Stamp` directly from a tick value and writer ID.
    from_tick : U64, U64 -> Stamp
    from_tick = |tick, writer| { tick, writer }

    ## Subtract `delta` from `local.tick`, failing with `Err(Underflow)` if `delta > local.tick`.
    retreat_by : Stamp, U64 -> Try(Stamp, [Underflow])
    retreat_by = |local, delta| {
        if delta > local.tick {
            Err(Underflow)
        } else {
            Ok({ ..local, tick: local.tick - delta })
        }
    }

    ## True when the absolute tick distance between `a` and `b` is at most `max_skew`.
    within_ticks : Stamp, Stamp, U64 -> Bool
    within_ticks = |a, b, max_skew| tick_delta(a, b) <= max_skew

    ## Count how many stamps in `stamps` were issued by `writer`.
    count_same_writer : List(Stamp), U64 -> U64
    count_same_writer = |stamps, writer| {
        List.fold(stamps, 0.U64, |acc, stamp| if stamp.writer == writer { acc + 1 } else { acc })
    }

    ## Observe a batch of remote stamps and advance by one, saturating at U64 max.
    receive_all_saturating : Stamp, List(Stamp) -> Stamp
    receive_all_saturating = |local, remotes| advance_saturating(merge_all(local, remotes))

    ## Return all stamps in `stamps` issued by `writer` in their original order.
    filter_writer : List(Stamp), U64 -> List(Stamp)
    filter_writer = |stamps, writer| {
        List.fold(stamps, [], |acc, stamp| if stamp.writer == writer { List.append(acc, stamp) } else { acc })
    }

    ## True when every adjacent pair in `stamps` strictly increases under `compare`.
    is_strictly_increasing : List(Stamp) -> Bool
    is_strictly_increasing = |stamps| {
        init : { prev : [None, Some(Stamp)], ok : Bool }
        init = { prev: None, ok: Bool.True }
        state = List.fold(stamps, init, |acc, stamp| {
            if !acc.ok {
                acc
            } else {
                match acc.prev {
                    None => { prev: Some(stamp), ok: Bool.True }
                    Some(prior) => { prev: Some(stamp), ok: is_before(prior, stamp) }
                }
            }
        })
        state.ok
    }

    ## Return `latest.tick - earliest.tick` across `stamps` (`0` for empty or singleton lists).
    tick_span : List(Stamp) -> U64
    tick_span = |stamps| match span(stamps) {
        Err(Empty) => 0
        Ok(range) => range.latest.tick - range.earliest.tick
    }

    ## True when every adjacent pair in `stamps` satisfies `precedes_or_equal`.
    is_non_decreasing : List(Stamp) -> Bool
    is_non_decreasing = |stamps| {
        init : { prev : [None, Some(Stamp)], ok : Bool }
        init = { prev: None, ok: Bool.True }
        state = List.fold(stamps, init, |acc, stamp| {
            if !acc.ok {
                acc
            } else {
                match acc.prev {
                    None => { prev: Some(stamp), ok: Bool.True }
                    Some(prior) => { prev: Some(stamp), ok: precedes_or_equal(prior, stamp) }
                }
            }
        })
        state.ok
    }

    ## Saturating companion to `reserve`: rejects `count == 0` with `Err(EmptyBatch)`
    ## and saturates `first` and `last` at `U64` max instead of failing on exhaustion.
    reserve_saturating : Stamp, U64 -> Try({ first : Stamp, last : Stamp }, [EmptyBatch])
    reserve_saturating = |local, count| {
        if count == 0 {
            Err(EmptyBatch)
        } else {
            Ok({
                first: advance_saturating(local),
                last: advance_by_saturating(local, count),
            })
        }
    }

    ## True when `stamp` strictly follows every stamp in `others` under the total order.
    is_newer_than_all : Stamp, List(Stamp) -> Bool
    is_newer_than_all = |stamp, others| {
        List.all(others, |other| is_after(stamp, other))
    }
}

expect {
    z = LogicalClock.zero(7)
    a = { tick: 3, writer: 7 }
    b = { tick: 3, writer: 9 }
    c = { tick: 10, writer: 2 }
    LogicalClock.is_zero(z)
        and !LogicalClock.is_zero(a)
        and LogicalClock.same_writer(z, a)
        and !LogicalClock.same_writer(a, b)
        and LogicalClock.min(a, b).tick == a.tick and LogicalClock.min(a, b).writer == a.writer
        and LogicalClock.min(c, b).tick == b.tick and LogicalClock.min(c, b).writer == b.writer
        and LogicalClock.tick_delta(a, c) == 7
        and LogicalClock.tick_delta(c, a) == 7
}

expect {
    local = { tick: 4, writer: 7 }
    r1 = { tick: 9, writer: 2 }
    r2 = { tick: 4, writer: 9 }
    merged = LogicalClock.merge(local, r1)
    max_s = LogicalClock.max_all(local, [r1, r2])
    min_s = LogicalClock.min_all(r1, [local, r2])
    rec_ok = match LogicalClock.receive_all(local, [r2, r1]) {
        Ok(next) => next.tick == 10 and next.writer == 7
        Err(_) => Bool.False
    }
    rec_empty = match LogicalClock.receive_all(local, []) {
        Ok(next) => next.tick == 5 and next.writer == 7
        Err(_) => Bool.False
    }
    rec_exhausted = match LogicalClock.receive_all(local, [{ tick: 18446744073709551615, writer: 1 }]) {
        Err(Exhausted) => Bool.True
        _ => Bool.False
    }
    merged.tick == 9
        and merged.writer == 7
        and max_s.tick == 9
        and max_s.writer == 2
        and min_s.tick == 4
        and min_s.writer == 7
        and LogicalClock.is_concurrent_tick(local, r2)
        and !LogicalClock.is_concurrent_tick(local, local)
        and !LogicalClock.is_concurrent_tick(local, r1)
        and rec_ok
        and rec_empty
        and rec_exhausted
}
expect {
    near_max = { tick: 18446744073709551610, writer: 3 }
    low = { tick: 5, writer: 2 }
    mid = { tick: 8, writer: 4 }
    high = { tick: 12, writer: 1 }
    merged = LogicalClock.merge_all(low, [high, mid])
    merged_empty = LogicalClock.merge_all(low, [])
    clamped_lo = LogicalClock.clamp({ tick: 1, writer: 9 }, low, high)
    clamped_mid = LogicalClock.clamp(mid, low, high)
    clamped_hi = LogicalClock.clamp({ tick: 20, writer: 0 }, low, high)
    clamped_inv = LogicalClock.clamp(mid, high, low)
    LogicalClock.remaining_ticks(near_max) == 5
        and !LogicalClock.can_reserve(near_max, 0)
        and LogicalClock.can_reserve(near_max, 5)
        and !LogicalClock.can_reserve(near_max, 6)
        and merged.tick == 12
        and merged.writer == 2
        and merged_empty.tick == 5
        and merged_empty.writer == 2
        and clamped_lo.tick == 5 and clamped_lo.writer == 2
        and clamped_mid.tick == 8 and clamped_mid.writer == 4
        and clamped_hi.tick == 12 and clamped_hi.writer == 1
        and clamped_inv.tick == 12 and clamped_inv.writer == 1
}
expect {
    low = { tick: 5, writer: 2 }
    mid = { tick: 8, writer: 4 }
    high = { tick: 12, writer: 1 }
    max_s = { tick: 18446744073709551615, writer: 9 }
    retagged = LogicalClock.with_writer(mid, 42)
    adv_mid = LogicalClock.advance_saturating(mid)
    adv_max = LogicalClock.advance_saturating(max_s)
    LogicalClock.is_between(mid, low, high)
        and LogicalClock.is_between(low, low, high)
        and !LogicalClock.is_between({ tick: 4, writer: 9 }, low, high)
        and !LogicalClock.is_between(mid, high, low)
        and !LogicalClock.is_exhausted(mid)
        and LogicalClock.is_exhausted(max_s)
        and retagged.tick == 8 and retagged.writer == 42
        and adv_mid.tick == 9 and adv_mid.writer == 4
        and adv_max.tick == 18446744073709551615 and adv_max.writer == 9
}
expect {
    base = { tick: 10, writer: 4 }
    same = { tick: 10, writer: 4 }
    higher = { tick: 10, writer: 9 }
    near_max = { tick: 18446744073709551610, writer: 4 }
    adv_zero = match LogicalClock.advance_by(base, 0) {
        Ok(s) => s.tick == 10 and s.writer == 4
        Err(_) => Bool.False
    }
    adv_five = match LogicalClock.advance_by(base, 5) {
        Ok(s) => s.tick == 15 and s.writer == 4
        Err(_) => Bool.False
    }
    adv_err = match LogicalClock.advance_by(near_max, 6) {
        Err(Exhausted) => Bool.True
        _ => Bool.False
    }
    sat = LogicalClock.advance_by_saturating(near_max, 99)
    latest_empty = match LogicalClock.latest_of([]) {
        Err(Empty) => Bool.True
        _ => Bool.False
    }
    latest_ok = match LogicalClock.latest_of([base, higher, { tick: 3, writer: 99 }]) {
        Ok(s) => s.tick == 10 and s.writer == 9
        Err(_) => Bool.False
    }
    adv_zero
        and adv_five
        and adv_err
        and sat.tick == 18446744073709551615 and sat.writer == 4
        and LogicalClock.precedes_or_equal(base, same)
        and LogicalClock.precedes_or_equal(base, higher)
        and !LogicalClock.precedes_or_equal(higher, base)
        and LogicalClock.follows_or_equal(base, same)
        and LogicalClock.follows_or_equal(higher, base)
        and !LogicalClock.follows_or_equal(base, higher)
        and latest_empty
        and latest_ok
}
expect {
    a = { tick: 3, writer: 9 }
    b = { tick: 3, writer: 2 }
    c = { tick: 12, writer: 5 }
    max_remote = { tick: 18446744073709551615, writer: 1 }
    earliest_empty = match LogicalClock.earliest_of([]) {
        Err(Empty) => Bool.True
        _ => Bool.False
    }
    earliest_ok = match LogicalClock.earliest_of([c, a, b]) {
        Ok(s) => s.tick == 3 and s.writer == 2
        Err(_) => Bool.False
    }
    span_empty = match LogicalClock.span([]) {
        Err(Empty) => Bool.True
        _ => Bool.False
    }
    span_ok = match LogicalClock.span([a, c, b]) {
        Ok(r) => r.earliest.tick == 3 and r.earliest.writer == 2 and r.latest.tick == 12 and r.latest.writer == 5
        Err(_) => Bool.False
    }
    ret_ok = LogicalClock.retreat_saturating(c, 5)
    ret_zero = LogicalClock.retreat_saturating(a, 10)
    rec_ok = LogicalClock.receive_saturating(a, c)
    rec_sat = LogicalClock.receive_saturating(a, max_remote)
    earliest_empty
        and earliest_ok
        and span_empty
        and span_ok
        and ret_ok.tick == 7 and ret_ok.writer == 5
        and ret_zero.tick == 0 and ret_zero.writer == 9
        and LogicalClock.has_same_tick(a, b)
        and !LogicalClock.has_same_tick(a, c)
        and rec_ok.tick == 13 and rec_ok.writer == 9
        and rec_sat.tick == 18446744073709551615 and rec_sat.writer == 9
}

expect {
    s1 = LogicalClock.from_tick(10, 3)
    s2 = LogicalClock.from_tick(14, 7)
    s3 = LogicalClock.from_tick(2, 3)
    ret_ok = match LogicalClock.retreat_by(s1, 4) {
        Ok(r) => r.tick == 6 and r.writer == 3
        Err(_) => Bool.False
    }
    ret_zero = match LogicalClock.retreat_by(s1, 10) {
        Ok(r) => r.tick == 0 and r.writer == 3
        Err(_) => Bool.False
    }
    ret_err = match LogicalClock.retreat_by(s1, 11) {
        Err(Underflow) => Bool.True
        _ => Bool.False
    }
    s1.tick == 10
        and s1.writer == 3
        and ret_ok
        and ret_zero
        and ret_err
        and LogicalClock.within_ticks(s1, s2, 4)
        and !LogicalClock.within_ticks(s1, s2, 3)
        and LogicalClock.count_same_writer([s1, s2, s3], 3) == 2
        and LogicalClock.count_same_writer([s1, s2, s3], 99) == 0
}
expect {
    local = LogicalClock.from_tick(4, 7)
    r1 = LogicalClock.from_tick(10, 2)
    r2 = LogicalClock.from_tick(10, 9)
    max_s = LogicalClock.from_tick(18446744073709551615, 1)
    rec = LogicalClock.receive_all_saturating(local, [r1, r2])
    rec_sat = LogicalClock.receive_all_saturating(local, [max_s])
    filtered = LogicalClock.filter_writer([local, r1, LogicalClock.from_tick(12, 7)], 7)
    rec.tick == 11
        and rec.writer == 7
        and rec_sat.tick == 18446744073709551615
        and rec_sat.writer == 7
        and List.len(filtered) == 2
        and LogicalClock.is_strictly_increasing([])
        and LogicalClock.is_strictly_increasing([local])
        and LogicalClock.is_strictly_increasing([local, r1, r2])
        and !LogicalClock.is_strictly_increasing([local, r2, r1])
        and !LogicalClock.is_strictly_increasing([r1, r1])
        and LogicalClock.tick_span([]) == 0
        and LogicalClock.tick_span([local]) == 0
        and LogicalClock.tick_span([r1, local, LogicalClock.from_tick(19, 3)]) == 15
}
expect {
    s1 = LogicalClock.from_tick(4, 2)
    s2 = LogicalClock.from_tick(4, 7)
    s3 = LogicalClock.from_tick(9, 1)
    near_max = LogicalClock.from_tick(18446744073709551614, 5)
    res_empty = match LogicalClock.reserve_saturating(s1, 0) {
        Err(EmptyBatch) => Bool.True
        _ => Bool.False
    }
    res_ok = match LogicalClock.reserve_saturating(s1, 3) {
        Ok(r) => r.first.tick == 5 and r.last.tick == 7 and r.last.writer == 2
        Err(_) => Bool.False
    }
    res_sat = match LogicalClock.reserve_saturating(near_max, 10) {
        Ok(r) => r.first.tick == 18446744073709551615 and r.last.tick == 18446744073709551615 and r.last.writer == 5
        Err(_) => Bool.False
    }
    LogicalClock.is_non_decreasing([])
        and LogicalClock.is_non_decreasing([s1, s1, s2, s3])
        and !LogicalClock.is_non_decreasing([s1, s3, s2])
        and res_empty
        and res_ok
        and res_sat
        and LogicalClock.is_newer_than_all(s1, [])
        and LogicalClock.is_newer_than_all(s3, [s1, s2])
        and !LogicalClock.is_newer_than_all(s2, [s1, s2])
}
