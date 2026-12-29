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

    ## True when no retries remain after `used` attempts.
    is_exhausted : Policy, U64 -> Bool
    is_exhausted = |policy, used| used >= policy.retries

    ## True when the delay for retry `used` has reached or exceeded `policy.ceiling`.
    is_capped : Policy, U64 -> Bool
    is_capped = |policy, used| grow(policy.initial, policy.ceiling, used) >= policy.ceiling

    ## Return the next wait delay, or `Err(Exhausted)` once the retry budget is spent.
    next_delay : Policy, U64 -> Try(U64, [Exhausted])
    next_delay = |policy, used| match next(policy, used) {
        Decision.Stop => Err(Exhausted)
        Decision.Wait(delay) => Ok(delay)
    }
    ## True while `used` is strictly below the policy's retry budget.
    can_retry : Policy, U64 -> Bool
    can_retry = |policy, used| used < policy.retries

    ## True once `used` has reached or exceeded the policy's retry budget.
    is_exhausted : Policy, U64 -> Bool
    is_exhausted = |policy, used| used >= policy.retries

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

## Clamp before doubling, so even the largest policy takes at most 64 doublings.
grow = |delay, ceiling, steps| {
    if delay >= ceiling { ceiling }
    else if steps == 0 or delay == 0 { delay }
    else if delay > ceiling - delay { ceiling }
    else { grow(delay + delay, ceiling, steps - 1) }
}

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

expect {
    p = { initial: 5, ceiling: 19, retries: 3 }
    !Backoff.is_exhausted(p, 0)
        and !Backoff.is_exhausted(p, 2)
        and Backoff.is_exhausted(p, 3)
        and !Backoff.is_capped(p, 0)
        and !Backoff.is_capped(p, 1)
        and Backoff.is_capped(p, 2)
}

expect match (Backoff.next_delay({ initial: 5, ceiling: 19, retries: 2 }, 1), Backoff.next_delay({ initial: 5, ceiling: 19, retries: 2 }, 2)) {
    (Ok(10), Err(Exhausted)) => Bool.True
    _ => Bool.False
    p = { initial: 10, ceiling: 25, retries: 3 }
    Backoff.can_retry(p, 0) and !Backoff.is_exhausted(p, 2) and Backoff.is_exhausted(p, 3) and !Backoff.can_retry(p, 3)
}

expect {
    p = { initial: 10, ceiling: 25, retries: 3 }
    Backoff.delay_or_zero(p, 0) == 10 and Backoff.delay_or_zero(p, 1) == 20 and Backoff.delay_or_zero(p, 2) == 25 and Backoff.delay_or_zero(p, 3) == 0
}

expect {
    clamped = { initial: 50, ceiling: 15, retries: 2 }
    Backoff.effective_initial(clamped) == 15 and Backoff.delay_or_zero(clamped, 0) == 15 and Backoff.total_wait(clamped) == 30
}
