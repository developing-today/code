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

    ## Empty timeline with zero events and zero duration.
    empty : Timeline
    empty = { events: [], length_ticks: 0 }

    ## True when the timeline has no note events.
    is_empty : Timeline -> Bool
    is_empty = |timeline| List.len(timeline.events) == 0

    ## Count of lowered note events on the timeline.
    event_count : Timeline -> U64
    event_count = |timeline| List.len(timeline.events)

    ## Total sounding duration across all note events in ticks.
    active_ticks : Timeline -> U64
    active_ticks = |timeline|
        List.fold(timeline.events, 0.U64, |acc, note| acc + note.duration_ticks)

    ## Total non-sounding duration on the timeline in ticks.
    silence_ticks : Timeline -> U64
    silence_ticks = |timeline| {
        sounding = active_ticks(timeline)
        if timeline.length_ticks > sounding { timeline.length_ticks - sounding } else { 0 }
    }

    ## Convert a validated octave (0..=8) and pitch class (0..=11) into MIDI pitch.
    midi_pitch : U64, U64 -> Try(U64, Failure)
    midi_pitch = |octave, pitch_class| {
        if octave > 8 or pitch_class > 11 { Err(Failure.InvalidPitch) }
        else { Ok((octave + 1) * 12 + pitch_class) }
    }

    ## Minimum and maximum MIDI pitch present in the timeline.
    pitch_range : Timeline -> Try({ low : U64, high : U64 }, [Empty])
    pitch_range = |timeline| match List.get(timeline.events, 0) {
        Err(_) => Err(Empty)
        Ok(first) => {
            init : { low : U64, high : U64 }
            init = { low: first.midi, high: first.midi }
            Ok(List.fold(timeline.events, init, |acc, note| {
                low: if note.midi < acc.low { note.midi } else { acc.low },
                high: if note.midi > acc.high { note.midi } else { acc.high },
            }))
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
expect Track.is_empty(Track.empty) == Bool.True
expect Track.event_count(Track.empty) == 0
expect Track.active_ticks(Track.empty) == 0
expect Track.silence_ticks(Track.empty) == 0
expect match Track.pitch_range(Track.empty) {
    Err(Empty) => Bool.True
    _ => Bool.False
}

expect match (Track.midi_pitch(4, 0), Track.midi_pitch(0, 0), Track.midi_pitch(8, 11), Track.midi_pitch(9, 0), Track.midi_pitch(4, 12)) {
    (Ok(60), Ok(12), Ok(119), Err(Track.Failure.InvalidPitch), Err(Track.Failure.InvalidPitch)) => Bool.True
    _ => Bool.False
}

expect match Track.lower([
    Track.Token.Note({ octave: 4, pitch_class: 0, length: { denominator: 4, dotted: Bool.False } }),
    Track.Token.Rest({ denominator: 8, dotted: Bool.False }),
    Track.Token.Note({ octave: 5, pitch_class: 7, length: { denominator: 16, dotted: Bool.False } }),
]) {
    Ok(line) =>
        Track.is_empty(line) == Bool.False
        and Track.event_count(line) == 2
        and Track.active_ticks(line) == 20
        and Track.silence_ticks(line) == 8
        and match Track.pitch_range(line) {
            Ok(span) => span.low == 60 and span.high == 79
            Err(_) => Bool.False
        }
    Err(_) => Bool.False
}
