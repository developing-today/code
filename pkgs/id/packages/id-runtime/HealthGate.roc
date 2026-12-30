## Pure deterministic readiness and liveness health gate portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks consecutive successes/failures with explicit `now_ms` cooldown timestamps so flapping backends do not thrash readiness.
HealthGate := {}.{
    Status : [Healthy, Degraded, Unhealthy]

    State : {
        fail_threshold : U64,
        recover_threshold : U64,
        cooldown_ms : U64,
        consecutive_failures : U64,
        consecutive_successes : U64,
        status : Status,
        last_transition_ms : U64,
    }

    ## Create a healthy gate with `fail_threshold > 0` and `recover_threshold > 0`.
    init : U64, U64, U64, U64 -> Try(State, [InvalidThreshold])
    init = |fail_threshold, recover_threshold, cooldown_ms, now_ms| {
        if fail_threshold == 0 or recover_threshold == 0 {
            Err(InvalidThreshold)
        } else {
            Ok({
                fail_threshold: fail_threshold,
                recover_threshold: recover_threshold,
                cooldown_ms: cooldown_ms,
                consecutive_failures: 0,
                consecutive_successes: 0,
                status: Healthy,
                last_transition_ms: now_ms,
            })
        }
    }

    ## True when traffic may be routed (`Healthy` or `Degraded`).
    is_ready : State -> Bool
    is_ready = |state| match state.status {
        Unhealthy => Bool.False
        _ => Bool.True
    }

    ## True when an unhealthy gate has waited at least `cooldown_ms` before probing again.
    can_probe : State, U64 -> Bool
    can_probe = |state, now_ms| match state.status {
        Unhealthy => now_ms >= state.last_transition_ms + state.cooldown_ms
        _ => Bool.True
    }

    ## Record a failed probe at `now_ms`, transitioning Healthy -> Degraded -> Unhealthy.
    record_failure : State, U64 -> State
    record_failure = |state, now_ms| {
        failures = state.consecutive_failures + 1
        next_status =
            if failures >= state.fail_threshold {
                Unhealthy
            } else {
                Degraded
            }
        transition_ms = if next_status == state.status { state.last_transition_ms } else { now_ms }
        {
            fail_threshold: state.fail_threshold,
            recover_threshold: state.recover_threshold,
            cooldown_ms: state.cooldown_ms,
            consecutive_failures: failures,
            consecutive_successes: 0,
            status: next_status,
            last_transition_ms: transition_ms,
        }
    }

    ## Record a successful probe at `now_ms`, requiring `recover_threshold` successes to restore `Healthy`.
    record_success : State, U64 -> State
    record_success = |state, now_ms| {
        successes = state.consecutive_successes + 1
        next_status =
            if state.status == Healthy {
                Healthy
            } else if successes >= state.recover_threshold {
                Healthy
            } else {
                state.status
            }
        transition_ms = if next_status == state.status { state.last_transition_ms } else { now_ms }
        {
            fail_threshold: state.fail_threshold,
            recover_threshold: state.recover_threshold,
            cooldown_ms: state.cooldown_ms,
            consecutive_failures: 0,
            consecutive_successes: successes,
            status: next_status,
            last_transition_ms: transition_ms,
        }
    }

    ## Reset counters back to `Healthy` at `now_ms`.
    reset : State, U64 -> State
    reset = |state, now_ms| {
        {
            fail_threshold: state.fail_threshold,
            recover_threshold: state.recover_threshold,
            cooldown_ms: state.cooldown_ms,
            consecutive_failures: 0,
            consecutive_successes: 0,
            status: Healthy,
            last_transition_ms: now_ms,
        }
    }
}

expect HealthGate.init(0, 2, 5_000, 100) == Err(InvalidThreshold)
expect HealthGate.init(3, 0, 5_000, 100) == Err(InvalidThreshold)
expect {
    when_init = HealthGate.init(2, 2, 5_000, 100)
    match when_init {
        Ok(s0) => {
            s1 = HealthGate.record_failure(s0, 200)
            s2 = HealthGate.record_failure(s1, 300)
            s1.status == Degraded
                and HealthGate.is_ready(s1) == Bool.True
                and s2.status == Unhealthy
                and HealthGate.is_ready(s2) == Bool.False
                and HealthGate.can_probe(s2, 5_299) == Bool.False
                and HealthGate.can_probe(s2, 5_300) == Bool.True
        }
        Err(_) => Bool.False
    }
}
expect {
    when_init = HealthGate.init(1, 2, 1_000, 0)
    match when_init {
        Ok(s0) => {
            s1 = HealthGate.record_failure(s0, 100)
            s2 = HealthGate.record_success(s1, 1_200)
            s3 = HealthGate.record_success(s2, 1_300)
            s2.status == Unhealthy and s3.status == Healthy and s3.last_transition_ms == 1_300
        }
        Err(_) => Bool.False
    }
}
