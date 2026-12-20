## Lower normalized notes and rests without a clock or audio host.
Track := {}.{
    Length := { denominator : U64, dotted : Bool }.{}
    Tone := { octave : U64, pitch_class : U64, length : Length }.{}
    Token := [Note(Tone), Rest(Length)].{}
    NoteEvent := { start_tick : U64, duration_ticks : U64, midi : U64 }.{}
    Timeline := { events : List(NoteEvent), length_ticks : U64 }.{}
    Failure := [TooManyTokens, InvalidLength, InvalidPitch].{}

    ## Exact tick count for one supported length.
    duration_ticks : Length -> Try(U64, Failure)
    duration_ticks = |spec| {
        n = spec.denominator
        if n == 1 or n == 2 or n == 4 or n == 8 or n == 16 or n == 32 {
            base = 64.U64 / n
            Ok(if spec.dotted { base + base / 2 } else { base })
        } else { Err(Failure.InvalidLength) }
    }

    ## One whole note is 64 ticks. Rests advance the timeline but produce
    ## no events. At most 128 tokens; no token can exceed 96 ticks.
    lower : List(Token) -> Try(Timeline, Failure)
    lower = |tokens| {
        if List.len(tokens) > 128 { Err(Failure.TooManyTokens) }
        else {
            List.fold(tokens, Ok({ events: [], length_ticks: 0 }), |state, token|
                match state {
                    Err(reason) => Err(reason)
                    Ok(line) => add_token(line, token)
                }
            )
        }
    }
}

add_token : Track.Timeline, Track.Token -> Try(Track.Timeline, Track.Failure)
add_token = |line, token| match token {
    Track.Token.Rest(spec) => match Track.duration_ticks(spec) {
        Err(reason) => Err(reason)
        Ok(len) => Ok({ ..line, length_ticks: line.length_ticks + len })
    }
    Track.Token.Note(tone) =>
        if tone.octave > 8 or tone.pitch_class > 11 { Err(Track.Failure.InvalidPitch) }
        else { match Track.duration_ticks(tone.length) {
            Err(reason) => Err(reason)
            Ok(len) => Ok({
                events: List.append(line.events, {
                    start_tick: line.length_ticks,
                    duration_ticks: len,
                    midi: (tone.octave + 1) * 12 + tone.pitch_class,
                }),
                length_ticks: line.length_ticks + len,
            })
        } }
}
