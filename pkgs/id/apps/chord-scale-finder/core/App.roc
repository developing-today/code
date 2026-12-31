import kit.Commands
import kit.Panel
import primitives.OptionalCap
import primitives.Cohort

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
## `gmode` is 0 before a challenge, 1 running, 2 won, 3 lost and 4 quit
## (quit is kept apart from a loss so quitting cannot farm an easier tier).
## `tier` is the difficulty tier 0..4 (2 is standard); `attempt` salts the
## questions so a restart never re-deals a memorised board.
Model : { kind : U64, letter : U64, acc : I64, item : U64, message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : Str, prompt : Str, hinted : Bool, hint_debt : U64, tier : U64, attempt : U64 }

title = "Guitar Chord & Scale Finder"
app_id = "chord-scale-finder"
help = "Try chord C, chord F#m7, chord Bb maj7, scale A minor or scale D dorian. Or play the arcade challenge: challenge starts a seeded 9-round quiz. GOAL: reach the tier goal (1200 points on the standard tier) in 9 rounds. DANGER: a wrong answer costs one of 3 lives and hint costs 25 points. answer <notes> (or guess) answers, next skips a round, quit ends it without easing the tier, restart retries the seed with fresh questions once it ends; winning escalates the next game a tier, losing eases it. Lookups and reset pause during a round."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |model| Panel.records(panel(model))

## The host seed is the pending challenge seed (0 means "use 1"), folded
## into the 1..100000000 range challenge seeds and snapshots accept.
normalize_seed : U64 -> U64
normalize_seed = |seed| if seed == 0 { 0 } else { (seed - 1) % 100000000 + 1 }

next_seed : U64 -> U64
next_seed = |seed| if seed >= 100000000 { 1 } else { seed + 1 }

init : U64 -> Model
init = |seed| { kind: 0, letter: 0, acc: 0, item: 0, message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: normalize_seed(seed), target: "", prompt: "", hinted: Bool.False, hint_debt: 0, tier: 2, attempt: 0 }

## Junk is a loud ERROR with zero state change, including the empty,
## multiline and over-long inputs dispatch would otherwise reject quietly.
## reset/help/example are routed to apply ourselves: dispatch intercepting
## exact lowercase reset would bypass the mid-round reset refusal (and
## refund lives and hint debt), and its help/example ignore extra words.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = words_of(raw)
    first = lower(Commands.arg(words, 0))
    if List.is_empty(words) {
        fail_msg(model, "Type a command, like chord C, scale A minor or challenge.")
    } else if Str.contains(raw, "\n") or Str.contains(raw, "\r") or List.len(Str.to_utf8(raw)) > 200 {
        fail_msg(model, "Use one command of at most 200 bytes.")
    } else if first == "reset" or first == "help" or first == "example" {
        apply(model, words)
    } else {
        Commands.dispatch(model, raw, 200, "Chord qualities: ${quality_names}. Scales: ${scale_names}. ${help}", { reset: init, example, apply })
    }
}

words_of : Str -> List(Str)
words_of = |raw| List.keep_if(List.join(List.map(Str.split_on(raw, " "), |part| Str.split_on(part, "\t"))), |word| word != "")

## Reset clears the lookup but keeps the seed, tier and attempt lineage,
## so it cannot clear an escalation or re-deal a memorised board.
reset_model : Model -> Model
reset_model = |model| { ..init(model.seed), tier: model.tier, attempt: if model.gmode == 0 { model.attempt } else { next_attempt(model.attempt) } }

