import lib.RocNum
import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Rhythm Lanes: notes fall down four lanes on a fixed beat grid.
#
# GOAL: clear the chart. The chart comes from the seed: after a four-beat
# lead-in, each of 48 beats (8 ticks apart) holds a note in one of four
# lanes or a rest. Tap a lane with d, f, j or k (or 1 to 4) when its note
# reaches the line. A tap within one tick of the beat is perfect (300),
# within the good window is good (100), and a note that passes the line
# by more than the window is a miss that breaks the combo. Each combo
# step adds a tenth to the points, up to four times. A stray tap (no note
# due in that lane) costs 100 points and the combo, so mashing every lane
# cannot farm a score.
#
# Groove is the health meter: it starts at 100, perfects and goods refill
# it a little, and misses drain it. The song escalates in thirds: the
# tempo quickens, miss drain grows, and the good window tightens from
# three ticks to two in the final third. Empty groove fails the song on
# the spot; finishing the chart under 50% accuracy also fails. Clearing
# the chart at 50% or better with groove left wins, graded S to F by
# accuracy. A hint costs points and is refused when the score cannot pay
# it, so it is never a free oracle. Judging uses the tick count alone,
# never the wall clock, so the same seed and the same taps on the same
# ticks always give the same score.
#
# Commands are case-insensitive word aliases, normalized (trimmed,
# lowercased, single-spaced) before anything records them, so "D",
# "Tap 1" and "d" are the same canonical command and a word like "Dance"
# is refused whole, never decomposed into lane keys.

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
    paused : Bool,
    endless_mode : Bool,
    wave : U64,
    difficulty : Str,
    refused_caps : List(Str),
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
    program = { init, update, view, layout, records, wants, snapshot: kept_snapshot, restore: kept_restore }
}

lead_in : U64
lead_in = 4

beat_ticks : U64
beat_ticks = 8

beats : U64
beats = 48

## How many ticks either side of the beat still count, early on. The
## final third of the chart tightens this to two (see `window_for`).
window : U64
window = 3

perfect_window : U64
perfect_window = 1

## Which third of the chart a note falls in: 0, 1 or 2. Notes before
## the lead-in ends (only in crafted records) count as section 0, and
## the subtraction is guarded so it can never underflow.
section_of_at : U64 -> U64
section_of_at = |at| {
    if at < lead_in * beat_ticks {
        0
    } else {
        beat = at / beat_ticks - lead_in
        if beat >= 32 { 2 } else if beat >= 16 { 1 } else { 0 }
    }
}

## The good window for one note: three ticks, two in the final third.
window_for : Note -> U64
window_for = |note| if section_of_at(note.at) >= 2 { 2 } else { window }

## Groove drained by one miss, growing as the song escalates.
miss_penalty : Note -> U64
miss_penalty = |note| {
    section = section_of_at(note.at)
    if section >= 2 { 20 } else if section >= 1 { 16 } else { 12 }
}

## Host tick period in milliseconds: the tempo quickens by section.
tempo_ms : Model -> U64
tempo_ms = |model| {
    base = if model.ticks >= (lead_in + 32) * beat_ticks {
        35
    } else if model.ticks >= (lead_in + 16) * beat_ticks {
        42
    } else {
        50
    }
    drop = if model.endless_mode and model.wave > 1 { (model.wave - 1) * 4 } else { 0 }
    if drop + 20 >= base { 20 } else { base - drop }
}

## Points a stray tap costs, and a hint costs.
stray_cost : U64
stray_cost = 100

hint_cost : U64
hint_cost = 25

## Accuracy needed at the end of the chart to clear it.
clear_accuracy : U64
clear_accuracy = 50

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
    { difficulty: "normal", refused_caps: [], seed, ticks: 0, notes, marks: List.repeat(0, List.len(notes)), score: 0, combo: 0, best: 0, last: "", outcome: "", paused: Bool.False, endless_mode: Bool.False, wave: 1 }
}

escalate_wave : Model -> Model
escalate_wave = |model| {
    next_seed = if model.seed >= 18446744073709551615 { 0 } else { model.seed + 1 }
    notes = chart(next_seed)
    {
        ..model,
        seed: next_seed,
        ticks: 0,
        notes,
        marks: List.repeat(0, List.len(notes)),
        wave: model.wave + 1,
        outcome: "wave_up",
        last: "wave ${(model.wave + 1).to_str()}",
    }
}

## Groove (health), derived from the judgements so the legacy snapshot
## format needs no new field: start 100, perfect +4, good +2 (capped at
## 100), miss drains by section, floored at 0.
groove : Model -> U64
groove = |model| List.fold(RocList.indices(List.len(model.marks)), 100, |acc, i| {
    mark = List.get(model.marks, i) ?? 0
    note = List.get(model.notes, i) ?? { lane: 0, at: 0 }
    if mark == 1 {
        if acc + 4 > 100 { 100 } else { acc + 4 }
    } else if mark == 2 {
        if acc + 2 > 100 { 100 } else { acc + 2 }
    } else if mark == 3 {
        penalty = miss_penalty(note)
        if acc > penalty { acc - penalty } else { 0 }
    } else {
        acc
    }
})

all_judged : Model -> Bool
all_judged = |model| List.all(model.marks, |m| m != 0)

