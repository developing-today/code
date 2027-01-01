## Compute capped exponential retry delays from a zero-based retry count.
Backoff := {}.{
    Policy := { initial : U64, ceiling : U64, retries : U64 }.{}
    Decision := [Stop, Wait(U64)].{}

    ## Choose one time unit for both delays. A zero ceiling means immediate retries.
    next : Policy, U64 -> Decision
    next = |policy, used| {
        if used >= policy.retries { Decision.Stop }
        else { Decision.Wait(grow(policy.initial, policy.ceiling, used)) }
    }

    ## Count how many retries remain after `used` retries have been scheduled.
    remaining : Policy, U64 -> U64
    remaining = |policy, used| {
        if used >= policy.retries { 0 } else { policy.retries - used }
    }

    ## Sum all retry waits for the policy, saturating at U64 max on overflow.
    total_wait : Policy -> U64
    total_wait = |policy| sum_waits(policy.initial, policy.ceiling, policy.retries, 0, 0)

    ## True once `used` retries have reached or exceeded the policy budget.
    is_exhausted : Policy, U64 -> Bool
    is_exhausted = |policy, used| used >= policy.retries

    ## Materialize up to 64 retry delays in zero-based attempt order.
    schedule : Policy -> Try(List(U64), [TooManyRetries])
    schedule = |policy| {
        if policy.retries > 64 { Err(TooManyRetries) }
        else { Ok(build_schedule(policy.initial, policy.ceiling, policy.retries, 0, List.with_capacity(policy.retries))) }
    }

    ## Sum the remaining retry waits starting at `used`, saturating at U64 max.
    remaining_wait : Policy, U64 -> U64
    remaining_wait = |policy, used| sum_waits(policy.initial, policy.ceiling, policy.retries, used, 0)

    ## Policy with zero retries and zero delay.
    none : Policy
    none = { initial: 0, ceiling: 0, retries: 0 }

    ## Policy with a constant `delay` for `retries` attempts.
    fixed : U64, U64 -> Policy
    fixed = |delay, retries| { initial: delay, ceiling: delay, retries }

    ## Return the delay for attempt `used`, or `Err(Exhausted)` when budget is spent.
    delay_for : Policy, U64 -> Try(U64, [Exhausted])
    delay_for = |policy, used| match next(policy, used) {
        Decision.Wait(delay) => Ok(delay)
        Decision.Stop => Err(Exhausted)
    }

    ## Apply deterministic downward jitter within `[delay - spread, delay]` where
    ## `max_jitter_pct` is clamped to `0..=100` and `seed` selects the offset.
    with_jitter : U64, U64, U64 -> U64
    with_jitter = |delay, seed, max_jitter_pct| {
        pct = if max_jitter_pct > 100 { 100 } else { max_jitter_pct }
        spread = (delay / 100) * pct + ((delay % 100) * pct) / 100
        if spread == 0 {
            delay
        } else if spread == 18446744073709551615 {
            seed
        } else {
            delay - spread + (seed % (spread + 1))
        }
    }

    ## Count how many retries from `policy` fit within a total wait `budget`.
    attempts_within : Policy, U64 -> U64
    attempts_within = |policy, budget| count_within(policy.initial, policy.ceiling, policy.retries, 0, budget)

    ## Apply deterministic equal jitter within `[delay / 2, delay]` using `seed`.
    with_equal_jitter : U64, U64 -> U64
    with_equal_jitter = |delay, seed| {
        half = delay / 2
        span = delay - half
        if span == 0 {
            delay
        } else if span == 18446744073709551615 {
            seed
        } else {
            half + (seed % (span + 1))
        }
    }

    ## Sum the retry waits already elapsed across attempts `0..<used`, clamped to
    ## `policy.retries` and saturating at U64 max on overflow.
    elapsed_wait : Policy, U64 -> U64
    elapsed_wait = |policy, used| {
        done = if used < policy.retries { used } else { policy.retries }
        sum_waits(policy.initial, policy.ceiling, done, 0, 0)
    }

    ## Clamp `policy.ceiling` (and `policy.initial` if larger) to `max_ceiling`.
    cap_policy : Policy, U64 -> Policy
    cap_policy = |policy, max_ceiling| {
        ceiling = if policy.ceiling > max_ceiling { max_ceiling } else { policy.ceiling }
        initial = if policy.initial > ceiling { ceiling } else { policy.initial }
        { initial, ceiling, retries: policy.retries }
    }

    ## Apply deterministic full jitter within `[0, delay]` using `seed`.
    with_full_jitter : U64, U64 -> U64
    with_full_jitter = |delay, seed| {
        if delay == 0 {
            0
        } else if delay == 18446744073709551615 {
            seed
        } else {
            seed % (delay + 1)
        }
    }

    ## Compute the saturating monotonic deadline `now + delay` for attempt `used`,
    ## or `Stop` once the policy retry budget is exhausted.
    next_at : Policy, U64, U64 -> [Stop, At(U64)]
    next_at = |policy, used, now| match next(policy, used) {
        Decision.Stop => Stop
        Decision.Wait(delay) => {
            if now > 18446744073709551615 - delay { At(18446744073709551615) }
            else { At(now + delay) }
        }
    }

    ## Scale `policy.initial` and `policy.ceiling` by `factor`, saturating at U64 max.
    scale_policy : Policy, U64 -> Policy
    scale_policy = |policy, factor| {
        initial: sat_mul(policy.initial, factor),
        ceiling: sat_mul(policy.ceiling, factor),
        retries: policy.retries,
    }

    ## Return a copy of `policy` with an updated retry count budget.
    with_retries : Policy, U64 -> Policy
    with_retries = |policy, retries| {
        initial: policy.initial,
        ceiling: policy.ceiling,
        retries,
    }

    ## True when every scheduled retry executes with zero delay.
    is_immediate : Policy -> Bool
    is_immediate = |policy| policy.initial == 0 or policy.ceiling == 0

    ## Raise `policy.initial` (and `policy.ceiling` if smaller) to at least `min_initial`.
    with_floor : Policy, U64 -> Policy
    with_floor = |policy, min_initial| {
        initial = if policy.initial < min_initial { min_initial } else { policy.initial }
        ceiling = if policy.ceiling < initial { initial } else { policy.ceiling }
        { initial, ceiling, retries: policy.retries }
    }

    ## Return the first 0-based retry index whose delay reaches `policy.ceiling`,
    ## or `Err(NeverCapped)` if the policy finishes before reaching `ceiling`.
    capped_at_attempt : Policy -> Try(U64, [NeverCapped])
    capped_at_attempt = |policy| {
        if policy.retries == 0 {
            Err(NeverCapped)
        } else if policy.ceiling == 0 {
            Ok(0)
        } else if policy.initial == 0 {
            Err(NeverCapped)
        } else {
            find_cap_attempt(policy.initial, policy.ceiling, policy.retries, 0)
        }
    }

    ## Normalize a policy so `initial` never exceeds `ceiling` while keeping `retries`.
    normalize : Policy -> Policy
    normalize = |policy| {
        initial = if policy.initial > policy.ceiling { policy.ceiling } else { policy.initial }
        { initial, ceiling: policy.ceiling, retries: policy.retries }
    }

    ## Apply deterministic decorrelated jitter within `[initial, min(ceiling, prev * 3)]`,
    ## using `seed` to pick the offset. Clamps `initial` to `ceiling` and saturates on overflow.
    with_decorrelated_jitter : Policy, U64, U64 -> U64
    with_decorrelated_jitter = |policy, prev, seed| {
        if policy.ceiling == 0 {
            0
        } else {
            low = if policy.initial > policy.ceiling { policy.ceiling } else { policy.initial }
            base = if prev < low { low } else { prev }
            tripled = sat_mul(base, 3)
            high = if tripled > policy.ceiling { policy.ceiling } else { tripled }
            span = high - low
            if span == 0 {
                low
            } else if span == 18446744073709551615 {
                seed
            } else {
                low + (seed % (span + 1))
            }
        }
    }

    ## True when every scheduled retry uses the same delay (including immediate
    ## policies and policies whose initial delay is already at or above ceiling).
    is_fixed : Policy -> Bool
    is_fixed = |policy| policy.initial == 0 or policy.initial >= policy.ceiling

    ## Return the delay of the final scheduled attempt, or `Err(Exhausted)` when `retries == 0`.
    last_delay : Policy -> Try(U64, [Exhausted])
    last_delay = |policy| {
        if policy.retries == 0 { Err(Exhausted) }
        else { delay_for(policy, policy.retries - 1) }
    }

    ## Materialize up to 64 remaining retry delays starting at `used` in attempt order.
    remaining_schedule : Policy, U64 -> Try(List(U64), [TooManyRetries])
    remaining_schedule = |policy, used| {
        rem = remaining(policy, used)
        if rem > 64 { Err(TooManyRetries) }
        else { Ok(build_schedule(policy.initial, policy.ceiling, policy.retries, used, List.with_capacity(rem))) }
    }

    ## Return the inclusive `[min, max]` range produced by `with_jitter(delay, _, max_jitter_pct)`.
    jitter_bounds : U64, U64 -> { min : U64, max : U64 }
    jitter_bounds = |delay, max_jitter_pct| {
        pct = if max_jitter_pct > 100 { 100 } else { max_jitter_pct }
        spread = (delay / 100) * pct + ((delay % 100) * pct) / 100
        { min: delay - spread, max: delay }
    }

    ## Return the inclusive `[min, max]` range produced by `with_equal_jitter(delay, _)`.
    equal_jitter_bounds : U64 -> { min : U64, max : U64 }
    equal_jitter_bounds = |delay| { min: delay / 2, max: delay }

    ## True when every scheduled retry in `policy` fits within total wait `budget`.
    can_finish_within : Policy, U64 -> Bool
    can_finish_within = |policy, budget| attempts_within(policy, budget) == policy.retries

    ## Count how many remaining retries starting at `used` fit within total wait `budget`.
    remaining_attempts_within : Policy, U64, U64 -> U64
    remaining_attempts_within = |policy, used, budget| {
        if used >= policy.retries {
            0
        } else {
            count_within(policy.initial, policy.ceiling, policy.retries, used, budget) - used
        }
    }

    ## Increase `policy.retries` by `extra`, saturating at U64 max on overflow.
    add_retries : Policy, U64 -> Policy
    add_retries = |policy, extra| {
        retries = if extra > 18446744073709551615 - policy.retries {
            18446744073709551615
        } else {
            policy.retries + extra
        }
        { initial: policy.initial, ceiling: policy.ceiling, retries }
    }

    ## Return a copy of `policy` with an updated `initial` delay.
    with_initial : Policy, U64 -> Policy
    with_initial = |policy, initial| {
        initial,
        ceiling: policy.ceiling,
        retries: policy.retries,
    }

    ## Return a copy of `policy` with an updated `ceiling` delay.
    with_ceiling : Policy, U64 -> Policy
    with_ceiling = |policy, ceiling| {
        initial: policy.initial,
        ceiling,
        retries: policy.retries,
    }

    ## Decrease `policy.retries` by `drop`, saturating at zero.
    sub_retries : Policy, U64 -> Policy
    sub_retries = |policy, drop| {
        retries = if drop >= policy.retries { 0 } else { policy.retries - drop }
        { initial: policy.initial, ceiling: policy.ceiling, retries }
    }

    ## Retry-count progress in permille (`0..1000`) without U64 overflow.
    ## Returns `1000` when `policy.retries == 0` or `used >= policy.retries`.
    progress_permille : Policy, U64 -> U64
    progress_permille = |policy, used| {
        if policy.retries == 0 or used >= policy.retries {
            1000
        } else if used <= 18446744073709551615 / 1000 {
            (used * 1000) / policy.retries
        } else {
            q = used / (policy.retries / 1000)
            if q > 1000 { 1000 } else { q }
        }
    }

    ## True when attempt `used` is within `policy.retries` and its delay has
    ## reached `policy.ceiling` (including zero-ceiling immediate policies).
    is_capped : Policy, U64 -> Bool
    is_capped = |policy, used| match next(policy, used) {
        Decision.Stop => Bool.False
        Decision.Wait(delay) => delay >= policy.ceiling
    }

    ## Combine `next` with `with_full_jitter`, returning `Decision.Stop` once exhausted.
    next_with_full_jitter : Policy, U64, U64 -> Decision
    next_with_full_jitter = |policy, used, seed| match next(policy, used) {
        Decision.Stop => Decision.Stop
        Decision.Wait(delay) => Decision.Wait(with_full_jitter(delay, seed))
    }

    ## Combine `next` with `with_equal_jitter`, returning `Decision.Stop` once exhausted.
    next_with_equal_jitter : Policy, U64, U64 -> Decision
    next_with_equal_jitter = |policy, used, seed| match next(policy, used) {
        Decision.Stop => Decision.Stop
        Decision.Wait(delay) => Decision.Wait(with_equal_jitter(delay, seed))
    }

    ## Time-weighted retry progress in permille (`0..1000`) without U64 overflow.
    ## Returns `1000` when `total_wait(policy) == 0` or `elapsed_wait >= total_wait`.
    wait_progress_permille : Policy, U64 -> U64
    wait_progress_permille = |policy, used| {
        total = total_wait(policy)
        elapsed = elapsed_wait(policy, used)
        if total == 0 or elapsed >= total {
            1000
        } else if elapsed <= 18446744073709551615 / 1000 {
            (elapsed * 1000) / total
        } else {
            q = elapsed / (total / 1000)
            if q > 1000 { 1000 } else { q }
        }
    }

    ## Combine `next` with `with_jitter`, returning `Decision.Stop` once exhausted.
    next_with_jitter : Policy, U64, U64, U64 -> Decision
    next_with_jitter = |policy, used, seed, max_jitter_pct| match next(policy, used) {
        Decision.Stop => Decision.Stop
        Decision.Wait(delay) => Decision.Wait(with_jitter(delay, seed, max_jitter_pct))
    }

    ## Compute the saturating monotonic deadline `now + with_full_jitter(delay, seed)`
    ## for attempt `used`, or `Stop` once the policy retry budget is exhausted.
    next_at_with_full_jitter : Policy, U64, U64, U64 -> [Stop, At(U64)]
    next_at_with_full_jitter = |policy, used, now, seed| match next(policy, used) {
        Decision.Stop => Stop
        Decision.Wait(delay) => {
            jittered = with_full_jitter(delay, seed)
            if now > 18446744073709551615 - jittered { At(18446744073709551615) }
            else { At(now + jittered) }
        }
    }

    ## Return the inclusive `[min, max]` range produced by `with_decorrelated_jitter(policy, prev, _)`.
    decorrelated_jitter_bounds : Policy, U64 -> { min : U64, max : U64 }
    decorrelated_jitter_bounds = |policy, prev| {
        if policy.ceiling == 0 {
            { min: 0, max: 0 }
        } else {
            low = if policy.initial > policy.ceiling { policy.ceiling } else { policy.initial }
            base = if prev < low { low } else { prev }
            tripled = sat_mul(base, 3)
            high = if tripled > policy.ceiling { policy.ceiling } else { tripled }
            { min: low, max: high }
        }
    }

    ## Return the next wait delay, or `Err(Exhausted)` once the retry budget is spent.
    next_delay : Policy, U64 -> Try(U64, [Exhausted])
    next_delay = |policy, used| match next(policy, used) {
        Decision.Stop => Err(Exhausted)
        Decision.Wait(delay) => Ok(delay)
    }

    ## True while `used` is strictly below the policy's retry budget.
    can_retry : Policy, U64 -> Bool
    can_retry = |policy, used| used < policy.retries

    ## Return the next wait duration, or 0 once the retry budget is exhausted.
    delay_or_zero : Policy, U64 -> U64
    delay_or_zero = |policy, used| match next(policy, used) {
        Decision.Stop => 0
        Decision.Wait(wait) => wait
    }

    ## First retry delay after clamping `initial` against `ceiling`.
    effective_initial : Policy -> U64
    effective_initial = |policy| if policy.initial > policy.ceiling { policy.ceiling } else { policy.initial }
}

