## Lower normalized notes and rests without a clock or audio host.
Track := {}.{
    Length := { denominator : U64, dotted : Bool }.{}
    Tone := { octave : U64, pitch_class : U64, length : Length }.{}
    Token := [Note(Tone), Rest(Length)].{}
    NoteEvent := { start_tick : U64, duration_add_token : Track.Timeline, Track.Token -> Try(Track.Timeline, Track.Failure)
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
