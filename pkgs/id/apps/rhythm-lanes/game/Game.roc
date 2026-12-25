import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng

# Rhythm Lanes: notes fall down four lanes on a fixed beat grid.
#
# The chart comes from the seed: after a four-beat lead-in, each of 48
# beats (8 ticks apart) holds a note in one of four lanes or a rest. Tap
# a lane with d, f, j or k (or 1 to 4) when its note reaches the line. A
# tap within one tick of the beat is perfect (300), within three is good
# (100), and a note that passes the line by more than three ticks is a
# miss that breaks the combo. Each combo step adds a tenth to the points,
# up to four times. Judging uses the tick count alone, never the wall
# clock, so the same seed and the same taps on the same ticks always give
# the same score.

Note : { lane : U64, at : U64 }

## `marks` holds one judgement per note: 0 waiting, 1 perfect, 2 good,
## 3 miss.
Model : {
    seed : U64,
    ticks : U64,
    notes : List(Note),
    marks : List(U64),
    score : U64,
    combo : U64,
    best : U64,
    last : Str,
    outcome : Str,
}

Game := {}.{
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
}

lead_in : U64
lead_in = 4

beat_ticks : U64
beat_ticks = 8

beats : U64
beats = 48

## How many ticks either side of the beat still count.
window : U64
window = 3

perfect_window : U64
perfect_window = 1

## Notes show this many ticks before they reach the line, two per row.
rows : U64
rows = 16

max_steps : U64
max_steps = 1000

lane_keys : List(Str)
lane_keys = ["d", "f", "j", "k"]

## Park-Miller MINSTD with rejection, so every index is equally likely.
sample : U64, U64 -> { rng : U64, index : U64 }
sample = |rng, range| {
    drawn = Rng.park_miller_draw(rng, range) ?? { state: rng, index: 0 }
    { rng: drawn.state, index: drawn.index }
}

## Each beat is a note in lane 0 to 3, or a rest (two chances in six).
chart : U64 -> List(Note)
chart = |seed| {
    built = List.fold(RocList.indices(beats), { rng: seed % 2147483646 + 1, notes: [] }, |acc, b| {
        drawn = sample(acc.rng, 6)
        notes = if drawn.index < 4 { List.append(acc.notes, { lane: drawn.index, at: (b + lead_in) * beat_ticks }) } else { acc.notes }
        { rng: drawn.rng, notes }
    })
    built.notes
}

init : U64 -> Model
init = |seed| {
    notes = chart(seed)
    { seed, ticks: 0, notes, marks: List.repeat(0, List.len(notes)), score: 0, combo: 0, best: 0, last: "", outcome: "" }
}

over : Model -> Bool
over = |model| List.all(model.marks, |m| m != 0)

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    lane = lane_of(trimmed)
    if trimmed == "reset" {
        { ..init(model.seed), outcome: "reset" }
    } else if lane < 4 {
        tap(model, lane)
    } else if trimmed == "tick" {
        advance(model, 1)
    } else if Str.starts_with(trimmed, "step ") {
        count = digits(List.drop_first(Str.to_utf8(trimmed), 5), 7)
        if count.ok and count.value >= 1 and count.value <= max_steps {
            advance(model, count.value)
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "Tick" {
                    advance(model, 1)
                } else {
                    { ..model, outcome: "refused" }
                }

            Err(_) => { ..model, outcome: "refused" }
        }
    }
}

## d f j k, 1 2 3 4 or "tap N" pick a lane; anything else gives 4.
lane_of : Str -> U64
lane_of = |text| {
    keyed = List.fold(RocList.indices(4), 4, |acc, i| if acc == 4 and List.get(lane_keys, i) == Ok(text) { i } else { acc })
    if keyed < 4 {
        keyed
    } else if text == "1" or text == "tap 1" {
        0
    } else if text == "2" or text == "tap 2" {
        1
    } else if text == "3" or text == "tap 3" {
        2
    } else if text == "4" or text == "tap 4" {
        3
    } else {
        4
    }
}

advance : Model, U64 -> Model
advance = |model, count| {
    ran = List.fold(RocList.indices(count), model, |m, _i| tick(m))
    { ..ran, outcome: if over(ran) { "done" } else { "ticked" } }
}

