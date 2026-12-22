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

    ## True when both stamps were issued by the same writer.
    same_writer : Stamp, Stamp -> Bool
    same_writer = |a, b| a.writer == b.writer

    ## Number of additional ticks available before `advance` or `reserve` returns `Exhausted`.
    remaining_ticks : Stamp -> U64
    remaining_ticks = |local| 18446744073709551615 - local.tick

    ## Timestamp a batch receive strictly after `local` and every stamp in `remotes`,
    ## preserving `local.writer`.
    receive_all : Stamp, List(Stamp) -> Try(Stamp, [Exhausted])
    receive_all = |local, remotes| {
        highest = List.fold(remotes, local.tick, |best, remote| if remote.tick > best { remote.tick } else { best })
        advance({ tick: highest, writer: local.writer })
    }
}

expect LogicalClock.min({ tick: 2, writer: 9 }, { tick: 5, writer: 1 }) == { tick: 2, writer: 9 }
expect LogicalClock.min({ tick: 5, writer: 2 }, { tick: 5, writer: 7 }) == { tick: 5, writer: 2 }
expect LogicalClock.max({ tick: 5, writer: 2 }, { tick: 5, writer: 7 }) == { tick: 5, writer: 7 }
expect LogicalClock.same_writer(LogicalClock.zero(4), { tick: 9, writer: 4 }) == Bool.True
expect LogicalClock.same_writer(LogicalClock.zero(4), { tick: 9, writer: 5 }) == Bool.False
expect LogicalClock.remaining_ticks(LogicalClock.zero(1)) == 18446744073709551615
expect LogicalClock.remaining_ticks({ tick: 18446744073709551615, writer: 1 }) == 0
expect LogicalClock.receive_all({ tick: 3, writer: 7 }, []) == Ok({ tick: 4, writer: 7 })
expect LogicalClock.receive_all({ tick: 3, writer: 7 }, [{ tick: 10, writer: 2 }, { tick: 6, writer: 9 }]) == Ok({ tick: 11, writer: 7 })
expect LogicalClock.receive_all({ tick: 3, writer: 7 }, [{ tick: 18446744073709551615, writer: 2 }]) == Err(Exhausted)
