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
}

## Clamp before doubling, so even the largest policy takes at most 64 doublings.
grow : U64, U64, U64 -> U64
grow = |delay, ceiling, steps| {
    if delay >= ceiling { ceiling }
    else if steps == 0 or delay == 0 { delay }
    else if delay > ceiling - delay { ceiling }
    else { grow(delay + delay, ceiling, steps - 1) }
}
