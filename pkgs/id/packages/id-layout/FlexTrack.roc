## Pure 1D deterministic track distribution and gap/clamping helpers for cross-platform layouts.
FlexTrack := {}.{
    SplitTwo : {
        first : U64,
        second : U64,
        gap : U64,
    }

    TrackBounds : {
        min_size : U64,
        max_size : U64,
    }

    ## Clamp a track size into `[bounds.min_size, bounds.max_size]` (if `min > max`, `min` wins).
    clamp_size : U64, TrackBounds -> U64
    clamp_size = |size, bounds| {
        if size < bounds.min_size {
            bounds.min_size
        } else if bounds.max_size >= bounds.min_size and size > bounds.max_size {
            bounds.max_size
        } else {
            size
        }
    }

    ## Compute available content space after subtracting `gap * (count - 1)` from `total`, saturating at 0.
    available_space : U64, U64, U64 -> U64
    available_space = |total, count, gap| {
        if count <= 1 {
            total
        } else {
            total_gap = (count - 1) * gap
            if total_gap >= total {
                0
            } else {
                total - total_gap
            }
        }
    }

    ## Split `total` across two weighted tracks separated by `gap`, assigning any rounding remainder to `first`.
    split_two : U64, U64, U64, U64 -> Try(SplitTwo, [ZeroWeight])
    split_two = |total, weight_a, weight_b, gap| {
        weight_sum = weight_a + weight_b
        if weight_sum == 0 {
            Err(ZeroWeight)
        } else {
            usable = available_space(total, 2, gap)
            second = (usable * weight_b) // weight_sum
            first = usable - second
            effective_gap = if total >= usable { total - usable } else { 0 }
            Ok({
                first: first,
                second: second,
                gap: effective_gap,
            })
        }
    }

    ## Compute the exact size of track `index` when dividing `total` evenly across `count` tracks with `gap`.
    ## Any remainder pixels are distributed +1 to the first `rem` tracks so the sum equals `available_space`.
    equal_track_size : U64, U64, U64, U64 -> Try(U64, [ZeroCount, OutOfRange])
    equal_track_size = |total, count, gap, index| {
        if count == 0 {
            Err(ZeroCount)
        } else if index >= count {
            Err(OutOfRange)
        } else {
            usable = available_space(total, count, gap)
            base = usable // count
            rem = usable % count
            if index < rem {
                Ok(base + 1)
            } else {
                Ok(base)
            }
        }
    }
}

expect FlexTrack.clamp_size(20, { min_size: 40, max_size: 100 }) == 40
expect FlexTrack.clamp_size(150, { min_size: 40, max_size: 100 }) == 100
expect FlexTrack.clamp_size(75, { min_size: 40, max_size: 100 }) == 75
expect FlexTrack.available_space(100, 3, 10) == 80
expect FlexTrack.available_space(15, 4, 10) == 0
expect FlexTrack.split_two(100, 0, 0, 8) == Err(ZeroWeight)
expect FlexTrack.split_two(100, 1, 2, 10) == Ok({ first: 30, second: 60, gap: 10 })
expect FlexTrack.split_two(101, 1, 1, 0) == Ok({ first: 51, second: 50, gap: 0 })
expect FlexTrack.equal_track_size(100, 0, 4, 0) == Err(ZeroCount)
expect FlexTrack.equal_track_size(100, 3, 4, 3) == Err(OutOfRange)
expect FlexTrack.equal_track_size(100, 3, 4, 0) == Ok(31)
expect FlexTrack.equal_track_size(100, 3, 4, 1) == Ok(31)
expect FlexTrack.equal_track_size(100, 3, 4, 2) == Ok(30)
