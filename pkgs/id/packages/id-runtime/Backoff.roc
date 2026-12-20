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

    ## Saturating count of retry attempts remaining after `used` retries.
    remaining : Policy, U64 -> U64
    remaining = |policy, used| {
        if used >= policy.retries { 0 }
        else { policy.retries - used }
    }

    ## True once the retry budget has been spent.
    exhausted : Policy, U64 -> Bool
    exhausted = |policy, used| used >= policy.retries

    ## Saturating cumulative wait across all scheduled retries in O(log ceiling) steps.
    total_wait : Policy -> U64
    total_wait = |policy| sum_wait(policy.initial, policy.ceiling, policy.retries, 0)
}

## Clamp before doubling, so even the largest policy takes at most 64 doublings.
grow : U64, U64, U64 -> U64
grow = |delay, ceiling, steps| {
    if delay >= ceiling { ceiling }
    else if steps == 0 or delay == 0 { delay }
    else if delay > ceiling - delay { ceiling }
    else { grow(delay + delay, ceiling, steps - 1) }
}

saturating_add : U64, U64 -> U64
saturating_add = |a, b| {
    if a > 18446744073709551615 - b { 18446744073709551615 }
    else { a + b }
}

saturating_mul : U64, U64 -> U64
saturating_mul = |a, b| {
    if a == 0 or b == 0 { 0 }
    else if a > 18446744073709551615 / b { 18446744073709551615 }
    else { a * b }
}

sum_wait : U64, U64, U64, U64 -> U64
sum_wait = |delay, ceiling, left, acc| {
    if left == 0 or ceiling == 0 or delay == 0 { acc }
    else if delay >= ceiling { saturating_add(acc, saturating_mul(left, ceiling)) }
    else {
        next_acc = saturating_add(acc, delay)
        next_delay = if delay > ceiling - delay { ceiling } else { delay + delay }
        sum_wait(next_delay, ceiling, left - 1, next_acc)
    }
}
