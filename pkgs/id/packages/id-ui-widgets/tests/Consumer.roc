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