## The clock moves on; notes now more than `window` past the line miss.
tick : Model -> Model
tick = |model| {
    if over(model) {
        model
    } else {
        now = model.ticks + 1
        judged = List.fold(RocList.indices(List.len(model.notes)), { marks: model.marks, missed: Bool.False }, |acc, i| {
            note = List.get(model.notes, i) ?? { lane: 0, at: 0 }
            if (List.get(acc.marks, i) ?? 1) == 0 and note.at + window < now {
                { marks: List.set(acc.marks, i, 3) ?? acc.marks, missed: Bool.True }
            } else {
                acc
            }
        })
        { ..model, ticks: now, marks: judged.marks, combo: if judged.missed { 0 } else { model.combo }, last: if judged.missed { "miss" } else { model.last } }
    }
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

## Points for one hit: a tenth more per combo step, up to four times.
points : U64, U64 -> U64
points = |base, combo| base * (10 + (if combo > 30 { 30 } else { combo })) / 10

tap : Model, U64 -> Model
tap = |model, lane| {
    open = List.keep_if(RocList.indices(List.len(model.notes)), |i| {
        note = List.get(model.notes, i) ?? { lane: 9, at: 0 }
        (List.get(model.marks, i) ?? 1) == 0 and note.lane == lane and gap(note.at, model.ticks) <= window
    })
    match List.first(open) {
        # A stray tap breaks the combo, so mashing every lane cannot
        # farm hits: you have to tap the lane that is actually due.
        Err(_) => { ..model, combo: 0, last: "stray", outcome: "stray" }
        Ok(i) => {
            note = List.get(model.notes, i) ?? { lane, at: model.ticks }
            perfect = gap(note.at, model.ticks) <= perfect_window
            combo = model.combo + 1
            judged = if perfect { "perfect" } else if model.ticks < note.at { "early" } else { "late" }
            {
                ..model,
                marks: List.set(model.marks, i, if perfect { 1 } else { 2 }) ?? model.marks,
                score: model.score + points(if perfect { 300 } else { 100 }, model.combo),
                combo,
                best: if combo > model.best { combo } else { model.best },
                last: judged,
                outcome: judged,
            }
        }
    }
}

count_marks : Model, U64 -> U64
count_marks = |model, kind| List.len(List.keep_if(model.marks, |m| m == kind))

## Accuracy in whole percent: perfect is worth 3, good 1, miss 0.
accuracy : Model -> U64
accuracy = |model| {
    judged = List.len(model.marks) - count_marks(model, 0)
    if judged == 0 {
        100
    } else {
        (count_marks(model, 1) * 300 + count_marks(model, 2) * 100) / (judged * 3)
    }
}

grade : Model -> Str
grade = |model| {
    a = accuracy(model)
    if a >= 95 { "S" } else if a >= 85 { "A" } else if a >= 70 { "B" } else if a >= 50 { "C" } else { "D" }
}

## The note glyph for a lane at a row, or a blank.
cell : Model, U64, U64 -> Str
cell = |model, lane, row| {
    line = row + 1 == rows
    shown = List.any(RocList.indices(List.len(model.notes)), |i| {
        note = List.get(model.notes, i) ?? { lane: 9, at: 0 }
        if (List.get(model.marks, i) ?? 1) != 0 or note.lane != lane or note.at < model.ticks {
            Bool.False
        } else {
            ahead = note.at - model.ticks
            ahead / 2 < rows and rows - 1 - ahead / 2 == row
        }
    })
    if shown { if line { "=O=" } else { " o " } } else if line { "===" } else { "   " }
}

view : Model -> Str
view = |model| {
    header = "Rhythm Lanes  score ${model.score.to_str()}  combo ${model.combo.to_str()}  best ${model.best.to_str()}"
    field = List.map(RocList.indices(rows), |row| "|${Str.join_with(List.map(RocList.indices(4), |lane| cell(model, lane, row)), "|")}|")
    keys = "  D   F   J   K"
    tally = "perfect ${count_marks(model, 1).to_str()}  good ${count_marks(model, 2).to_str()}  miss ${count_marks(model, 3).to_str()}  notes ${List.len(model.notes).to_str()}"
    status = if over(model) {
        "Finished: grade ${grade(model)}, ${accuracy(model).to_str()}% accuracy"
    } else if model.last == "" {
        "Tap d f j k as notes reach the line"
    } else {
        "Last: ${model.last}"
    }
    Str.join_with(List.concat(List.concat([header], field), [keys, tally, status, "d f j k | tick | step 8 | reset"]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Notes fall on the host's tick clock, 20 ticks a second.
wants : Model -> Str
wants = |model| if over(model) { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: num(model.ticks) },
        { key: "score", value: num(model.score) },
        { key: "combo", value: num(model.combo) },
        { key: "best_combo", value: num(model.best) },
        { key: "notes", value: num(List.len(model.notes)) },
        { key: "perfect", value: num(count_marks(model, 1)) },
        { key: "good", value: num(count_marks(model, 2)) },
        { key: "miss", value: num(count_marks(model, 3)) },
        { key: "accuracy", value: num(accuracy(model)) },
        { key: "last", value: RocJson.String(model.last) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("rhythm-lanes") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: num(model.score) },
                { key: "outcome", value: RocJson.String(if over(model) { "grade_${grade(model)}" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("Rhythm Lanes ${model.score.to_str()} points, best combo ${model.best.to_str()}") },
            ]),
        },
    ]),
)

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the last judgement and the outcome, so
## the snapshot keeps both.
snapshot : Model -> Str
snapshot = |snap_model| Str.concat(snapshot_body(snap_model), Str.concat(outcome_marker, Str.concat(snap_model.outcome, Str.concat(last_marker, snap_model.last))))

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Str.split_on(snap_text, outcome_marker)
    snap_body = List.first(snap_parts) ?? ""
    if List.len(snap_parts) == 2 {
        snap_restored = restore_body(snap_body)
        snap_tail = Str.split_on(List.last(snap_parts) ?? "", last_marker)
        if snapshot_body(snap_restored) == snap_body and List.len(snap_tail) == 2 {
            { ..snap_restored, outcome: List.first(snap_tail) ?? "", last: List.last(snap_tail) ?? "" }
        } else if snapshot_body(snap_restored) == snap_body {
            { ..snap_restored, outcome: List.last(snap_parts) ?? "" }
        } else {
            snap_restored
        }
    } else {
        restore_body(snap_text)
    }
}

