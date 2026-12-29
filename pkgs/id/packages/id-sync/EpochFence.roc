## Pure deterministic monotonic fencing-token and epoch guard portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Rejects stale writer epochs and enforces monotonic progression so replicated storage writers never regress state.
EpochFence := {}.{
    State : {
        epoch : U64,
    }

    ## Initialize an epoch fence at `initial_epoch`.
    init : U64 -> State
    init = |initial_epoch| { epoch: initial_epoch }

    ## Current active fencing epoch.
    current_epoch : State -> U64
    current_epoch = |state| state.epoch

    ## True when `candidate` is strictly older than the active epoch.
    is_stale : State, U64 -> Bool
    is_stale = |state, candidate| candidate < state.epoch

    ## True when `candidate` matches the active epoch exactly.
    is_current : State, U64 -> Bool
    is_current = |state, candidate| candidate == state.epoch

    ## Accept a request at `candidate >= current_epoch`, advancing the fence if newer, or return `Err(StaleEpoch)`.
    accept : State, U64 -> Try(State, [StaleEpoch])
    accept = |state, candidate| {
        if candidate < state.epoch {
            Err(StaleEpoch)
        } else {
            Ok({ epoch: candidate })
        }
    }

    ## Strictly advance the fence to `candidate > current_epoch`, or return `Err(NotNewer)`.
    advance : State, U64 -> Try(State, [NotNewer])
    advance = |state, candidate| {
        if candidate <= state.epoch {
            Err(NotNewer)
        } else {
            Ok({ epoch: candidate })
        }
    }
}

expect {
    f0 = EpochFence.init(5)
    accept_same = EpochFence.accept(f0, 5)
    accept_newer = EpochFence.accept(f0, 8)
    advance_ok = EpochFence.advance(f0, 6)
    EpochFence.current_epoch(f0) == 5
        and EpochFence.is_stale(f0, 4) == Bool.True
        and EpochFence.is_stale(f0, 5) == Bool.False
        and EpochFence.is_current(f0, 5) == Bool.True
        and EpochFence.accept(f0, 4) == Err(StaleEpoch)
        and accept_same == Ok({ epoch: 5 })
        and accept_newer == Ok({ epoch: 8 })
        and EpochFence.advance(f0, 5) == Err(NotNewer)
        and advance_ok == Ok({ epoch: 6 })
}
