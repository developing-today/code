import layout.FlexTrack

## Public package regression tests for `layout.FlexTrack`.
FlexTrack2320z := {}.{}

expect FlexTrack.clamp_size(0, { min_size: 12, max_size: 80 }) == 12
expect FlexTrack.clamp_size(12, { min_size: 12, max_size: 80 }) == 12
expect FlexTrack.clamp_size(80, { min_size: 12, max_size: 80 }) == 80
expect FlexTrack.clamp_size(99, { min_size: 12, max_size: 80 }) == 80

## Inverted bounds: `min_size` wins even when `min_size > max_size`.
expect FlexTrack.clamp_size(5, { min_size: 60, max_size: 20 }) == 60
expect FlexTrack.clamp_size(40, { min_size: 60, max_size: 20 }) == 60
expect FlexTrack.clamp_size(90, { min_size: 60, max_size: 20 }) == 90

## Available space edge cases: zero/single track and gap saturation.
expect FlexTrack.available_space(120, 0, 16) == 120
expect FlexTrack.available_space(120, 1, 16) == 120
expect FlexTrack.available_space(120, 4, 10) == 90
expect FlexTrack.available_space(30, 4, 10) == 0
expect FlexTrack.available_space(25, 4, 10) == 0

## Weighted two-track split: zero-weight error, one-sided weight, remainder to first, and gap saturation.
expect FlexTrack.split_two(200, 0, 0, 12) == Err(ZeroWeight)
expect FlexTrack.split_two(200, 3, 0, 20) == Ok({ first: 180, second: 0, gap: 20 })
expect FlexTrack.split_two(200, 0, 3, 20) == Ok({ first: 0, second: 180, gap: 20 })
expect FlexTrack.split_two(101, 1, 2, 10) == Ok({ first: 31, second: 60, gap: 10 })
expect FlexTrack.split_two(12, 1, 1, 20) == Ok({ first: 0, second: 0, gap: 12 })

## Equal track distribution: error bounds and remainder-sum conservation.
expect FlexTrack.equal_track_size(100, 0, 8, 0) == Err(ZeroCount)
expect FlexTrack.equal_track_size(100, 4, 8, 4) == Err(OutOfRange)
expect FlexTrack.equal_track_size(100, 4, 8, 9) == Err(OutOfRange)
expect {
    ## 5 tracks across 103px with 4px gap => usable = 103 - 16 = 87 => 18, 18, 17, 17, 17 (sum 87).
    t0 = FlexTrack.equal_track_size(103, 5, 4, 0)
    t1 = FlexTrack.equal_track_size(103, 5, 4, 1)
    t2 = FlexTrack.equal_track_size(103, 5, 4, 2)
    t3 = FlexTrack.equal_track_size(103, 5, 4, 3)
    t4 = FlexTrack.equal_track_size(103, 5, 4, 4)
    match (t0, t1, t2, t3, t4) {
        (Ok(a), Ok(b), Ok(c), Ok(d), Ok(e)) =>
            a == 18 and b == 18 and c == 17 and d == 17 and e == 17
                and a + b + c + d + e == FlexTrack.available_space(103, 5, 4)
        _ => Bool.False
    }
}
