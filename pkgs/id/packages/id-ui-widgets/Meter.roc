## Project a resource meter without choosing a color, label, or renderer.
Meter := {}.{
    Thresholds := { critical_bps : U64, warning_bps : U64 }.{}
    Band := [Empty, Critical, Low, Normal, Full].{}
    Projection := { value : U64, capacity : U64, overflow : U64, basis_points : U64, band : Band,
        whole_segments : U64, partial_bps : U64, segments : U64 }.{}
    Failure := [BadCapacity, BadThresholds, BadSegments].{}

    ## Maximum supported meter capacity.
    max_capacity : U64
    max_capacity = 1_000_000_000_000

    ## Maximum supported discrete segments.
    max_segments : U64
    max_segments = 128

    ## Partial segment fill and whole fill percentage use integer flooring.
    ## The semantic thresholds are inclusive and compare the unrounded ratio.
    project : U64, U64, Thresholds, U64 -> Try(Projection, Failure)
    project = |value, capacity, limits, segments| {
        if capacity == 0 or capacity > max_capacity { Err(Failure.BadCapacity) }
        else if limits.critical_bps >= limits.warning_bps or limits.warning_bps >= 10_000 { Err(Failure.BadThresholds) }
        else if segments == 0 or segments > max_segments { Err(Failure.BadSegments) }
        else {
            bounded = if value > capacity { capacity } else { value }
            scaled = bounded * 10_000
            position = bounded * segments
            band = if bounded == 0 { Band.Empty }
                else if bounded == capacity { Band.Full }
                else if scaled <= capacity * limits.critical_bps { Band.Critical }
                else if scaled <= capacity * limits.warning_bps { Band.Low }
                else { Band.Normal }
            Ok({ value, capacity, overflow: value - bounded, basis_points: scaled / capacity, band,
                whole_segments: position / capacity, partial_bps: (position % capacity) * 10_000 / capacity, segments })
        }
    }
    Segmented := { meter : Projection, fills : List(U64) }.{}

    ## Renderer-ready basis points per segment, in fill order.
    ## Return exactly the requested number of segments after validation.
    project_segments : U64, U64, Thresholds, U64 -> Try(Segmented, Failure)
    project_segments = |value, capacity, limits, segments| match project(value, capacity, limits, segments) {
        Err(reason) => Err(reason)
        Ok(meter) => {
            fills = List.map_with_index(List.repeat(Bool.True, meter.segments), |_, index|
                if index < meter.whole_segments { 10_000 }
                else if index == meter.whole_segments { meter.partial_bps }
                else { 0 }
            )
            Ok({ meter, fills })
        }
    }


    Transition := { change_bps : I64, band_changed : Bool, overflow_changed : Bool, scale_changed : Bool }.{}

    ## Compare rendered snapshots. Positive delta means a higher fill ratio.
    ## The scale flag lets callers reset animation on capacity changes.
    transition : Projection, Projection -> Transition
    transition = |before, after| {
        old_fill = if before.basis_points > 10_000 { 10_000 } else { before.basis_points }
        new_fill = if after.basis_points > 10_000 { 10_000 } else { after.basis_points }
        { change_bps: U64.to_i64_wrap(new_fill) - U64.to_i64_wrap(old_fill),
            band_changed: bands_differ(before.band, after.band),
            overflow_changed: before.overflow != after.overflow,
            scale_changed: before.capacity != after.capacity or before.segments != after.segments }
    }

    ## Whether the projected meter is empty.
    is_empty : Projection -> Bool
    is_empty = |p| match p.band {
        Band.Empty => Bool.True
        _ => Bool.False
    }

    ## Whether the projected meter reached or exceeded capacity.
    is_full : Projection -> Bool
    is_full = |p| match p.band {
        Band.Full => Bool.True
        _ => Bool.False
    }

    ## Whether the input value exceeded capacity.
    is_overflowing : Projection -> Bool
    is_overflowing = |p| p.overflow > 0

    ## Whether the meter is in Empty, Critical, or Low band.
    needs_attention : Projection -> Bool
    needs_attention = |p| match p.band {
        Band.Empty | Band.Critical | Band.Low => Bool.True
        _ => Bool.False
    }

    ## Remaining capacity before reaching full, saturating at 0.
    remaining : Projection -> U64
    remaining = |p| if p.value >= p.capacity { 0 } else { p.capacity - p.value }

    ## Whole percentage filled (`0..=100`) using integer flooring.
    fill_percent : Projection -> U64
    fill_percent = |p| p.basis_points / 100
}

bands_differ : Meter.Band, Meter.Band -> Bool
bands_differ = |before, after| match (before, after) {
    (Meter.Band.Empty, Meter.Band.Empty) => Bool.False
    (Meter.Band.Critical, Meter.Band.Critical) => Bool.False
    (Meter.Band.Low, Meter.Band.Low) => Bool.False
    (Meter.Band.Normal, Meter.Band.Normal) => Bool.False
    (Meter.Band.Full, Meter.Band.Full) => Bool.False
    _ => Bool.True
}

expect {
    limits = { critical_bps: 2_000, warning_bps: 5_000 }
    empty = Meter.project(0, 100, limits, 10) ?? crash "empty meter"
    crit = Meter.project(20, 100, limits, 10) ?? crash "critical meter"
    low = Meter.project(50, 100, limits, 10) ?? crash "low meter"
    normal = Meter.project(75, 100, limits, 10) ?? crash "normal meter"
    full = Meter.project(125, 100, limits, 10) ?? crash "full meter"
    Meter.is_empty(empty)
        and Meter.needs_attention(empty)
        and Meter.remaining(empty) == 100
        and Meter.fill_percent(empty) == 0
        and Meter.needs_attention(crit)
        and Meter.fill_percent(crit) == 20
        and Meter.needs_attention(low)
        and Meter.fill_percent(low) == 50
        and !Meter.needs_attention(normal)
        and Meter.remaining(normal) == 25
        and Meter.fill_percent(normal) == 75
        and Meter.is_full(full)
        and Meter.is_overflowing(full)
        and !Meter.needs_attention(full)
        and Meter.remaining(full) == 0
        and Meter.fill_percent(full) == 100
        and match Meter.project(1, 0, limits, 10) { Err(Meter.Failure.BadCapacity) => Bool.True, _ => Bool.False }
        and match Meter.project(1, 100, { critical_bps: 5_000, warning_bps: 5_000 }, 10) { Err(Meter.Failure.BadThresholds) => Bool.True, _ => Bool.False }
        and match Meter.project(1, 100, limits, 0) { Err(Meter.Failure.BadSegments) => Bool.True, _ => Bool.False }
}