## The example is a lookup, so it pauses mid-round like chord/scale:
## showing a spelled chord during a round would leak answers.
example : Model -> Model
example = |model| if model.gmode == 1 { fail_msg(model, "Lookups pause during a challenge round — answer, hint, next or quit first.") } else { apply(model, ["chord", "C"]) }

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
    # update routes reset/help/example here directly (any case), so
    # their arity and the mid-round pauses are enforced in one place.
    if command == "reset" {
        if List.len(words) != 1 {
            fail_msg(model, "Use reset with no arguments.")
        } else if model.gmode == 1 {
            fail_msg(model, "Reset pauses during a challenge round — it would refund lives and hint debt. Answer, hint, next or quit first.")
        } else {
            reset_model(model)
        }
    } else if command == "help" {
        if List.len(words) == 1 { { ..model, ok: Bool.True, message: help } } else { fail_msg(model, "Use help with no arguments.") }
    } else if command == "example" {
        if List.len(words) == 1 { example(model) } else { fail_msg(model, "Use example with no arguments.") }
    } else if command == "challenge" {
        challenge_cmd(model, words)
    } else if command == "answer" or command == "guess" {
        answer_cmd(model, words)
    } else if command == "hint" {
        if List.len(words) == 1 { hint_cmd(model) } else { fail_msg(model, "Use hint with no arguments.") }
    } else if command == "next" {
        if List.len(words) == 1 { next_cmd(model) } else { fail_msg(model, "Use next with no arguments.") }
    } else if command == "restart" {
        if List.len(words) == 1 { restart_cmd(model) } else { fail_msg(model, "Use restart with no arguments.") }
    } else if command == "quit" {
        if List.len(words) == 1 { quit_cmd(model) } else { fail_msg(model, "Use quit with no arguments.") }
    } else if command == "challenge-state" {
        # Snapshot state is restored by the host via restore, never typed:
        # accepting it here would let anyone forge score/lives/a win.
        fail_msg(model, "That snapshot is restored by the host, not typed as a command.")
    } else if command == "chord" and List.len(words) >= 2 {
        if model.gmode == 1 {
            fail_msg(model, "Lookups pause during a challenge round — answer, hint, next or quit first.")
        } else {
            parsed = parse_root(Str.join_with(List.drop_first(words, 1), ""))
            index = quality_index(parsed.rest)
            if !parsed.ok {
                fail_msg(model, "Start the chord with a root from A to G, with # or b if you like, such as chord F#m7.")
            } else if index >= List.len(qualities) {
                fail_msg(model, "${parsed.rest} is not a chord quality here. Try one of: ${quality_names}.")
            } else {
                settle({ ..model, kind: 1, letter: parsed.letter, acc: parsed.acc, item: index })
            }
        }
    } else if command == "scale" and List.len(words) >= 2 {
        if model.gmode == 1 {
            fail_msg(model, "Lookups pause during a challenge round — answer, hint, next or quit first.")
        } else {
            parsed = parse_root(Commands.arg(words, 1))
            mode = if List.len(words) > 2 { lower(Str.join_with(List.drop_first(words, 2), "-")) } else { "major" }
            index = scale_index(mode)
            if !parsed.ok or parsed.rest != "" {
                fail_msg(model, "Give the scale a root from A to G, with # or b if you like, such as scale Bb major.")
            } else if index >= List.len(scales) {
                fail_msg(model, "That scale is not in this finder. Try one of: ${scale_names}.")
            } else {
                settle({ ..model, kind: 2, letter: parsed.letter, acc: parsed.acc, item: index })
            }
        }
    } else {
        fail_msg(model, "Unknown command. ${help}")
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
degree_label = |note| "${acc_text(note.semis - natural_semis(note.degree))}${note.degree.to_str()}"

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
## Every failure is a loud ERROR and changes nothing but ok/message.
fail_msg = |model, text| { ..model, ok: Bool.False, message: "ERROR: ${text}" }

## Questions name a chord or scale and ask for its spelled notes, taken
## from the same tone tables chord/scale use: level 1 major/minor triads
## on natural roots, level 2 seventh and altered triads with accidentals,
## level 3 scales. Target is the note list, e.g. "F# A C# E".
challenge_question : U64, U64, U64 -> { prompt : Str, target : Str }
challenge_question = |seed, round_no, attempt| {
    level = challenge_level(round_no)
    letter = challenge_pick(seed, attempt, round_no, 0, 7)
    if level == 3 {
        item = List.get([0, 1, 2, 5, 7, 10], challenge_pick(seed, attempt, round_no, 1, 6)) ?? 0
        scale = scale_at(item)
        root = { letter, acc: 0 }
        notes = Str.join_with(List.map(scale.tones, |t| spelled(spell(root, t.degree, t.semis))), " ")
        { prompt: "Name the notes of ${note_name(letter, 0)} ${scale.name} — answer like answer C D E F G A B.", target: notes }
    } else {
        acc = if level == 1 { 0 } else { challenge_pick(seed, attempt, round_no, 2, 3).to_i64_wrap() - 1 }
        item = if level == 1 { challenge_pick(seed, attempt, round_no, 1, 2) } else { List.get([6, 7, 8, 2, 3, 5], challenge_pick(seed, attempt, round_no, 1, 6)) ?? 6 }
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

## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels.
## Difficulty tiers 0..4 (2 standard: goal 1200, 3 lives; perfect play
## scores 1650, and even the easiest goal 900 cannot be reached by
## skipping to the level-3 rounds, which bank only 630). Winning
## escalates the next game a tier (higher goal, fewer lives at the
## top), losing eases it, quitting keeps it. Correct answers pay
## 50 + 50/level plus a streak bonus; hint costs 25 points once per
## round (any unpaid part is owed from the next correct answer);
## next skips a round without revealing it (or, after the end, starts
## the next seed at the adjusted tier); restart retries the seed with
## fresh questions once the game has ended.
challenge_rounds : U64
challenge_rounds = 9

## The standard tier's goal; other tiers scale around it.
challenge_goal : U64
challenge_goal = 1200

tier_goal : U64 -> U64
tier_goal = |tier| challenge_goal - 300 + tier * 150

tier_lives : U64 -> U64
tier_lives = |tier| match tier {
    0 => 5
    1 => 4
    4 => 2
    _ => 3
}

tier_name : U64 -> Str
tier_name = |tier| List.get(["easy", "relaxed", "standard", "hard", "expert"], tier) ?? "standard"

## The tier the next game deals at after this outcome: a win escalates,
## a loss eases, a quit (or no game) keeps the tier.
tier_after : U64, U64 -> U64
tier_after = |gmode, tier| if gmode == 2 {
    if tier >= 4 { 4 } else { tier + 1 }
} else if gmode == 3 {
    if tier == 0 { 0 } else { tier - 1 }
} else {
    tier
}

next_attempt : U64 -> U64
next_attempt = |attempt| if attempt >= 1000000 { 0 } else { attempt + 1 }

tier_note : U64, U64 -> Str
tier_note = |gmode, tier| {
    adjusted = tier_after(gmode, tier)
    if gmode == 2 and adjusted > tier {
        " Next game escalates to tier ${tier_name(adjusted)} (goal ${tier_goal(adjusted).to_str()})."
    } else if gmode == 3 and adjusted < tier {
        " Next game eases to tier ${tier_name(adjusted)} (goal ${tier_goal(adjusted).to_str()})."
    } else if gmode == 4 {
        " Quitting keeps tier ${tier_name(tier)} for the next game."
    } else {
        ""
    }
}

streak_bonus : U64 -> U64
streak_bonus = |streak| if streak > 5 { 50 } else { streak * 10 }

round_points : U64, U64 -> U64
round_points = |round_no, streak| 50 + challenge_level(round_no) * 50 + streak_bonus(streak)

## Most points still winnable from a round, answering every round.
max_from : U64, U64 -> U64
max_from = |round_no, streak| if round_no > challenge_rounds { 0 } else { round_points(round_no, streak) + max_from(round_no + 1, streak + 1) }

grade_at : U64, U64 -> Str
grade_at = |score, tier| {
    goal = tier_goal(tier)
    if score >= 1650 or score >= goal + 300 { "S" } else if score >= goal { "A" } else if score * 4 >= goal * 3 { "B" } else if score * 2 >= goal { "C" } else if score * 4 >= goal { "D" } else { "F" }
}

grade_for : U64 -> Str
grade_for = |score| grade_at(score, 2)

challenge_level : U64 -> U64
challenge_level = |round_no| if round_no <= 3 { 1 } else if round_no <= 6 { 2 } else { 3 }

## Deterministic LCG kept under 2^31 so the multiply never overflows U64.
challenge_rng_steps : U64, U64 -> U64
challenge_rng_steps = |value, steps| if steps == 0 { value } else { challenge_rng_steps((value * 1103515245 + 12345) % 2147483648, steps - 1) }

## The full seed feeds the mix (seed <= 100000000, so the product stays
## far under U64 overflow); folding seed % 1000003 first made seeds
## 1000003 apart deal identical games. Seeds under 1000003 are unchanged.
## Attempt 0 deals exactly the boards earlier versions dealt; later
## attempts salt the mix so restart/reset cannot re-deal seen questions.
challenge_pick : U64, U64, U64, U64, U64 -> U64
challenge_pick = |seed, attempt, round_no, salt, span| challenge_rng_steps((seed * 1000003 + attempt * 104729 + round_no * 97 + 12345) % 2147483648, salt + 1) % span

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

## Challenge status under any normal result, plus the declared Buttons
## row hosts render as default controls / auto text box / Quake terminal
## keys. Buttons are state-aware and verbatim: every entry is an exact
## accepted command in that state, and no dead buttons are shown (answer
## needs notes, so it is named in the prompt, not as a button; reset is
## refused mid-round, so it is only offered outside one).
game_lines : Model -> List(Str)
game_lines = |model| {
    if model.gmode == 0 {
        ["Buttons: challenge | example | reset | help"]
    } else {
        buttons = if model.gmode == 1 { "Buttons: hint | next | quit | help" } else { "Buttons: next | restart | example | reset | help" }
        status = "GOAL: ${tier_goal(model.tier).to_str()} points (tier ${tier_name(model.tier)})  Score: ${model.score.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()} (grade ${grade_at(model.score, model.tier)})."
        } else if model.gmode == 4 {
            "Quit — no win. Final score ${model.score.to_str()} (grade ${grade_at(model.score, model.tier)})."
        } else {
            "Game over. Final score ${model.score.to_str()} (grade ${grade_at(model.score, model.tier)})."
        }
        base = if model.gmode == 1 {
            [status, headline, "DANGER: a wrong answer costs a life; hint costs 25 points."]
        } else {
            [status, headline]
        }
        life_warned = if model.gmode == 1 and model.lives == 1 { List.append(base, "⚠ Danger: 1 life left!") } else { base }
        warned = if model.gmode == 1 and model.score + max_from(model.round_no, model.streak) < tier_goal(model.tier) + model.hint_debt {
            List.append(life_warned, "⚠ Danger: the goal is out of reach — play for the grade!")
        } else {
            life_warned
        }
        List.append(warned, buttons)
    }
}

## Mid-round the previous lookup is hidden (it could spell the answer);
## it is preserved in the model and reappears when the game ends.
view_lines : Model -> List(Str)
view_lines = |model| if model.gmode == 1 { game_lines(model) } else { List.concat(lines(model), game_lines(model)) }

start_challenge : Model, U64, U64, U64 -> Model
start_challenge = |model, seed, tier, attempt| {
    question = challenge_question(seed, 1, attempt)
    { ..model, gmode: 1, score: 0, lives: tier_lives(tier), streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, hint_debt: 0, tier, attempt, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()}, tier ${tier_name(tier)})! GOAL: ${tier_goal(tier).to_str()} points in ${challenge_rounds.to_str()} rounds. DANGER: ${tier_lives(tier).to_str()} lives — a wrong answer costs one. ${question.prompt} Hint costs 25 points, next skips a round." }
}

no_game_msg : Model -> Str
no_game_msg = |model| if model.gmode == 0 { "No challenge is running. Type challenge to start one." } else { "That challenge has ended. Type restart to retry seed ${model.seed.to_str()} with fresh questions, or next for a new seed." }

## The tier carries across games: after a win the next game escalates
## and after a loss it eases, even when the player names the seed, so
## choosing a seed cannot dodge the adjustment. Naming the seed just
## played re-deals it at the next attempt, never the memorised board.
challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if model.gmode == 1 {
        fail_msg(model, "A challenge is already running — answer, next or quit first; restart unlocks when it ends.")
    } else if List.len(words) == 1 {
        # Before any game the pending (host/init) seed deals; after a
        # game, challenge deals the next seed, like next.
        if model.gmode == 0 {
            start_challenge(model, if model.seed == 0 { 1 } else { model.seed }, model.tier, model.attempt)
        } else {
            start_challenge(model, next_seed(model.seed), tier_after(model.gmode, model.tier), 0)
        }
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            attempt = if seed == model.seed and model.gmode != 0 {
                next_attempt(model.attempt)
            } else if seed == model.seed {
                model.attempt
            } else {
                0
            }
            start_challenge(model, seed, tier_after(model.gmode, model.tier), attempt)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= tier_goal(model.tier)
    gmode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    { ..model, gmode, target: "", prompt: "", ok: Bool.True, message: "${prefix} ${verdict} Final score ${model.score.to_str()} / goal ${tier_goal(model.tier).to_str()} (grade ${grade_at(model.score, model.tier)}).${tier_note(gmode, model.tier)} Type restart to retry seed ${model.seed.to_str()} with fresh questions, or next for a new seed." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no, model.attempt)
        level_note = if challenge_level(round_no) > challenge_level(model.round_no) { " Level up!" } else { "" }
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix}${level_note} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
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
        fail_msg(model, no_game_msg(model))
    } else {
        verdict = check_answer(model, answer_text_of(words))
        if verdict == 0 {
            fail_msg(model, "Name the notes like answer C E G.")
        } else if verdict == 1 {
            points = round_points(model.round_no, model.streak)
            paid = if model.hint_debt < points { model.hint_debt } else { points }
            net = points - paid
            scored = { ..model, score: model.score + net, streak: model.streak + 1, hint_debt: model.hint_debt - paid }
            note = if paid == 0 {
                "Correct! +${net.to_str()} points (score ${scored.score.to_str()})."
            } else {
                "Correct! +${net.to_str()} points (${points.to_str()} - ${paid.to_str()} hint debt, score ${scored.score.to_str()})."
            }
            advance_challenge(scored, note)
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: "", prompt: "", ok: Bool.False, message: "ERROR: Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${tier_goal(model.tier).to_str()} (grade ${grade_at(model.score, model.tier)}).${tier_note(3, model.tier)} Type restart to retry with fresh questions, or next for a new seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

## A hint always costs the full 25: what the score cannot pay now is
## owed from the next correct answer, and the debt survives skips, so
## hinting at score 0 (round 1) is never free and never refunded.
hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.gmode != 1 {
        fail_msg(model, no_game_msg(model))
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already taken:") }
    } else {
        paid_now = if model.score < 25 { model.score } else { 25 }
        score = model.score - paid_now
        owed = 25 - paid_now
        charged = { ..model, score, hinted: Bool.True, hint_debt: model.hint_debt + owed }
        note = if owed == 0 {
            "Hint (-25 points, score ${score.to_str()}):"
        } else {
            "Hint (-25 points, score ${score.to_str()}, ${charged.hint_debt.to_str()} owed from your next correct answer):"
        }
        { ..charged, ok: Bool.True, message: hint_text(charged, note) }
    }
}

## Skipping never reveals the answer: reveal-on-skip plus restart on
## the same seed was a memorize-and-farm loop.
next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped.")
    } else if model.gmode >= 2 {
        start_challenge(model, next_seed(model.seed), tier_after(model.gmode, model.tier), 0)
    } else {
        fail_msg(model, no_game_msg(model))
    }
}

