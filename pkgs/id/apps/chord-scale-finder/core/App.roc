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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
Model : { kind : U64, letter : U64, acc : I64, item : U64, message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : Str, prompt : Str, hinted : Bool }

title = "Guitar Chord & Scale Finder"
app_id = "chord-scale-finder"
help = "Try chord C, chord F#m7, chord Bb maj7, scale A minor or scale D dorian. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives), answer <value> (or guess) answers, hint costs 25 points, next skips a round, restart retries the seed."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { kind: 0, letter: 0, acc: 0, item: 0, message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: "", prompt: "", hinted: Bool.False }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 200, "Chord qualities: ${quality_names}. Scales: ${scale_names}. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["chord", "C"])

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
    if command == "challenge" {
        challenge_cmd(model, words)
    } else if command == "answer" or command == "guess" {
        answer_cmd(model, words)
    } else if command == "hint" and List.len(words) == 1 {
        hint_cmd(model)
    } else if command == "next" and List.len(words) == 1 {
        next_cmd(model)
    } else if command == "restart" and List.len(words) == 1 {
        restart_cmd(model)
    } else if command == "challenge-state" {
        restore_challenge(model, words)
    } else if command == "chord" and List.len(words) >= 2 {
        parsed = parse_root(Str.join_with(List.drop_first(words, 1), ""))
        index = quality_index(parsed.rest)
        if !parsed.ok {
            Commands.fail(model, "Start the chord with a root from A to G, with # or b if you like, such as chord F#m7.")
        } else if index >= List.len(qualities) {
            Commands.fail(model, "${parsed.rest} is not a chord quality here. Try one of: ${quality_names}.")
        } else {
            settle({ ..model, kind: 1, letter: parsed.letter, acc: parsed.acc, item: index })
        }
    } else if command == "scale" and List.len(words) >= 2 {
        parsed = parse_root(Commands.arg(words, 1))
        mode = if List.len(words) > 2 { lower(Str.join_with(List.drop_first(words, 2), "-")) } else { "major" }
        index = scale_index(mode)
        if !parsed.ok or parsed.rest != "" {
            Commands.fail(model, "Give the scale a root from A to G, with # or b if you like, such as scale Bb major.")
        } else if index >= List.len(scales) {
            Commands.fail(model, "That scale is not in this finder. Try one of: ${scale_names}.")
        } else {
            settle({ ..model, kind: 2, letter: parsed.letter, acc: parsed.acc, item: index })
        }
    } else {
        Commands.fail(model, help)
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

legacy_snapshot : Model -> Str
legacy_snapshot = |m| match m.kind {
    1 => "chord ${root_name(m)}${quality_at(m.item).suffix}"
    2 => "scale ${root_name(m)} ${scale_at(m.item).key}"
    _ => ""
}

legacy_restore : Str -> Model
legacy_restore = |text| {
    known = Str.starts_with(text, "chord ") or Str.starts_with(text, "scale ")
    restored = update(init(0), 1, text)
    if known and restored.ok { restored } else { init(0) }
}


fail_msg : Model, Str -> Model
fail_msg = |model, text| { ..model, ok: Bool.False, message: text }

## Questions name a chord or scale and ask for its spelled notes, taken
## from the same tone tables chord/scale use: level 1 major/minor triads
## on natural roots, level 2 seventh and altered triads with accidentals,
## level 3 scales. Target is the note list, e.g. "F# A C# E".
challenge_question : U64, U64 -> { prompt : Str, target : Str }
challenge_question = |seed, round_no| {
    level = challenge_level(round_no)
    letter = challenge_pick(seed, round_no, 0, 7)
    if level == 3 {
        item = List.get([0, 1, 2, 5, 7, 10], challenge_pick(seed, round_no, 1, 6)) ?? 0
        scale = scale_at(item)
        root = { letter, acc: 0 }
        notes = Str.join_with(List.map(scale.tones, |t| spelled(spell(root, t.degree, t.semis))), " ")
        { prompt: "Name the notes of ${note_name(letter, 0)} ${scale.name} — answer like answer C D E F G A B.", target: notes }
    } else {
        acc = if level == 1 { 0 } else { challenge_pick(seed, round_no, 2, 3).to_i64_wrap() - 1 }
        item = if level == 1 { challenge_pick(seed, round_no, 1, 2) } else { List.get([6, 7, 8, 2, 3, 5], challenge_pick(seed, round_no, 1, 6)) ?? 6 }
        quality = quality_at(item)
        root = { letter, acc }
        notes = Str.join_with(List.map(quality.tones, |t| spelled(spell(root, t.degree, t.semis))), " ")
        { prompt: "Name the notes of ${note_name(letter, acc)}${quality.suffix} (${quality.name}) — answer like answer C E G.", target: notes }
    }
}

## Compare note lists ignoring case, spaces and commas: spelling matters.
normalize_notes : Str -> Str
normalize_notes = |text| lower(Str.from_utf8_lossy(List.fold(Str.to_utf8(text), [], |acc, b| {
    if b == 32 or b == 44 { acc } else { List.append(acc, b) }
})))

check_answer : Model, Str -> U64
check_answer = |model, text| {
    guess = normalize_notes(text)
    if guess == "" { 0 } else if guess == normalize_notes(model.target) { 1 } else { 2 }
}

answer_display : Model -> Str
answer_display = |model| model.target

perfect_answer : Model -> Str
perfect_answer = |model| model.target

hint_text : Model, Str -> Str
hint_text = |model, prefix| {
    tip = match challenge_level(model.round_no) {
        1 => "a major triad is 1-3-5 and a minor triad is 1-b3-5, one letter per tone from the root"
        2 => "build the triad first, then add the seventh (or altered fifth) one letter past the fifth"
        _ => "spell one letter per degree from the root; major is W-W-H-W-W-W-H and natural minor is W-H-W-W-H-W-W"
    }
    "${prefix} ${tip}. ${model.prompt}"
}

## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels,
## 3 lives, goal 600. Correct answers pay 50 + 50/level plus a streak
## bonus; hint costs 25 points once per round; next skips a round (or,
## after the end, starts the next seed); restart retries the seed.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

challenge_level : U64 -> U64
challenge_level = |round_no| if round_no <= 3 { 1 } else if round_no <= 6 { 2 } else { 3 }

## Deterministic LCG kept under 2^31 so the multiply never overflows U64.
challenge_rng_steps : U64, U64 -> U64
challenge_rng_steps = |value, steps| if steps == 0 { value } else { challenge_rng_steps((value * 1103515245 + 12345) % 2147483648, steps - 1) }

challenge_pick : U64, U64, U64, U64 -> U64
challenge_pick = |seed, round_no, salt, span| challenge_rng_steps(((seed % 1000003) * 1000003 + round_no * 97 + 12345) % 2147483648, salt + 1) % span

## Plain natural number for seeds/snapshots; 999999999 means unparseable.
parse_nat : Str -> U64
parse_nat = |text| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, ok: Bool.True, count: 0 }, |acc, b| {
        if b < 48 or b > 57 or acc.value > 100000000 {
            { ..acc, ok: Bool.False }
        } else {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: acc.ok, count: acc.count + 1 }
        }
    })
    if parsed.ok and parsed.count > 0 { parsed.value } else { 999999999 }
}

