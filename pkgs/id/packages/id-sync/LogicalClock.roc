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
