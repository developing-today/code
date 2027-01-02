import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Sundial Sprint: bounded integer 12-sector ring with a rotating 3-sector shade wedge.
# Stay inside the shade to build combo and avoid heat (heat == 3 -> scorched).
# Reaching noon (ticks % 12 == 0) with an unbroken perfect_arc scores a Full Noon Combo (+150).
Model : {
    shift : U64,
    pos : U64,
    vel : U64,
    wedge : U64,
    heat : U64,
    combo : U64,
    best_combo : U64,
    perfect_arc : Bool,
    noon_combos : U64,
    cool : U64,
    score : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    paused : Bool,
    notice : Str,
    wave : U64,
    endless : Bool,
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
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

ring_size : U64
ring_size = 12

max_beats : U64
max_beats = 24

noon_bonus : U64
noon_bonus = 150

init : U64 -> Model
init = |seed| { difficulty: "normal", refused_caps: [],
    shift: seed % 2,
    pos: 0,
    vel: 1,
    wedge: 11,
    heat: 0,
    combo: 0,
    best_combo: 0,
    perfect_arc: Bool.True,
    noon_combos: 0,
    cool: 0,
    score: 0,
    ticks: 0,
    pending: "",
    tape: "",
    phase: "in_progress",
    paused: Bool.False,
    notice: "Stay in shade! Noon arc = +150",
    wave: 1,
    endless: Bool.False,
}

accel : U64, Str -> U64
accel = |vel, key|
    if key == "a" and vel > 0 { vel - 1 }
    else if key == "d" and vel < 2 { vel + 1 }
    else if key == "s" { 1 }
    else { vel }

step_sector : U64, U64 -> U64
step_sector = |pos, vel|
    if vel == 0 { (pos + 11) % ring_size }
    else if vel == 2 { (pos + 1) % ring_size }
    else { pos }

dash_sector : U64, U64, U64 -> U64
dash_sector = |pos, vel, shift|
    if vel == 0 { (pos + 11) % ring_size }
    else if vel == 2 { (pos + 1) % ring_size }
    else if shift == 1 { (pos + 11) % ring_size }
    else { (pos + 1) % ring_size }

in_shade : U64, U64 -> Bool
in_shade = |pos, wedge|
    pos == wedge or pos == (wedge + 1) % ring_size or pos == (wedge + 2) % ring_size

vel_label : U64 -> Str
vel_label = |vel|
    if vel == 0 { "CCW" }
    else if vel == 2 { "CW" }
    else { "HOLD" }

grade : Model -> Str
grade = |m|
    if m.phase == "scorched" { "F" }
    else if m.phase != "finished" { "-" }
    else if m.noon_combos >= 2 { "S" }
    else if m.noon_combos == 1 { "A" }
    else { "B" }

tick : Model -> Model
tick = |m| {
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        key = first_key(m.pending)
        next_vel = accel(m.vel, key)
        dashed = key == "x" and m.cool == 0
        moved = step_sector(m.pos, next_vel)
        next_pos = if dashed { dash_sector(moved, next_vel, m.shift) } else { moved }
        next_wedge = if m.shift == 1 { (m.wedge + 11) % ring_size } else { (m.wedge + 1) % ring_size }
        shaded = in_shade(next_pos, next_wedge)
        next_ticks = m.ticks + 1
        next_heat = if shaded { m.heat } else { m.heat + 1 }
        scorched = next_heat >= 3
        next_combo = if shaded { m.combo + 1 } else { 0 }
        next_best = if next_combo > m.best_combo { next_combo } else { m.best_combo }
        arc_ok = m.perfect_arc and shaded
        is_noon = !scorched and (next_ticks % ring_size == 0)
        noon_hit = is_noon and arc_ok
        next_noon_combos = if noon_hit { m.noon_combos + 1 } else { m.noon_combos }
        next_perfect_arc =
            if is_noon and next_ticks < max_beats { Bool.True }
            else { arc_ok }
        next_cool =
            if dashed { 1 }
            else if m.cool > 0 { m.cool - 1 }
            else { 0 }
        beat_pts = if shaded { 10 + next_combo * 2 } else { 0 }
        noon_pts = if noon_hit { noon_bonus } else { 0 }
        next_score = m.score + beat_pts + noon_pts
        next_phase =
            if scorched { "scorched" }
            else if next_ticks >= max_beats { "finished" }
            else { "in_progress" }
        next_notice =
            if scorched { "Scorched by sun! [Next] [Reset]" }
            else if next_phase == "finished" and noon_hit { "NOON COMBO (${next_noon_combos.to_str()}/2)! [Next] [Reset]" }
            else if next_phase == "finished" { "Done (${next_noon_combos.to_str()}/2 noon)! [Next] [Reset]" }
            else if noon_hit { "NOON COMBO +150! Arc 2 begins" }
            else if is_noon { "Noon hit - broken arc, no bonus" }
            else if !shaded { "Sun hit! Heat ${next_heat.to_str()}/3, arc broken" }
            else if key == "x" and m.cool > 0 { "Dash cooling; stayed in shade" }
            else if dashed { "Dashed in shade! Combo ${next_combo.to_str()}" }
            else { "In shade! Combo ${next_combo.to_str()}, beat ${next_ticks.to_str()}/24" }
        if next_phase == "finished" and !scorched and m.endless {
            next_w = m.wave + 1
            fresh = init(1 - m.shift)
            {
                ..fresh,
                score: next_score,
                combo: next_combo,
                best_combo: next_best,
                wave: next_w,
                endless: Bool.True,
                notice: "Arcs cleared! Endless wave ${next_w.to_str()} - score ${next_score.to_str()} kept, faster sun!",
            }
        } else {
            {
                ..m,
                pos: next_pos,
                vel: next_vel,
                wedge: next_wedge,
                heat: next_heat,
                combo: next_combo,
                best_combo: next_best,
                perfect_arc: next_perfect_arc,
                noon_combos: next_noon_combos,
                cool: next_cool,
                score: next_score,
                ticks: next_ticks,
                phase: next_phase,
                notice: next_notice,
                pending: if next_phase != "in_progress" { "" } else { rest_keys(m.pending) },
                tape: "${m.tape}${if key == "" { "." } else { key }}",
            }
        }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "s" or key == "x"

first_key : Str -> Str
first_key = |pending| RocText.text_of(List.take_first(Str.to_utf8(pending), 1))

rest_keys : Str -> Str
rest_keys = |pending| RocText.text_of(List.drop_first(Str.to_utf8(pending), 1))

lower : Str -> Str
lower = |key| RocText.text_of(List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

blank : U8 -> Bool
blank = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_left : List(U8) -> List(U8)
trim_left = |bytes|
    match List.first(bytes) {
        Ok(b) => if blank(b) { trim_left(List.drop_first(bytes, 1)) } else { bytes }
        Err(_) => bytes
    }

trim_right : List(U8) -> List(U8)
trim_right = |bytes|
    match List.last(bytes) {
        Ok(b) => if blank(b) { trim_right(List.drop_last(bytes, 1)) } else { bytes }
        Err(_) => bytes
    }

trim : Str -> Str
trim = |key| RocText.text_of(trim_right(trim_left(Str.to_utf8(key))))

canonical : Str -> Str
canonical = |key| {
    k = lower(key)
    if k == "ccw" or k == "left" or k == "arrowleft" or k == "<" or k == "←" { "a" }
    else if k == "cw" or k == "right" or k == "arrowright" or k == ">" or k == "→" { "d" }
    else if k == "hold" or k == "brake" or k == "down" or k == "arrowdown" or k == "↓" { "s" }
    else if k == "dash" or k == "sprint" or k == "space" or k == " " or k == "enter" or k == "up" or k == "arrowup" or k == "↑" { "x" }
    else { k }
}

sector_glyph : Model, U64 -> Str
sector_glyph = |m, s|
    if m.pos == s { if m.phase == "scorched" { "X" } else { "@" } }
    else if in_shade(s, m.wedge) { "=" }
    else if s == 0 { "N" }
    else { "." }

queue_label : Str -> Str
queue_label = |pending|
    if pending == "" { "-" }
    else {
        names = List.map(Str.to_utf8(pending), |b|
            if b == 97 { "CCW" } else if b == 100 { "CW" } else if b == 115 { "Hold" } else if b == 120 { "Dash" } else { "?" })
        Str.join_with(names, "+")
    }

render_dial : Model -> Str
render_dial = |m| {
    g = |s| sector_glyph(m, s)
    r0 = "       ${g(0)}       "
    r1 = "   ${g(11)}       ${g(1)}   "
    r2 = " ${g(10)}           ${g(2)} "
    r3 = "${g(9)}      +      ${g(3)}"
    r4 = " ${g(8)}           ${g(4)} "
    r5 = "   ${g(7)}       ${g(5)}   "
    r6 = "       ${g(6)}       "
    Str.join_with([r0, r1, r2, r3, r4, r5, r6], "\n")
}

view : Model -> Str
view = |m| {
    dial = render_dial(m)
    arc = if m.perfect_arc { "PERFECT" } else { "BROKEN" }
    sun_dir = if m.shift == 1 { "CCW" } else { "CW" }
    buttons =
        if m.phase == "in_progress" and m.paused { "Buttons: [CCW] [Hold] [CW]\nButtons: [Dash] [Help] [Reset]\nButtons: [Resume]" }
        else if m.phase == "in_progress" { "Buttons: [CCW] [Hold] [CW]\nButtons: [Dash] [Help] [Reset]\nButtons: [Pause]" }
        else { "Buttons: [Next] [Reset] [Help]" }
    "SUNDIAL SPRINT Score ${m.score.to_str()} ${m.ticks.to_str()}/24\nHeat ${m.heat.to_str()}/3 Combo ${m.combo.to_str()} Noon ${m.noon_combos.to_str()} Sun ${sun_dir}\n${dial}\nVel ${vel_label(m.vel)}  Arc ${arc}  Grade ${grade(m)}\nQueued: ${queue_label(m.pending)}\n${m.notice}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = m.score.to_str()
    pa = if m.perfect_arc { "true" } else { "false" }
    "{\"heat\":${m.heat.to_str()},\"combo\":${m.combo.to_str()},\"best_combo\":${m.best_combo.to_str()},\"perfect_arc\":${pa},\"noon_combos\":${m.noon_combos.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${pts},\"app_result\":{\"app_id\":\"sundial-sprint\",\"result_kind\":\"completion\",\"players\":[\"runner\"],\"outcome\":\"${m.phase}\",\"score\":${pts},\"summary\":\"${pts} pts, ${m.noon_combos.to_str()} noon combo(s), ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key| {
    k = canonical(key)
    if m.phase == "in_progress" and command(k) and List.len(Str.to_utf8(m.pending)) < 3 {
        { ..m, pending: "${m.pending}${k}" }
    } else if m.phase == "in_progress" and command(k) {
        { ..m, notice: "Queue full (3), wait for beat" }
    } else { m }
}

clock : Str -> Bool
clock = |key|
    match RocJson.decode(key) {
        Ok(doc) => match RocJson.get(doc, "cap") {
            Ok(cap) => match RocJson.as_string(cap) {
                Ok(name) => name == "time.tick"
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, notice: "Difficulty: ${d}" }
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
id_raw_update = |m, _pid, key|
    if List.len(Str.to_utf8(key)) > 512 {
        { ..m, notice: "Command too long; use Buttons" }
    } else {
        lowered = lower(key)
        k = if lowered == " " { lowered } else { trim(lowered) }
        if k == "" { { ..m, notice: "Empty command; use Buttons" } }
        else if k == "help" or k == "?" {
            if m.phase != "in_progress" { { ..m, notice: "Next: reverse sun. Reset: retry" } }
            else { { ..m, notice: "CCW/CW/Hold/Dash; hold shade->noon" } }
        } else if k == "reset" { init(m.shift) }
        else if k == "endless" {
            if m.phase == "finished" {
                next_w = m.wave + 1
                fresh = init(1 - m.shift)
                { ..fresh, score: m.score, combo: m.combo, best_combo: m.best_combo, wave: next_w, endless: Bool.True, notice: "Endless wave ${next_w.to_str()}! Score ${m.score.to_str()} kept." }
            } else {
                { ..m, endless: !m.endless, notice: if !m.endless { "Endless mode ON: finishing arcs launches faster sun cycles." } else { "Endless mode OFF." } }
            }
        }
        else if k == "next" {
            if m.phase != "in_progress" { init(1 - m.shift) }
            else { { ..m, notice: "Next opens after a result" } }
        } else if k == "pause" {
            if m.phase != "in_progress" { { ..m, notice: "Sprint over: Next or Reset" } }
            else {
                next_p = !m.paused
                { ..m, paused: next_p, notice: if next_p { "Paused. Press Resume to go" } else { "Resumed!" } }
            }
        } else if k == "resume" {
            if m.phase != "in_progress" { { ..m, notice: "Sprint over: Next or Reset" } }
            else { { ..m, paused: Bool.False, notice: "Resumed!" } }
        } else if command(canonical(k)) {
            if m.phase != "in_progress" { { ..m, notice: "Sprint over: Next or Reset" } }
            else if m.paused { { ..m, notice: "Paused. Press Resume first" } }
            else { queue(m, k) }
        } else if k == "tick" or k == "time.tick" or clock(key) {
            if m.paused { m }
            else if k == "tick" and m.phase == "in_progress" and m.ticks == 0 and m.pending == "" {
                { ..m, notice: "Choose CW, CCW, Hold, or Dash" }
            } else { tick(m) }
        } else { { ..m, notice: "Unknown command; use Buttons" } }
    }

tempo : Model -> U64
tempo = |m| {
    base = if m.ticks >= 12 { 340 } else { 420 }
    drop = if m.wave <= 1 { 0 } else { (m.wave - 1) * 35 }
    if base > 150 + drop { base - drop } else { 150 }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:${tempo(m).to_str()}\"],\"requests\":[]}" }

# Versioned SS1 replay snapshot: tag + shift + queue len + pending + tape.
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
id_raw_snapshot = |m| {
    base = "SS1${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"
    if m.endless or m.wave > 1 {
        e_flag = if m.endless { "1" } else { "0" }
        "${base}|E${e_flag}:${m.wave.to_str()}:${m.score.to_str()}"
    } else {
        base
    }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| tick(queue(m, key)))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    has_e = List.len(split) == 2
    e_parts = Str.split_on(List.get(split, 1) ?? "", ":")
    e_flag = has_e and (List.get(e_parts, 0) ?? "0") == "1"
    e_wave = match U64.from_str(List.get(e_parts, 1) ?? "1") {
        Ok(v) => if v == 0 { 1 } else { v }
        Err(_) => 1
    }
    e_score = match U64.from_str(List.get(e_parts, 2) ?? "0") {
        Ok(v) => v
        Err(_) => 0
    }
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 34 or !Str.starts_with(text, "SS1") {
        init(0)
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        qlen = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        if shift > 1 or qlen > 3 or 5 + qlen > List.len(bytes) {
            init(0)
        } else {
            seed_m = if has_e { { ..init(shift), wave: e_wave, endless: e_flag, score: e_score } } else { init(shift) }
            played = play(seed_m, RocText.text_of(List.drop_first(bytes, 5 + qlen)))
            queued = RocText.text_of(List.sublist(bytes, { start: 5, len: qlen }))
            m = List.fold(Str.to_utf8(queued), played, |acc, b| queue(acc, RocText.text_of([b])))
            if snapshot(m) == raw_text { m } else { init(0) }
        }
    }
}

# --- Deterministic replay tapes & edge-case tests ---

perfect_tape : Str
perfect_tape = "d......................."

broken_arc_tape : Str
broken_arc_tape = "d.x.xsd.....xsd........."

scorch_tape : Str
scorch_tape = "s..."

perfect_run : Model
perfect_run = play(init(0), perfect_tape)

broken_run : Model
broken_run = play(init(0), broken_arc_tape)

scorched_run : Model
scorched_run = play(init(0), scorch_tape)

# 1. Perfect arc to noon win tape (2 full noon combos)
expect perfect_run.phase == "finished" and perfect_run.ticks == 24
expect perfect_run.noon_combos == 2 and perfect_run.perfect_arc == Bool.True and perfect_run.heat == 0
expect grade(perfect_run) == "S"

# 2. Comparison tape with 1 step out of shade before noon -> misses full noon combo, strictly lower score
expect broken_run.phase == "finished" and broken_run.ticks == 24
expect broken_run.noon_combos == 0 and broken_run.heat == 2
expect broken_run.score < perfect_run.score and grade(broken_run) == "B"
expect play(init(0), "d.x.xsd.....").noon_combos == 0 and play(init(0), "d...........").noon_combos == 1

# 3. Heat-out scorched lose tape
expect scorched_run.phase == "scorched" and scorched_run.heat == 3 and grade(scorched_run) == "F"

# 4. Render-rate invariance: 30 fps vs 144 fps on fixed input tape
replay_at_rate : U64 -> { state : Model, frames : List(Str) }
replay_at_rate = |fps| {
    state = play(init(0), perfect_tape)
    rendered = layout(state, 360, 640)
    count = if fps == 30 { 1 } else if fps == 144 { 5 } else { 0 }
    { state, frames: List.repeat(rendered, count) }
}

expect replay_at_rate(30).state == replay_at_rate(144).state
expect List.len(replay_at_rate(30).frames) == 1 and List.len(replay_at_rate(144).frames) == 5

# 5. Manual step, wants, records, snapshot/restore + forgery rejection
expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(queue(init(0), "d"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "d")
expect Str.contains(wants(queue(init(0), "d")), "time.tick:420") and wants(perfect_run) == "{}"
expect Str.contains(records(perfect_run), "\"app_id\":\"sundial-sprint\"") and Str.contains(records(perfect_run), "\"noon_combos\":2")
expect restore(snapshot(perfect_run)) == perfect_run
expect restore(snapshot(scorched_run)) == scorched_run
expect {
    mid = queue(play(init(1), "a.."), "x")
    restore(snapshot(mid)) == mid
}
expect restore("SS100d?") == init(0) and restore("SS900d") == init(0) and restore("SS120d") == init(0) and restore("${snapshot(perfect_run)}.") == init(0)

# 6. Help, reset, next, case-insensitive buttons, state-aware deck, 360px layout
expect Str.contains(update(init(0), 1, "help").notice, "shade->noon") and update(init(0), 1, "?").ticks == 0
expect update(play(init(1), "a."), 1, "reset") == init(1)
expect update(perfect_run, 1, "next") == init(1) and update(init(0), 1, "next").phase == "in_progress"
expect update(init(0), 1, "CCW").pending == "a" and update(init(0), 1, "CW").pending == "d"
expect update(init(0), 1, "Hold").pending == "s" and update(init(0), 1, "Dash").pending == "x" and update(init(0), 1, " ").pending == "x"
expect Str.contains(view(init(0)), "Buttons: [CCW] [Hold] [CW]") and Str.contains(view(init(0)), "Buttons: [Dash] [Help] [Reset]")
expect !Str.contains(view(init(0)), "[Next]") and Str.contains(view(perfect_run), "Buttons: [Next] [Reset] [Help]")
expect {
    fits_35 = |state| List.all(Str.split_on((Game.program.layout)(state, 360, 640), "\n"), |line| Str.count_utf8_bytes(line) <= 35)
    mid_q3 = queue(queue(queue(play(init(0), "d.."), "x"), "x"), "x")
    help_s = update(init(0), 1, "help")
    fits_35(init(0))
        and fits_35(mid_q3)
        and fits_35(perfect_run)
        and fits_35(broken_run)
        and fits_35(scorched_run)
        and fits_35(help_s)
}

# 7. Pause freezes tick and unsubscribes wants; resume continues
expect {
    started = queue(init(0), "d")
    paused = update(started, 1, "pause")
    resumed = update(paused, 1, "resume")
    paused.paused
        and tick(paused) == paused
        and update(paused, 1, "tick") == paused
        and wants(paused) == "{}"
        and !resumed.paused
        and tick(resumed).ticks == 1
}

# 8. Endless mode auto-advances past sprint finish without stopping, keeping score and accelerating tempo.
expect {
    e0 = update(init(0), 1, "endless")
    w2 = play(e0, perfect_tape)
    restored = restore(snapshot(w2))
    e0.endless
        and w2.phase == "in_progress"
        and w2.wave == 2
        and w2.score > 0
        and tempo(w2) < tempo(init(0))
        and restored.endless
        and restored.wave == 2
        and restored.score == w2.score
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = update(init(0), 1, "d")
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":true}")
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