## Challenge status under any normal result, plus the declared button row
## hosts render as default controls / auto text box / Quake terminal keys.
game_lines : Model -> List(Str)
game_lines = |model| {
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if model.gmode == 0 {
        [buttons]
    } else {
        status = "Score: ${model.score.to_str()} / Goal: ${challenge_goal.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()}."
        } else {
            "Game over. Final score ${model.score.to_str()}."
        }
        base = [status, headline]
        warned = if model.gmode == 1 and model.lives == 1 { List.append(base, "⚠ Danger: 1 life left!") } else { base }
        List.append(warned, buttons)
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.concat(lines(model), game_lines(model))

start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! ${question.prompt} Hint costs 25 points, next skips a round." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if List.len(words) == 1 {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed + 1 })
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            start_challenge(model, seed)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= challenge_goal
    gmode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    { ..model, gmode, target: "", prompt: "", ok: Bool.True, message: "${prefix} ${verdict} Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry seed ${model.seed.to_str()}, or next for a new seed." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
    }
}

answer_text_of : List(Str) -> Str
answer_text_of = |words| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index == 0 {
        { index: 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else {
        verdict = check_answer(model, answer_text_of(words))
        if verdict == 0 {
            fail_msg(model, "Name the notes like answer C E G.")
        } else if verdict == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: "", prompt: "", ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry, or next for a new seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already paid for:") }
    } else {
        score = if model.score >= 25 { model.score - 25 } else { 0 }
        charged = { ..model, score, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-25 points, score ${score.to_str()}):") }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped — the answer was ${answer_display(model)}.")
    } else if model.gmode == 2 or model.gmode == 3 {
        start_challenge(model, model.seed + 1)
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

restart_cmd : Model -> Model
restart_cmd = |model| start_challenge(model, if model.seed == 0 { 1 } else { model.seed })

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+round_no, never stored.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    legacy = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < 8 {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds and score <= 100000 and lives <= 3 and streak <= challenge_rounds and gmode >= 1 and gmode <= 3 and hinted <= 1 and (gmode != 1 or lives >= 1)
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { "" }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Type restart or next."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## With no challenge running the snapshot is exactly the legacy form, so
## old snapshots restore unchanged; a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored).
snapshot : Model -> Str
snapshot = |model| {
    if model.gmode == 0 {
        legacy_snapshot(model)
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted}"
        legacy = legacy_snapshot(model)
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
    } else {
        legacy_restore(text)
    }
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
expect snapshot(example(init(0))) == "chord C"
expect snapshot(update(init(0), 1, "chord bb M7")) == "chord Bbmaj7"
expect snapshot(update(init(0), 1, "scale a aeolian")) == "scale A minor"
expect restore(snapshot(update(init(0), 1, "scale D# harmonic minor"))) == update(init(0), 1, "scale D# harmonic minor")
expect restore("") == init(0) and snapshot(init(0)) == "" and restore("chord Q") == init(0) and restore("help") == init(0)
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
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

## Challenge: seeded determinism, hint/next, win/lose to completion,
## restart after the end, and snapshot restore (legacy and challenge).
expect update(init(0), 1, "challenge 1").gmode == 1 and update(init(0), 1, "challenge 1").lives == 3
expect update(init(0), 1, "challenge 1").prompt == update(init(0), 1, "challenge 1").prompt
expect Str.contains(view(update(init(0), 1, "challenge 1")), "[Challenge] [Hint] [Next] [Help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target)).round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)).score == 100
expect update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)), 1, "hint").score == 75
expect update(update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)), 1, "hint"), 1, "hint").score == 75
expect update(update(init(0), 1, "challenge 1"), 1, "hint").score == 0
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).gmode == 3
expect challenge_play_perfect(1).gmode == 2
expect challenge_play_perfect(1).score == 1650
expect challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1 and update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer Z Z Z").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer Z Z Z"), 1, "answer Z Z Z")), "Danger: 1 life left")
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer Z Z Z"), 1, "answer Z Z Z"), 1, "answer Z Z Z").gmode == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer Z Z Z"), 1, "answer Z Z Z"), 1, "answer Z Z Z"), 1, "restart").lives == 3
expect challenge_play_perfect(1).seed == 1 and challenge_play_perfect(1).round_no == 9 and challenge_play_perfect(1).lives == 3 and challenge_play_perfect(1).hinted == Bool.False
expect legacy_snapshot(challenge_play_perfect(1)) == ""
expect Str.starts_with(snapshot(challenge_play_perfect(1)), "challenge-state 1 9 1650 3 9 2 0")
expect restore(snapshot(challenge_play_perfect(1))).gmode == 2 and restore(snapshot(challenge_play_perfect(1))).score == 1650
expect restore(snapshot(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)))).score == 100
expect !update(init(0), 1, "answer Z Z Z").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect normalize_notes("C, Eb G") == "cebg" and normalize_notes("F# A C# E") == "f#ac#e"
expect snapshot(example(init(0))) == "chord C" and restore("chord C") == example(init(0))
expect restore(snapshot(update(update(update(init(0), 1, "challenge 1"), 1, "chord C"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)))).kind == 1
