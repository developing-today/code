import mml.Tempo
import mml.TempoMap

TempoMap0110z := {}.{}

# Tempo: BPM bounds, beat/measure microseconds, telescoping spans, and error guards.
expect !Tempo.is_valid_bpm(19)
    and Tempo.is_valid_bpm(20)
    and Tempo.is_valid_bpm(400)
    and !Tempo.is_valid_bpm(401)

expect match (
    Tempo.beat_microseconds(120),
    Tempo.micros_per_quarter(120),
    Tempo.measure_microseconds(120, 4),
    Tempo.span(120, 0, 8),
    Tempo.span(120, 8, 16),
) {
    (Ok(500_000), Ok(500_000), Ok(2_000_000), Ok(a), Ok(b)) => a + b == 500_000
    _ => Bool.False
}

expect match (
    Tempo.beat_microseconds(10),
    Tempo.span(120, 10, 5),
    Tempo.at(120, 12_289),
) {
    (Err(_), Err(_), Err(_)) => Bool.True
    _ => Bool.False
}

# TempoMap: constant map, multi-tempo elapsed accumulation, bpm_at, spans clipping, and tick_at seek.
expect {
    single = TempoMap.constant(120)
    multi = [{ tick: 0, bpm: 120 }, { tick: 16, bpm: 240 }]
    TempoMap.is_valid(single)
        and TempoMap.change_count(single) == 1
        and TempoMap.is_valid(multi)
        and TempoMap.change_count(multi) == 2
        and match (
            TempoMap.at(multi, 16),
            TempoMap.at(multi, 32),
            TempoMap.span(multi, 16, 32),
            TempoMap.bpm_at(multi, 15),
            TempoMap.bpm_at(multi, 16),
            TempoMap.tick_at(multi, 500_000, 32),
            TempoMap.tick_at(multi, 750_000, 32),
        ) {
            (Ok(500_000), Ok(750_000), Ok(250_000), Ok(120), Ok(240), Ok(16), Ok(32)) => Bool.True
            _ => Bool.False
        }
}

expect {
    multi = [{ tick: 0, bpm: 120 }, { tick: 16, bpm: 240 }]
    match TempoMap.spans(multi, 8, 24) {
        Ok(segs) =>
            List.len(segs) == 2
                and match (List.get(segs, 0), List.get(segs, 1)) {
                    (Ok(s0), Ok(s1)) =>
                        s0.start == 8
                            and s0.stop == 16
                            and s0.bpm == 120
                            and s1.start == 16
                            and s1.stop == 24
                            and s1.bpm == 240
                    _ => Bool.False
                }
        Err(_) => Bool.False
    }
}

expect {
    bad_start = [{ tick: 4, bpm: 120 }]
    !TempoMap.is_valid(bad_start)
        and match (
            TempoMap.at(bad_start, 0),
            TempoMap.at(TempoMap.constant(120), 12_289),
            TempoMap.span(TempoMap.constant(120), 20, 10),
        ) {
            (Err(_), Err(_), Err(_)) => Bool.True
            _ => Bool.False
        }
}
