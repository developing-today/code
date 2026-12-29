## Pure deterministic sync checkpoint and compaction lag tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks monotonic committed vs. flushed sequence numbers and signals when unflushed lag crosses a configured threshold.
CheckpointWindow := {}.{
    State : {
        committed_seq : U64,
        flushed_seq : U64,
        max_lag : U64,
    }

    ## Create a checkpoint window starting at sequence `0` with `max_lag > 0`.
    init : U64 -> Try(State, [InvalidMaxLag])
    init = |max_lag| {
        if max_lag == 0 {
            Err(InvalidMaxLag)
        } else {
            Ok({ committed_seq: 0, flushed_seq: 0, max_lag: max_lag })
        }
    }

    ## Monotonically advance `committed_seq` (ignores regressive sequences below current `committed_seq`).
    advance_committed : State, U64 -> State
    advance_committed = |state, seq| {
        next_committed = if seq > state.committed_seq { seq } else { state.committed_seq }
        { committed_seq: next_committed, flushed_seq: state.flushed_seq, max_lag: state.max_lag }
    }

    ## Monotonically advance `flushed_seq`, clamped to `committed_seq` so flushed never overtakes committed.
    mark_flushed : State, U64 -> State
    mark_flushed = |state, seq| {
        clamped = if seq > state.committed_seq { state.committed_seq } else { seq }
        next_flushed = if clamped > state.flushed_seq { clamped } else { state.flushed_seq }
        { committed_seq: state.committed_seq, flushed_seq: next_flushed, max_lag: state.max_lag }
    }

    ## Number of committed entries not yet flushed.
    pending_count : State -> U64
    pending_count = |state| {
        if state.committed_seq <= state.flushed_seq { 0 } else { state.committed_seq - state.flushed_seq }
    }

    ## True when all committed entries have been flushed.
    is_caught_up : State -> Bool
    is_caught_up = |state| pending_count(state) == 0

    ## True when pending unflushed entries have reached or exceeded `max_lag`.
    needs_flush : State -> Bool
    needs_flush = |state| pending_count(state) >= state.max_lag

    ## Pending lag as integer basis points of `max_lag`, capped at `10_000` (`100%`).
    lag_bps : State -> U64
    lag_bps = |state| {
        if state.max_lag == 0 {
            10_000
        } else {
            raw = (pending_count(state) * 10_000) // state.max_lag
            if raw > 10_000 { 10_000 } else { raw }
        }
    }
}

expect CheckpointWindow.init(0) == Err(InvalidMaxLag)
expect CheckpointWindow.init(100) == Ok({ committed_seq: 0, flushed_seq: 0, max_lag: 100 })
expect CheckpointWindow.advance_committed({ committed_seq: 10, flushed_seq: 4, max_lag: 20 }, 6) == { committed_seq: 10, flushed_seq: 4, max_lag: 20 }
expect CheckpointWindow.advance_committed({ committed_seq: 10, flushed_seq: 4, max_lag: 20 }, 24) == { committed_seq: 24, flushed_seq: 4, max_lag: 20 }
expect CheckpointWindow.mark_flushed({ committed_seq: 24, flushed_seq: 4, max_lag: 20 }, 30) == { committed_seq: 24, flushed_seq: 24, max_lag: 20 }
expect CheckpointWindow.pending_count({ committed_seq: 24, flushed_seq: 4, max_lag: 20 }) == 20
expect CheckpointWindow.needs_flush({ committed_seq: 24, flushed_seq: 4, max_lag: 20 }) == Bool.True
expect CheckpointWindow.is_caught_up({ committed_seq: 24, flushed_seq: 24, max_lag: 20 }) == Bool.True
expect CheckpointWindow.lag_bps({ committed_seq: 14, flushed_seq: 4, max_lag: 20 }) == 5_000
expect CheckpointWindow.lag_bps({ committed_seq: 50, flushed_seq: 0, max_lag: 20 }) == 10_000