## Restart is a post-game retry, not a mid-game undo: during play it
## would refund lives, score and hint costs on demand. It retries the
## seed at the next attempt, so quitting, looking every prompt up in
## the finder and restarting cannot replay a memorised board. A win
## still escalates; a loss eases only on the next seed, so the retry
## is never both memorised and eased.
restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.gmode == 1 {
        fail_msg(model, "A challenge is already running — answer, next or quit first; restart unlocks when it ends.")
    } else if model.gmode == 0 {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed }, model.tier, model.attempt)
    } else {
        tier = if model.gmode == 2 { tier_after(2, model.tier) } else { model.tier }
        start_challenge(model, model.seed, tier, next_attempt(model.attempt))
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.gmode != 1 {
        fail_msg(model, no_game_msg(model))
    } else {
        { ..model, gmode: 4, target: "", prompt: "", ok: Bool.True, message: "Quit — no win. Final score ${model.score.to_str()} / goal ${tier_goal(model.tier).to_str()} (grade ${grade_at(model.score, model.tier)}).${tier_note(4, model.tier)} Type restart to retry seed ${model.seed.to_str()} with fresh questions, or next for a new seed." }
    }
}

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+attempt+round_no, never stored. The hint
## field packs hint state as hint_debt * 2 + hinted, so snapshots from
## before hint debt existed (0 or 1) decode exactly as before; a final
## numeric field packs attempt * 5 + tier, and snapshots without it
## decode as attempt 0 on the standard tier (an old quit, recorded as
## gmode 3 with lives left before round 9, restores as a quit). Only
## reachable states validate: score is capped by what perfect play
## could have banked before that round (1650 only for a game that
## finished round 9 alive), scores are multiples of 5, lives fit the
## tier, a new-format win must reach its tier goal, a finished loss
## must miss it, and hint debt only exists at score 0. A pre-goal-change
## win (score under today's 1200) still restores as a win.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hint_code = parse_nat(Commands.arg(words, 7))
    tier_code = parse_nat(Commands.arg(words, 8))
    new_format = tier_code <= 5000004
    tier = if new_format { tier_code % 5 } else { 2 }
    attempt = if new_format { tier_code / 5 } else { 0 }
    legacy_start = if new_format { 9 } else { 8 }
    legacy = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < legacy_start {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    capped_round = if round_no >= 1 and round_no <= challenge_rounds { round_no } else { 1 }
    finished_alive = capped_round == challenge_rounds and (gmode == 2 or (gmode == 3 and lives > 0))
    score_cap = if finished_alive { 1650 } else { 1650 - max_from(capped_round, capped_round - 1) }
    arity = List.len(words)
    valid = ((new_format and (arity == 9 or arity == 11 or arity == 12)) or (!new_format and (arity == 8 or arity == 10 or arity == 11)))
        and seed >= 1 and seed <= 100000000
        and round_no >= 1 and round_no <= challenge_rounds
        and score <= score_cap and score % 5 == 0
        and lives <= tier_lives(tier) and streak <= challenge_rounds
        and gmode >= 1 and gmode <= 4 and (new_format or gmode <= 3)
        and hint_code <= 451 and (hint_code < 2 or score == 0)
        and (gmode != 1 or (lives >= 1 and streak < round_no))
        and (gmode != 2 or (round_no == challenge_rounds and lives >= 1 and (!new_format or score >= tier_goal(tier))))
        and (gmode != 3 or lives > 0 or streak == 0)
        and (gmode != 3 or round_no == challenge_rounds or lives == 0 or !new_format)
        and (gmode != 3 or round_no != challenge_rounds or lives == 0 or score < tier_goal(tier))
        and (gmode != 4 or (lives >= 1 and streak < round_no))
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            restored_gmode = if !new_format and gmode == 3 and round_no < challenge_rounds and lives > 0 { 4 } else { gmode }
            question = challenge_question(seed, round_no, attempt)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { "" }
            message = if gmode == 1 {
                "Challenge restored (tier ${tier_name(tier)}, goal ${tier_goal(tier).to_str()}). ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points (grade ${grade_at(score, tier)})! Type restart or next."
            } else if restored_gmode == 4 {
                "Challenge restored: quit with ${score.to_str()} points (grade ${grade_at(score, tier)}). Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points (grade ${grade_at(score, tier)}). Type restart or next."
            }
            { ..base, gmode: restored_gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hint_code % 2 == 1, hint_debt: hint_code / 2, tier, attempt, ok: Bool.True, message }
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
        hint_code = model.hint_debt * 2 + (if model.hinted { 1 } else { 0 })
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hint_code.to_str()} ${(model.attempt * 5 + model.tier).to_str()}"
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
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: hint | next | quit | help") and Str.contains(view(update(init(0), 1, "challenge 1")), "DANGER: a wrong answer costs a life")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "GOAL: 1200 points (tier standard)  Score: 0  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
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
expect snapshot(challenge_play_perfect(1)) == "challenge-state 1 9 1650 3 9 2 0 2"
expect restore(snapshot(challenge_play_perfect(1))).gmode == 2 and restore(snapshot(challenge_play_perfect(1))).score == 1650
expect restore(snapshot(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)))).score == 100
expect !update(init(0), 1, "answer Z Z Z").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect normalize_notes("C, Eb G") == "cebg" and normalize_notes("F# A C# E") == "f#ac#e"
expect snapshot(example(init(0))) == "chord C" and restore("chord C") == example(init(0))
expect restore(snapshot(update(update(init(0), 1, "chord C"), 1, "challenge 1"))).kind == 1

