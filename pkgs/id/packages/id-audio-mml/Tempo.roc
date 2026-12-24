## Map monotonic tick boundaries at one constant tempo.
Tempo := {}.{
    Failure := [InvalidTempo, OutsideTrackLimit, ReversedSpan].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : Failure -> U64
        rank = |value| match value {
            InvalidTempo => 0
            OutsideTrackLimit => 1
            ReversedSpan => 2
        }
    }

    ## Microseconds from track start, rounded down once at the boundary.
    at : U64, U64 -> Try(U64, Failure)
    at = |bpm, tick| span(bpm, 0, tick)

    ## A quarter note has 16 ticks. Subtract rounded absolute endpoints
    ## so adjoining spans telescope instead of each losing a fraction.
    span : U64, U64, U64 -> Try(U64, Failure)
    span = |bpm, first, last| {
        if bpm < 20 or bpm > 400 { Err(Failure.InvalidTempo) }
        else if first > 12_288 or last > 12_288 { Err(Failure.OutsideTrackLimit) }
        else if first > last { Err(Failure.ReversedSpan) }
        else {
            denominator = bpm * 16
            Ok(last * 60_000_000 / denominator - first * 60_000_000 / denominator)
        }
    }

    ## True when `bpm` is within the supported integer BPM range (`20..=400`).
    is_valid_bpm : U64 -> Bool
    is_valid_bpm = |bpm| bpm >= 20 and bpm <= 400

    ## Microseconds per quarter note (16 ticks), matching Standard MIDI File `SetTempo`.
    micros_per_quarter : U64 -> Try(U64, Failure)
    micros_per_quarter = |bpm| span(bpm, 0, 16)

    ## Microseconds for the first single tick at `bpm`.
    micros_per_tick : U64 -> Try(U64, Failure)
    micros_per_tick = |bpm| span(bpm, 0, 1)

    ## Convert whole quarter-note beats to monotonic ticks (16 ticks per beat).
    beats_to_ticks : U64 -> U64
    beats_to_ticks = |beats| beats * 16
}

expect Tempo.is_valid_bpm(19) == Bool.False
expect Tempo.is_valid_bpm(20) == Bool.True
expect Tempo.is_valid_bpm(400) == Bool.True
expect Tempo.is_valid_bpm(401) == Bool.False
expect Tempo.beats_to_ticks(4) == 64
expect (match Tempo.micros_per_quarter(120) { Ok(got__) => got__ == 500_000, _ => Bool.False })
expect (match Tempo.micros_per_tick(120) { Ok(got__) => got__ == 31_250, _ => Bool.False })
expect (match Tempo.at(120, 32) { Ok(got__) => got__ == 1_000_000, _ => Bool.False })
expect (match Tempo.span(120, 16, 32) { Ok(got__) => got__ == 500_000, _ => Bool.False })
expect (match Tempo.span(10, 0, 16) { Err(Tempo.Failure.InvalidTempo) => Bool.True, _ => Bool.False })
expect (match Tempo.span(120, 0, 12_289) { Err(Tempo.Failure.OutsideTrackLimit) => Bool.True, _ => Bool.False })
expect (match Tempo.span(120, 16, 8) { Err(Tempo.Failure.ReversedSpan) => Bool.True, _ => Bool.False })
