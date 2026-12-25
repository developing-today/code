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

    ## Fixed SMF timing division (ticks per quarter note) emitted by this encoder.
    ticks_per_quarter : U64
    ticks_per_quarter = 16

    ## Combined byte length of the 14-byte MThd header and 8-byte MTrk prefix.
    header_size : U64
    header_size = 22

    ## Maximum timeline length in ticks accepted by encode and encode_with_tempos.
    max_ticks : U64
    max_ticks = 12288

    ## Maximum number of note events accepted per track.
    max_events : U64
    max_events = 128

    ## True when an integer BPM falls within the encoder's supported range (20..=400).
    is_valid_bpm : U64 -> Bool
    is_valid_bpm = |bpm| bpm >= 20 and bpm <= 400

    ## True when smf carries a valid MThd/MTrk header whose declared length matches its bytes.
    is_valid_smf : List(U8) -> Bool
    is_valid_smf = |smf| match track_data_size(smf) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Compute the exact encoded SMF byte length for a constant-tempo timeline.
    encoded_size : Track.Timeline, U64 -> Try(U64, Failure)
    encoded_size = |timeline, bpm| match encode(timeline, bpm) {
        Ok(bytes) => Ok(List.len(bytes))
        Err(reason) => Err(reason)
    }

    ## Convert a validated integer BPM (20..=400) into SMF Set Tempo microseconds per quarter note.
    microseconds_per_quarter : U64 -> Try(U64, Failure)
    microseconds_per_quarter = |bpm| {
        if bpm < 20 or bpm > 400 { Err(Failure.BadTempo) }
        else { Ok(60000000 / bpm) }
    }

    ## Encoded variable-length quantity byte count (1 or 2) for a bounded tick delta.
    vlq_len : U64 -> U64
    vlq_len = |ticks| if ticks < 128 { 1 } else { 2 }

    ## Verify the MThd/MTrk header of an exported SMF byte list and return its MTrk payload length.
    track_data_size : List(U8) -> Try(U64, Failure)
    track_data_size = |smf| {
        if List.len(smf) < 22 { Err(Failure.BadTimeline) }
        else {
            mthd_ok =
                (List.get(smf, 0) ?? 0) == 77
                and (List.get(smf, 1) ?? 0) == 84
                and (List.get(smf, 2) ?? 0) == 104
                and (List.get(smf, 3) ?? 0) == 100
            mtrk_ok =
                (List.get(smf, 14) ?? 0) == 77
                and (List.get(smf, 15) ?? 0) == 84
                and (List.get(smf, 16) ?? 0) == 114
                and (List.get(smf, 17) ?? 0) == 107
            if !mthd_ok or !mtrk_ok { Err(Failure.BadTimeline) }
            else {
                b0 = U8.to_u64(List.get(smf, 18) ?? 0)
                b1 = U8.to_u64(List.get(smf, 19) ?? 0)
                b2 = U8.to_u64(List.get(smf, 20) ?? 0)
                b3 = U8.to_u64(List.get(smf, 21) ?? 0)
                size = b0 * 16777216 + b1 * 65536 + b2 * 256 + b3
                if List.len(smf) == 22 + size { Ok(size) } else { Err(Failure.BadTimeline) }
            }
        }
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
expect Midi.ticks_per_quarter == 16
expect Midi.header_size == 22
expect Midi.vlq_len(0) == 1 and Midi.vlq_len(127) == 1 and Midi.vlq_len(128) == 2

expect match (Midi.microseconds_per_quarter(120), Midi.microseconds_per_quarter(19), Midi.microseconds_per_quarter(401)) {
    (Ok(500000), Err(Midi.Failure.BadTempo), Err(Midi.Failure.BadTempo)) => Bool.True
    _ => Bool.False
}

expect match Midi.encode({ length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 16, midi: 60 }] }, 120) {
    Ok(bytes) => match Midi.track_data_size(bytes) {
        Ok(size) => size + Midi.header_size == List.len(bytes)
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

expect match Midi.track_data_size([77, 84, 104, 100]) {
    Err(Midi.Failure.BadTimeline) => Bool.True
    _ => Bool.False
}

expect Midi.max_ticks == 12288 and Midi.max_events == 128
expect Midi.is_valid_bpm(20) and Midi.is_valid_bpm(120) and Midi.is_valid_bpm(400)
expect !Midi.is_valid_bpm(19) and !Midi.is_valid_bpm(401)
expect !Midi.is_valid_smf([77, 84, 104, 100])

expect match (
    Midi.encode({ length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 16, midi: 60 }] }, 120),
    Midi.encoded_size({ length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 16, midi: 60 }] }, 120),
    Midi.encoded_size({ length_ticks: 16, events: [] }, 19),
) {
    (Ok(bytes), Ok(len), Err(Midi.Failure.BadTempo)) =>
        Midi.is_valid_smf(bytes) and len == List.len(bytes)
    _ => Bool.False
}
