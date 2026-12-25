## Pure fixed-point percentage arithmetic in basis points (`0..10_000`, representing `0.00%` to `100.00%`).
## Avoids floating-point nondeterminism across CLI, desktop, web, Android, and cloud Roc hosts.
Percent := {}.{
    bps_max : U64
    bps_max = 10_000

    ## Construct a percentage from basis points (`0..10_000`), rejecting out-of-range values.
    from_bps : U64 -> Try(U64, [OutOfRange])
    from_bps = |bps| {
        if bps > bps_max {
            Err(OutOfRange)
        } else {
            Ok(bps)
        }
    }

    ## Clamp any basis-points value into `0..10_000`.
    clamp_bps : U64 -> U64
    clamp_bps = |bps| {
        if bps > bps_max { bps_max } else { bps }
    }

    ## Construct a percentage from whole percent (`0..100`), rejecting values above `100`.
    from_whole : U64 -> Try(U64, [OutOfRange])
    from_whole = |pct| {
        if pct > 100 {
            Err(OutOfRange)
        } else {
            Ok(pct * 100)
        }
    }

    ## Convert a ratio `part / total` into clamped basis points (`0..10_000`).
    ## Returns `Err(ZeroTotal)` when `total == 0`.
    from_ratio : U64, U64 -> Try(U64, [ZeroTotal])
    from_ratio = |part, total| {
        if total == 0 {
            Err(ZeroTotal)
        } else if part >= total {
            Ok(bps_max)
        } else {
            Ok((part * bps_max) // total)
        }
    }

    ## Complement of a clamped percentage (`10_000 - bps`).
    complement : U64 -> U64
    complement = |bps| bps_max - clamp_bps(bps)

    ## Apply a clamped basis-points percentage to an integer amount (flooring division).
    of_u64 : U64, U64 -> U64
    of_u64 = |bps, amount| {
        clamped = clamp_bps(bps)
        (amount * clamped) // bps_max
    }

    ## Linearly interpolate between `start` and `end` at progress `bps` (`0..10_000`).
    lerp_u64 : U64, U64, U64 -> U64
    lerp_u64 = |start, end, bps| {
        t = clamp_bps(bps)
        if end >= start {
            start + (((end - start) * t) // bps_max)
        } else {
            start - (((start - end) * t) // bps_max)
        }
    }

    ## Whole-number percentage (`0..100`) by truncating fractional basis points.
    whole_part : U64 -> U64
    whole_part = |bps| clamp_bps(bps) // 100

    ## Fractional hundredths (`0..99`) of a clamped basis-points value.
    frac_part : U64 -> U64
    frac_part = |bps| clamp_bps(bps) % 100

    ## Format as a whole percentage string (e.g. `7500` -> `"75%"`).
    format_whole : U64 -> Str
    format_whole = |bps| Str.concat(whole_part(bps).to_str(), "%")

    ## Format with two decimal places (e.g. `7505` -> `"75.05%"`).
    format_bps : U64 -> Str
    format_bps = |bps| {
        w = whole_part(bps)
        f = frac_part(bps)
        f_str = if f < 10 { Str.concat("0", f.to_str()) } else { f.to_str() }
        Str.concat(Str.join_with([w.to_str(), f_str], "."), "%")
    }
}

expect Percent.from_bps(0) == Ok(0)
expect Percent.from_bps(10_000) == Ok(10_000)
expect Percent.from_bps(10_001) == Err(OutOfRange)
expect Percent.clamp_bps(15_000) == 10_000
expect Percent.from_whole(75) == Ok(7_500)
expect Percent.from_whole(101) == Err(OutOfRange)
expect Percent.from_ratio(1, 4) == Ok(2_500)
expect Percent.from_ratio(5, 4) == Ok(10_000)
expect Percent.from_ratio(1, 0) == Err(ZeroTotal)
expect Percent.complement(2_500) == 7_500
expect Percent.of_u64(2_500, 400) == 100
expect Percent.lerp_u64(100, 200, 5_000) == 150
expect Percent.lerp_u64(200, 100, 2_500) == 175
expect Percent.format_whole(7_599) == "75%"
expect Percent.format_bps(7_505) == "75.05%"
expect Percent.format_bps(10_000) == "100.00%"