## Win: the whole chart judged, groove left, accuracy at the bar.
cleared : Model -> Bool
cleared = |model| all_judged(model) and groove(model) > 0 and accuracy(model) >= clear_accuracy

## Lose: groove emptied mid-song, or the chart ended under the bar.
failed : Model -> Bool
failed = |model| groove(model) == 0 or (all_judged(model) and accuracy(model) < clear_accuracy)

over : Model -> Bool
over = |model| cleared(model) or failed(model)

state_of : Model -> Str
state_of = |model| if cleared(model) { "won" } else if failed(model) { "failed" } else { "in_progress" }

## Canonical form of a command, applied before anything records it:
## trimmed, lowercased, runs of spaces collapsed to one. Every alias
## below is matched against this form only, so snapshots and tapes only
## ever see the canonical command, and a capitalized word can never
## decompose into individual lane keys.
canonical : Str -> Str
canonical = |ev| {
    parts = List.keep_if(Str.split_on(RocText.lowercase(RocText.trim(ev)), " "), |part| part != "")
    Str.join_with(parts, " ")
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d }
                Err(_) => m_cap
            }
        } else {
            next = { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
            if next.score > m_cap.score and m_cap.difficulty != "normal" {
                delta = next.score - m_cap.score
                { ..next, score: m_cap.score + Cohort.difficulty_score_bonus(delta, m_cap.difficulty) }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    cmd = canonical(ev)
    lane = lane_of(cmd)
    if cmd == "reset" or cmd == "restart" or cmd == "retry" or cmd == "rematch" or cmd == "again" {
        # Restart/rematch preserve the setup: the same seed, same chart.
        { ..init(model.seed), outcome: "reset" }
    } else if Cohort.is_endless_cmd(ev) {
        { ..model, endless_mode: Bool.True, outcome: "endless" }
    } else if cmd == "p" or cmd == "pause" or cmd == "resume" {
        if over(model) {
            { ..model, outcome: "refused" }
        } else if cmd == "resume" or model.paused {
            { ..model, paused: Bool.False, outcome: "resumed" }
        } else {
            { ..model, paused: Bool.True, outcome: "paused" }
        }
    } else if cmd == "next" or cmd == "new" or cmd == "next chart" {
        # Next chart: the following seed, everything else fresh. The
        # largest seed wraps to 0 instead of overflowing.
        { ..init(if model.seed >= 18446744073709551615 { 0 } else { model.seed + 1 }), outcome: "next" }
    } else if Str.starts_with(cmd, "seed ") {
        chosen = digits(List.drop_first(Str.to_utf8(cmd), 5), 20)
        if chosen.ok {
            { ..init(chosen.value), outcome: "seed" }
        } else {
            { ..model, outcome: "refused" }
        }
    } else if cmd == "help" or cmd == "?" {
        { ..model, outcome: "help" }
    } else if model.paused {
        match RocJson.decode(cmd) {
            Ok(doc) => if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "tick" { model } else { { ..model, outcome: "paused" } }
            Err(_) => { ..model, outcome: "paused" }
        }
    } else if cmd == "hint" {
        if over(model) {
            { ..model, outcome: "refused" }
        } else if model.score < hint_cost {
            # Refused whole: flooring the cost at a zero score would
            # make hints a free, repeatable oracle at song start.
            { ..model, outcome: "hint_refused" }
        } else {
            # A hint names the next note; it costs points and no tick,
            # so it can never be farmed or used to stall the song.
            { ..model, score: model.score - hint_cost, outcome: "hint" }
        }
    } else if lane < 4 {
        tap(model, lane)
    } else if cmd == "tick" or cmd == "wait" {
        advance(model, 1)
    } else if cmd == "step" {
        advance(model, 8)
    } else if Str.starts_with(cmd, "step ") {
        count = digits(List.drop_first(Str.to_utf8(cmd), 5), 7)
        if count.ok and count.value >= 1 and count.value <= max_steps {
            advance(model, count.value)
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        match RocJson.decode(cmd) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "tick" {
                    advance(model, 1)
                } else {
                    { ..model, outcome: "refused" }
                }

            Err(_) => { ..model, outcome: "refused" }
        }
    }
}

## One lane token: d f j k or 1 2 3 4; anything else gives 4.
lane_token : Str -> U64
lane_token = |text| {
    keyed = List.fold(RocList.indices(4), 4, |acc, i| if acc == 4 and List.get(lane_keys, i) == Ok(text) { i } else { acc })
    if keyed < 4 {
        keyed
    } else if text == "1" {
        0
    } else if text == "2" {
        1
    } else if text == "3" {
        2
    } else if text == "4" {
        3
    } else {
        4
    }
}

## A lane command: a bare token, or "tap X" / "hit X" / "lane X".
## Anything else gives 4 and the caller refuses it whole.
lane_of : Str -> U64
lane_of = |text| {
    if Str.starts_with(text, "tap ") {
        lane_token(Str.join_with(List.drop_first(Str.split_on(text, " "), 1), " "))
    } else if Str.starts_with(text, "hit ") {
        lane_token(Str.join_with(List.drop_first(Str.split_on(text, " "), 1), " "))
    } else if Str.starts_with(text, "lane ") {
        lane_token(Str.join_with(List.drop_first(Str.split_on(text, " "), 1), " "))
    } else {
        lane_token(text)
    }
}

advance : Model, U64 -> Model
advance = |model, count| {
    if model.paused {
        model
    } else if over(model) {
        # The song is over: the clock is dead, say so instead of
        # silently ticking a finished chart.
        { ..model, outcome: "refused" }
    } else {
        ran = List.fold(RocList.indices(count), model, |m, _i| tick(m))
        # A miss during this advance is this command's outcome, so its
        # notice shows once and then clears instead of going stale.
        missed = count_marks(ran, 3) > count_marks(model, 3)
        if cleared(ran) and ran.endless_mode {
            escalate_wave(ran)
        } else {
            { ..ran, outcome: if cleared(ran) { "won" } else if failed(ran) { "failed" } else if missed { "miss" } else { "ticked" } }
        }
    }
}

## The clock moves on; notes now past their window miss. A miss that
## empties the groove ends the song at this tick: later ticks no-op.
tick : Model -> Model
tick = |model| {
    if over(model) or model.paused {
        model
    } else {
        now = model.ticks + 1
        judged = List.fold(RocList.indices(List.len(model.notes)), { marks: model.marks, missed: Bool.False }, |acc, i| {
            note = List.get(model.notes, i) ?? { lane: 0, at: 0 }
            if (List.get(acc.marks, i) ?? 1) == 0 and note.at + window_for(note) < now {
                { marks: List.set(acc.marks, i, 3) ?? acc.marks, missed: Bool.True }
            } else {
                acc
            }
        })
        { ..model, ticks: now, marks: judged.marks, combo: if judged.missed { 0 } else { model.combo }, last: if judged.missed { "miss" } else { model.last } }
    }
}

## Points for one hit: a tenth more per combo step, up to four times.
points : U64, U64 -> U64
points = |base, combo| base * (10 + (if combo > 30 { 30 } else { combo })) / 10

tap : Model, U64 -> Model
tap = |model, lane| {
    if over(model) or model.paused {
        { ..model, outcome: "refused" }
    } else {
        open = List.keep_if(RocList.indices(List.len(model.notes)), |i| {
            note = List.get(model.notes, i) ?? { lane: 9, at: 0 }
            (List.get(model.marks, i) ?? 1) == 0 and note.lane == lane and RocNum.abs_diff(note.at, model.ticks) <= window_for(note)
        })
        match List.first(open) {
            # A stray tap breaks the combo and costs points, so mashing
            # every lane nets about nothing: you have to tap the lane
            # that is actually due, once.
            Err(_) => { ..model, score: if model.score > stray_cost { model.score - stray_cost } else { 0 }, combo: 0, last: "stray", outcome: "stray" }
            Ok(i) => {
                note = List.get(model.notes, i) ?? { lane, at: model.ticks }
                perfect = RocNum.abs_diff(note.at, model.ticks) <= perfect_window
                combo = model.combo + 1
                judged = if perfect { "perfect" } else if model.ticks < note.at { "early" } else { "late" }
                landed = {
                    ..model,
                    marks: List.set(model.marks, i, if perfect { 1 } else { 2 }) ?? model.marks,
                    score: model.score + points(if perfect { 300 } else { 100 }, model.combo),
                    combo,
                    best: if combo > model.best { combo } else { model.best },
                    last: judged,
                    outcome: judged,
                }
                if cleared(landed) and landed.endless_mode {
                    escalate_wave(landed)
                } else if cleared(landed) {
                    { ..landed, outcome: "won" }
                } else if failed(landed) {
                    { ..landed, outcome: "failed" }
                } else {
                    landed
                }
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
    if a >= 95 { "S" } else if a >= 85 { "A" } else if a >= 70 { "B" } else if a >= 50 { "C" } else if a >= 35 { "D" } else { "F" }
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

lane_label : U64 -> Str
lane_label = |lane| List.get(["D", "F", "J", "K"], lane) ?? "?"

## Which third of the song the clock is in, 1 to 3, for the tally.
section_now : Model -> U64
section_now = |model| {
    if model.ticks >= (lead_in + 32) * beat_ticks { 3 } else if model.ticks >= (lead_in + 16) * beat_ticks { 2 } else { 1 }
}

## Index of the first waiting note, or the note count if none wait.
first_waiting : Model -> U64
first_waiting = |model| List.fold(RocList.indices(List.len(model.marks)), List.len(model.marks), |acc, i| {
    if acc == List.len(model.marks) and (List.get(model.marks, i) ?? 1) == 0 { i } else { acc }
})

hint_line : Model -> Str
hint_line = |model| {
    waiting = first_waiting(model)
    if waiting >= List.len(model.notes) {
        "Hint: no notes left waiting."
    } else {
        note = List.get(model.notes, waiting) ?? { lane: 0, at: model.ticks }
        timing = if note.at > model.ticks {
            "in ${(note.at - model.ticks).to_str()} ticks"
        } else if note.at == model.ticks {
            "due NOW"
        } else {
            "in its late window, tap now"
        }
        "Hint (-${hint_cost.to_str()} pts): next note lane ${lane_label(note.lane)} ${timing} — tap [${lane_label(note.lane)}] as it crosses the line."
    }
}

## One feedback line for the last command: wins, losses, refusals and
## other notices are always visible, never silent.
notice_line : Model -> Str
notice_line = |model| {
    if model.outcome == "refused" and over(model) {
        "ERROR: the song is over — nothing changed. [Rematch] same chart, [Next] new chart, or seed N."
    } else if model.outcome == "help" {
        "Commands: d f j k (or 1-4, tap/hit/lane N) tap a lane; tick/wait, step N (1-${max_steps.to_str()}); hint (-${hint_cost.to_str()}, refused if your score cannot pay); seed N picks a chart; reset/rematch replays it; next is seed+1. Case does not matter."
    } else if cleared(model) {
        "WIN! Chart cleared. [Next] for a new chart, [Rematch] to replay this seed."
    } else if failed(model) and groove(model) == 0 {
        "LOSE — groove empty, song stopped. [Rematch] same chart, [Next] new chart."
    } else if failed(model) {
        "LOSE — finished under ${clear_accuracy.to_str()}% accuracy. [Rematch] same chart, [Next] new chart."
    } else if model.outcome == "hint_refused" {
        "ERROR: a hint costs ${hint_cost.to_str()} pts and your score cannot pay it — nothing changed and no tick was spent."
    } else if model.outcome == "refused" {
        "ERROR: unknown or invalid command — nothing changed and no tick was spent. Try help, or a button below."
    } else if model.outcome == "hint" {
        hint_line(model)
    } else if model.outcome == "reset" {
        "NOTICE: chart restarted — same seed ${model.seed.to_str()}, same notes."
    } else if model.outcome == "next" {
        "NOTICE: next chart, seed ${model.seed.to_str()}."
    } else if model.outcome == "seed" {
        "NOTICE: chart seed ${model.seed.to_str()} loaded."
    } else if model.outcome == "stray" {
        "NOTICE: stray tap — combo lost, -${stray_cost.to_str()} pts. Tap only the lane that is due."
    } else if model.outcome == "miss" {
        "NOTICE: miss — groove ${groove(model).to_str()} left."
    } else {
        ""
    }
}

view : Model -> Str
view = |model| {
    pause_tag = if model.paused { "  [PAUSED]" } else { "" }
    wave_tag = if model.endless_mode { "  wave ${model.wave.to_str()}" } else { "" }
    header = "Rhythm Lanes${wave_tag}  score ${model.score.to_str()}  combo ${model.combo.to_str()}  best ${model.best.to_str()}  groove ${groove(model).to_str()}${pause_tag}"
    goal = "GOAL: clear the chart — tap D F J K as notes cross the line, keep groove above 0, finish at ${clear_accuracy.to_str()}%+ accuracy. Perfect 300, good 100, stray -${stray_cost.to_str()}."
    field = List.map(RocList.indices(rows), |row| "|${Str.join_with(List.map(RocList.indices(4), |lane| cell(model, lane, row)), "|")}|")
    keys = "  D   F   J   K"
    judged = List.len(model.marks) - count_marks(model, 0)
    accuracy_text = if judged == 0 { "--" } else { "${accuracy(model).to_str()}%" }
    tally = "perfect ${count_marks(model, 1).to_str()}  good ${count_marks(model, 2).to_str()}  miss ${count_marks(model, 3).to_str()}  left ${count_marks(model, 0).to_str()}  accuracy ${accuracy_text}  section ${section_now(model).to_str()}/3  seed ${model.seed.to_str()}  tempo ${tempo_ms(model).to_str()}ms"
    status = if model.paused {
        "PAUSED — press [p] or resume to continue"
    } else if cleared(model) {
        "WIN — Finished: grade ${grade(model)}, ${accuracy(model).to_str()}% accuracy"
    } else if failed(model) {
        "LOSE — Finished: grade ${grade(model)}, ${accuracy(model).to_str()}% accuracy, groove ${groove(model).to_str()}"
    } else if model.last == "" {
        "Tap d f j k as notes reach the line (p pauses)"
    } else {
        "Last: ${model.last}"
    }
    danger = if !over(model) and groove(model) <= 30 {
        "DANGER: groove ${groove(model).to_str()} — a few more misses end the song!"
    } else if !over(model) and groove(model) <= 50 {
        "Warning: groove ${groove(model).to_str()} — misses drain more as the tempo rises."
    } else {
        ""
    }
    notice = notice_line(model)
    lines_a = List.concat(List.concat([header, goal], field), [keys, tally, status])
    lines_b = if notice == "" { lines_a } else { List.append(lines_a, notice) }
    lines_c = if danger == "" { lines_b } else { List.append(lines_b, danger) }
    # State-aware: once the song ends the lane/clock/hint buttons are
    # dead, so only the commands that still work are advertised. Every
    # label is a verbatim accepted command in both states.
    buttons = if over(model) {
        "Buttons: [Rematch] [Next] [Help]"
    } else if model.paused {
        "Buttons: [Resume] [Help] [Reset]"
    } else {
        "Buttons: [D] [F] [J] [K] [Tick] [Step 8] [Hint] [Help] [Reset] [Rematch] [Next]"
    }
    Str.join_with(List.append(lines_c, buttons), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Notes fall on the host's tick clock, quickening by section (50 ms a
## tick, then 42, then 35); the subscription clears when paused or when the song ends.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if over(model) or model.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${tempo_ms(model).to_str()}\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.wave)

id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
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
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "remaining", value: num(count_marks(model, 0)) },
        { key: "groove", value: num(groove(model)) },
        { key: "seed", value: num(model.seed) },
        { key: "state", value: RocJson.String(state_of(model)) },
        { key: "last", value: RocJson.String(model.last) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("rhythm-lanes") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: num(model.score) },
                { key: "outcome", value: RocJson.String(if cleared(model) { "grade_${grade(model)}" } else if failed(model) { "failed" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("Rhythm Lanes ${model.score.to_str()} points, best combo ${model.best.to_str()}, ${state_of(model)}") },
            ]),
        },
    ]),
)

## The chart comes from the seed, so a snapshot holds the seed, the
## clock, the scores and one digit per note. Groove, win and lose are
## derived from those digits, so this legacy v1 format is unchanged.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| {
    marks = Str.join_with(List.map(model.marks, |m| m.to_str()), "")
    base = "rhythm-lanes v1 ${model.seed.to_str()} ${model.ticks.to_str()} ${model.score.to_str()} ${model.combo.to_str()} ${model.best.to_str()} ${marks}"
    if model.paused { "${base}|paused" } else { base }
}

## The most points a mark sequence could ever have earned: hits pay
## with the combo built by the hits before them, a miss resets it, and
## stray/hint deductions only ever lower the real score. A snapshot
## claiming more than this was forged, not played.
max_score_for : List(U64) -> U64
max_score_for = |marks| {
    folded = List.fold(marks, { combo: 0, total: 0 }, |acc, mark| {
        if mark == 1 {
            { combo: acc.combo + 1, total: acc.total + points(300, acc.combo) }
        } else if mark == 2 {
            { combo: acc.combo + 1, total: acc.total + points(100, acc.combo) }
        } else if mark == 3 {
            { combo: 0, total: acc.total }
        } else {
            acc
        }
    })
    folded.total
}

## Longest run of hits in a mark sequence (a miss breaks it): the best
## combo a snapshot may claim. Stray taps only shorten real runs.
longest_run : List(U64) -> U64
longest_run = |marks| {
    folded = List.fold(marks, { run: 0, best: 0 }, |acc, mark| {
        if mark == 1 or mark == 2 {
            run = acc.run + 1
            { run, best: if run > acc.best { run } else { acc.best } }
        } else if mark == 3 {
            { run: 0, best: acc.best }
        } else {
            acc
        }
    })
    folded.best
}

## Hits since the last miss: the live combo a snapshot may claim.
trailing_run : List(U64) -> U64
trailing_run = |marks| List.fold(marks, 0, |acc, mark| {
    if mark == 1 or mark == 2 { acc + 1 } else if mark == 3 { 0 } else { acc }
})

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    was_paused = Str.ends_with(RocText.trim(text), "|paused")
    core = if was_paused { Str.drop_suffix(RocText.trim(text), "|paused") } else { RocText.trim(text) }
    words = Str.split_on(core, " ")
    field = |i| digits(Str.to_utf8(List.get(words, i) ?? ""), 20)
    seed = field(2)
    ticks = field(3)
    score = field(4)
    combo = field(5)
    best = field(6)
    marks_text = Str.to_utf8(List.get(words, 7) ?? "")
    fresh = init(seed.value)
    marks = List.map(marks_text, |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 9 })
    sane_marks = List.all(marks_text, |b| b >= 48 and b <= 51) and List.len(marks) == List.len(fresh.notes)
    consistent = List.all(RocList.indices(List.len(fresh.notes)), |i| {
        note = List.get(fresh.notes, i) ?? { lane: 0, at: 0 }
        mark = List.get(marks, i) ?? 0
        if note.at + window < ticks.value {
            mark != 0
        } else if mark == 3 {
            note.at + window_for(note) < ticks.value
        } else if mark == 1 or mark == 2 {
            if note.at <= window_for(note) { Bool.True } else { ticks.value >= note.at - window_for(note) }
        } else {
            Bool.True
        }
    })
    shape = List.len(words) == 8 and List.get(words, 0) == Ok("rhythm-lanes") and List.get(words, 1) == Ok("v1")
    numbers = seed.ok and ticks.ok and score.ok and combo.ok and best.ok and combo.value <= best.value
    if shape and numbers and sane_marks and consistent {
        hits = List.len(List.keep_if(marks, |m| m == 1 or m == 2))
        reachable = score.value <= max_score_for(marks) and best.value <= longest_run(marks) and combo.value <= trailing_run(marks) and (hits == 0 or best.value >= 1)
        if reachable {
            built = { ..fresh, ticks: ticks.value, marks, score: score.value, combo: combo.value, best: best.value }
            { ..built, paused: was_paused and !over(built) }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

## ASCII digits only, one to `most` of them, and never past the U64
## ceiling: a 20-digit seed is legal, a value above the maximum is
## refused instead of overflowing the fold.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            digit = if b >= 48 { (b - 48).to_u64() } else { 0 }
            if !acc.ok or b < 48 or b > 57 or acc.value > 1844674407370955161 or (acc.value == 1844674407370955161 and digit > 5) {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + digit }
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
expect restore(snapshot(midway)) == { ..midway, outcome: "", last: "" }
expect autoplay(restore(snapshot(midway)), 220, |i| List.get([0, 1, 2, -2], i % 4) ?? 0, |i| i % 5 == 4).score == mixed.score
expect restore(snapshot(perfect_run)) == { ..perfect_run, outcome: "", last: "" }
expect restore("rhythm-lanes v1 0 40 0 0 0 00000000000000000000000000") == init(0)
expect restore("rhythm-lanes v1 0 10 0 0 0 30000000000000000000000000") == init(0)
expect restore("rhythm-lanes v1 0 40 0 0 9 30000000000000000000000000") == init(0)
expect restore("nonsense") == init(0) and restore("") == init(0)

expect update(seed0, 1, "dance").outcome == "refused" and update(seed0, 1, "step 0").outcome == "refused"
expect update(mixed, 1, "reset").ticks == 0 and update(mixed, 1, "reset").score == 0
expect Str.contains(view(seed0), "Rhythm Lanes  score 0  combo 0  best 0")
expect Str.contains(view(perfect_run), "Finished: grade S, 100% accuracy")
expect Str.contains(records(perfect_run), "\"score\":17550") and Str.contains(records(perfect_run), "\"outcome\":\"grade_S\"")

# --- arcade-quarter additions ----------------------------------------------
# Win to completion: perfect and mixed runs clear; the view says so.
expect cleared(perfect_run) and !failed(perfect_run) and groove(perfect_run) == 100
expect cleared(mixed) and accuracy(mixed) == 55
expect Str.contains(view(perfect_run), "WIN") and Str.contains(view(seed0), "GOAL:")
expect Str.contains(view(seed0), "Buttons: [D] [F] [J] [K] [Tick] [Step 8] [Hint] [Help] [Reset] [Rematch] [Next]")
expect Str.contains(records(perfect_run), "\"state\":\"won\"")

# Lose to completion: doing nothing empties the groove and stops the
# song early, with notes still waiting; the clock and taps then refuse.
idle_run : Model
idle_run = update(seed0, 1, "step 1000")
expect failed(idle_run) and over(idle_run) and groove(idle_run) == 0 and idle_run.outcome == "failed"
expect count_marks(idle_run, 3) >= 7 and count_marks(idle_run, 0) > 0
expect Str.contains(view(idle_run), "LOSE") and (wants(idle_run) == "{}")
expect Str.contains(records(idle_run), "\"state\":\"failed\"") and Str.contains(records(idle_run), "\"outcome\":\"failed\"")
expect update(idle_run, 1, "d").outcome == "refused" and update(idle_run, 1, "d").score == idle_run.score
expect update(idle_run, 1, "tick").ticks == idle_run.ticks and update(idle_run, 1, "step 8").outcome == "refused"
expect update(perfect_run, 1, "tick").outcome == "refused" and update(perfect_run, 1, "d").score == perfect_run.score

# Finishing every note only "good" is under the accuracy bar: a loss
# with groove to spare.
good_run : Model
good_run = autoplay(seed0, 420, |_i| 2, |_i| Bool.False)
expect count_marks(good_run, 2) == 26 and accuracy(good_run) == 33 and groove(good_run) == 100
expect failed(good_run) and !cleared(good_run) and over(good_run)

# Restart/rematch preserve the seed; next advances it; seed picks one
# and reset then preserves that choice.
expect update(idle_run, 1, "Rematch").seed == 0 and update(idle_run, 1, "Rematch").ticks == 0
expect update(idle_run, 1, "Next").seed == 1 and update(idle_run, 1, "Next").ticks == 0
expect update(seed0, 1, "seed 42").seed == 42 and List.len(update(seed0, 1, "seed 42").notes) == 30
expect update(update(seed0, 1, "seed 42"), 1, "reset").seed == 42

# Every button label works verbatim, capitals and all.
expect (update(update(seed0, 1, "step 32"), 1, "D")).last == "perfect"
expect (update(update(seed0, 1, "step 32"), 1, "F")).outcome == "stray"
expect (update(update(seed0, 1, "step 32"), 1, "J")).outcome == "stray"
expect (update(update(seed0, 1, "step 32"), 1, "K")).outcome == "stray"
expect update(seed0, 1, "Tick").ticks == 1 and update(seed0, 1, "Step 8").ticks == 8
expect update(seed0, 1, "Hint").outcome == "hint_refused" and update(seed0, 1, "Help").outcome == "help"
expect update(update(seed0, 1, "step 8"), 1, "Reset").ticks == 0

# Case-insensitive word aliases all drive the same canonical commands.
expect canonical("  Tap   1 ") == "tap 1" and canonical("D") == "d"
expect (update(update(seed0, 1, "step 32"), 1, "TAP 1")).last == "perfect"
expect (update(update(seed0, 1, "step 32"), 1, "Lane 1")).last == "perfect"
expect (update(update(seed0, 1, "step 32"), 1, "hit d")).last == "perfect"
expect update(seed0, 1, "WAIT").ticks == 1 and update(seed0, 1, "step").ticks == 8
expect update(update(seed0, 1, "step 8"), 1, "Retry").ticks == 0
expect update(update(seed0, 1, "step 8"), 1, "Again").ticks == 0
expect update(seed0, 1, "New").seed == 1
expect update(seed0, 0, "{\"v\":1,\"kind\":\"Tick\"}").ticks == 1

# A capitalized word is refused whole, never decomposed into lane keys,
# and invalid input is a visible notice that changes nothing.
expect update(seed0, 1, "Dance").outcome == "refused" and update(seed0, 1, "Dance").ticks == 0
expect update(seed0, 1, "Dance").marks == seed0.marks and update(seed0, 1, "dfjk").outcome == "refused"
expect Str.contains(view(update(seed0, 1, "Dance")), "ERROR:")
expect update(seed0, 1, "step 1001").outcome == "refused" and update(seed0, 1, "step x").outcome == "refused"
expect update(seed0, 1, "step 8 now").outcome == "refused" and update(seed0, 1, "").outcome == "refused"
expect update(seed0, 1, "seed x").outcome == "refused" and update(seed0, 1, "seed x").seed == 0
expect Str.contains(view(update(seed0, 1, "help")), "Commands:")

# Mashing every lane on the beat nets nothing after stray costs.
expect {
    mashed = update(update(update(update(update(seed0, 1, "step 32"), 1, "d"), 1, "f"), 1, "j"), 1, "k")
    mashed.score == 0 and mashed.combo == 0 and count_marks(mashed, 1) == 1
}

# A hint costs points, spends no tick, and names the next note.
expect {
    hinted = update(update(update(seed0, 1, "step 32"), 1, "d"), 1, "hint")
    hinted.score == 275 and hinted.ticks == 32 and Str.contains(view(hinted), "next note lane D in 24 ticks")
}
expect update(update(update(update(seed0, 1, "step 32"), 1, "d"), 1, "hint"), 1, "hint").score == 250

# Escalation: tighter window and heavier miss drain late, faster tempo.
expect window_for({ lane: 0, at: 32 }) == 3 and window_for({ lane: 0, at: 288 }) == 2
expect miss_penalty({ lane: 0, at: 32 }) == 12 and miss_penalty({ lane: 0, at: 160 }) == 16 and miss_penalty({ lane: 0, at: 288 }) == 20
expect tempo_ms(seed0) == 50 and tempo_ms({ ..seed0, ticks: 160 }) == 42 and tempo_ms({ ..seed0, ticks: 288 }) == 35
expect Str.contains(wants(seed0), "time.tick:50") and Str.contains(wants({ ..seed0, ticks: 288 }), "time.tick:35")

# Low groove is a visible danger state before it is a loss.
expect {
    danger_model = { ..seed0, marks: List.concat([3, 3, 3, 3, 3, 3], List.repeat(0, 20)) }
    groove(danger_model) <= 30 and groove(danger_model) > 0 and Str.contains(view(danger_model), "DANGER:")
}

# Snapshots: a failed song restores as failed, and a legacy-format
# snapshot restores exactly as before.
expect restore(snapshot(idle_run)) == { ..idle_run, outcome: "", last: "" }
expect failed(restore(snapshot(idle_run)))
expect restore("rhythm-lanes v1 0 36 0 0 0 30000000000000000000000000").ticks == 36
expect count_marks(restore("rhythm-lanes v1 0 36 0 0 0 30000000000000000000000000"), 3) == 1

# --- exploit regressions ---------------------------------------------------
# Win to completion through the public commands alone (lane keys and
# tick), not the internal tap/tick helpers.
autoplay_commands : Model, U64 -> Model
autoplay_commands = |model, length| List.fold(RocList.indices(length), model, |m, _t| {
    tapped = List.fold(RocList.indices(List.len(m.notes)), m, |acc, i| {
        note = List.get(acc.notes, i) ?? { lane: 0, at: 0 }
        if (List.get(acc.marks, i) ?? 1) == 0 and note.at == acc.ticks { update(acc, 1, List.get(lane_keys, note.lane) ?? "d") } else { acc }
    })
    update(tapped, 1, "tick")
})

expect cleared(autoplay_commands(seed0, 420)) and autoplay_commands(seed0, 420).score == 17550
expect grade(good_run) == "F" and grade(idle_run) == "F"
expect grade({ ..seed0, marks: List.concat([1, 1, 3, 3, 3], List.repeat(0, 21)) }) == "D"

# Buttons are state-aware: no dead lane/clock/hint buttons once over,
# and every advertised label still works verbatim in that state.
expect Str.contains(view(idle_run), "Buttons: [Rematch] [Next] [Help]")
expect !Str.contains(view(idle_run), "[Tick]") and !Str.contains(view(perfect_run), "[Hint]")
expect update(idle_run, 1, "Rematch").ticks == 0 and update(idle_run, 1, "Next").seed == 1
expect Str.contains(view(seed0), "left 26") and Str.contains(view(seed0), "accuracy --") and Str.contains(view(seed0), "section 1/3")
expect Str.contains(records(idle_run), "\"grade\":\"F\"") and Str.contains(records(seed0), "\"remaining\":26")

# A hint the score cannot pay is an ERROR with zero state change and
# no oracle leak; exactly the cost pays, one point less refuses.
expect update(seed0, 1, "hint").outcome == "hint_refused" and update(seed0, 1, "hint").score == 0
expect update(seed0, 1, "hint").ticks == 0 and update(seed0, 1, "hint").marks == seed0.marks
expect Str.contains(view(update(seed0, 1, "hint")), "ERROR:") and !Str.contains(view(update(seed0, 1, "hint")), "next note lane")
expect update({ ..seed0, score: 25 }, 1, "hint").score == 0 and update({ ..seed0, score: 25 }, 1, "hint").outcome == "hint"
expect update({ ..seed0, score: 24 }, 1, "hint").outcome == "hint_refused" and update({ ..seed0, score: 24 }, 1, "hint").score == 24

# Forged snapshots: future perfects, inflated score and inflated best
# all restore a fresh game; the reachable ceiling itself restores.
expect restore("rhythm-lanes v1 0 0 0 0 0 11111111111111111111111111") == init(0)
expect restore("rhythm-lanes v1 0 32 1200 1 1 10000000000000000000000000") == init(0)
expect restore("rhythm-lanes v1 0 32 300 1 2 10000000000000000000000000") == init(0)
expect restore("rhythm-lanes v1 0 32 300 1 1 10000000000000000000000000").score == 300
expect max_score_for([1, 1, 3, 1]) == 930 and longest_run([1, 2, 3, 1]) == 2 and trailing_run([1, 2, 3, 1]) == 1

# Seed extremes: next wraps instead of overflowing, a 20-digit seed
# is legal, and one past the U64 ceiling is refused whole.
expect update(init(18446744073709551615), 1, "next").seed == 0
expect update(seed0, 1, "seed 18446744073709551615").seed == 18446744073709551615
expect update(seed0, 1, "seed 18446744073709551616").outcome == "refused" and update(seed0, 1, "seed 18446744073709551616").seed == 0
expect restore(snapshot(init(18446744073709551615))).seed == 18446744073709551615

# Miss/stray notices belong to the command that caused them and clear
# on the next command instead of going stale.
expect update(seed0, 1, "step 36").outcome == "miss" and Str.contains(view(update(seed0, 1, "step 36")), "NOTICE: miss")
expect !Str.contains(view(update(update(seed0, 1, "step 36"), 1, "tick")), "NOTICE: miss")
expect {
    strayed = update(update(update(seed0, 1, "step 32"), 1, "d"), 1, "f")
    Str.contains(view(strayed), "NOTICE: stray") and !Str.contains(view(update(strayed, 1, "tick")), "NOTICE: stray")
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry `outcome`, `last`, so the program's snapshot
## keeps them on marker lines after the app's own snapshot, which is unchanged.
outcome_marker : Str
outcome_marker = "\n#outcome "

last_marker : Str
last_marker = "\n#last "

kept_snapshot : Model -> Str
kept_snapshot = |model| Str.concat(Str.concat(Str.concat(Str.concat(snapshot(model), outcome_marker), model.outcome), last_marker), model.last)

kept_restore : Str -> Model
kept_restore = |text| {
    rest0 = text
    split0 = Str.split_on(rest0, last_marker)
    rest1 = List.first(split0) ?? ""
    last_value = List.last(split0) ?? ""
    split1 = Str.split_on(rest1, outcome_marker)
    rest2 = List.first(split1) ?? ""
    outcome_value = List.last(split1) ?? ""
    restored = restore(rest2)
    # The marker values are validated too: only outcomes/lasts play can
    # produce, consistent with the restored song — otherwise a forged
    # "#outcome hint" would print a hint nobody paid for.
    known_outcome = List.any(["", "reset", "next", "seed", "help", "hint", "hint_refused", "refused", "stray", "miss", "perfect", "early", "late", "ticked", "won", "failed"], |known| known == outcome_value)
    known_last = List.any(["", "perfect", "early", "late", "miss", "stray"], |known| known == last_value)
    consistent = (outcome_value != "won" or cleared(restored)) and (outcome_value != "failed" or failed(restored)) and (outcome_value != "hint" or !over(restored)) and (outcome_value != "hint_refused" or !over(restored))
    if List.len(split0) == 2 and List.len(split1) == 2 and snapshot(restored) == rest2 and known_outcome and known_last and consistent {
        { ..restored, last: last_value, outcome: outcome_value }
    } else {
        restore(text)
    }
}

# Checkpoint markers round-trip real states and reject forged ones:
# a claimed win on a fresh chart, or an outcome play cannot produce.
expect kept_restore(kept_snapshot(midway)) == midway
expect kept_restore(kept_snapshot({ ..perfect_run, outcome: "won", last: "perfect" })) == { ..perfect_run, outcome: "won", last: "perfect" }
expect kept_restore(Str.concat(snapshot(seed0), "\n#outcome won\n#last perfect")) == init(0)
expect kept_restore(Str.concat(snapshot(seed0), "\n#outcome jackpot\n#last perfect")) == init(0)

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    m0 = init(7)
    paused = update(m0, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":50,\"now\":50}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":50,\"now\":100}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.ticks == paused.ticks
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.ticks == resumed.ticks + 1
}

# Genuine in-loop endless escalation: clearing wave 1 advances to wave 2 preserving score & combo with faster tempo.
expect {
    em = update(init(7), 1, "endless")
    last_idx = List.len(em.notes) - 1
    last_note = List.get(em.notes, last_idx) ?? { lane: 0, at: 32 }
    almost_marks = List.set(List.repeat(1, List.len(em.notes)), last_idx, 0) ?? em.marks
    almost = { ..em, ticks: last_note.at, score: 4200, combo: 12, best: 12, marks: almost_marks }
    wave2 = tap(almost, last_note.lane)
    wave2.wave == 2
    and wave2.score > 4200
    and wave2.combo == 13
    and !over(wave2)
    and tempo_ms(wave2) < tempo_ms(em)
    and Str.contains(records(wave2), "\"endless_mode\":true")
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
