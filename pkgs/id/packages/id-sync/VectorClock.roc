## Pure causal vector clock for detecting happened-before, equality, and concurrency across peers.
VectorClock := {}.{
    Entry := {
        node : U64,
        tick : U64,
    }.{}

    u64_max : U64
    u64_max = 18446744073709551615

    ## Empty vector clock where every node has implicit tick `0`.
    empty : List(Entry)
    empty = []

    ## Read the logical tick recorded for `node` (`0` when absent).
    tick_of : List(Entry), U64 -> U64
    tick_of = |clock, node| {
        List.walk(clock, 0, |acc, entry| {
            if entry.node == node { entry.tick } else { acc }
        })
    }

    ## Set `node` to `tick` while maintaining ascending `node` order and omitting zero ticks.
    set_tick : List(Entry), U64, U64 -> List(Entry)
    set_tick = |clock, node, tick| {
        var $out = []
        var $inserted = Bool.False
        for entry in clock {
            if entry.node < node {
                $out = List.append($out, entry)
            } else if entry.node == node {
                if tick > 0 {
                    $out = List.append($out, { node, tick })
                }
                $inserted = Bool.True
            } else {
                if !$inserted {
                    if tick > 0 {
                        $out = List.append($out, { node, tick })
                    }
                    $inserted = Bool.True
                }
                $out = List.append($out, entry)
            }
        }
        if !$inserted and tick > 0 {
            $out = List.append($out, { node, tick })
        }
        $out
    }

    ## Increment `node`'s tick by 1, returning `Err(Exhausted)` at `U64` max.
    increment : List(Entry), U64 -> Try(List(Entry), [Exhausted])
    increment = |clock, node| {
        cur = tick_of(clock, node)
        if cur == u64_max {
            Err(Exhausted)
        } else {
            Ok(set_tick(clock, node, cur + 1))
        }
    }

    ## Increment `node`'s tick by 1, saturating at `U64` max.
    increment_saturating : List(Entry), U64 -> List(Entry)
    increment_saturating = |clock, node| {
        cur = tick_of(clock, node)
        next = if cur == u64_max { u64_max } else { cur + 1 }
        set_tick(clock, node, next)
    }

    ## Pointwise maximum of two vector clocks, preserving canonical ascending `node` order.
    merge : List(Entry), List(Entry) -> List(Entry)
    merge = |a, b| {
        List.walk(b, a, |acc, entry| {
            cur = tick_of(acc, entry.node)
            best = if entry.tick > cur { entry.tick } else { cur }
            set_tick(acc, entry.node, best)
        })
    }

    ## Causal partial order between `a` and `b`: `Equal`, `Before`, `After`, or `Concurrent`.
    compare : List(Entry), List(Entry) -> [Equal, Before, After, Concurrent]
    compare = |a, b| {
        var $has_less = Bool.False
        var $has_greater = Bool.False
        for ea in a {
            tb = tick_of(b, ea.node)
            if ea.tick < tb {
                $has_less = Bool.True
            } else if ea.tick > tb {
                $has_greater = Bool.True
            }
        }
        for eb in b {
            ta = tick_of(a, eb.node)
            if ta < eb.tick {
                $has_less = Bool.True
            } else if ta > eb.tick {
                $has_greater = Bool.True
            }
        }
        if $has_less and $has_greater {
            Concurrent
        } else if $has_less {
            Before
        } else if $has_greater {
            After
        } else {
            Equal
        }
    }

    ## True when neither clock causally precedes the other.
    is_concurrent : List(Entry), List(Entry) -> Bool
    is_concurrent = |a, b| compare(a, b) == Concurrent

    ## True when `a` strictly happened after `b`.
    dominates : List(Entry), List(Entry) -> Bool
    dominates = |a, b| compare(a, b) == After

    ## True when `a` is equal to or causally after `b`.
    is_descendant_of : List(Entry), List(Entry) -> Bool
    is_descendant_of = |a, b| {
        ord = compare(a, b)
        ord == After or ord == Equal
    }

    ## Number of non-zero node entries stored in the clock.
    node_count : List(Entry) -> U64
    node_count = |clock| List.len(clock)

    ## Highest tick across all entries, or `0` when empty.
    max_tick : List(Entry) -> U64
    max_tick = |clock| {
        List.walk(clock, 0, |acc, entry| {
            if entry.tick > acc { entry.tick } else { acc }
        })
    }
}

expect VectorClock.tick_of(VectorClock.empty, 1) == 0
expect VectorClock.node_count(VectorClock.empty) == 0
expect VectorClock.max_tick(VectorClock.empty) == 0
expect VectorClock.compare(VectorClock.empty, VectorClock.empty) == Equal
expect {
    c0 = VectorClock.empty
    c1 = VectorClock.increment_saturating(c0, 2)
    c2 = VectorClock.increment_saturating(c1, 1)
    d1 = VectorClock.increment_saturating(c0, 1)
    d2 = VectorClock.increment_saturating(d1, 1)
    merged = VectorClock.merge(c2, d2)
    VectorClock.tick_of(c2, 1) == 1
        and VectorClock.tick_of(c2, 2) == 1
        and VectorClock.node_count(c2) == 2
        and VectorClock.compare(c1, c2) == Before
        and VectorClock.compare(c2, c1) == After
        and VectorClock.is_concurrent(c2, d2) == Bool.True
        and VectorClock.dominates(merged, c2) == Bool.True
        and VectorClock.dominates(merged, d2) == Bool.True
        and VectorClock.is_descendant_of(merged, merged) == Bool.True
        and VectorClock.max_tick(merged) == 2
        and VectorClock.merge(c2, d2) == VectorClock.merge(d2, c2)
}
expect {
    maxed = VectorClock.set_tick(VectorClock.empty, 7, 18446744073709551615)
    cleared = VectorClock.set_tick(maxed, 7, 0)
    VectorClock.increment(maxed, 7) == Err(Exhausted)
        and VectorClock.node_count(cleared) == 0
}
