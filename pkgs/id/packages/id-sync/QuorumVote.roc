## Pure deterministic replication quorum evaluator portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks replica acknowledgements and rejections to decide early commit or early failure without wall-clock or network coupling.
QuorumVote := {}.{
    Outcome : [Pending, Committed, Failed]

    State : {
        replicas : U64,
        quorum : U64,
        acks : U64,
        nacks : U64,
    }

    ## Create a quorum tracker with `replicas > 0` and `0 < quorum <= replicas`.
    init : U64, U64 -> Try(State, [InvalidQuorum])
    init = |replicas, quorum| {
        if replicas == 0 or quorum == 0 or quorum > replicas {
            Err(InvalidQuorum)
        } else {
            Ok({
                replicas: replicas,
                quorum: quorum,
                acks: 0,
                nacks: 0,
            })
        }
    }

    ## Replicas that have neither acknowledged nor rejected yet.
    pending : State -> U64
    pending = |state| {
        decided = state.acks + state.nacks
        if decided >= state.replicas { 0 } else { state.replicas - decided }
    }

    ## True once enough acknowledgements have arrived to satisfy `quorum`.
    has_quorum : State -> Bool
    has_quorum = |state| state.acks >= state.quorum

    ## True when even unanimous acknowledgements from all pending replicas can no longer reach `quorum`.
    is_failed : State -> Bool
    is_failed = |state| state.acks < state.quorum and (state.acks + pending(state)) < state.quorum

    ## Additional acknowledgements needed to reach `quorum` (`0` once committed).
    remaining_needed : State -> U64
    remaining_needed = |state| {
        if state.acks >= state.quorum { 0 } else { state.quorum - state.acks }
    }

    ## Aggregate decision state: `Committed`, `Failed`, or `Pending`.
    outcome : State -> Outcome
    outcome = |state| {
        if has_quorum(state) {
            Committed
        } else if is_failed(state) {
            Failed
        } else {
            Pending
        }
    }

    ## Record one replica acknowledgement, refusing if all `replicas` have already voted.
    record_ack : State -> Try(State, [AllVotesRecorded])
    record_ack = |state| {
        if pending(state) == 0 {
            Err(AllVotesRecorded)
        } else {
            Ok({
                replicas: state.replicas,
                quorum: state.quorum,
                acks: state.acks + 1,
                nacks: state.nacks,
            })
        }
    }

    ## Record one replica rejection, refusing if all `replicas` have already voted.
    record_nack : State -> Try(State, [AllVotesRecorded])
    record_nack = |state| {
        if pending(state) == 0 {
            Err(AllVotesRecorded)
        } else {
            Ok({
                replicas: state.replicas,
                quorum: state.quorum,
                acks: state.acks,
                nacks: state.nacks + 1,
            })
        }
    }
}

expect QuorumVote.init(0, 1) == Err(InvalidQuorum)
expect QuorumVote.init(3, 0) == Err(InvalidQuorum)
expect QuorumVote.init(3, 4) == Err(InvalidQuorum)
expect {
    match QuorumVote.init(5, 3) {
        Ok(q0) => {
            commit_path = match QuorumVote.record_ack(q0) {
                Ok(q1) => {
                    match QuorumVote.record_ack(q1) {
                        Ok(q2) => {
                            match QuorumVote.record_ack(q2) {
                                Ok(q3) => {
                                    QuorumVote.outcome(q2) == Pending
                                        and QuorumVote.remaining_needed(q2) == 1
                                        and QuorumVote.has_quorum(q3) == Bool.True
                                        and QuorumVote.outcome(q3) == Committed
                                        and QuorumVote.remaining_needed(q3) == 0
                                        and QuorumVote.pending(q3) == 2
                                }
                                Err(_) => Bool.False
                            }
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
            fail_path = match QuorumVote.record_nack(q0) {
                Ok(n1) => {
                    match QuorumVote.record_nack(n1) {
                        Ok(n2) => {
                            match QuorumVote.record_nack(n2) {
                                Ok(n3) => {
                                    QuorumVote.outcome(n2) == Pending
                                        and QuorumVote.is_failed(n3) == Bool.True
                                        and QuorumVote.outcome(n3) == Failed
                                }
                                Err(_) => Bool.False
                            }
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
            QuorumVote.pending(q0) == 5
                and QuorumVote.outcome(q0) == Pending
                and commit_path
                and fail_path
        }
        Err(_) => Bool.False
    }
}