outcome_marker : Str
outcome_marker = "\n#outcome "

last_marker : Str
last_marker = "\n#last "

## The chart comes from the seed, so a snapshot holds the seed, the
## clock, the scores and one digit per note.
snapshot_body : Model -> Str
snapshot_body = |model| {
    marks = Str.join_with(List.map(model.marks, |m| m.to_str()), "")
    "rhythm-lanes v1 ${model.seed.to_str()} ${model.ticks.to_str()} ${model.score.to_str()} ${model.combo.to_str()} ${model.best.to_str()} ${marks}"
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(RocText.trim(text), " ")
    field = |i| digits(Str.to_utf8(List.get(words, i) ?? ""), 19)
    seed = field(2)
    ticks = field(3)
    score = field(4)
    combo = field(5)
    best = field(6)
    marks_text = Str.to_utf8(List.get(words, 7) ?? "")
    fresh = init(seed.value)
    marks = List.map(marks_text, |b| (b - 48).to_u64())
    sane_marks = List.all(marks_text, |b| b >= 48 and b <= 51) and List.len(marks) == List.len(fresh.notes)
    # Notes the clock has carried past the line must have been judged.
    consistent = List.all(RocList.indices(List.len(fresh.notes)), |i| {
        note = List.get(fresh.notes, i) ?? { lane: 0, at: 0 }
        mark = List.get(marks, i) ?? 0
        if note.at + window < ticks.value { mark != 0 } else { mark != 3 }
    })
    shape = List.len(words) == 8 and List.get(words, 0) == Ok("rhythm-lanes") and List.get(words, 1) == Ok("v1")
    numbers = seed.ok and ticks.ok and score.ok and combo.ok and best.ok and combo.value <= best.value
    if shape and numbers and sane_marks and consistent {
        hits = List.len(List.keep_if(marks, |m| m == 1 or m == 2))
        if best.value <= hits and score.value <= hits * 1200 {
            { ..fresh, ticks: ticks.value, marks, score: score.value, combo: combo.value, best: best.value }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

## ASCII digits only, one to `most` of them.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "rhythm-lanes attempted to encode an invalid JSON value"
    }

string_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_string(found) {
                Ok(text) => text
                Err(_) => ""
            }

        Err(_) => ""
    }

# --- tests -----------------------------------------------------------------
# Golden values come from an independent Python model of the same rules.

seed0 : Model
seed0 = init(0)

expect List.len(seed0.notes) == 26
expect List.take_first(seed0.notes, 5) == [{ lane: 0, at: 32 }, { lane: 0, at: 56 }, { lane: 0, at: 64 }, { lane: 0, at: 112 }, { lane: 2, at: 128 }]
expect List.len(init(42).notes) == 30 and List.take_first(init(42).notes, 3) == [{ lane: 0, at: 32 }, { lane: 2, at: 40 }, { lane: 1, at: 64 }]

## Taps every waiting note whose beat is `offset` ticks away (negative
## offsets tap late), then lets the clock run, for `length` ticks.
autoplay : Model, U64, (U64 -> I64), (U64 -> Bool) -> Model
autoplay = |model, length, offset, skip| List.fold(RocList.indices(length), model, |m, _t| {
    tapped = List.fold(RocList.indices(List.len(m.notes)), m, |acc, i| {
        note = List.get(acc.notes, i) ?? { lane: 0, at: 0 }
        due = note.at.to_i64_wrap() + offset(i)
        if (List.get(acc.marks, i) ?? 1) == 0 and !skip(i) and due == acc.ticks.to_i64_wrap() { tap(acc, note.lane) } else { acc }
    })
    tick(tapped)
})

perfect_run : Model
perfect_run = autoplay(seed0, 420, |_i| 0, |_i| Bool.False)
expect perfect_run.score == 17550 and perfect_run.best == 26 and count_marks(perfect_run, 1) == 26 and over(perfect_run)
expect grade(perfect_run) == "S" and accuracy(perfect_run) == 100

## Note k is tapped 0, 1, 2 then -2 ticks from its beat, and every fifth
## is left to miss.
mixed : Model
mixed = autoplay(seed0, 420, |i| List.get([0, 1, 2, -2], i % 4) ?? 0, |i| i % 5 == 4)
expect mixed.score == 4860 and mixed.best == 4 and mixed.combo == 1
expect count_marks(mixed, 1) == 11 and count_marks(mixed, 2) == 10 and count_marks(mixed, 3) == 5

idle : Model
idle = update(update(seed0, 1, "step 30"), 1, "step 10")
expect idle.ticks == 40 and List.take_first(idle.marks, 4) == [3, 0, 0, 0] and idle.last == "miss"

# Timing windows: 35 is a miss boundary for the note at 32.
expect (update(update(seed0, 1, "step 31"), 1, "d")).last == "perfect"
expect (update(update(seed0, 1, "step 33"), 1, "1")).last == "perfect"
expect (update(update(seed0, 1, "step 29"), 1, "tap 1")).last == "early"
expect (update(update(seed0, 1, "step 35"), 1, "d")).last == "late"
expect (update(seed0, 1, "step 36")).last == "miss" and (update(update(seed0, 1, "step 36"), 1, "d")).last == "stray"
expect (update(update(seed0, 1, "step 28"), 1, "d")).last == "stray"
expect (update(update(seed0, 1, "step 32"), 1, "f")).last == "stray"
expect (update(update(seed0, 1, "step 32"), 1, "d")).score == 300
expect {
    hit = update(update(seed0, 1, "step 32"), 1, "d")
    hit.combo == 1 and update(hit, 1, "f").combo == 0 and update(hit, 1, "f").last == "stray"
}
expect points(300, 0) == 300 and points(300, 5) == 450 and points(100, 30) == 400 and points(100, 99) == 400

# A host tick is the same step as a text tick.
expect update(seed0, 0, "{\"v\":1,\"cap\":\"time.tick\"}").ticks == 1

# Snapshots restore the same game, and it plays on identically.
midway : Model
midway = autoplay(seed0, 200, |i| List.get([0, 1, 2, -2], i % 4) ?? 0, |i| i % 5 == 4)
expect restore_body(snapshot_body(midway)) == { ..midway, outcome: "", last: "" }
expect autoplay(restore_body(snapshot_body(midway)), 220, |i| List.get([0, 1, 2, -2], i % 4) ?? 0, |i| i % 5 == 4).score == mixed.score
expect restore_body(snapshot_body(perfect_run)) == { ..perfect_run, outcome: "", last: "" }
expect restore_body("rhythm-lanes v1 0 40 0 0 0 00000000000000000000000000") == init(0)
expect restore_body("rhythm-lanes v1 0 10 0 0 0 30000000000000000000000000") == init(0)
expect restore_body("rhythm-lanes v1 0 40 0 0 9 30000000000000000000000000") == init(0)
expect restore_body("nonsense") == init(0) and restore_body("") == init(0)

expect update(seed0, 1, "dance").outcome == "refused" and update(seed0, 1, "step 0").outcome == "refused"
expect update(mixed, 1, "reset").ticks == 0 and update(mixed, 1, "reset").score == 0
expect Str.contains(view(seed0), "Rhythm Lanes  score 0  combo 0  best 0")
expect Str.contains(view(perfect_run), "Finished: grade S, 100% accuracy")
expect Str.contains(records(perfect_run), "\"score\":17550") and Str.contains(records(perfect_run), "\"outcome\":\"grade_S\"")
