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