## Arcade hardening: no oracle lookups mid-round, no mid-game restart or
## re-deal, hint debt, state-aware buttons, seed handling, snapshot
## forgery resistance, and a goal skipping cannot farm.
expect init(42).seed == 42 and update(init(42), 1, "challenge").seed == 42 and init(100000001).seed == 1
expect update(restore("challenge-state 100000000 9 1650 3 9 2 0"), 1, "next").seed == 1
expect challenge_question(1, 1, 0).prompt != challenge_question(1000004, 1, 0).prompt and challenge_question(1, 1, 0).prompt != challenge_question(1, 1, 1).prompt
expect max_from(1, 0) == 1650 and grade_for(1650) == "S" and grade_for(1200) == "A" and grade_for(1199) == "B" and grade_for(600) == "C" and grade_for(300) == "D" and grade_for(299) == "F" and grade_for(0) == "F"
expect Str.contains(view(init(0)), "Buttons: challenge | example | reset | help") and !Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: challenge") and !Str.contains(view(update(init(0), 1, "challenge 1")), "| reset")
expect Str.contains(view(challenge_play_perfect(1)), "Buttons: next | restart | example | reset | help")
expect !update(update(init(0), 1, "challenge 1"), 1, "chord C").ok and update(update(init(0), 1, "challenge 1"), 1, "chord C").kind == 0
expect !update(update(init(0), 1, "challenge 1"), 1, "scale C major").ok and !update(update(init(0), 1, "challenge 1"), 1, "Example").ok
expect !Str.contains(view(update(update(init(0), 1, "chord C"), 1, "challenge 1")), "C major triad")
expect Str.contains(view(update(update(update(init(0), 1, "chord C"), 1, "challenge 1"), 1, "quit")), "C major triad")
expect update(update(update(init(0), 1, "challenge 1"), 1, "hint"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)).score == 75
expect update(update(init(0), 1, "challenge 1"), 1, "hint").hint_debt == 25
expect {
    skipped = update(update(update(init(0), 1, "challenge 1"), 1, "hint"), 1, "next")
    answered = update(skipped, 1, "answer ${skipped.target}")
    skipped.hint_debt == 25 and !skipped.hinted and answered.score == 75 and answered.hint_debt == 0
}
expect snapshot(update(update(init(0), 1, "challenge 1"), 1, "hint")) == "challenge-state 1 1 0 3 0 1 51 2"
expect restore("challenge-state 1 1 0 3 0 1 51").hint_debt == 25 and restore("challenge-state 1 1 0 3 0 1 51").hinted
expect {
    hurt = update(update(init(0), 1, "challenge 1"), 1, "answer Z Z Z")
    !update(hurt, 1, "restart").ok and update(hurt, 1, "restart").lives == 2 and !update(hurt, 1, "challenge").ok and !update(hurt, 1, "challenge 99").ok and update(hurt, 1, "challenge 99").seed == 1
}
expect {
    quit = update(update(init(0), 1, "challenge 1"), 1, "quit")
    quit.ok and quit.gmode == 4 and !update(quit, 1, "answer C E G").ok and !update(quit, 1, "hint").ok and update(quit, 1, "next").seed == 2 and restore(snapshot(quit)).gmode == 4 and update(quit, 1, "next").tier == 2
}
expect !Str.contains(update(update(init(0), 1, "challenge 1"), 1, "next").message, "answer was")
expect {
    skipped = List.fold([1, 2, 3, 4, 5, 6], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next"))
    finished = List.fold([1, 2, 3], skipped, |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))
    finished.gmode == 3 and finished.score == 630 and Str.contains(view(skipped), "goal is out of reach")
}
expect Str.contains(challenge_play_perfect(1).message, "grade S")
expect Str.contains(List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).message, "grade F")
expect Str.contains(List.fold([1, 2, 3], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).message, "Level up!")
expect !update(update(init(0), 1, "challenge 1"), 1, "challenge-state 1 9 1650 3 9 2 0").ok
expect update(update(init(0), 1, "challenge 1"), 1, "challenge-state 1 9 1650 3 9 2 0").score == 0
expect restore("challenge-state 1 1 1650 3 0 2 0") == init(0) and restore("challenge-state 1 2 101 3 1 1 0") == init(0)
expect restore("challenge-state 1 1 0 0 0 1 0") == init(0) and restore("challenge-state 1 2 100 3 2 1 0") == init(0)
expect restore("challenge-state 1 1 0 3 0 1 999") == init(0) and restore("challenge-state 1 1 0 3 0 1 0 junk") == init(0)
expect restore("challenge-state 1 9 700 3 9 2 0").gmode == 2 and restore("challenge-state 1 9 700 3 9 2 0").score == 700
expect restore("challenge-state 1 2 100 3 1 1 1 chord C").hinted and restore("challenge-state 1 2 100 3 1 1 1 chord C").hint_debt == 0 and restore("challenge-state 1 2 100 3 1 1 1 chord C").kind == 1
expect update(update(init(0), 1, "challenge 1"), 1, "HINT").hinted and !update(update(init(0), 1, "challenge 1"), 1, "Hint please").ok
expect !update(update(init(0), 1, "challenge 1"), 1, "Hint please").hinted and update(update(init(0), 1, "challenge 1"), 1, "NEXT").round_no == 2
expect !update(update(init(0), 1, "challenge 1"), 1, "Quit now").ok and update(update(init(0), 1, "challenge 1"), 1, "Quit now").gmode == 1
expect update(init(0), 1, "Help").ok and !update(init(0), 1, "Help me").ok and update(init(0), 1, "Example").kind == 1
expect !update(update(init(42), 1, "challenge"), 1, "Reset").ok and update(update(init(42), 1, "challenge"), 1, "Reset").gmode == 1 and !update(update(init(42), 1, "challenge"), 1, "reset").ok and update(update(init(42), 1, "challenge"), 1, "reset").lives == 3
expect !update(update(init(0), 1, "challenge 1"), 1, "Reset now").ok and update(update(init(0), 1, "challenge 1"), 1, "Reset now").gmode == 1
expect update(challenge_play_perfect(1), 1, "challenge").seed == 2 and update(challenge_play_perfect(1), 1, "chord C").kind == 1

