import mml.Track
import mml.Tempo

Consumer := {}.{}

note : U64, U64, U64, Bool -> Track.Token
note = |oct, pc, n, dotted| Track.Token.Note({ octave: oct, pitch_class: pc, length: { denominator: n, dotted } })

rest : U64, Bool -> Track.Token
rest = |n, dotted| Track.Token.Rest({ denominator: n, dotted })

expect match Track.lower([note(4, 0, 4, Bool.False), rest(8, Bool.True), note(4, 9, 32, Bool.True), rest(2, Bool.False)]) {
    Ok(line) =>
        line.length_ticks == 63
        and List.map(line.events, |e| (e.start_tick, e.duration_ticks, e.midi)) == [(0, 16, 60), (28, 3, 69)]
    Err(_) => Bool.False
}

expect match (Track.lower([]), Track.lower([rest(1, Bool.True)]), Track.lower([note(0, 0, 1, Bool.False), note(8, 11, 2, Bool.False)])) {
    (Ok(empty), Ok(silent), Ok(pitches)) =>
        List.len(empty.events) == 0 and empty.length_ticks == 0
        and List.len(silent.events) == 0 and silent.length_ticks == 96
        and List.map(pitches.events, |e| e.midi) == [12, 119]
    _ => Bool.False
}

expect match (Track.lower([rest(0, Bool.False)]), Track.lower([note(4, 5, 3, Bool.True)]), Track.lower([note(9, 0, 4, Bool.False)]), Track.lower([note(4, 12, 4, Bool.False)])) {
    (Err(Track.Failure.InvalidLength), Err(Track.Failure.InvalidLength), Err(Track.Failure.InvalidPitch), Err(Track.Failure.InvalidPitch)) => Bool.True
    _ => Bool.False
}

expect match (Track.lower(List.repeat(note(4, 0, 1, Bool.True), 128)), Track.lower(List.repeat(rest(1, Bool.True), 129))) {
    (Ok(long), Err(Track.Failure.TooManyTokens)) =>
        long.length_ticks == 12_288 and List.len(long.events) == 128
    _ => Bool.False
}

expect
    Tempo.at(120, 16) == Ok(500_000)
    and Tempo.at(20, 12_288) == Ok(2_304_000_000)
    and Tempo.at(400, 12_288) == Ok(115_200_000)
    and Tempo.span(123, 9, 9) == Ok(0)

expect
    Tempo.at(123, 3) == Ok(91_463)
    and Tempo.span(123, 0, 1) == Ok(30_487)
    and Tempo.span(123, 1, 2) == Ok(30_488)
    and Tempo.span(123, 2, 3) == Ok(30_488)
    and Tempo.span(123, 1, 3) == Ok(60_976)

expect match (Tempo.at(19, 0), Tempo.at(401, 0), Tempo.at(120, 12_289), Tempo.span(120, 2, 1)) {
    (Err(Tempo.Failure.InvalidTempo), Err(Tempo.Failure.InvalidTempo), Err(Tempo.Failure.OutsideTrackLimit), Err(Tempo.Failure.ReversedSpan)) => Bool.True
    _ => Bool.False
}
