## Map monotonic tick boundaries at one constant tempo.
Tempo := {}.{
    Failure := [InvalidTempo, OutsideTrackLimit, ReversedSpan].{}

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
}
