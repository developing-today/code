import Track

## A deterministic description of music, not a playback engine.
Arrangement := {}.{
    Failure := [InvalidCount, InvalidGap, InvalidPhrase, BadEvent(U64), OutputTooLong, TooManyEvents].{}

    ## Preserve the original silence and add the gap only between copies.
    ## Results fit the monophonic MIDI export's original bounds.
    repeat : Track.Timeline, U64, U64 -> Try(Track.Timeline, Failure)
    repeat = |phrase, count, gap| {
        length = phrase.length_ticks
        events = List.len(phrase.events)
        if count == 0 or count > 128 { Err(Failure.InvalidCount) }
        else if gap > 12288 { Err(Failure.InvalidGap) }
        else if length > 12288 or events > 128 { Err(Failure.InvalidPhrase) }
        else {
            combined_length = length * count + gap * (count - 1)
            if combined_length > 12288 { Err(Failure.OutputTooLong) }
            else if events * count > 128 { Err(Failure.TooManyEvents) }
            else { match validate(phrase) {
                Err(reason) => Err(reason)
                Ok(_) => {
                    stride = length + gap
                    copies = List.map_with_index(List.repeat(Bool.True, count), |_, i|
                        List.map(phrase.events, |note| {
                            shifted : Track.NoteEvent
                            shifted = { ..note, start_tick: note.start_tick + i * stride }
                            shifted
                        }))
                    Ok({ length_ticks: combined_length,
                        events: List.fold(copies, [], |acc, notes| List.concat(acc, notes)) })
                }
            } }
        }
    }
}

validate : Track.Timeline -> Try(U64, Arrangement.Failure)
validate = |phrase| {
    List.fold_with_index(phrase.events, Ok(0.U64), |state, note, index| match state {
        Err(reason) => Err(reason)
        Ok(previous_end) => {
            start = note.start_tick
            if start < previous_end or start > phrase.length_ticks or note.duration_ticks == 0 or
                note.duration_ticks > phrase.length_ticks - start or note.midi > 127 {
                Err(Arrangement.Failure.BadEvent(index))
            } else { Ok(start + note.duration_ticks) }
        }
    })
}