sat_mul : U64, U64 -> U64
sat_mul = |a, b| {
    if a == 0 or b == 0 { 0 }
    else if a > 18446744073709551615 / b { 18446744073709551615 }
    else { a * b }
}

## Clamp before doubling, so even the largest policy takes at most 64 doublings.
grow : U64, U64, U64 -> U64
grow = |delay, ceiling, steps| {
    if delay >= ceiling { ceiling }
    else if steps == 0 or delay == 0 { delay }
    else if delay > ceiling - delay { ceiling }
    else { grow(delay + delay, ceiling, steps - 1) }
}

sum_waits : U64, U64, U64, U64, U64 -> U64
sum_waits = |initial, ceiling, retries, used, acc| {
    if used >= retries or initial == 0 or ceiling == 0 { acc }
    else {
        delay = grow(initial, ceiling, used)
        if delay == ceiling {
            rem = retries - used
            headroom = 18446744073709551615 - acc
            if rem > headroom / ceiling {
                18446744073709551615
            } else {
                acc + rem * ceiling
            }
        } else if delay > 18446744073709551615 - acc {
            18446744073709551615
        } else {
            sum_waits(initial, ceiling, retries, used + 1, acc + delay)
        }
    }
}

build_schedule : U64, U64, U64, U64, List(U64) -> List(U64)
build_schedule = |initial, ceiling, retries, used, acc| {
    if used >= retries { acc }
    else {
        delay = grow(initial, ceiling, used)
        build_schedule(initial, ceiling, retries, used + 1, List.append(acc, delay))
    }
}

