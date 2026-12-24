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
