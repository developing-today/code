## Project a resource meter without choosing a color, label, or renderer.
Meter := {}.{
    Thresholds := { critical_bps : U64, warning_bps : U64 }.{}
    Band := [Empty, Critical, Low, Normal, Full].{}
    Projection := { value : U64, capacity : U64, overflow : U64, basis_points : U64, band : Band,
        whole_segments : U64, partial_bps : U64, segments : U64 }.{}
    Failure := [BadCapacity, BadThresholds, BadSegments].{}

    ## Partial segment fill and whole fill percentage use integer flooring.
    ## The semantic thresholds are inclusive and compare the unrounded ratio.
    project : U64, U64, Thresholds, U64 -> Try(Projection, Failure)
    project = |value, capacity, limits, segments| {
        if capacity == 0 or capacity > 1_000_000_000_000 { Err(Failure.BadCapacity) }
        else if limits.critical_bps >= limits.warning_bps or limits.warning_bps >= 10_000 { Err(Failure.BadThresholds) }
        else if segments == 0 or segments > 128 { Err(Failure.BadSegments) }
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