count_within : U64, U64, U64, U64, U64 -> U64
count_within = |initial, ceiling, retries, used, budget| {
    if used >= retries {
        used
    } else if initial == 0 or ceiling == 0 {
        retries
    } else {
        delay = grow(initial, ceiling, used)
        if delay > budget {
            used
        } else if delay == ceiling {
            rem = retries - used
            can_fit = budget / ceiling
            take = if can_fit < rem { can_fit } else { rem }
            used + take
        } else {
            count_within(initial, ceiling, retries, used + 1, budget - delay)
        }
    }
}

find_cap_attempt : U64, U64, U64, U64 -> Try(U64, [NeverCapped])
find_cap_attempt = |initial, ceiling, retries, used| {
    if used >= retries {
        Err(NeverCapped)
    } else if grow(initial, ceiling, used) >= ceiling {
        Ok(used)
    } else {
        find_cap_attempt(initial, ceiling, retries, used + 1)
    }
}

expect !Backoff.is_exhausted({ initial: 5, ceiling: 19, retries: 4 }, 0)
expect !Backoff.is_exhausted({ initial: 5, ceiling: 19, retries: 4 }, 3)
expect Backoff.is_exhausted({ initial: 5, ceiling: 19, retries: 4 }, 4)
expect Backoff.is_exhausted({ initial: 5, ceiling: 19, retries: 4 }, 99)
expect Backoff.schedule({ initial: 5, ceiling: 19, retries: 4 }) == Ok([5, 10, 19, 19])
expect Backoff.schedule({ initial: 5, ceiling: 19, retries: 0 }) == Ok([])
expect Backoff.schedule({ initial: 5, ceiling: 19, retries: 65 }) == Err(TooManyRetries)
expect Backoff.remaining_wait({ initial: 5, ceiling: 19, retries: 4 }, 0) == 53
expect Backoff.remaining_wait({ initial: 5, ceiling: 19, retries: 4 }, 1) == 48
expect Backoff.remaining_wait({ initial: 5, ceiling: 19, retries: 4 }, 3) == 19
expect Backoff.remaining_wait({ initial: 5, ceiling: 19, retries: 4 }, 4) == 0
expect Backoff.remaining_wait({ initial: 5, ceiling: 19, retries: 4 }, 99) == 0
expect Backoff.remaining_wait({ initial: 18446744073709551615, ceiling: 18446744073709551615, retries: 4 }, 1) == 18446744073709551615
expect Backoff.delay_for(Backoff.none, 0) == Err(Exhausted)
expect Backoff.schedule(Backoff.fixed(25, 3)) == Ok([25, 25, 25])
expect Backoff.delay_for({ initial: 5, ceiling: 19, retries: 4 }, 1) == Ok(10)
expect Backoff.delay_for({ initial: 5, ceiling: 19, retries: 4 }, 4) == Err(Exhausted)
expect Backoff.with_jitter(100, 7, 0) == 100
expect Backoff.with_jitter(100, 0, 20) == 80
expect Backoff.with_jitter(100, 20, 20) == 100
expect Backoff.with_jitter(100, 10, 150) == 10
expect Backoff.with_jitter(18446744073709551615, 42, 100) == 42
expect Backoff.attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 0) == 0
expect Backoff.attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 15) == 2
expect Backoff.attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 53) == 4
expect Backoff.attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 1000) == 4
expect Backoff.total_wait({ initial: 0, ceiling: 10, retries: 1000000000 }) == 0
expect Backoff.total_wait({ initial: 5, ceiling: 0, retries: 1000000000 }) == 0
expect Backoff.total_wait({ initial: 1, ceiling: 10, retries: 1000000000 }) == 9999999975
expect Backoff.attempts_within({ initial: 0, ceiling: 10, retries: 1000000000 }, 0) == 1000000000
expect Backoff.attempts_within({ initial: 1, ceiling: 10, retries: 1000000000 }, 100) == 12
expect Backoff.with_equal_jitter(0, 7) == 0
expect Backoff.with_equal_jitter(100, 0) == 50
expect Backoff.with_equal_jitter(100, 50) == 100
expect Backoff.with_equal_jitter(101, 51) == 101
expect Backoff.elapsed_wait({ initial: 5, ceiling: 19, retries: 4 }, 0) == 0
expect Backoff.elapsed_wait({ initial: 5, ceiling: 19, retries: 4 }, 2) == 15
expect Backoff.elapsed_wait({ initial: 5, ceiling: 19, retries: 4 }, 99) == 53
expect {
    policy = Backoff.cap_policy({ initial: 20, ceiling: 100, retries: 4 }, 15)
    policy.initial == 15 and policy.ceiling == 15 and policy.retries == 4
}
expect {
    policy = Backoff.cap_policy({ initial: 5, ceiling: 100, retries: 4 }, 30)
    policy.initial == 5 and policy.ceiling == 30 and policy.retries == 4
}
expect Backoff.with_full_jitter(0, 99) == 0
expect Backoff.with_full_jitter(10, 0) == 0
expect Backoff.with_full_jitter(10, 10) == 10
expect Backoff.with_full_jitter(10, 11) == 0
expect Backoff.with_full_jitter(18446744073709551615, 77) == 77
expect Backoff.next_at({ initial: 5, ceiling: 19, retries: 4 }, 1, 100) == At(110)
expect Backoff.next_at({ initial: 5, ceiling: 19, retries: 4 }, 4, 100) == Stop
expect Backoff.next_at({ initial: 5, ceiling: 19, retries: 4 }, 2, 18446744073709551610) == At(18446744073709551615)
expect {
    scaled = Backoff.scale_policy({ initial: 5, ceiling: 19, retries: 4 }, 3)
    sat = Backoff.scale_policy({ initial: 1000000000000, ceiling: 18446744073709551615, retries: 2 }, 2)
    retried = Backoff.with_retries(scaled, 7)
    scaled.initial == 15
        and scaled.ceiling == 57
        and scaled.retries == 4
        and sat.ceiling == 18446744073709551615
        and retried.initial == 15
        and retried.retries == 7
}
expect Backoff.is_immediate(Backoff.none)
expect Backoff.is_immediate({ initial: 0, ceiling: 10, retries: 3 })
expect Backoff.is_immediate({ initial: 5, ceiling: 0, retries: 3 })
expect !Backoff.is_immediate({ initial: 5, ceiling: 19, retries: 4 })
expect {
    floored = Backoff.with_floor({ initial: 5, ceiling: 10, retries: 4 }, 15)
    kept = Backoff.with_floor({ initial: 20, ceiling: 50, retries: 4 }, 15)
    floored.initial == 15
        and floored.ceiling == 15
        and floored.retries == 4
        and kept.initial == 20
        and kept.ceiling == 50
}
expect Backoff.capped_at_attempt({ initial: 5, ceiling: 19, retries: 4 }) == Ok(2)
expect Backoff.capped_at_attempt({ initial: 5, ceiling: 19, retries: 2 }) == Err(NeverCapped)
expect Backoff.capped_at_attempt({ initial: 5, ceiling: 0, retries: 2 }) == Ok(0)
expect Backoff.capped_at_attempt({ initial: 0, ceiling: 10, retries: 3 }) == Err(NeverCapped)
expect Backoff.capped_at_attempt(Backoff.none) == Err(NeverCapped)
expect {
    norm = Backoff.normalize({ initial: 50, ceiling: 20, retries: 3 })
    kept = Backoff.normalize({ initial: 5, ceiling: 20, retries: 3 })
    norm.initial == 20 and norm.ceiling == 20 and norm.retries == 3 and kept.initial == 5 and kept.ceiling == 20
}
expect Backoff.with_decorrelated_jitter({ initial: 5, ceiling: 0, retries: 4 }, 10, 7) == 0
expect Backoff.with_decorrelated_jitter({ initial: 10, ceiling: 100, retries: 4 }, 10, 0) == 10
expect Backoff.with_decorrelated_jitter({ initial: 10, ceiling: 100, retries: 4 }, 10, 20) == 30
expect Backoff.with_decorrelated_jitter({ initial: 10, ceiling: 100, retries: 4 }, 50, 90) == 100
expect Backoff.with_decorrelated_jitter({ initial: 10, ceiling: 100, retries: 4 }, 0, 20) == 30
expect Backoff.with_decorrelated_jitter({ initial: 10, ceiling: 18446744073709551615, retries: 4 }, 18446744073709551615, 0) == 10
expect Backoff.is_fixed(Backoff.none)
expect Backoff.is_fixed(Backoff.fixed(25, 3))
expect Backoff.is_fixed({ initial: 50, ceiling: 20, retries: 3 })
expect !Backoff.is_fixed({ initial: 5, ceiling: 19, retries: 4 })
expect Backoff.last_delay(Backoff.none) == Err(Exhausted)
expect Backoff.last_delay({ initial: 5, ceiling: 19, retries: 4 }) == Ok(19)
expect Backoff.last_delay({ initial: 5, ceiling: 100, retries: 2 }) == Ok(10)
expect Backoff.remaining_schedule({ initial: 5, ceiling: 19, retries: 4 }, 1) == Ok([10, 19, 19])
expect Backoff.remaining_schedule({ initial: 5, ceiling: 19, retries: 4 }, 4) == Ok([])
expect Backoff.remaining_schedule({ initial: 5, ceiling: 19, retries: 100 }, 35) == Err(TooManyRetries)
expect match Backoff.remaining_schedule({ initial: 5, ceiling: 19, retries: 100 }, 36) {
    Ok(items) => List.len(items) == 64
    Err(_) => Bool.False
}
expect {
    b0 = Backoff.jitter_bounds(100, 0)
    b20 = Backoff.jitter_bounds(100, 20)
    b_clamped = Backoff.jitter_bounds(100, 150)
    b_max = Backoff.jitter_bounds(18446744073709551615, 100)
    b0.min == 100 and b0.max == 100
        and b20.min == 80 and b20.max == 100
        and b_clamped.min == 0 and b_clamped.max == 100
        and b_max.min == 0 and b_max.max == 18446744073709551615
}
expect {
    b0 = Backoff.equal_jitter_bounds(0)
    b100 = Backoff.equal_jitter_bounds(100)
    b101 = Backoff.equal_jitter_bounds(101)
    b0.min == 0 and b0.max == 0
        and b100.min == 50 and b100.max == 100
        and b101.min == 50 and b101.max == 101
}
expect Backoff.can_finish_within(Backoff.none, 0)
expect Backoff.can_finish_within({ initial: 5, ceiling: 19, retries: 4 }, 53)
expect !Backoff.can_finish_within({ initial: 5, ceiling: 19, retries: 4 }, 52)
expect Backoff.remaining_attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 1, 9) == 0
expect Backoff.remaining_attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 1, 29) == 2
expect Backoff.remaining_attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 2, 1000) == 2
expect Backoff.remaining_attempts_within({ initial: 5, ceiling: 19, retries: 4 }, 4, 100) == 0
expect {
    p1 = Backoff.add_retries({ initial: 5, ceiling: 19, retries: 4 }, 3)
    p2 = Backoff.add_retries({ initial: 5, ceiling: 19, retries: 18446744073709551610 }, 10)
    p1.initial == 5 and p1.ceiling == 19 and p1.retries == 7
        and p2.retries == 18446744073709551615
}

