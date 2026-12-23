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
    if used >= retries { acc }
    else {
        delay = grow(initial, ceiling, used)
        if delay > 18446744073709551615 - acc {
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
