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

    ## Standard 15% critical / 35% warning resource thresholds.
    default_thresholds : Thresholds
    default_thresholds = { critical_bps: 1_500, warning_bps: 3_500 }

    ## Whole floored percentage (`0..=100`) derived from `basis_points`.
    percent : Projection -> U64
    percent = |projection| projection.basis_points / 100

    ## True when the meter is empty or in the critical threshold band.
    is_critical : Projection -> Bool
    is_critical = |projection| match projection.band {
        Band.Empty => Bool.True
        Band.Critical => Bool.True
        _ => Bool.False
    }

    ## True when the meter has reached or exceeded full capacity.
    is_full : Projection -> Bool
    is_full = |projection| match projection.band {
        Band.Full => Bool.True
        _ => Bool.False
    }

    ## True when `value` exceeded `capacity`.
    has_overflow : Projection -> Bool
    has_overflow = |projection| projection.overflow > 0

    ## Saturating remaining capacity before the meter reaches full (`0` when full or overflowing).
    remaining : Projection -> U64
    remaining = |projection| {
        if projection.value >= projection.capacity { 0 }
        else { projection.capacity - projection.value }
    }
}

expect Meter.project(0, 0, Meter.default_thresholds, 10) == Err(Meter.Failure.BadCapacity)
expect Meter.project(50, 100, { critical_bps: 3_500, warning_bps: 3_500 }, 10) == Err(Meter.Failure.BadThresholds)
expect Meter.project(50, 100, Meter.default_thresholds, 0) == Err(Meter.Failure.BadSegments)
expect match Meter.project(15, 100, Meter.default_thresholds, 10) {
    Ok(p) => Meter.percent(p) == 15 and Meter.is_critical(p) and !Meter.is_full(p) and !Meter.has_overflow(p) and Meter.remaining(p) == 85
    Err(_) => Bool.False
}
expect match Meter.project(120, 100, Meter.default_thresholds, 10) {
    Ok(p) => Meter.percent(p) == 100 and !Meter.is_critical(p) and Meter.is_full(p) and Meter.has_overflow(p) and Meter.remaining(p) == 0 and p.overflow == 20
    Err(_) => Bool.False
}