expect {
    base = { initial: 5, ceiling: 19, retries: 4 }
    p_init = Backoff.with_initial(base, 12)
    p_ceil = Backoff.with_ceiling(base, 40)
    p_sub = Backoff.sub_retries(base, 2)
    p_zero = Backoff.sub_retries(base, 99)
    p_init.initial == 12 and p_init.ceiling == 19 and p_init.retries == 4
        and p_ceil.initial == 5 and p_ceil.ceiling == 40 and p_ceil.retries == 4
        and p_sub.retries == 2
        and p_zero.retries == 0
}
expect Backoff.progress_permille(Backoff.none, 0) == 1000
expect Backoff.progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 0) == 0
expect Backoff.progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 1) == 250
expect Backoff.progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 4) == 1000
expect Backoff.progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 10) == 1000
expect Backoff.progress_permille({ initial: 1, ceiling: 10, retries: 10000000000000000000 }, 5000000000000000000) == 500
expect !Backoff.is_capped({ initial: 5, ceiling: 19, retries: 4 }, 0)
expect !Backoff.is_capped({ initial: 5, ceiling: 19, retries: 4 }, 1)
expect Backoff.is_capped({ initial: 5, ceiling: 19, retries: 4 }, 2)
expect !Backoff.is_capped({ initial: 5, ceiling: 19, retries: 4 }, 4)
expect Backoff.is_capped({ initial: 5, ceiling: 0, retries: 2 }, 0)
expect match Backoff.next_with_full_jitter({ initial: 5, ceiling: 19, retries: 4 }, 1, 7) {
    Decision.Wait(delay) => delay == 7
    Decision.Stop => Bool.False
}
expect match Backoff.next_with_full_jitter({ initial: 5, ceiling: 19, retries: 4 }, 4, 7) {
    Decision.Stop => Bool.True
    Decision.Wait(_) => Bool.False
}
expect match Backoff.next_with_equal_jitter({ initial: 10, ceiling: 100, retries: 4 }, 1, 0) {
    Decision.Wait(delay) => delay == 10
    Decision.Stop => Bool.False
}
expect match Backoff.next_with_equal_jitter({ initial: 10, ceiling: 100, retries: 4 }, 1, 10) {
    Decision.Wait(delay) => delay == 20
    Decision.Stop => Bool.False
}
expect Backoff.wait_progress_permille(Backoff.none, 0) == 1000
expect Backoff.wait_progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 0) == 0
expect Backoff.wait_progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 2) == 283
expect Backoff.wait_progress_permille({ initial: 5, ceiling: 19, retries: 4 }, 4) == 1000
expect match Backoff.next_with_jitter({ initial: 100, ceiling: 400, retries: 3 }, 0, 0, 20) {
    Decision.Wait(delay) => delay == 80
    Decision.Stop => Bool.False
}
expect match Backoff.next_with_jitter({ initial: 100, ceiling: 400, retries: 3 }, 3, 0, 20) {
    Decision.Stop => Bool.True
    Decision.Wait(_) => Bool.False
}
expect Backoff.next_at_with_full_jitter({ initial: 5, ceiling: 19, retries: 4 }, 1, 100, 7) == At(107)
expect Backoff.next_at_with_full_jitter({ initial: 5, ceiling: 19, retries: 4 }, 4, 100, 7) == Stop
expect Backoff.next_at_with_full_jitter({ initial: 5, ceiling: 19, retries: 4 }, 2, 18446744073709551610, 10) == At(18446744073709551615)
expect {
    b_zero = Backoff.decorrelated_jitter_bounds({ initial: 5, ceiling: 0, retries: 4 }, 10)
    b_grow = Backoff.decorrelated_jitter_bounds({ initial: 10, ceiling: 100, retries: 4 }, 10)
    b_cap = Backoff.decorrelated_jitter_bounds({ initial: 10, ceiling: 100, retries: 4 }, 50)
    b_zero.min == 0 and b_zero.max == 0
        and b_grow.min == 10 and b_grow.max == 30
        and b_cap.min == 10 and b_cap.max == 100
}
expect match (Backoff.next_delay({ initial: 5, ceiling: 19, retries: 2 }, 1), Backoff.next_delay({ initial: 5, ceiling: 19, retries: 2 }, 2)) {
    (Ok(10), Err(Exhausted)) => Bool.True
    _ => Bool.False
}
expect {
    p = { initial: 10, ceiling: 25, retries: 3 }
    Backoff.can_retry(p, 0)
        and !Backoff.is_exhausted(p, 2)
        and Backoff.is_exhausted(p, 3)
        and !Backoff.can_retry(p, 3)
        and Backoff.delay_or_zero(p, 0) == 10
        and Backoff.delay_or_zero(p, 1) == 20
        and Backoff.delay_or_zero(p, 2) == 25
        and Backoff.delay_or_zero(p, 3) == 0
}
expect {
    clamped = { initial: 50, ceiling: 15, retries: 2 }
    Backoff.effective_initial(clamped) == 15
        and Backoff.delay_or_zero(clamped, 0) == 15
        and Backoff.total_wait(clamped) == 30
}
