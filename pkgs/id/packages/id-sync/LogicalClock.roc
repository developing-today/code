## Timestamp local events and order concurrent writers without consulting wall time.
LogicalClock := {}.{
    Stamp := { tick : U64, writer : U64 }.{}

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

    ## Construct the initial zero-tick stamp for a writer ID.
    zero : U64 -> Stamp
    zero = |writer| { tick: 0, writer }

    ## Return the later stamp under the total order (idempotent join).
    max_stamp : Stamp, Stamp -> Stamp
    max_stamp = |a, b| match compare(a, b) {
        Earlier => b
        _ => a
    }

    ## True when the first stamp strictly follows the second under the total order.
    is_after : Stamp, Stamp -> Bool
    is_after = |a, b| match compare(a, b) {
        Later => Bool.True
        _ => Bool.False
    }

    ## Number of ticks remaining before advance or reserve returns Exhausted.
    remaining_capacity : Stamp -> U64
    remaining_capacity = |local| 18446744073709551615 - local.tick

    ## A total order for resolution. Writer ID only breaks equal-tick ties.
    compare : Stamp, Stamp -> [Earlier, Same, Later]
    compare = |a, b| {
        if a.tick < b.tick { Earlier }
        else if a.tick > b.tick { Later }
        else if a.writer < b.writer { Earlier }
        else if a.writer > b.writer { Later }
        else { Same }
    }

    ## Initial zero-tick stamp for a writer ID.
    zero : U64 -> Stamp
    zero = |writer| { tick: 0, writer }

    ## True when a strictly precedes b in the total order.
    is_before : Stamp, Stamp -> Bool
    is_before = |a, b| LogicalClock.compare(a, b) == Earlier

    ## True when a strictly follows b in the total order.
    is_after : Stamp, Stamp -> Bool
    is_after = |a, b| LogicalClock.compare(a, b) == Later

    ## Return the greater stamp under the total order.
    max : Stamp, Stamp -> Stamp
    max = |a, b| if LogicalClock.compare(a, b) == Earlier { b } else { a }

    ## Return the lesser stamp under the total order.
    min : Stamp, Stamp -> Stamp
    min = |a, b| if LogicalClock.compare(a, b) == Later { b } else { a }

    ## Observe a remote stamp without issuing a new local tick; preserves local.writer.
    witness : Stamp, Stamp -> Stamp
    witness = |local, remote| {
        tick: if remote.tick > local.tick { remote.tick } else { local.tick },
        writer: local.writer,
    }
}

expect LogicalClock.zero(7) == { tick: 0, writer: 7 }
expect LogicalClock.is_before({ tick: 1, writer: 9 }, { tick: 2, writer: 1 }) == Bool.True
expect LogicalClock.is_before({ tick: 2, writer: 1 }, { tick: 2, writer: 2 }) == Bool.True
expect LogicalClock.is_after({ tick: 2, writer: 2 }, { tick: 2, writer: 1 }) == Bool.True
expect LogicalClock.max({ tick: 2, writer: 1 }, { tick: 2, writer: 5 }) == { tick: 2, writer: 5 }
expect LogicalClock.min({ tick: 2, writer: 1 }, { tick: 2, writer: 5 }) == { tick: 2, writer: 1 }
expect LogicalClock.witness({ tick: 3, writer: 1 }, { tick: 9, writer: 4 }) == { tick: 9, writer: 1 }
expect LogicalClock.witness({ tick: 9, writer: 1 }, { tick: 3, writer: 4 }) == { tick: 9, writer: 1 }
