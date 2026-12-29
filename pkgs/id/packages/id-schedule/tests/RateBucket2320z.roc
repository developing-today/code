import schedule.RateBucket

## Public package regression tests for `schedule.RateBucket`.
RateBucket2320z := {}.{}

expect RateBucket.make(0, 2, 1000, 0) == Err(InvalidConfig)
expect RateBucket.make(10, 0, 1000, 0) == Err(InvalidConfig)
expect RateBucket.make(10, 2, 0, 0) == Err(InvalidConfig)

## Zero-cost take and monotonic clock guard (older timestamps do not rewind or refill).
expect {
    match RateBucket.make(6, 2, 1000, 500) {
        Err(_) => Bool.False
        Ok(b0) => match RateBucket.try_take(b0, 4, 500) {
            Err(_) => Bool.False
            Ok(b1) => match RateBucket.try_take(b1, 0, 400) {
                Err(_) => Bool.False
                Ok(b2) =>
                    b2.tokens == 2
                        and b2.last_refill_ms == 500
                        and RateBucket.available(b2, 400) == 2
                        and RateBucket.available(b2, 1499) == 2
                        and RateBucket.available(b2, 1500) == 4
                        and !RateBucket.is_full(b2, 1500)
                        and RateBucket.is_full(b2, 2500)
            }
        }
    }
}

## Multi-window refill caps at capacity and preserves sub-window alignment for `ms_until_ready`.
expect {
    match RateBucket.make(5, 2, 1000, 1000) {
        Err(_) => Bool.False
        Ok(b0) => match RateBucket.try_take(b0, 5, 1000) {
            Err(_) => Bool.False
            Ok(empty) =>
                empty.tokens == 0
                    and RateBucket.ms_until_ready(empty, 0, 1250) == Ok(0)
                    and RateBucket.ms_until_ready(empty, 1, 1250) == Ok(750)
                    and RateBucket.ms_until_ready(empty, 2, 1250) == Ok(750)
                    and RateBucket.ms_until_ready(empty, 3, 1250) == Ok(1750)
                    and RateBucket.ms_until_ready(empty, 5, 1250) == Ok(2750)
                    and RateBucket.ms_until_ready(empty, 6, 1250) == Err(ExceedsCapacity)
                    and RateBucket.try_take(empty, 3, 2500) == Err(RateLimited)
                    and RateBucket.ms_until_ready(empty, 3, 2500) == Ok(500)
                    and RateBucket.available(empty, 9000) == 5
        }
    }
}

## Refill advances `last_refill_ms` by whole elapsed windows only, preserving fractional remainder.
expect {
    match RateBucket.make(4, 1, 1000, 100) {
        Err(_) => Bool.False
        Ok(b0) => match RateBucket.try_take(b0, 4, 100) {
            Err(_) => Bool.False
            Ok(b1) => {
                b2 = RateBucket.refill(b1, 2600)
                b2.tokens == 2
                    and b2.last_refill_ms == 2100
                    and RateBucket.ms_until_ready(b2, 3, 2600) == Ok(500)
            }
        }
    }
}
