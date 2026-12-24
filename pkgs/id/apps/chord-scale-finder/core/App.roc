import kit.Commands
import kit.Panel

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

## `kind` is 0 before any lookup, 1 for a chord and 2 for a scale. The root is
## a letter (0 for C up to 6 for B) with an accidental from -1 (flat) to 1
## (sharp); `item` indexes `qualities` or `scales`.
Model : { kind : U64, letter : U64, acc : I64, item : U64, message : Str, ok : Bool }

title = "Guitar Chord & Scale Finder"
app_id = "chord-scale-finder"
help = "Try chord C, chord F#m7, chord Bb maj7, scale A minor or scale D dorian."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { kind: 0, letter: 0, acc: 0, item: 0, message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 200, "Chord qualities: ${quality_names}. Scales: ${scale_names}. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["chord", "C"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message }

## Messages depend only on the state, so a restored snapshot reads the same.
settle : Model -> Model
settle = |model| {
    message = match model.kind {
        1 => "Notes are spelled up from the root, one letter per chord tone. The diagram runs from the low E string on the left; # marks a fretted note."
        2 => "Notes are spelled up from the root, one letter per scale degree. W is a whole step and H a half step."
        _ => help
    }
    { ..model, ok: Bool.True, message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = lower(Commands.arg(words, 0))
    if command == "chord" and List.len(words) >= 2 {
        parsed = parse_root(Str.join_with(List.drop_first(words, 1), ""))
        index = quality_index(parsed.rest)
        if !parsed.ok {
            refuse(model, "Start the chord with a root from A to G, with # or b if you like, such as chord F#m7.")
        } else if index >= List.len(qualities) {
            refuse(model, "${parsed.rest} is not a chord quality here. Try one of: ${quality_names}.")
        } else {
            settle({ ..model, kind: 1, letter: parsed.letter, acc: parsed.acc, item: index })
        }
    } else if command == "scale" and List.len(words) >= 2 {
        parsed = parse_root(Commands.arg(words, 1))
        mode = if List.len(words) > 2 { lower(Str.join_with(List.drop_first(words, 2), "-")) } else { "major" }
        index = scale_index(mode)
        if !parsed.ok or parsed.rest != "" {
            refuse(model, "Give the scale a root from A to G, with # or b if you like, such as scale Bb major.")
        } else if index >= List.len(scales) {
            refuse(model, "That scale is not in this finder. Try one of: ${scale_names}.")
        } else {
            settle({ ..model, kind: 2, letter: parsed.letter, acc: parsed.acc, item: index })
        }
    } else {
        refuse(model, help)
    }
}

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

# --- notes -------------------------------------------------------------------------

letters : List(Str)
letters = ["C", "D", "E", "F", "G", "A", "B"]

letter_pc : List(I64)
letter_pc = [0, 2, 4, 5, 7, 9, 11]

modulo : I64, I64 -> I64
modulo = |a, n| ((a % n) + n) % n

pc_of_letter : U64 -> I64
pc_of_letter = |letter| List.get(letter_pc, letter) ?? 0

acc_text : I64 -> Str
acc_text = |acc| if acc < 0 { Str.repeat("b", (0 - acc).to_u64_wrap()) } else { Str.repeat("#", acc.to_u64_wrap()) }

note_name : U64, I64 -> Str
note_name = |letter, acc| "${List.get(letters, letter) ?? "?"}${acc_text(acc)}"

Note : { letter : U64, acc : I64 }

## The note a given scale degree and number of semitones above the root,
## spelled with the degree's letter.
spell : Note, U64, I64 -> Note
spell = |root, degree, semis| {
    letter = (root.letter + degree - 1) % 7
    root_pc = modulo(pc_of_letter(root.letter) + root.acc, 12)
    acc = modulo(root_pc + semis - pc_of_letter(letter) + 6, 12) - 6
    { letter, acc }
}

spelled : Note -> Str
spelled = |n| note_name(n.letter, n.acc)

natural_semis : U64 -> I64
natural_semis = |degree| match degree {
    2 => 2
    3 => 4
    4 => 5
    5 => 7
    6 => 9
    7 => 11
    9 => 14
    _ => 0
}

degree_label : Tone -> Str
degree_label = |tone| "${acc_text(tone.semis - natural_semis(tone.degree))}${tone.degree.to_str()}"

Root : { ok : Bool, letter : U64, acc : I64, rest : Str }

## A root letter, either case, then an optional # or b; the rest is returned.
parse_root : Str -> Root
parse_root = |text| {
    bytes = Str.to_utf8(text)
    first = List.first(bytes) ?? 0
    upper = if first >= 97 and first <= 122 { first - 32 } else { first }
    letter = if upper == 67 { 0 } else if upper == 68 { 1 } else if upper == 69 { 2 } else if upper == 70 { 3 } else if upper == 71 { 4 } else if upper == 65 { 5 } else if upper == 66 { 6 } else { 7 }
    second = List.get(bytes, 1) ?? 0
    acc = if second == 35 { 1 } else if second == 98 { -1 } else { 0 }
    skip = if acc == 0 { 1 } else { 2 }
    rest = Str.from_utf8_lossy(List.drop_first(bytes, skip))
    { ok: letter < 7, letter, acc, rest }
}

root_note : Model -> Note
root_note = |model| { letter: model.letter, acc: model.acc }

root_name : Model -> Str
root_name = |model| note_name(model.letter, model.acc)

# --- chords ------------------------------------------------------------------------

Tone : { degree : U64, semis : I64 }

Quality : { key : Str, suffix : Str, name : Str, tones : List(Tone) }

tone : U64, I64 -> Tone
tone = |degree, semis| { degree, semis }

qualities : List(Quality)
qualities = [
    { key: "major", suffix: "", name: "major triad", tones: [tone(1, 0), tone(3, 4), tone(5, 7)] },
    { key: "minor", suffix: "m", name: "minor triad", tones: [tone(1, 0), tone(3, 3), tone(5, 7)] },
    { key: "dim", suffix: "dim", name: "diminished triad", tones: [tone(1, 0), tone(3, 3), tone(5, 6)] },
    { key: "aug", suffix: "aug", name: "augmented triad", tones: [tone(1, 0), tone(3, 4), tone(5, 8)] },
    { key: "sus2", suffix: "sus2", name: "suspended second", tones: [tone(1, 0), tone(2, 2), tone(5, 7)] },
    { key: "sus4", suffix: "sus4", name: "suspended fourth", tones: [tone(1, 0), tone(4, 5), tone(5, 7)] },
    { key: "7", suffix: "7", name: "dominant seventh", tones: [tone(1, 0), tone(3, 4), tone(5, 7), tone(7, 10)] },
    { key: "maj7", suffix: "maj7", name: "major seventh", tones: [tone(1, 0), tone(3, 4), tone(5, 7), tone(7, 11)] },
    { key: "m7", suffix: "m7", name: "minor seventh", tones: [tone(1, 0), tone(3, 3), tone(5, 7), tone(7, 10)] },
    { key: "m7b5", suffix: "m7b5", name: "half-diminished seventh", tones: [tone(1, 0), tone(3, 3), tone(5, 6), tone(7, 10)] },
    { key: "dim7", suffix: "dim7", name: "diminished seventh", tones: [tone(1, 0), tone(3, 3), tone(5, 6), tone(7, 9)] },
    { key: "6", suffix: "6", name: "major sixth", tones: [tone(1, 0), tone(3, 4), tone(5, 7), tone(6, 9)] },
    { key: "m6", suffix: "m6", name: "minor sixth", tones: [tone(1, 0), tone(3, 3), tone(5, 7), tone(6, 9)] },
    { key: "9", suffix: "9", name: "dominant ninth", tones: [tone(1, 0), tone(3, 4), tone(5, 7), tone(7, 10), tone(9, 14)] },
    { key: "add9", suffix: "add9", name: "added ninth", tones: [tone(1, 0), tone(3, 4), tone(5, 7), tone(9, 14)] },
    { key: "5", suffix: "5", name: "power chord", tones: [tone(1, 0), tone(5, 7)] },
]

## Other ways to write each quality. Case matters: M7 is major seventh, m7 minor.
aliases : List({ alias : Str, key : Str })
aliases = [
    { alias: "", key: "major" },
    { alias: "maj", key: "major" },
    { alias: "M", key: "major" },
    { alias: "major", key: "major" },
    { alias: "m", key: "minor" },
    { alias: "min", key: "minor" },
    { alias: "minor", key: "minor" },
    { alias: "-", key: "minor" },
    { alias: "dim", key: "dim" },
    { alias: "o", key: "dim" },
    { alias: "aug", key: "aug" },
    { alias: "+", key: "aug" },
    { alias: "sus2", key: "sus2" },
    { alias: "sus4", key: "sus4" },
    { alias: "sus", key: "sus4" },
    { alias: "7", key: "7" },
    { alias: "dom7", key: "7" },
    { alias: "maj7", key: "maj7" },
    { alias: "M7", key: "maj7" },
    { alias: "m7", key: "m7" },
    { alias: "min7", key: "m7" },
    { alias: "-7", key: "m7" },
    { alias: "m7b5", key: "m7b5" },
    { alias: "m7-5", key: "m7b5" },
    { alias: "dim7", key: "dim7" },
    { alias: "o7", key: "dim7" },
    { alias: "6", key: "6" },
    { alias: "m6", key: "m6" },
    { alias: "9", key: "9" },
    { alias: "add9", key: "add9" },
    { alias: "5", key: "5" },
]

seq : U64 -> List(U64)
seq = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

quality_index : Str -> U64
quality_index = |text| {
    key = match List.find_first(aliases, |a| a.alias == text) {
        Ok(found) => found.key
        Err(_) => "?"
    }
    List.fold(seq(List.len(qualities)), List.len(qualities), |found, i| if found == List.len(qualities) and quality_at(i).key == key { i } else { found })
}

quality_at : U64 -> Quality
quality_at = |i| List.get(qualities, i) ?? { key: "major", suffix: "", name: "major triad", tones: [] }

quality_names : Str
quality_names = Str.join_with(List.map(qualities, |q| if q.suffix == "" { "major (no suffix)" } else { q.suffix }), ", ")

## Guitar strings from low E to high E, as pitch classes.
open_strings : List(I64)
open_strings = [4, 9, 2, 7, 11, 4]

## A muted string in a shape.
mute : I64
mute = -99

## Open-position chords by name, low E string first; -1 is a muted string.
open_shapes : List({ name : Str, frets : List(I64) })
open_shapes = [
    { name: "C", frets: [-1, 3, 2, 0, 1, 0] },
    { name: "Cmaj7", frets: [-1, 3, 2, 0, 0, 0] },
    { name: "C7", frets: [-1, 3, 2, 3, 1, 0] },
    { name: "Cadd9", frets: [-1, 3, 2, 0, 3, 0] },
    { name: "D", frets: [-1, -1, 0, 2, 3, 2] },
    { name: "Dm", frets: [-1, -1, 0, 2, 3, 1] },
    { name: "D7", frets: [-1, -1, 0, 2, 1, 2] },
    { name: "Dm7", frets: [-1, -1, 0, 2, 1, 1] },
    { name: "Dmaj7", frets: [-1, -1, 0, 2, 2, 2] },
    { name: "Dsus2", frets: [-1, -1, 0, 2, 3, 0] },
    { name: "Dsus4", frets: [-1, -1, 0, 2, 3, 3] },
    { name: "G", frets: [3, 2, 0, 0, 0, 3] },
    { name: "G7", frets: [3, 2, 0, 0, 0, 1] },
    { name: "G6", frets: [3, 2, 0, 0, 0, 0] },
    { name: "Fmaj7", frets: [-1, -1, 3, 2, 1, 0] },
    { name: "B7", frets: [-1, 2, 1, 2, 0, 2] },
]

## Movable shapes: the root on the low E string (0) or the A string (1), and
## each string's fret relative to the root's fret.
movable : List({ key : Str, string : U64, label : Str, rel : List(I64) })
movable = [
    { key: "major", string: 0, label: "E", rel: [0, 2, 2, 1, 0, 0] },
    { key: "major", string: 1, label: "A", rel: [mute, 0, 2, 2, 2, 0] },
    { key: "minor", string: 0, label: "E", rel: [0, 2, 2, 0, 0, 0] },
    { key: "minor", string: 1, label: "A", rel: [mute, 0, 2, 2, 1, 0] },
    { key: "7", string: 0, label: "E", rel: [0, 2, 0, 1, 0, 0] },
    { key: "7", string: 1, label: "A", rel: [mute, 0, 2, 0, 2, 0] },
    { key: "maj7", string: 0, label: "E", rel: [0, 2, 1, 1, 0, 0] },
    { key: "maj7", string: 1, label: "A", rel: [mute, 0, 2, 1, 2, 0] },
    { key: "m7", string: 0, label: "E", rel: [0, 2, 0, 0, 0, 0] },
    { key: "m7", string: 1, label: "A", rel: [mute, 0, 2, 0, 1, 0] },
    { key: "dim", string: 1, label: "A", rel: [mute, 0, 1, 2, 1, mute] },
    { key: "aug", string: 1, label: "A", rel: [mute, 0, -1, -2, -2, mute] },
    { key: "sus2", string: 1, label: "A", rel: [mute, 0, 2, 2, 0, 0] },
    { key: "sus4", string: 0, label: "E", rel: [0, 2, 2, 2, 0, 0] },
    { key: "sus4", string: 1, label: "A", rel: [mute, 0, 2, 2, 3, 0] },
    { key: "m7b5", string: 1, label: "A", rel: [mute, 0, 1, 0, 1, mute] },
    { key: "dim7", string: 1, label: "A", rel: [mute, 0, 1, -1, 1, mute] },
    { key: "6", string: 1, label: "A", rel: [mute, 0, 2, 2, 2, 2] },
    { key: "m6", string: 1, label: "A", rel: [mute, 0, 2, 2, 1, 2] },
    { key: "9", string: 1, label: "A", rel: [mute, 0, -1, 0, 0, 0] },
    { key: "add9", string: 0, label: "E", rel: [0, 2, 4, 1, 0, mute] },
    { key: "5", string: 0, label: "E", rel: [0, 2, 2, mute, mute, mute] },
    { key: "5", string: 1, label: "A", rel: [mute, 0, 2, 2, mute, mute] },
]

Fingering : { frets : List(I64), top : I64, place : Str }

min_of : List(I64) -> I64
min_of = |xs| List.fold(xs, 99, |m, x| if x < m { x } else { m })

max_of : List(I64) -> I64
max_of = |xs| List.fold(xs, -1, |m, x| if x > m { x } else { m })

## An open shape when the chord has one, otherwise the movable shape with the
## lowest top fret (the first listed on a tie).
fingering : Model -> Fingering
fingering = |model| {
    quality = quality_at(model.item)
    chord_name = "${root_name(model)}${quality.suffix}"
    root_pc = modulo(pc_of_letter(model.letter) + model.acc, 12)
    match List.find_first(open_shapes, |s| s.name == chord_name) {
        Ok(shape) => { frets: shape.frets, top: max_of(shape.frets), place: "open position" }
        Err(_) => {
            candidates = List.keep_if(movable, |s| s.key == quality.key)
            none = { frets: [], top: 99, place: "" }
            List.fold(candidates, none, |best, shape| {
                start = modulo(root_pc - (List.get(open_strings, shape.string) ?? 0), 12)
                low = min_of(List.keep_if(shape.rel, |f| f != mute))
                fret = if start + low < 0 { start + 12 } else { start }
                frets = List.map(shape.rel, |f| if f == mute { -1 } else { fret + f })
                top = max_of(frets)
                place = if fret == 0 { "open position" } else { "${shape.label}-shape at fret ${fret.to_str()}" }
                candidate = { frets, top, place }
                if top < best.top { candidate } else { best }
            })
        }
    }
}

fret_text : List(I64) -> Str
fret_text = |frets| Str.join_with(List.map(frets, |f| if f < 0 { "x" } else { f.to_str() }), " ")

trim_end : Str -> Str
trim_end = |text| {
    bytes = Str.to_utf8(text)
    keep = List.fold(seq(List.len(bytes)), 0, |last, i| if (List.get(bytes, i) ?? 32) != 32 { i + 1 } else { last })
    Str.from_utf8_lossy(List.take_first(bytes, keep))
}

pad2 : I64 -> Str
pad2 = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

## A fret grid: string names, open and muted marks, then one row per fret.
diagram : List(I64) -> List(Str)
diagram = |frets| {
    played = List.keep_if(frets, |f| f > 0)
    hi = max_of(List.append(played, 0))
    lo = if List.is_empty(played) { 1 } else { min_of(played) }
    base = if hi <= 4 { 1 } else { lo }
    span = hi - base + 1
    rows = if span > 4 { span } else { 4 }
    marks = trim_end("   ${Str.join_with(List.map(frets, |f| if f < 0 { "x" } else if f == 0 { "o" } else { " " }), " ")}")
    header = if marks == "" { ["   E A D G B e"] } else { ["   E A D G B e", marks] }
    grid = List.map(seq(rows.to_u64_wrap()), |k| {
        fret = base + k.to_i64_wrap()
        "${pad2(fret)} ${Str.join_with(List.map(frets, |f| if f == fret { "#" } else { "|" }), " ")}"
    })
    List.concat(header, grid)
}

chord_lines : Model -> List(Str)
chord_lines = |model| {
    quality = quality_at(model.item)
    root = root_note(model)
    notes = List.map(quality.tones, |t| spelled(spell(root, t.degree, t.semis)))
    intervals = Str.join_with(List.map(quality.tones, degree_label), " ")
    semis = Str.join_with(List.map(quality.tones, |t| t.semis.to_str()), " ")
    shape = fingering(model)
    List.concat([
        "${root_name(model)}${quality.suffix}: ${root_name(model)} ${quality.name}, ${Str.join_with(notes, " ")}",
        "Intervals: ${intervals} (semitones ${semis})",
        "Fingering: ${fret_text(shape.frets)}, ${shape.place}",
    ], diagram(shape.frets))
}

# --- scales ------------------------------------------------------------------------

## `mode` is the scale's place among the modes of the major scale (1 for
## major, 6 for natural minor), or 0 for the other scales.
Scale : { key : Str, name : Str, tones : List(Tone), mode : U64 }

scales : List(Scale)
scales = [
    { key: "major", name: "major", tones: [tone(1, 0), tone(2, 2), tone(3, 4), tone(4, 5), tone(5, 7), tone(6, 9), tone(7, 11)], mode: 1 },
    { key: "minor", name: "natural minor", tones: [tone(1, 0), tone(2, 2), tone(3, 3), tone(4, 5), tone(5, 7), tone(6, 8), tone(7, 10)], mode: 6 },
    { key: "dorian", name: "Dorian", tones: [tone(1, 0), tone(2, 2), tone(3, 3), tone(4, 5), tone(5, 7), tone(6, 9), tone(7, 10)], mode: 2 },
    { key: "phrygian", name: "Phrygian", tones: [tone(1, 0), tone(2, 1), tone(3, 3), tone(4, 5), tone(5, 7), tone(6, 8), tone(7, 10)], mode: 3 },
    { key: "lydian", name: "Lydian", tones: [tone(1, 0), tone(2, 2), tone(3, 4), tone(4, 6), tone(5, 7), tone(6, 9), tone(7, 11)], mode: 4 },
    { key: "mixolydian", name: "Mixolydian", tones: [tone(1, 0), tone(2, 2), tone(3, 4), tone(4, 5), tone(5, 7), tone(6, 9), tone(7, 10)], mode: 5 },
    { key: "locrian", name: "Locrian", tones: [tone(1, 0), tone(2, 1), tone(3, 3), tone(4, 5), tone(5, 6), tone(6, 8), tone(7, 10)], mode: 7 },
    { key: "harmonic-minor", name: "harmonic minor", tones: [tone(1, 0), tone(2, 2), tone(3, 3), tone(4, 5), tone(5, 7), tone(6, 8), tone(7, 11)], mode: 0 },
    { key: "melodic-minor", name: "melodic minor", tones: [tone(1, 0), tone(2, 2), tone(3, 3), tone(4, 5), tone(5, 7), tone(6, 9), tone(7, 11)], mode: 0 },
    { key: "major-pentatonic", name: "major pentatonic", tones: [tone(1, 0), tone(2, 2), tone(3, 4), tone(5, 7), tone(6, 9)], mode: 0 },
    { key: "minor-pentatonic", name: "minor pentatonic", tones: [tone(1, 0), tone(3, 3), tone(4, 5), tone(5, 7), tone(7, 10)], mode: 0 },
    { key: "blues", name: "blues", tones: [tone(1, 0), tone(3, 3), tone(4, 5), tone(5, 6), tone(5, 7), tone(7, 10)], mode: 0 },
]

scale_aliases : List({ alias : Str, key : Str })
scale_aliases = [
    { alias: "major", key: "major" },
    { alias: "ionian", key: "major" },
    { alias: "minor", key: "minor" },
    { alias: "aeolian", key: "minor" },
    { alias: "natural-minor", key: "minor" },
    { alias: "pentatonic", key: "major-pentatonic" },
]

scale_at : U64 -> Scale
scale_at = |i| List.get(scales, i) ?? { key: "major", name: "major", tones: [], mode: 0 }

scale_index : Str -> U64
scale_index = |text| {
    key = match List.find_first(scale_aliases, |a| a.alias == text) {
        Ok(found) => found.key
        Err(_) => text
    }
    List.fold(seq(List.len(scales)), List.len(scales), |found, i| if found == List.len(scales) and scale_at(i).key == key { i } else { found })
}

scale_names : Str
scale_names = Str.join_with(List.map(scales, |s| s.key), ", ")

step_name : I64 -> Str
step_name = |n| if n == 1 { "H" } else if n == 2 { "W" } else { "WH" }

scale_lines : Model -> List(Str)
scale_lines = |model| {
    scale = scale_at(model.item)
    root = root_note(model)
    notes = List.map(scale.tones, |t| spell(root, t.degree, t.semis))
    semis = List.map(scale.tones, |t| t.semis)
    count = List.len(semis)
    steps = List.map_with_index(semis, |x, i| {
        next = if i + 1 < count { List.get(semis, i + 1) ?? 12 } else { 12 }
        next - x
    })
    note_at = |i| spelled(List.get(notes, i) ?? root)
    base = [
        "${root_name(model)} ${scale.name}: ${Str.join_with(List.map(notes, spelled), " ")}",
        "Steps: ${Str.join_with(List.map(steps, step_name), " ")} (semitones ${Str.join_with(List.map(steps, |s| s.to_str()), " ")})",
        "Degrees: ${Str.join_with(List.map(scale.tones, degree_label), " ")}",
    ]
    if scale.mode == 1 {
        List.append(base, "Relative minor: ${note_at(5)} natural minor")
    } else if scale.mode == 6 {
        List.append(base, "Relative major: ${note_at(2)} major")
    } else if scale.mode > 1 {
        List.append(base, "Parent major: ${note_at(8 - scale.mode)} major")
    } else {
        base
    }
}

lines : Model -> List(Str)
lines = |model| match model.kind {
    1 => chord_lines(model)
    2 => scale_lines(model)
    _ => []
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |m| match m.kind {
    1 => "chord ${root_name(m)}${quality_at(m.item).suffix}"
    2 => "scale ${root_name(m)} ${scale_at(m.item).key}"
    _ => ""
}

restore_body : Str -> Model
restore_body = |text| {
    known = Str.starts_with(text, "chord ") or Str.starts_with(text, "scale ")
    restored = update(init(0), 1, text)
    if known and restored.ok { restored } else { init(0) }
}

# --- tests -------------------------------------------------------------------------

run : Str -> List(Str)
run = |line| lines(update(init(0), 1, line))

## Fixtures checked by hand against standard chord and scale tables.
expect run("chord C") == [
    "C: C major triad, C E G",
    "Intervals: 1 3 5 (semitones 0 4 7)",
    "Fingering: x 3 2 0 1 0, open position",
    "   E A D G B e",
    "   x     o   o",
    " 1 | | | | # |",
    " 2 | | # | | |",
    " 3 | # | | | |",
    " 4 | | | | | |",
]
expect run("scale A minor") == [
    "A natural minor: A B C D E F G",
    "Steps: W H W W H W W (semitones 2 1 2 2 1 2 2)",
    "Degrees: 1 2 b3 4 5 b6 b7",
    "Relative major: C major",
]
expect run("example") == run("chord C") and update(init(0), 1, "example") == example(init(0))
expect List.first(run("chord F#m7")) == Ok("F#m7: F# minor seventh, F# A C# E")
expect List.get(run("chord F#m7"), 2) == Ok("Fingering: 2 4 2 2 2 2, E-shape at fret 2")
expect List.first(run("chord Bb maj7")) == Ok("Bbmaj7: Bb major seventh, Bb D F A") and run("chord BbM7") == run("chord Bbmaj7")
expect run("chord Cm7") != run("chord CM7")
expect List.first(run("chord Cdim7")) == Ok("Cdim7: C diminished seventh, C Eb Gb Bbb")
expect List.first(run("chord Caug")) == Ok("Caug: C augmented triad, C E G#")
expect List.get(run("chord Caug"), 2) == Ok("Fingering: x 3 2 1 1 x, A-shape at fret 3")
expect List.get(run("chord G9"), 2) == Ok("Fingering: x 10 9 10 10 10, A-shape at fret 10")
expect List.get(run("chord G9"), 5) == Ok(" 9 | | # | | |")
expect List.get(run("chord E"), 2) == Ok("Fingering: 0 2 2 1 0 0, open position")
expect List.get(run("chord F"), 2) == Ok("Fingering: 1 3 3 2 1 1, E-shape at fret 1")
expect List.first(run("chord Bm7b5")) == Ok("Bm7b5: B half-diminished seventh, B D F A")
expect List.first(run("chord e5")) == Ok("E5: E power chord, E B")
expect run("scale C") == [
    "C major: C D E F G A B",
    "Steps: W W H W W W H (semitones 2 2 1 2 2 2 1)",
    "Degrees: 1 2 3 4 5 6 7",
    "Relative minor: A natural minor",
]
expect List.first(run("scale F major")) == Ok("F major: F G A Bb C D E")
expect List.last(run("scale D dorian")) == Ok("Parent major: C major")
expect List.last(run("scale B locrian")) == Ok("Parent major: C major")
expect List.first(run("scale Eb natural minor")) == Ok("Eb natural minor: Eb F Gb Ab Bb Cb Db")
expect List.first(run("scale E harmonic minor")) == Ok("E harmonic minor: E F# G A B C D#")
expect List.first(run("scale A blues")) == Ok("A blues: A C D Eb E G")
expect List.get(run("scale A minor pentatonic"), 1) == Ok("Steps: WH W W WH W (semitones 3 2 2 3 2)")
expect run("scale g# Aeolian") == run("scale G# minor")
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "chord H").ok
expect !update(init(0), 1, "chord Cmaj9").ok
expect !update(init(0), 1, "chord").ok
expect !update(init(0), 1, "scale Am").ok
expect !update(init(0), 1, "scale C bebop").ok
expect !update(init(0), 1, "").ok
expect !update(init(0), 1, "notes C").ok
expect lines(update(example(init(0)), 1, "chord X")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
expect update(init(0), 1, "help").ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "chord C"
expect snapshot_body(update(init(0), 1, "chord bb M7")) == "chord Bbmaj7"
expect snapshot_body(update(init(0), 1, "scale a aeolian")) == "scale A minor"
expect restore_body(snapshot_body(update(init(0), 1, "scale D# harmonic minor"))) == update(init(0), 1, "scale D# harmonic minor")
expect restore_body("") == init(0) and snapshot_body(init(0)) == "" and restore_body("chord Q") == init(0) and restore_body("help") == init(0)
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Guitar Chord & Scale Finder") and Str.contains(records(example(init(0))), "C major triad")
expect Str.contains(stdio_view(update(init(0), 1, "scale A minor")), "A B C D E F G")
## Every shape plays only the chord's notes, with the root in the bass. A
## chord of four or more notes may leave out its perfect fifth, as x32310 for
## C7 does.
expect {
    roots = List.join(List.map(seq(7), |letter| [{ letter, acc: -1 }, { letter, acc: 0 }, { letter, acc: 1 }]))
    List.all(roots, |r| List.all(seq(List.len(qualities)), |q| {
        model = { ..init(0), kind: 1, letter: r.letter, acc: r.acc, item: q }
        shape = fingering(model)
        root_pc = modulo(pc_of_letter(r.letter) + r.acc, 12)
        tones = quality_at(q).tones
        wanted = List.map(tones, |t| modulo(root_pc + t.semis, 12))
        needed = List.map(List.keep_if(tones, |t| List.len(tones) <= 3 or t.degree != 5 or t.semis != 7), |t| modulo(root_pc + t.semis, 12))
        sounding = List.join(List.map_with_index(shape.frets, |f, s| if f < 0 { [] } else { [modulo((List.get(open_strings, s) ?? 0) + f, 12)] }))
        bass = List.first(sounding) ?? -1
        bass == root_pc and List.all(sounding, |p| List.contains(wanted, p)) and List.all(needed, |p| List.contains(sounding, p))
    }))
}
