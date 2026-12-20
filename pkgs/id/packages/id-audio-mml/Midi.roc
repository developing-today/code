import Track
import TempoMap

## Export one monophonic Standard MIDI File track (format 0, channel 1).
Midi := {}.{
    Failure := [BadTempo, BadTimeline, BadEvent(U64)].{}

    ## Uses 16 ticks per quarter note and a constant integer BPM.
    encode : Track.Timeline, U64 -> Try(List(U8), Failure)
    encode = |timeline, bpm| encode_with_tempos(timeline, [{ tick: 0, bpm }])

    ## A validated tempo map must fit inside the track. At a note boundary,
    ## note-off precedes tempo changes and tempo changes precede note-on.
    ## Tempo changes inside rests and held notes retain their exact tick.
    encode_with_tempos : Track.Timeline, List(TempoMap.Change) -> Try(List(U8), Failure)
    encode_with_tempos = |timeline, changes| {
        length = timeline.length_ticks
        if length > 12288 or List.len(timeline.events) > 128 {
            Err(Failure.BadTimeline)
        } else { match TempoMap.at(changes, 0) {
            Err(_) => Err(Failure.BadTempo)
            Ok(_) => {
                if !List.all(changes, |change| change.tick <= length) { Err(Failure.BadTempo) }
                else {
                    init : Bytes
                    init = { previous_tick: 0, tempo_index: 0, data: [] }
                    indices = List.map_with_index(timeline.events, |_, i| i)
                    built = List.fold(indices, Ok(init), |acc, index| match acc {
                        Err(reason) => Err(reason)
                        Ok(state) => match List.get(timeline.events, index) {
                            Err(_) => Err(Failure.BadEvent(index))
                            Ok(event) => append_note(state, changes, event, length, index)
                        }
                    })
                    match built {
                        Err(reason) => Err(reason)
                        Ok(track) => {
                            tail = write_event(flush_tempos(track, changes, length), length, [255, 47, 0])
                            size = List.len(tail.data)
                            header : List(U8)
                            header = [77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 16,
                                77, 84, 114, 107, 0, 0, byte(size / 256), byte(size)]
                            Ok(List.concat(header, tail.data))
                        }
                    }
                }
            }
        } }
    }
}

Bytes : { previous_tick : U64, tempo_index : U64, data : List(U8) }

append_note : Bytes, List(TempoMap.Change), Track.NoteEvent, U64, U64 -> Try(Bytes, Midi.Failure)
append_note = |state, changes, event, length, index| {
    start = event.start_tick
    if start < state.previous_tick or start > length or
        event.duration_ticks == 0 or event.duration_ticks > length - start or event.midi > 127 {
        Err(Midi.Failure.BadEvent(index))
    } else {
        pitch = byte(event.midi)
        end = start + event.duration_ticks
        on = write_event(flush_tempos(state, changes, start), start, [144, pitch, 80])
        Ok(write_event(flush_tempos(on, changes, end - 1), end, [128, pitch, 0]))
    }
}

flush_tempos : Bytes, List(TempoMap.Change), U64 -> Bytes
flush_tempos = |state, changes, through| match List.get(changes, state.tempo_index) {
    Err(_) => state
    Ok(change) => {
        if change.tick > through { state }
        else {
            micros = 60000000 / change.bpm
            emitted = write_event(state, change.tick, [255, 81, 3, byte(micros / 65536), byte(micros / 256), byte(micros)])
            next : Bytes
            next = { previous_tick: emitted.previous_tick, tempo_index: emitted.tempo_index + 1, data: emitted.data }
            flush_tempos(next, changes, through)
        }
    }
}

write_event : Bytes, U64, List(U8) -> Bytes
write_event = |state, tick, payload| {
    chunk = List.concat(delta(tick - state.previous_tick), payload)
    { previous_tick: tick, tempo_index: state.tempo_index, data: List.concat(state.data, chunk) }
}

byte : U64 -> U8
byte = |n| U64.to_u8_wrap(n)

## The 12,288 tick limit guarantees at most two variable-length bytes.
delta : U64 -> List(U8)
delta = |n| if n < 128 { [byte(n)] } else { [byte(128 + n / 128), byte(n % 128)] }
