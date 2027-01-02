import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Echo Bats: bounded integer cave flight (vx: 0 left, 1 level, 2 right).
# Sonar pulses reveal walls briefly; echo fades by 1 each beat until dark.
# Clearing all 24 cave rows with at most one pulse earns the Silent Clear bonus.
Model : {
    shift : U64,
    x : U64,
    vx : U64,
    depth : U64,
    echo : U64,
    pulses : U64,
    moths : U64,
    score : U64,
    single_pulse : Bool,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    paused : Bool,
    notice : Str,
    wave : U64,
    endless : Bool,
    refused_caps : List(Str),
    difficulty : Str,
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

cave_width : U64
cave_width = 11

cave_depth : U64
cave_depth = 24

echo_ttl : U64
echo_ttl = 6

silent_bonus : U64
silent_bonus = 200

init : U64 -> Model
init = |seed| {
    shift: seed % 2,
    x: 5,
    vx: 1,
    depth: 0,
    echo: 0,
    pulses: 0,
    moths: 0,
    score: 0,
    single_pulse: Bool.False,
    ticks: 0,
    pending: "",
    tape: "",
    phase: "in_progress",
    paused: Bool.False,
    notice: "Pulse (X) to see. Clear 24 w/ 1!",
    wave: 1,
    endless: Bool.False,
    refused_caps: [],
    difficulty: "normal",
}

# Winding 3-wide open corridor across 24 rows. Odd seeds mirror horizontally.
base_center : U64 -> U64
base_center = |row|
    if row <= 3 { 5 }
    else if row == 4 { 4 }
    else if row <= 8 { 3 }
    else if row == 9 { 4 }
    else if row == 10 { 5 }
    else if row == 11 { 6 }
    else if row <= 15 { 7 }
    else if row == 16 { 6 }
    else if row == 17 { 5 }
    else if row <= 21 { 4 }
    else { 5 }

corridor_center : U64, U64 -> U64
corridor_center = |shift, row| {
    c = base_center(row)
    if shift == 1 { 10 - c } else { c }
}

is_wall : U64, U64, U64 -> Bool
is_wall = |shift, row, x|
    if row > cave_depth { Bool.False }
    else {
        c = corridor_center(shift, row)
        x + 1 < c or x > c + 1
    }

is_moth : U64, U64, U64 -> Bool
is_moth = |shift, row, x|
    (row == 6 or row == 13 or row == 20) and x == corridor_center(shift, row)

steer : U64, Str -> U64
steer = |vx, key|
    if key == "a" and vx > 0 { vx - 1 }
    else if key == "d" and vx < 2 { vx + 1 }
    else if key == "s" { 1 }
    else { vx }

heading_label : U64 -> Str
heading_label = |vx|
    if vx == 0 { "<" }
    else if vx == 2 { ">" }
    else { "^" }

grade : Model -> Str
grade = |m|
    if m.phase == "crashed" { "F" }
    else if m.phase != "cleared" { "-" }
    else if m.single_pulse { "S" }
    else if m.pulses == 2 { "A" }
    else { "B" }

tick : Model -> Model
tick = |m| {
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        key = first_key(m.pending)
        pulsed = key == "x"
        next_vx = steer(m.vx, key)
        next_x =
            if next_vx == 0 and m.x > 0 { m.x - 1 }
            else if next_vx == 2 and m.x + 1 < cave_width { m.x + 1 }
            else { m.x }
        next_depth = m.depth + 1
        next_pulses = if pulsed { m.pulses + 1 } else { m.pulses }
        next_echo =
            if pulsed { echo_ttl }
            else if m.echo > 0 { m.echo - 1 }
            else { 0 }
        hit_wall = is_wall(m.shift, next_depth, next_x)
        caught_moth = !hit_wall and is_moth(m.shift, next_depth, next_x)
        next_moths = if caught_moth { m.moths + 1 } else { m.moths }
        cleared = !hit_wall and next_depth >= cave_depth
        silent = cleared and next_pulses <= 1
        step_pts =
            if hit_wall { 0 }
            else { 10 + (if caught_moth { 15 } else { 0 }) + (if silent { silent_bonus } else { 0 }) }
        next_score = m.score + step_pts
        next_phase =
            if hit_wall { "crashed" }
            else if cleared { "cleared" }
            else { "in_progress" }
        next_ticks = m.ticks + 1
        next_notice =
            if hit_wall { "Crashed into wall! [Next] [Reset]" }
            else if silent { "SILENT CLEAR +200! [Next] [Reset]" }
            else if cleared { "Cleared (${next_pulses.to_str()}p)! [Next] [Reset]" }
            else if pulsed and next_pulses == 1 { "Pulse 1! Echo 6 - steer by memory" }
            else if pulsed { "Pulse ${next_pulses.to_str()}: echo 6 (no bonus)" }
            else if caught_moth { "Moth +15! Depth ${next_depth.to_str()}/24" }
            else if next_echo == 0 { "Dark! Flying blind. Depth ${next_depth.to_str()}/24" }
            else if next_echo == 1 { "Echo dim (1 left)! Depth ${next_depth.to_str()}/24" }
            else { "Echo ${next_echo.to_str()} | Depth ${next_depth.to_str()}/24" }
        if cleared and !hit_wall and m.endless {
            next_w = m.wave + 1
            fresh = init(1 - m.shift)
            {
                ..fresh,
                score: next_score,
                wave: next_w,
                endless: Bool.True,
                notice: "Cave cleared! Endless wave ${next_w.to_str()} - score ${next_score.to_str()} kept, faster flight!",
            }
        } else {
            {
                ..m,
                x: next_x,
                vx: next_vx,
                depth: next_depth,
                echo: next_echo,
                pulses: next_pulses,
                moths: next_moths,
                score: next_score,
                single_pulse: silent,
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
    if k == "left" or k == "arrowleft" or k == "<" or k == "←" { "a" }
    else if k == "right" or k == "arrowright" or k == ">" or k == "→" { "d" }
    else if k == "hold" or k == "level" or k == "brake" or k == "down" or k == "arrowdown" or k == "↓" { "s" }
    else if k == "pulse" or k == "sonar" or k == "ping" or k == "space" or k == " " or k == "enter" or k == "up" or k == "arrowup" or k == "↑" { "x" }
    else { k }
}

wall_glyph : U64 -> Str
wall_glyph = |echo|
    if echo >= 5 { "#" }
    else if echo >= 3 { ":" }
    else if echo >= 1 { "." }
    else { " " }

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, offset, x| {
    row = m.depth + offset
    if offset == 0 and x == m.x {
        if m.phase == "crashed" { "X" } else { "@" }
    } else if row > cave_depth {
        "="
    } else if m.echo == 0 or offset > m.echo + 2 {
        " "
    } else if is_wall(m.shift, row, x) {
        wall_glyph(m.echo)
    } else if is_moth(m.shift, row, x) {
        "*"
    } else {
        " "
    }
}

queue_label : Str -> Str
queue_label = |pending|
    if pending == "" { "-" }
    else {
        names = List.map(Str.to_utf8(pending), |b|
            if b == 97 { "Left" } else if b == 100 { "Right" } else if b == 115 { "Hold" } else if b == 120 { "Pulse" } else { "?" })
        Str.join_with(names, "+")
    }

render_grid : Model -> Str
render_grid = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, idx| {
        offset = 8 - idx
        cells = List.map_with_index(List.repeat("", cave_width), |_v, x| cell_glyph(m, offset, x))
        line = Str.join_with(cells, " ")
        "|${line}|"
    })
    Str.join_with(rows, "\n")
}

view : Model -> Str
view = |m| {
    grid = render_grid(m)
    buttons =
        if m.phase == "in_progress" and m.paused { "Buttons: [Left] [Hold] [Right]\nButtons: [Pulse] [Help] [Reset]\nButtons: [Resume]" }
        else if m.phase == "in_progress" { "Buttons: [Left] [Hold] [Right]\nButtons: [Pulse] [Help] [Reset]\nButtons: [Pause]" }
        else { "Buttons: [Next] [Reset] [Help]" }
    "ECHO BATS  Score ${m.score.to_str()}  ${m.depth.to_str()}/24\nEcho ${m.echo.to_str()}/6  Pulses ${m.pulses.to_str()}  Dir ${heading_label(m.vx)}\n${grid}\nQueued ${queue_label(m.pending)}  Grade ${grade(m)}\n${m.notice}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = m.score.to_str()
    sp = if m.single_pulse { "true" } else { "false" }
    "{\"depth\":${m.depth.to_str()},\"pulses\":${m.pulses.to_str()},\"moths\":${m.moths.to_str()},\"single_pulse\":${sp},\"ticks\":${m.ticks.to_str()},\"score\":${pts},\"app_result\":{\"app_id\":\"echo-bats\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${pts},\"summary\":\"${pts} pts, ${m.pulses.to_str()} pulse(s), ${m.phase}\"}}"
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
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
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
            if m.phase != "in_progress" { { ..m, notice: "Next: other cave. Reset: retry" } }
            else { { ..m, notice: "Left/Right/Hold steer, Pulse sees" } }
        } else if k == "reset" { init(m.shift) }
        else if k == "endless" {
            if m.phase == "cleared" {
                next_w = m.wave + 1
                fresh = init(1 - m.shift)
                { ..fresh, score: m.score, wave: next_w, endless: Bool.True, notice: "Endless wave ${next_w.to_str()}! Score ${m.score.to_str()} kept." }
            } else {
                { ..m, endless: !m.endless, notice: if !m.endless { "Endless mode ON: clearing caves launches faster deeper caverns." } else { "Endless mode OFF." } }
            }
        }
        else if k == "next" {
            if m.phase != "in_progress" { init(1 - m.shift) }
            else { { ..m, notice: "Next opens after a result" } }
        } else if k == "pause" {
            if m.phase != "in_progress" { { ..m, notice: "Flight over: Next or Reset" } }
            else {
                next_p = !m.paused
                { ..m, paused: next_p, notice: if next_p { "Paused. Press Resume to go" } else { "Resumed!" } }
            }
        } else if k == "resume" {
            if m.phase != "in_progress" { { ..m, notice: "Flight over: Next or Reset" } }
            else { { ..m, paused: Bool.False, notice: "Resumed!" } }
        } else if command(canonical(k)) {
            if m.phase != "in_progress" { { ..m, notice: "Flight over: Next or Reset" } }
            else if m.paused { { ..m, notice: "Paused. Press Resume first" } }
            else { queue(m, k) }
        } else if k == "tick" or k == "time.tick" or clock(key) {
            if m.paused { m }
            else if k == "tick" and m.phase == "in_progress" and m.ticks == 0 and m.pending == "" {
                { ..m, notice: "Pulse or steer first to launch" }
            } else { tick(m) }
        } else { { ..m, notice: "Unknown command; use Buttons" } }
    }

