import runtime.Backoff
import runtime.CircuitBreaker
import runtime.ConcurrencyCap

RuntimeResilience2009z := {}.{}

# Backoff: exponential cap, schedule limit, jitter bounds, elapsed/remaining wait, and saturating deadlines.
expect {
    policy : Backoff.Policy
    policy = { initial: 100, ceiling: 350, retries: 4 }
    match (
        Backoff.schedule(policy),
        Backoff.schedule({ initial: 10, ceiling: 100, retries: 65 }),
        Backoff.delay_for(policy, 0),
        Backoff.delay_for(policy, 3),
        Backoff.delay_for(policy, 4),
    ) {
        (Ok(sched), Err(TooManyRetries), Ok(100), Ok(350), Err(Exhausted)) =>
            sched == [100, 200, 350, 350]
                and Backoff.total_wait(policy) == 1000
                and Backoff.elapsed_wait(policy, 2) == 300
                and Backoff.remaining_wait(policy, 2) == 700
                and Backoff.remaining(policy, 2) == 2
                and Backoff.is_exhausted(policy, 4)
                and !Backoff.is_exhausted(policy, 3)
                and Backoff.attempts_within(policy, 300) == 2
                and Backoff.with_jitter(100, 0, 25) == 75
                and Backoff.with_equal_jitter(100, 0) == 50
                and Backoff.with_full_jitter(100, 0) == 0
                and Backoff.next_at(policy, 0, 18_446_744_073_709_551_600) == At(18_446_744_073_709_551_615)
                and Backoff.next_at(policy, 4, 1000) == Stop
        _ => Bool.False
    }
}

# CircuitBreaker: invalid config guard, Closed -> Open -> HalfOpen -> Closed lifecycle, and probe cap.
expect match CircuitBreaker.init({
    failure_threshold: 0,
    success_threshold: 1,
    cooldown_ms: 100,
    half_open_max_probes: 1,
}) {
    Err(InvalidConfig) => Bool.True
    _ => Bool.False
}

expect match CircuitBreaker.init({
    failure_threshold: 2,
    success_threshold: 2,
    cooldown_ms: 500,
    half_open_max_probes: 1,
}) {
    Ok(s0) => {
        s1 = CircuitBreaker.record_failure(s0, 1000)
        s2 = CircuitBreaker.record_failure(s1, 1050)
        blocked = CircuitBreaker.allow(s2, 1200)
        probe1 = CircuitBreaker.allow(s2, 1550)
        probe2 = CircuitBreaker.allow(probe1.state, 1551)
        after_ok1 = CircuitBreaker.record_success(probe1.state)
        after_ok2 = CircuitBreaker.record_success(after_ok1)
        CircuitBreaker.is_closed(s1)
            and CircuitBreaker.is_open(s2)
            and !blocked.allowed
            and blocked.retry_after_ms == 350
            and probe1.allowed
            and CircuitBreaker.is_half_open(probe1.state)
            and !probe2.allowed
            and CircuitBreaker.is_half_open(after_ok1)
            and CircuitBreaker.is_closed(after_ok2)
    }
    Err(_) => Bool.False
}

# ConcurrencyCap: AIMD additive growth, saturation guard, multiplicative backoff, and min/max clamping.
expect match (
    ConcurrencyCap.init(0, 8, 1, 5000),
    ConcurrencyCap.init(4, 2, 1, 5000),
    ConcurrencyCap.init(2, 8, 2, 10_000),
) {
    (Err(InvalidConfig), Err(InvalidConfig), Err(InvalidConfig)) => Bool.True
    _ => Bool.False
}

expect match ConcurrencyCap.init(2, 6, 2, 5000) {
    Ok(c0) => match ConcurrencyCap.acquire(c0) {
        Ok(c1) => match ConcurrencyCap.acquire(c1) {
            Ok(c2) => {
                sat = ConcurrencyCap.acquire(c2)
                match (sat, ConcurrencyCap.release_ok(c2)) {
                    (Err(Saturated), Ok(c3)) => match ConcurrencyCap.release_throttled(c3) {
                        Ok(c4) =>
                            ConcurrencyCap.is_saturated(c2)
                                and ConcurrencyCap.limit(c3) == 4
                                and ConcurrencyCap.in_flight(c3) == 1
                                and ConcurrencyCap.limit(c4) == 2
                                and ConcurrencyCap.in_flight(c4) == 0
                                and ConcurrencyCap.available(c4) == 2
                                and ConcurrencyCap.release_ok(c4) == Err(NoInFlight)
                        Err(_) => Bool.False
                    }
                    _ => Bool.False
                }
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}
