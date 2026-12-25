## Monotonic replication watermark tracking for checkpointing, lag reporting, and compaction floors.
Watermark := {}.{
    State := {
        applied : U64,
        target : U64,
    }.{}

    ## Create an initial watermark at sequence `seq` with zero lag.
    init : U64 -> State
    init = |seq| { applied: seq, target: seq }

    ## Record a newly observed remote head sequence without ever moving `target` backward.
    observe_target : State, U64 -> State
    observe_target = |state, remote_seq| {
        next_target = if remote_seq > state.target { remote_seq } else { state.target }
        { applied: state.applied, target: next_target }
    }

    ## Monotonically advance `applied` (and lift `target` if `seq` exceeds it).
    advance : State, U64 -> State
    advance = |state, seq| {
        next_applied = if seq > state.applied { seq } else { state.applied }
        next_target = if next_applied > state.target { next_applied } else { state.target }
        { applied: next_applied, target: next_target }
    }

    ## Number of unapplied sequences between `applied` and `target`.
    lag : State -> U64
    lag = |state| {
        if state.target > state.applied { state.target - state.applied } else { 0 }
    }

    ## True when `applied >= target`.
    is_caught_up : State -> Bool
    is_caught_up = |state| state.applied >= state.target

    ## Safe compaction floor across two peers: the minimum of their applied watermarks.
    merge_floor : State, State -> U64
    merge_floor = |a, b| if a.applied < b.applied { a.applied } else { b.applied }

    ## Highest observed target across two peers.
    merge_head : State, State -> U64
    merge_head = |a, b| if a.target > b.target { a.target } else { b.target }

    ## Safe compaction floor across a non-empty list of peer states.
    cluster_floor : List(State) -> Try(U64, [EmptyCluster])
    cluster_floor = |peers| {
        match List.first(peers) {
            Err(_) => Err(EmptyCluster)
            Ok(first) => {
                floor = List.walk(peers, first.applied, |acc, p| {
                    if p.applied < acc { p.applied } else { acc }
                })
                Ok(floor)
            }
        }
    }

    ## Progress in basis points `[0, 10000]` of `applied` relative to `target`.
    ## Returns `10000` when `target == 0` or `applied >= target`.
    progress_bps : State -> U64
    progress_bps = |state| {
        if state.target == 0 or state.applied >= state.target {
            10000
        } else if state.applied <= 18446744073709551615 / 10000 {
            (state.applied * 10000) / state.target
        } else {
            q = state.target / 10000
            if q == 0 { 10000 } else { state.applied / q }
        }
    }
}

expect Watermark.lag(Watermark.init(42)) == 0
expect Watermark.is_caught_up(Watermark.init(42)) == Bool.True
expect {
    s0 = Watermark.init(10)
    s1 = Watermark.observe_target(s0, 25)
    s2 = Watermark.observe_target(s1, 18)
    s3 = Watermark.advance(s2, 20)
    s4 = Watermark.advance(s3, 15)
    Watermark.lag(s1) == 15
        and Watermark.lag(s2) == 15
        and Watermark.lag(s3) == 5
        and Watermark.lag(s4) == 5
        and Watermark.progress_bps(s3) == 8000
        and !Watermark.is_caught_up(s3)
}
expect {
    a = Watermark.advance(Watermark.init(0), 100)
    b = Watermark.advance(Watermark.observe_target(Watermark.init(0), 150), 60)
    Watermark.merge_floor(a, b) == 60
        and Watermark.merge_head(a, b) == 150
        and Watermark.cluster_floor([a, b]) == Ok(60)
        and Watermark.cluster_floor([]) == Err(EmptyCluster)
}