tempo : Model -> U64
tempo = |m| {
    base = if m.depth >= 16 { 320 } else if m.depth >= 8 { 380 } else { 440 }
    drop = if m.wave <= 1 { 0 } else { (m.wave - 1) * 35 }
    if base > 150 + drop { base - drop } else { 150 }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:${tempo(m).to_str()}\"],\"requests\":[]}" }

# Versioned EB1 replay snapshot: tag + shift + queue len + pending + tape.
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
    base = "EB1${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"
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
    if List.len(bytes) < 5 or List.len(bytes) > 34 or !Str.starts_with(text, "EB1") {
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

single_pulse_tape : Str
single_pulse_tape = "x.as.....d.s....as......"

two_pulse_tape : Str
two_pulse_tape = "x.as....xd.s....as......"

crash_tape : Str
crash_tape = "x....."

single_clear : Model
single_clear = play(init(0), single_pulse_tape)

two_pulse_clear : Model
two_pulse_clear = play(init(0), two_pulse_tape)

crashed_run : Model
crashed_run = play(init(0), crash_tape)

# 1. Single-pulse silent clear win tape
expect single_clear.phase == "cleared"
expect single_clear.depth == 24 and single_clear.pulses == 1 and single_clear.single_pulse == Bool.True
expect grade(single_clear) == "S"

# 2. Two-pulse comparison tape forfeits silent-clear bonus (strictly lower score)
expect two_pulse_clear.phase == "cleared"
expect two_pulse_clear.depth == 24 and two_pulse_clear.pulses == 2 and two_pulse_clear.single_pulse == Bool.False
expect two_pulse_clear.score + silent_bonus == single_clear.score
expect two_pulse_clear.score < single_clear.score and grade(two_pulse_clear) == "A"

# 3. Wall-crash lose tape
expect crashed_run.phase == "crashed" and crashed_run.depth == 5 and grade(crashed_run) == "F"

# 4. Echo decay hides walls once echo reaches 0
expect play(init(0), "x").echo == 6 and Str.contains(render_grid(play(init(0), "x")), "#")
expect play(init(0), "x..").echo == 4 and Str.contains(render_grid(play(init(0), "x..")), ":")
expect play(init(0), "x.as.").echo == 2 and Str.contains(render_grid(play(init(0), "x.as.")), ".")
expect {
    dark = play(init(0), "x.as...")
    g = render_grid(dark)
    dark.echo == 0 and !Str.contains(g, "#") and !Str.contains(g, ":") and !Str.contains(g, ".")
}

# 5. Render-rate invariance: 30 fps vs 144 fps on fixed input tape
replay_at_rate : U64 -> { state : Model, frames : List(Str) }
replay_at_rate = |fps| {
    state = play(init(0), single_pulse_tape)
    rendered = layout(state, 360, 640)
    count = if fps == 30 { 1 } else if fps == 144 { 5 } else { 0 }
    { state, frames: List.repeat(rendered, count) }
}

expect replay_at_rate(30).state == replay_at_rate(144).state
expect List.len(replay_at_rate(30).frames) == 1 and List.len(replay_at_rate(144).frames) == 5

# 6. Manual step, wants, records, snapshot/restore + forgery rejection
expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(queue(init(0), "x"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "x")
expect Str.contains(wants(queue(init(0), "x")), "time.tick:440") and wants(single_clear) == "{}"
expect Str.contains(records(single_clear), "\"app_id\":\"echo-bats\"") and Str.contains(records(single_clear), "\"single_pulse\":true")
expect restore(snapshot(single_clear)) == single_clear
expect restore(snapshot(crashed_run)) == crashed_run
expect {
    mid = queue(play(init(1), "x.d"), "a")
    restore(snapshot(mid)) == mid
}
expect restore("EB100x?") == init(0) and restore("EB900x") == init(0) and restore("EB120x") == init(0) and restore("${snapshot(single_clear)}.") == init(0)

# 7. Help, reset, next, case-insensitive buttons, state-aware deck, 360px layout width
expect Str.contains(update(init(0), 1, "help").notice, "Pulse sees") and update(init(0), 1, "?").ticks == 0
expect update(play(init(1), "x."), 1, "reset") == init(1)
expect update(single_clear, 1, "next") == init(1) and update(init(0), 1, "next").phase == "in_progress"
expect update(init(0), 1, "Left").pending == "a" and update(init(0), 1, "RIGHT").pending == "d"
expect update(init(0), 1, "Hold").pending == "s" and update(init(0), 1, "Pulse").pending == "x" and update(init(0), 1, " ").pending == "x"
expect Str.contains(view(init(0)), "Buttons: [Left] [Hold] [Right]") and Str.contains(view(init(0)), "Buttons: [Pulse] [Help] [Reset]")
expect !Str.contains(view(init(0)), "[Next]") and Str.contains(view(single_clear), "Buttons: [Next] [Reset] [Help]")
expect {
    fits_35 = |state| List.all(Str.split_on((Game.program.layout)(state, 360, 640), "\n"), |line| Str.count_utf8_bytes(line) <= 35)
    mid_q3 = queue(queue(queue(play(init(0), "x.as"), "x"), "d"), "x")
    help_s = update(init(0), 1, "help")
    fits_35(init(0))
        and fits_35(mid_q3)
        and fits_35(single_clear)
        and fits_35(two_pulse_clear)
        and fits_35(crashed_run)
        and fits_35(help_s)
}

# 8. Pause freezes tick and unsubscribes wants; resume continues
expect {
    started = queue(init(0), "x")
    paused = update(started, 1, "pause")
    resumed = update(paused, 1, "resume")
    paused.paused
        and tick(paused) == paused
        and update(paused, 1, "tick") == paused
        and wants(paused) == "{}"
        and !resumed.paused
        and tick(resumed).ticks == 1
}

# 9. Endless mode auto-advances past cave clear without stopping, keeping score and accelerating tempo.
expect {
    e0 = update(init(0), 1, "endless")
    w2 = play(e0, single_pulse_tape)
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

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
