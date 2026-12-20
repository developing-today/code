import Track
import Tempo

## Export one monophonic Standard MIDI File track (format 0, channel 1).
Midi := {}.{
    Failure := [BadTempo, BadTimeline, BadEvent(U64)].{}

    ## Uses 16 ticks per quarter note and a constant integer BPM.
    ## Any leading/trailing rests are retained as event deltas.
    encode : Track.Timeline, U64 -> Try(List(U8), Failure)
    encode = |timeline, bpm| {
        if timeline.length_ticks > 12288 or List.len(timeline.events) > 128 {
            Err(Failure.BadTimeline)
        } else { match Tempo.at(bpm, 16) {
            Err(_) => Err(Failure.BadTempo)
            Ok(micros) => {
                init : Bytes
                init = { previous_end: 0, data: [0, 255, 81, 3, byte(micros / 65536), byte(micros / 256), byte(micros)] }
                indices = List.map_with_index(timeline.events, |_, i| i)
                built = List.fold(indices, Ok(init), |acc, index| match acc {
                    Err(reason) => Err(reason)
                    Ok(state) => match List.get(timeline.events, index) {
                        Err(_) => Err(Failure.BadEvent(index))
                        Ok(event) => append_note(state, event, timeline.length_ticks, index)
                    }
                })
                match built {
                    Err(reason) => Err(reason)
                    Ok(track) => {
                        last = List.concat(delta(timeline.length_ticks - track.previous_end), [255, 47, 0])
                        data = List.concat(track.data, last)
                        size = List.len(data)
                        header : List(U8)
                        header = [77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 16,
                            77, 84, 114, 107, 0, 0, byte(size / 256), byte(size)]
                        Ok(List.concat(header, data))
                    }
                }
            }
        } }
    }
}

Bytes : { previous_end : U64, data : List(U8) }

append_note : Bytes, Track.NoteEvent, U64, U64 -> Try(Bytes, Midi.Failure)
append_note = |state, event, length, index| {
    if event.start_tick < state.previous_end or event.start_tick > length or
        event.duration_ticks == 0 or event.duration_ticks > length - event.start_tick or event.midi > 127 {
        Err(Midi.Failure.BadEvent(index))
    } else {
        pitch = byte(event.midi)
        on = List.concat(delta(event.start_tick - state.previous_end), [144, pitch, 80])
        off = List.concat(delta(event.duration_ticks), [128, pitch, 0])
        Ok({ previous_end: event.start_tick + event.duration_ticks, data: List.concat(List.concat(state.data, on), off) })
    }
}

byte : U64 -> U8
byte = |n| U64.to_u8_wrap(n)

## The 12,288 tick limit guarantees at most two variable-length bytes.
delta : U64 -> List(U8)
delta = |n| if n < 128 { [byte(n)] } else { [byte(128 + n / 128), byte(n % 128)] }
