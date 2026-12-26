## Pure deterministic monotonic replica lag and staleness evaluator portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Computes saturating sequence lag between a leader and replica and classifies health into `CaughtUp`, `Lagging`, or `Critical`.
ReplicaLag := {}.{
    Thresholds : {
        warn_lag : U64,
        critical_lag : U64,
    }

    Health : [CaughtUp, Lagging, Critical]

    ## Create lag thresholds requiring `warn_lag > 0` and `critical_lag >= warn_lag`.
    init : U64, U64 -> Try(Thresholds, [InvalidThresholds])
    init = |warn_lag, critical_lag| {
        if warn_lag == 0 or critical_lag < warn_lag {
            Err(InvalidThresholds)
        } else {
            Ok({
                warn_lag: warn_lag,
                critical_lag: critical_lag,
            })
        }
    }

    ## Saturating sequence lag (`leader_seq - replica_seq`, floored at `0`).
    lag_of : U64, U64 -> U64
    lag_of = |leader_seq, replica_seq| {
        if leader_seq >= replica_seq {
            leader_seq - replica_seq
        } else {
            0
        }
    }

    ## Classify replica health against configured warning and critical lag thresholds.
    classify : Thresholds, U64, U64 -> Health
    classify = |thresholds, leader_seq, replica_seq| {
        lag = lag_of(leader_seq, replica_seq)
        if lag >= thresholds.critical_lag {
            Critical
        } else if lag >= thresholds.warn_lag {
            Lagging
        } else {
            CaughtUp
        }
    }

    ## True when the replica is at or ahead of `leader_seq`.
    is_caught_up : U64, U64 -> Bool
    is_caught_up = |leader_seq, replica_seq| lag_of(leader_seq, replica_seq) == 0

    ## True when replica lag meets or exceeds `critical_lag`.
    is_critical : Thresholds, U64, U64 -> Bool
    is_critical = |thresholds, leader_seq, replica_seq| {
        lag_of(leader_seq, replica_seq) >= thresholds.critical_lag
    }
}

expect ReplicaLag.init(0, 10) == Err(InvalidThresholds)
expect ReplicaLag.init(20, 10) == Err(InvalidThresholds)
expect {
    match ReplicaLag.init(5, 20) {
        Ok(t) => {
            ReplicaLag.lag_of(100, 100) == 0
                and ReplicaLag.lag_of(100, 105) == 0
                and ReplicaLag.lag_of(100, 92) == 8
                and ReplicaLag.is_caught_up(100, 100) == Bool.True
                and ReplicaLag.is_caught_up(100, 99) == Bool.False
                and ReplicaLag.classify(t, 100, 96) == CaughtUp
                and ReplicaLag.classify(t, 100, 95) == Lagging
                and ReplicaLag.classify(t, 100, 80) == Critical
                and ReplicaLag.is_critical(t, 100, 80) == Bool.True
                and ReplicaLag.is_critical(t, 100, 81) == Bool.False
        }
        Err(_) => Bool.False
    }
}
