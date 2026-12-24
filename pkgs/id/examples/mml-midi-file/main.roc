app [program] {
    pf: platform "../roc-stdio/platform.roc",
    mml: "../../packages/id-audio-mml/package.roc",
}

import mml.Arrangement
import mml.Midi
import mml.Source
import mml.Track
import mml.TempoMap

# Host ABI contract: targets `../roc-stdio/platform.roc` (native `x64musl`
# 3-callback stdio ABI: `roc_init`, `roc_update`, `roc_view`), driven by
# `../roc-stdio/host/src/stdio_host.zig` with escape-free stdout framing.
# Distinct from the 8-callback Wasm32 Plaza ABI v1 in `../roc-world/ABI.md`.

Model : Str

program = { init, update, view }

init : U64 -> Model
init = |_| "READY mml-midi"

view : Model -> Str
view = |model| model

update : Model, Str -> Model
update = |_, line| match Str.split_on(line, ":") {
    [tempo, source] => export(tempo, 1, 0, "0", source)
    [tempo, copies, silence, source] => export_settings(tempo, copies, silence, "0", source)
    [tempo, copies, silence, shift, source] => export_settings(tempo, copies, silence, shift, source)
    _ => "ERROR use BPM:MML or BPM:REPEAT:GAP[:SHIFT]:MML"
}

export_settings : Str, Str, Str, Str, Str -> Str
export_settings = |tempo, copies, silence, shift, source| match (read_number(copies, 3), read_number(silence, 5)) {
    (Ok(count), Ok(gap)) => export(tempo, count, gap, shift, source)
    _ => "ERROR invalid repeat or gap"
}

pitch_shift : Str -> Try((Arrangement.Direction, U64), [Invalid])
pitch_shift = |raw| match Str.split_on(raw, "-") {
    [digits] => match read_number(digits, 3) {
        Ok(amount) => Ok((Arrangement.Direction.Up, amount))
        Err(_) => Err(Invalid)
    }
    ["", digits] => match read_number(digits, 3) {
        Ok(amount) => Ok((Arrangement.Direction.Down, amount))
        Err(_) => Err(Invalid)
    }
    _ => Err(Invalid)
}

export : Str, U64, U64, Str, Str -> Str
export = |tempo, count, gap, raw_shift, source| match read_tempo(tempo) {
    Err(_) => "ERROR invalid tempo; use 20-400"
    Ok(bpm) => match Source.parse_with_tempos(source, bpm) {
        Err(problem) => tempo_source_error(problem)
        Ok(score) => match pitch_shift(raw_shift) {
            Err(_) => "ERROR invalid pitch shift; use -127 to 127"
            Ok((direction, amount)) => if amount == 0 { encode_phrase(score.timeline, score.tempos, count, gap) }
                else { match Arrangement.transpose(score.timeline, direction, amount) {
                    Err(Arrangement.TransposeFailure.AmountTooLarge) => "ERROR invalid pitch shift; use -127 to 127"
                    Err(Arrangement.TransposeFailure.OutOfRange(index)) =>
                        "ERROR pitch shift moves note ${U64.to_str(index + 1)} outside MIDI range"
                    Err(_) => "ERROR invalid phrase for pitch shift"
                    Ok(timeline) => encode_phrase(timeline, score.tempos, count, gap)
                } }
        }
    }
}

encode_phrase : Track.Timeline, List(TempoMap.Change), U64, U64 -> Str
encode_phrase = |timeline, tempos, count, gap| {
    if count == 1 and gap == 0 { encode(Midi.encode_with_tempos(timeline, tempos)) }
    else if count < 2 or count > 128 or gap > 12288 { "ERROR invalid repeat or gap" }
    else if List.len(tempos) == 1 { match Arrangement.repeat(timeline, count, gap) {
        Err(_) => "ERROR repeated phrase exceeds the export limits"
        Ok(line) => encode(Midi.encode_with_tempos(line, tempos))
    } }
    else { match Arrangement.repeat_with_tempos(timeline, tempos, count, gap) {
        Err(Arrangement.TempoFailure.TooManyTempos) => "ERROR repeated phrase has too many tempo changes"
        Err(_) => "ERROR repeated phrase exceeds the export limits"
        Ok(repeated) => encode(Midi.encode_with_tempos(repeated.timeline, repeated.tempos))
    } }
}

encode : Try(List(U8), Midi.Failure) -> Str
encode = |result| match result {
    Err(_) => "ERROR unable to encode MIDI"
    Ok(bytes) => {
        hex = Str.join_with(List.map(bytes, hex_byte), "")
        "MIDI ${hex}"
    }
}

tempo_source_error : Source.TempoFailure -> Str
tempo_source_error = |problem| match problem {
    Source.TempoFailure.SourceError(reason) => source_error(reason)
    Source.TempoFailure.InvalidInitialTempo => "ERROR invalid tempo; use 20-400"
    Source.TempoFailure.BadTempo(i) => "ERROR invalid inline tempo at byte ${U64.to_str(i)}"
    Source.TempoFailure.BadTie(i) => Str.join_with(["ERROR invalid tie at byte ", U64.to_str(i)], "")
    Source.TempoFailure.TooManyTempos(i) => "ERROR too many tempo changes at byte ${U64.to_str(i)}"
}

source_error : Source.Failure -> Str
source_error = |problem| match problem {
    Source.Failure.TooManyBytes => "ERROR source exceeds 512 bytes"
    Source.Failure.TooManyTokens => "ERROR too many notes or rests"
    Source.Failure.UnexpectedByte(i) => "ERROR unexpected byte at ${U64.to_str(i)}"
    Source.Failure.BadLength(i) => "ERROR invalid note length at byte ${U64.to_str(i)}"
    Source.Failure.BadOctave(i) => "ERROR invalid octave at byte ${U64.to_str(i)}"
    Source.Failure.BadAccidental(i) => "ERROR invalid accidental at byte ${U64.to_str(i)}"
    Source.Failure.TrackError(_) => "ERROR invalid track"
}

read_tempo : Str -> Try(U64, [Invalid])
read_tempo = |raw| {
    if List.len(Str.to_utf8(raw)) < 2 { Err(Invalid) }
    else { match read_number(raw, 3) {
        Ok(n) => if n >= 20 and n <= 400 { Ok(n) } else { Err(Invalid) }
        Err(_) => Err(Invalid)
    } }
}

read_number : Str, U64 -> Try(U64, [Invalid])
read_number = |raw, limit| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > limit { Err(Invalid) }
    else {
        List.fold(bytes, Ok(0.U64), |acc, digit| match acc {
            Err(_) => Err(Invalid)
            Ok(n) => if digit < 48 or digit > 57 { Err(Invalid) }
            else { Ok(n * 10 + U8.to_u64(digit - 48)) }
        })
    }
}

hex_byte : U8 -> Str
hex_byte = |byte| {
    digits = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f"]
    n = U8.to_u64(byte)
    high = List.get(digits, n / 16) ?? "0"
    low = List.get(digits, n % 16) ?? "0"
    "${high}${low}"
}
