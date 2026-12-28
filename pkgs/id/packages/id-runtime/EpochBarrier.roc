## Pure deterministic monotonic epoch barrier and quorum fence portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks quorum acknowledgements for the active epoch, rejects stale or future epoch acks, and requires strictly monotonic epoch advances.
EpochBarrier := {}.{
    State : {
        epoch : U64,
        required_acks : U64,
        acks : U64,
    }

    ## Create an epoch barrier starting at `initial_epoch` requiring `required_acks > 0` acknowledgements.
    init : U64, U64 -> Try(State, [InvalidQuorum])
    init = |initial_epoch, required_acks| {
        if required_acks == 0 {
            Err(InvalidQuorum)
        } else {
            Ok({
                epoch: initial_epoch,
                required_acks: required_acks,
                acks: 0,
            })
        }
    }

    ## Active epoch number.
    current_epoch : State -> U64
    current_epoch = |state| state.epoch

    ## Number of acknowledgements recorded in the current epoch (capped at `required_acks`).
    ack_count : State -> U64
    ack_count = |state| state.acks

    ## True once the active epoch has reached its required quorum.
    is_satisfied : State -> Bool
    is_satisfied = |state| state.acks >= state.required_acks

    ## Remaining acknowledgements needed before the current epoch is satisfied.
    remaining_acks : State -> U64
    remaining_acks = |state| {
        if state.acks >= state.required_acks {
            0
        } else {
            state.required_acks - state.acks
        }
    }

    ## Record an acknowledgement for `ack_epoch`. Rejects stale (`<`) and future (`>`) epochs and saturates at `required_acks`.
    record_ack : State, U64 -> Try(State, [StaleEpoch, FutureEpoch])
    record_ack = |state, ack_epoch| {
        if ack_epoch < state.epoch {
            Err(StaleEpoch)
        } else if ack_epoch > state.epoch {
            Err(FutureEpoch)
        } else {
            next_acks = if state.acks < state.required_acks { state.acks + 1 } else { state.required_acks }
            Ok({
                epoch: state.epoch,
                required_acks: state.required_acks,
                acks: next_acks,
            })
        }
    }

    ## Advance the barrier to a strictly greater `next_epoch`, resetting recorded acknowledgements to `0`.
    advance_epoch : State, U64 -> Try(State, [NonMonotonicEpoch])
    advance_epoch = |state, next_epoch| {
        if next_epoch <= state.epoch {
            Err(NonMonotonicEpoch)
        } else {
            Ok({
                epoch: next_epoch,
                required_acks: state.required_acks,
                acks: 0,
            })
        }
    }
}

expect EpochBarrier.init(1, 0) == Err(InvalidQuorum)
expect {
    match EpochBarrier.init(5, 2) {
        Ok(b0) =>
            match EpochBarrier.record_ack(b0, 5) {
                Ok(b1) =>
                    match EpochBarrier.record_ack(b1, 5) {
                        Ok(b2) =>
                            match EpochBarrier.advance_epoch(b2, 6) {
                                Ok(b3) =>
                                    EpochBarrier.current_epoch(b0) == 5
                                        and EpochBarrier.is_satisfied(b0) == Bool.False
                                        and EpochBarrier.remaining_acks(b1) == 1
                                        and EpochBarrier.is_satisfied(b2) == Bool.True
                                        and EpochBarrier.remaining_acks(b2) == 0
                                        and EpochBarrier.record_ack(b2, 4) == Err(StaleEpoch)
                                        and EpochBarrier.record_ack(b2, 6) == Err(FutureEpoch)
                                        and EpochBarrier.record_ack(b2, 5) == Ok(b2)
                                        and EpochBarrier.advance_epoch(b2, 5) == Err(NonMonotonicEpoch)
                                        and EpochBarrier.current_epoch(b3) == 6
                                        and EpochBarrier.ack_count(b3) == 0
                                        and EpochBarrier.is_satisfied(b3) == Bool.False
                                Err(_) => Bool.False
                            }
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}
