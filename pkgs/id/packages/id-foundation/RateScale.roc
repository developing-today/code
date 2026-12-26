## Pure deterministic integer throughput and basis-point scaling helper portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Eliminates floating-point drift when converting per-second rates to window budgets or scaling limits by basis points (`10_000 = 100%`).
##
## ABI drift audit (2026-12-26): pure Roc value module (`RateScale`) with no
## direct host FFI exports and zero drift against
## `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
## or `pkgs/id/examples/roc-stdio/platform.roc`.
RateScale := {}.{
    ## Convert a per-second rate to a per-minute rate.
    per_second_to_per_minute : U64 -> U64
    per_second_to_per_minute = |per_sec| per_sec * 60

    ## Convert a per-second rate to a per-hour rate.
    per_second_to_per_hour : U64 -> U64
    per_second_to_per_hour = |per_sec| per_sec * 3_600

    ## Integer floor of events permitted within `window_ms` at `per_sec` events/second.
    events_in_window_ms : U64, U64 -> U64
    events_in_window_ms = |per_sec, window_ms| (per_sec * window_ms) // 1_000

    ## Scale `value` by `factor_bps` basis points (`10_000` = 1.0x, `5_000` = 0.5x, `15_000` = 1.5x).
    scale_bps : U64, U64 -> U64
    scale_bps = |value, factor_bps| (value * factor_bps) // 10_000

    ## Compute integer basis-point ratio of `actual` against `target` (`0` when `target == 0`).
    ratio_bps : U64, U64 -> U64
    ratio_bps = |actual, target| {
        if target == 0 {
            0
        } else {
            (actual * 10_000) // target
        }
    }

    ## True when `actual` meets or exceeds `target`.
    meets_target : U64, U64 -> Bool
    meets_target = |actual, target| actual >= target

    ## Clamp `value` between `min_val` and `max_val` (returns `min_val` if `min_val > max_val`).
    clamp_rate : U64, U64, U64 -> U64
    clamp_rate = |value, min_val, max_val| {
        if min_val > max_val {
            min_val
        } else if value < min_val {
            min_val
        } else if value > max_val {
            max_val
        } else {
            value
        }
    }
}

expect RateScale.per_second_to_per_minute(25) == 1_500
expect RateScale.per_second_to_per_hour(10) == 36_000
expect RateScale.events_in_window_ms(100, 250) == 25
expect RateScale.events_in_window_ms(10, 50) == 0
expect RateScale.scale_bps(1_000, 12_500) == 1_250
expect RateScale.scale_bps(1_000, 5_000) == 500
expect RateScale.ratio_bps(75, 100) == 7_500
expect RateScale.ratio_bps(50, 0) == 0
expect RateScale.meets_target(100, 100) == Bool.True
expect RateScale.meets_target(99, 100) == Bool.False
expect RateScale.clamp_rate(5, 10, 50) == 10
expect RateScale.clamp_rate(80, 10, 50) == 50
expect RateScale.clamp_rate(25, 10, 50) == 25
