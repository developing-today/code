import widgets.Meter

Consumer := {}.{}

thresholds : Meter.Thresholds
thresholds = { critical_bps: 2500, warning_bps: 5000 }

expect match Meter.project(1, 3, thresholds, 10) {
    Ok(bar) => match bar.band {
        Meter.Band.Low => bar.basis_points == 3333 and bar.whole_segments == 3 and bar.partial_bps == 3333 and bar.segments == 10
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Meter.project(25, 100, thresholds, 10), Meter.project(50, 100, thresholds, 10),
    Meter.project(25001, 100000, thresholds, 10), Meter.project(50001, 100000, thresholds, 10)) {
    (Ok(a), Ok(b), Ok(c), Ok(d)) => match (a.band, b.band, c.band, d.band) {
        (Meter.Band.Critical, Meter.Band.Low, Meter.Band.Low, Meter.Band.Normal) =>
            c.basis_points == 2500 and d.basis_points == 5000
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Meter.project(0, 100, thresholds, 128), Meter.project(18446744073709551615, 100, thresholds, 128)) {
    (Ok(empty), Ok(full)) => match (empty.band, full.band) {
        (Meter.Band.Empty, Meter.Band.Full) => empty.whole_segments == 0 and empty.partial_bps == 0 and
            full.whole_segments == 128 and full.partial_bps == 0 and full.basis_points == 10000 and
            full.value == 18446744073709551615 and full.overflow == 18446744073709551515
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Meter.project(1, 0, thresholds, 10), Meter.project(1, 1_000_000_000_001, thresholds, 10),
    Meter.project(1, 100, { critical_bps: 5000, warning_bps: 5000 }, 10),
    Meter.project(1, 100, { critical_bps: 0, warning_bps: 10000 }, 10),
    Meter.project(1, 100, thresholds, 0), Meter.project(1, 100, thresholds, 129)) {
    (Err(Meter.Failure.BadCapacity), Err(Meter.Failure.BadCapacity), Err(Meter.Failure.BadThresholds),
        Err(Meter.Failure.BadThresholds), Err(Meter.Failure.BadSegments), Err(Meter.Failure.BadSegments)) => Bool.True
    _ => Bool.False
}

expect match Meter.project(1, 1_000_000_000_000, thresholds, 128) {
    Ok(tiny) => match tiny.band {
        Meter.Band.Critical => tiny.value == 1 and tiny.basis_points == 0 and tiny.partial_bps == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    capacity = 257.U64
    values = List.map_with_index(List.repeat(Bool.True, capacity + 1), |_, index| index)
    List.all([1.U64, 3, 7, 64, 128], |segments| List.all(values, |value|
        match Meter.project(value, capacity, thresholds, segments) {
            Ok(bar) => bar.whole_segments * 10_000 + bar.partial_bps == (value * segments * 10_000) / capacity
                and bar.partial_bps < 10_000 and bar.overflow == 0
                and bar.basis_points == (value * 10_000) / capacity
            _ => Bool.False
        }
    ))
}

expect match Meter.project(999_999_999_999, 1_000_000_000_000, thresholds, 128) {
    Ok(bar) => match bar.band {
        Meter.Band.Normal => bar.whole_segments == 127 and bar.partial_bps == 9999
            and bar.basis_points == 9999 and bar.overflow == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (
    Meter.project_segments(1, 3, thresholds, 5),
    Meter.project_segments(0, 3, thresholds, 2),
    Meter.project_segments(11, 3, thresholds, 2),
    Meter.project_segments(1, 3, thresholds, 129),
) {
    (Ok(partial_meter), Ok(empty_meter), Ok(full_meter), Err(Meter.Failure.BadSegments)) =>
        partial_meter.fills == [10000, 6666, 0, 0, 0]
        and empty_meter.fills == [0, 0] and full_meter.fills == [10000, 10000]
        and full_meter.meter.overflow == 8
    _ => Bool.False
}

expect List.all([1.U64, 4, 128], |segments|
    List.all(List.map_with_index(List.repeat(Bool.True, 17), |_, index| index), |value|
        match Meter.project_segments(value, 16, thresholds, segments) {
            Err(_) => Bool.False
            Ok(rendered) => List.len(rendered.fills) == segments
                and List.fold(rendered.fills, 0, |sum, fill| sum + fill)
                    == rendered.meter.whole_segments * 10000 + rendered.meter.partial_bps
        }
    )
)

expect {
    transition_limits = { critical_bps: 2000, warning_bps: 5000 }
    match (Meter.project(30, 100, transition_limits, 5), Meter.project(110, 100, transition_limits, 5),
        Meter.project(110, 200, transition_limits, 4)) {
        (Ok(low_meter), Ok(over_meter), Ok(scaled_meter)) => {
            filling = Meter.transition(low_meter, over_meter)
            rescaled = Meter.transition(over_meter, scaled_meter)
            unchanged = Meter.transition(low_meter, low_meter)
            filling.change_bps == 7000 and filling.band_changed and filling.overflow_changed and !filling.scale_changed
            and rescaled.change_bps == -4500 and rescaled.band_changed and rescaled.overflow_changed and rescaled.scale_changed
            and unchanged.change_bps == 0 and !unchanged.band_changed and !unchanged.overflow_changed and !unchanged.scale_changed
        }
        _ => Bool.False
    }
}

# A visual no-op can still require an accessibility update or a new scale.
expect match (
    Meter.project(101, 100, thresholds, 5),
    Meter.project(102, 100, thresholds, 5),
    Meter.project(102, 100, thresholds, 8),
    Meter.project(1, 1_000_000_000_000, thresholds, 8),
    Meter.project(0, 1_000_000_000_000, thresholds, 8),
) {
    (Ok(over_one), Ok(over_two), Ok(new_segments), Ok(tiny), Ok(empty_meter)) => {
        overflow_only = Meter.transition(over_one, over_two)
        scale_only = Meter.transition(over_two, new_segments)
        band_only = Meter.transition(tiny, empty_meter)
        overflow_only.change_bps == 0 and overflow_only.overflow_changed and !overflow_only.band_changed and !overflow_only.scale_changed
            and scale_only.change_bps == 0 and scale_only.scale_changed and !scale_only.band_changed and !scale_only.overflow_changed
            and band_only.change_bps == 0 and band_only.band_changed and !band_only.scale_changed and !band_only.overflow_changed
    }
    _ => Bool.False
}