## Tier flow: a win escalates and a loss eases (played to completion at
## the new tier), a quit keeps the tier, restart re-deals fresh
## questions, junk is a loud ERROR with zero state change, and forged
## new-format snapshots do not validate.
expect {
    escalated = update(challenge_play_perfect(1), 1, "next")
    finished = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], escalated, |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))
    escalated.tier == 3 and escalated.seed == 2 and Str.contains(escalated.message, "GOAL: 1350")
        and finished.gmode == 2 and finished.tier == 3 and finished.score == 1650
        and update(challenge_play_perfect(1), 1, "challenge 99").tier == 3
        and update(challenge_play_perfect(1), 1, "restart").tier == 3
        and update(challenge_play_perfect(1), 1, "restart").attempt == 1
}
expect {
    lost = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next"))
    eased = update(lost, 1, "next")
    dead = List.fold([1, 2, 3, 4], eased, |model, _round| update(model, 1, "answer Z Z Z"))
    lost.gmode == 3 and eased.tier == 1 and eased.lives == 4 and Str.contains(eased.message, "GOAL: 1050")
        and dead.gmode == 3 and dead.lives == 0 and dead.tier == 1
        and update(lost, 1, "restart").tier == 2 and update(lost, 1, "restart").attempt == 1
}
expect {
    quit = update(update(init(0), 1, "challenge 1"), 1, "quit")
    retried = update(quit, 1, "restart")
    quit.gmode == 4 and update(quit, 1, "next").tier == 2
        and retried.tier == 2 and retried.attempt == 1
        and retried.prompt != update(init(0), 1, "challenge 1").prompt
        and update(quit, 1, "challenge 1").attempt == 1
        and restore("challenge-state 1 1 0 3 0 3 0").gmode == 4
}
expect {
    running = update(update(init(0), 1, "challenge 1"), 1, "hint")
    junk = update(running, 1, "frobnicate the lot")
    empty = update(running, 1, "")
    long = update(running, 1, Str.repeat("x", 201))
    !junk.ok and Str.contains(junk.message, "ERROR:") and junk.score == running.score
        and junk.lives == running.lives and junk.round_no == running.round_no
        and junk.target == running.target and junk.hint_debt == running.hint_debt
        and !empty.ok and Str.contains(empty.message, "ERROR:") and empty.target == running.target
        and !long.ok and Str.contains(long.message, "ERROR:") and long.target == running.target
        and !update(running, 1, "reset now").ok and update(running, 1, "reset now").gmode == 1
}
expect restore("challenge-state 1 9 700 3 9 2 0 2") == init(0)
expect restore("challenge-state 1 9 1650 3 9 4 0 2") == init(0)
expect restore("challenge-state 1 9 1200 3 9 3 0 2") == init(0)
expect restore(snapshot(update(challenge_play_perfect(1), 1, "next"))).tier == 3
expect update(init(0), 1, "reset").gmode == 0 and update(update(init(0), 1, "chord C"), 1, "reset").kind == 0
