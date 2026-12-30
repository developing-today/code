## Pure deterministic sliding causal delivery window portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks contiguous committed sequence numbers, bounded lookahead, and out-of-order buffer occupancy for ordered replication.
CausalWindow := {}.{
    Arrival : [Duplicate, NextExpected, InWindow, BeyondWindow]

    State : {
        committed_seq : U64,
        window_size : U64,
        buffered : U64,
    }

    ## Create a causal window starting at `committed_seq` with lookahead `window_size > 0`.
    init : U64, U64 -> Try(State, [InvalidWindow])
    init = |committed_seq, window_size| {
        if window_size == 0 {
            Err(InvalidWindow)
        } else {
            Ok({
                committed_seq: committed_seq,
                window_size: window_size,
                buffered: 0,
            })
        }
    }

    ## Highest sequence number accepted within the current lookahead window.
    high_water_mark : State -> U64
    high_water_mark = |state| state.committed_seq + state.window_size

    ## Remaining out-of-order buffer slots inside the window.
    remaining_buffer : State -> U64
    remaining_buffer = |state| {
        if state.buffered >= state.window_size { 0 } else { state.window_size - state.buffered }
    }

    ## Classify an incoming sequence number relative to `committed_seq` and `window_size`.
    classify : State, U64 -> Arrival
    classify = |state, seq| {
        if seq <= state.committed_seq {
            Duplicate
        } else if seq == state.committed_seq + 1 {
            NextExpected
        } else if seq <= state.committed_seq + state.window_size {
            InWindow
        } else {
            BeyondWindow
        }
    }

    ## Record one out-of-order frame inside the bounded lookahead buffer.
    buffer_out_of_order : State -> Try(State, [BufferFull])
    buffer_out_of_order = |state| {
        if state.buffered >= state.window_size {
            Err(BufferFull)
        } else {
            Ok({
                committed_seq: state.committed_seq,
                window_size: state.window_size,
                buffered: state.buffered + 1,
            })
        }
    }

    ## Advance `committed_seq` by `count` contiguous in-order frames without touching buffered out-of-order frames.
    advance_contiguous : State, U64 -> State
    advance_contiguous = |state, count| {
        {
            committed_seq: state.committed_seq + count,
            window_size: state.window_size,
            buffered: state.buffered,
        }
    }

    ## Commit `contiguous_count` frames that drain `drained_buffered` previously buffered out-of-order frames.
    flush_buffered : State, U64, U64 -> Try(State, [InvalidDrain])
    flush_buffered = |state, contiguous_count, drained_buffered| {
        if drained_buffered > state.buffered or drained_buffered > contiguous_count {
            Err(InvalidDrain)
        } else {
            Ok({
                committed_seq: state.committed_seq + contiguous_count,
                window_size: state.window_size,
                buffered: state.buffered - drained_buffered,
            })
        }
    }
}

expect CausalWindow.init(0, 0) == Err(InvalidWindow)
expect {
    match CausalWindow.init(10, 4) {
        Ok(w0) => {
            cls_ok = CausalWindow.classify(w0, 9) == Duplicate
                and CausalWindow.classify(w0, 10) == Duplicate
                and CausalWindow.classify(w0, 11) == NextExpected
                and CausalWindow.classify(w0, 12) == InWindow
                and CausalWindow.classify(w0, 14) == InWindow
                and CausalWindow.classify(w0, 15) == BeyondWindow
                and CausalWindow.high_water_mark(w0) == 14
            buf_ok = match CausalWindow.buffer_out_of_order(w0) {
                Ok(w1) => {
                    match CausalWindow.buffer_out_of_order(w1) {
                        Ok(w2) => {
                            bad_drain = CausalWindow.flush_buffered(w2, 1, 2) == Err(InvalidDrain)
                            good_drain = match CausalWindow.flush_buffered(w2, 3, 2) {
                                Ok(w3) => {
                                    w3.committed_seq == 13
                                        and w3.buffered == 0
                                        and CausalWindow.remaining_buffer(w3) == 4
                                        and CausalWindow.high_water_mark(w3) == 17
                                }
                                Err(_) => Bool.False
                            }
                            CausalWindow.remaining_buffer(w2) == 2 and bad_drain and good_drain
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
            adv = CausalWindow.advance_contiguous(w0, 2)
            cls_ok and buf_ok and adv.committed_seq == 12 and adv.buffered == 0
        }
        Err(_) => Bool.False
    }
}
