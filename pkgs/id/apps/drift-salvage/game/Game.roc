import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# A rescue tug drifts under inertia on a toroidal cargo yard. Centered
# velocities 0..4 encode -2..+2. Both half-steps visit cells, so a fast
# pass cannot skip a crate or ghost through a rock on a cardinal lane.
Model : {
    shift : U64,
    pos : U64,
    vx : U64,
    vy : U64,
    remaining : List(U64),
    ticks : U64,
    fuel : U64,
    pending : Str,
    phase : Str,
    logbook : Str,
    sector : U64,
    bank : U64,
    hints : U64,
    notice : Str,
    paused : Bool,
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

dock : U64
dock = 87

cargo_for : U64 -> List(U64)
cargo_for = |sector| List.map([91, 95, 163, 155], |p| (p + 37 * (sector - 1)) % 187)

fuel_for : U64 -> U64
fuel_for = |sector| if sector >= 6 { 14 } else { 24 - 2 * (sector - 1) }

time_for : U64 -> U64
time_for = |sector| if sector >= 7 { 60 } else { 120 - 10 * (sector - 1) }

start : U64, U64, U64 -> Model
start = |shift, sector, bank| {
    shift: shift % 17, pos: dock, vx: 2, vy: 2,
    remaining: cargo_for(sector), ticks: 0, fuel: fuel_for(sector),
    pending: ".", phase: "in_progress", logbook: "",
    sector: sector, bank: bank, hints: 0, notice: "",
    paused: Bool.False,
    refused_caps: [],
    difficulty: "normal",
}

init : U64 -> Model
init = |seed| start(seed, 1, 0)

# Hints cost 25 points each (capped at 3 per sector, see update), so
# they can never be farmed for free; the penalty floors at zero earned.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "docked" and 220 + m.fuel > m.ticks { 220 + m.fuel - m.ticks } else { 0 }
    earned = (count(m) * 100 + bonus) * m.sector
    penalty = m.hints * 25
    m.bank + (if earned > penalty { earned - penalty } else { 0 })
}

grade_for : Model -> Str
grade_for = |m|
    if m.phase == "docked" {
        if m.ticks <= 32 and m.fuel >= 14 and m.hints == 0 { "S" }
        else if m.ticks <= 50 and m.hints <= 1 { "A" }
        else if m.ticks <= 80 { "B" }
        else { "C" }
    } else if m.phase == "in_progress" { "-" }
    else if count(m) >= 3 { "C" }
    else if count(m) == 2 { "D" }
    else { "F" }

# Four independent orbit lanes. The clock includes the seed offset.
rock : U64, U64 -> Bool
rock = |p, t|
    p == 51 + ((32 - (t % 17)) % 17) or p == 119 + ((t + 3) % 17) or p == 8 + 17 * ((t + 3) % 11) or p == 13 + 17 * ((19 - (t % 11)) % 11)

impulse : U64, Str, Str, Str -> U64
impulse = |v, key, negative, positive|
    if key == "x" { 2 }
    else if key == negative and v > 0 { v - 1 }
    else if key == positive and v < 4 { v + 1 }
    else { v }

step_axis : U64, U64, U64, Bool -> U64
step_axis = |coord, span, v, second|
    if second and v > 0 and v < 4 { coord }
    else if v < 2 { (coord + span - 1) % span }
    else if v > 2 { (coord + 1) % span }
    else { coord }

advance : U64, U64, U64, Bool -> U64
advance = |p, vx, vy, second| {
    x = step_axis(p % 17, 17, vx, second)
    y = step_axis(p / 17, 11, vy, second)
    y * 17 + x
}

# The tug moves first, then the rocks. Thrust takes effect once per tick
# and coasting costs no fuel. A full hold must stop on the dock to win.
tick : Model -> Model
tick = |m|
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        vx = impulse(m.vx, m.pending, "a", "d")
        vy = impulse(m.vy, m.pending, "w", "s")
        mid = advance(m.pos, vx, vy, Bool.False)
        end_pos = advance(mid, vx, vy, Bool.True)
        now = m.ticks + m.shift
        pos = if rock(mid, now) { mid } else { end_pos }
        hit = rock(pos, now) or rock(pos, now + 1)
        fuel = if m.pending == "." or m.pending == "c" or m.fuel == 0 { m.fuel } else { m.fuel - 1 }
        cargo = List.keep_if(m.remaining, |p| p != mid and p != pos)
        phase =
            if hit { "collision" }
            else if pos == dock and vx == 2 and vy == 2 and List.len(cargo) == 0 { "docked" }
            else if fuel == 0 { "out_of_fuel" }
            else if m.ticks + 1 == time_for(m.sector) { "timeout" }
            else { "in_progress" }
        {
            ..m,
            pos: pos,
            vx: vx,
            vy: vy,
            remaining: cargo,
            fuel: fuel,
            ticks: m.ticks + 1,
            pending: ".",
            phase: phase,
            logbook: "${m.logbook}${m.pending}",
        }
    }

control : Str -> Bool
control = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "c"

# Input is canonicalised BEFORE it can reach pending/logbook, so the
# tape (and every snapshot) only ever holds wasdxc: case, surrounding
# spaces/brackets and word aliases all fold to the same key. Typing a
# Buttons label verbatim, "[stop]", "STOP" or "brake" are one command.
clean_key : Str -> Str
clean_key = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    squeezed = List.keep_if(lowered, |b| b != 32 and b != 9)
    inner =
        if List.len(squeezed) >= 2 and List.get(squeezed, 0) == Ok(91) and List.get(squeezed, List.len(squeezed) - 1) == Ok(93) {
            List.sublist(squeezed, { start: 1, len: List.len(squeezed) - 2 })
        } else {
            squeezed
        }
    RocText.text_of(inner)
}

normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "up" or key == "north" or key == "w" { "w" }
    else if key == "<" or key == "left" or key == "west" or key == "a" { "a" }
    else if key == "v" or key == "down" or key == "south" or key == "s" { "s" }
    else if key == ">" or key == "right" or key == "east" or key == "d" { "d" }
    else if key == "stop" or key == "brake" or key == "halt" or key == "x" or key == "xstop" or key == "stopx" { "x" }
    else if key == "coast" or key == "wait" or key == "drift" or key == "c" or key == "." { "c" }
    else if key == "n" { "next" }
    else if key == "r" { "reset" }
    else if key == "h" { "hint" }
    else if key == "?" { "help" }
    else if key == "t" { "tick" }
    else { key }

axis_gap : U64, U64, U64 -> U64
axis_gap = |a, b, span| {
    diff = if a > b { a - b } else { b - a }
    if diff * 2 > span { span - diff } else { diff }
}

# A hint points at the nearest crate (or home) the short way round the
# wrap; it never reveals a route. Capped and score-costly in update.
hint_for : Model -> Str
hint_for = |m| {
    first_box = match List.first(m.remaining) { Ok(box) => box, Err(_) => dock }
    target = List.fold(m.remaining, first_box, |best, box|
        if axis_gap(m.pos % 17, box % 17, 17) + axis_gap(m.pos / 17, box / 17, 11) < axis_gap(m.pos % 17, best % 17, 17) + axis_gap(m.pos / 17, best / 17, 11) { box } else { best })
    east_dist = (target % 17 + 17 - m.pos % 17) % 17
    south_dist = (target / 17 + 11 - m.pos / 17) % 11
    horiz = if axis_gap(m.pos % 17, target % 17, 17) == 0 { "" } else if east_dist <= 8 { "east" } else { "west" }
    vert = if axis_gap(m.pos / 17, target / 17, 11) == 0 { "" } else if south_dist <= 5 { "south" } else { "north" }
    target_label = if List.len(m.remaining) == 0 { "home dock H" } else { "nearest crate" }
    fuel_note = if m.fuel <= 4 { " Fuel is low: coast, burn only to brake/dock." } else { "" }
    "Hint: ${target_label} lies ${vert} ${horiz} (edges wrap). Drift is ${velocity(m.vx)},${velocity(m.vy)}; brake with stop before H.${fuel_note}"
}

# Would the queued (or coasting) move touch a rock on the next tick,
# using exactly the collision rule tick applies?
danger_ahead : Model -> Bool
danger_ahead = |m|
    if m.phase != "in_progress" { Bool.False } else {
        next_vx = impulse(m.vx, m.pending, "a", "d")
        next_vy = impulse(m.vy, m.pending, "w", "s")
        mid = advance(m.pos, next_vx, next_vy, Bool.False)
        end_pos = advance(mid, next_vx, next_vy, Bool.True)
        now = m.ticks + m.shift
        landing = if rock(mid, now) { mid } else { end_pos }
        rock(mid, now) or rock(landing, now) or rock(landing, now + 1)
    }

help_text : Str
help_text = "Help: queue one burn (^ < v > / w a s d), stop (x) or coast, then tick/clock moves you. Collect 4 crates (*), return to H and stop. hint costs 25 pts (max 3/sector). reset keeps sector+bank; next only after docking."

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
id_raw_update = |m, _pid, raw_key| {
    key = normalize(clean_key(raw_key))
    waiting = m.ticks == 0 and m.pending == "."
    if key == "help" {
        { ..m, notice: help_text }
    } else if key == "pause" {
        if m.phase != "in_progress" {
            { ..m, notice: "Run over: nothing to pause. Use reset to retry." }
        } else {
            next_p = !m.paused
            { ..m, paused: next_p, notice: if next_p { "Paused - send resume or pause to continue." } else { "Resumed." } }
        }
    } else if key == "resume" {
        if m.phase != "in_progress" {
            { ..m, notice: "Run over: reset to retry." }
        } else {
            { ..m, paused: Bool.False, notice: "Resumed." }
        }
    } else if key == "reset" {
        start(m.shift, m.sector, m.bank)
    } else if key == "next" {
        if m.phase == "docked" and m.sector < 20 {
            start(m.shift, m.sector + 1, score(m))
        } else if m.phase == "docked" {
            { ..m, notice: "Campaign complete: sector 20 was the last. reset replays it with your bank intact." }
        } else {
            { ..m, notice: "next is locked: dock with all 4 crates first. No turn or fuel used." }
        }
    } else if m.phase != "in_progress" {
        if control(key) or key == "hint" or key == "tick" {
            next_note = if m.phase == "docked" { ", or next to advance" } else { "" }
            { ..m, notice: "Run over (${m.phase}, grade ${grade_for(m)}): reset to retry this sector${next_note}." }
        } else {
            { ..m, notice: "Unknown command. Use a Buttons label or help. No turn or fuel used." }
        }
    } else if key == "hint" {
        if m.hints >= 3 {
            { ..m, notice: "No hints left this sector (3/3 used). No turn or fuel used." }
        } else {
            { ..m, hints: m.hints + 1, notice: "${hint_for(m)} (hint ${(m.hints + 1).to_str()}/3, -25 pts)" }
        }
    } else if control(key) {
        warning =
            if key == "d" and m.vx == 4 { "East thrust saturated at +2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "a" and m.vx == 0 { "West thrust saturated at -2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "s" and m.vy == 4 { "South thrust saturated at +2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "w" and m.vy == 0 { "North thrust saturated at -2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "x" and m.vx == 2 and m.vy == 2 { "Already stopped: stop still burns 1 fuel. Queue coast to drift free." }
            else { "" }
        { ..m, pending: key, notice: warning }
    } else if key == "tick" {
        if m.paused {
            m
        } else if waiting {
            { ..m, notice: "Waiting to launch: queue thrust, stop or coast first. No turn or fuel used." }
        } else {
            tick({ ..m, notice: "" })
        }
    } else {
        match RocJson.decode(clean_key(raw_key)) {
            Ok(doc) =>
                match RocJson.get(doc, "cap") {
                    Ok(cap) =>
                        match RocJson.as_string(cap) {
                            Ok(name) =>
                                if name == "time.tick" {
                                    if m.paused { m }
                                    else if waiting { { ..m, notice: "Waiting to launch: queue thrust, stop or coast first." } }
                                    else { tick(m) }
                                } else {
                                    { ..m, notice: "Ignored unknown host event. No turn or fuel used." }
                                }
                            Err(_) => { ..m, notice: "Ignored malformed host event. No turn or fuel used." }
                        }
                    Err(_) => { ..m, notice: "Unknown command. Use a Buttons label or help. No turn or fuel used." }
                }
            Err(_) => { ..m, notice: "Unknown command. Use a Buttons label or help. No turn or fuel used." }
        }
    }
}

tile : Model, U64 -> Str
tile = |m, p| {
    now = m.ticks + m.shift
    if p == m.pos { if m.phase == "collision" { "!" } else { "@" } }
    else if p == dock { "H" }
    else if rock(p, now) { "O" }
    else if rock(p, now + 1) { "+" }
    else if List.any(m.remaining, |box| p == box) { "*" }
    else if (p + m.shift) % 19 == 0 { "." }
    else { " " }
}

velocity : U64 -> Str
velocity = |v|
    if v == 0 { "-2" }
    else if v == 1 { "-1" }
    else if v == 2 { "0" }
    else if v == 3 { "+1" }
    else { "+2" }

count : Model -> U64
count = |m| 4 - List.len(m.remaining)

pending_label : Model -> Str
pending_label = |m|
    if m.pending == "w" { "north (w)" }
    else if m.pending == "a" { "west (a)" }
    else if m.pending == "s" { "south (s)" }
    else if m.pending == "d" { "east (d)" }
    else if m.pending == "x" { "stop (x)" }
    else if m.pending == "c" { "coast" }
    else if m.ticks == 0 { "none - waiting to launch" }
    else { "coast" }

view : Model -> Str
view = |m| {
    grid = List.fold(
        List.map_with_index(List.repeat("", 187), |_v, i| i),
        "",
        |acc, p| {
            edge = if p % 17 == 0 { "\n|" } else { "" }
            tail = if p % 17 == 16 { "|" } else { " " }
            "${acc}${edge}${tile(m, p)}${tail}"
        },
    )
    time_left = if time_for(m.sector) > m.ticks { time_for(m.sector) - m.ticks } else { 0 }
    status =
        if m.phase == "docked" and m.sector >= 20 { "Docked! Campaign complete - Grade ${grade_for(m)}. reset replays sector 20." }
        else if m.phase == "docked" { "Docked! Grade ${grade_for(m)} - next sails sector ${(m.sector + 1).to_str()}: less fuel, faster clock" }
        else if m.phase != "in_progress" { "${m.phase} - Grade ${grade_for(m)}. reset to retry sector ${m.sector.to_str()} (bank kept)" }
        else if m.fuel <= 4 { "LOW FUEL - coast, burn only to dock!" }
        else if time_left <= 10 { "LOW TIME - ${time_left.to_str()} ticks left!" }
        else if count(m) == 4 { "Hold full: return to H and stop there (passing at speed does not dock)" }
        else { "Collect *  Avoid O (+ is a rock's next spot)" }
    danger_line = if danger_ahead(m) { "\nDANGER: a rock is on your next-tick path - queue a burn or stop to change course!" } else { "" }
    notice_line = if m.notice == "" { "" } else { "\nNotice: ${m.notice}" }
    buttons =
        if m.phase == "docked" and m.sector < 20 { "Buttons: [next] [reset] [help]" }
        else if m.phase != "in_progress" { "Buttons: [reset] [help]" }
        else {
            hint_btn = if m.hints < 3 { " [hint]" } else { "" }
            tick_btn = if m.ticks == 0 and m.pending == "." { "" } else { " [tick]" }
            "Buttons: [^] [<] [v] [>] [stop] [coast]${hint_btn} [help]${tick_btn} [reset]"
        }
    legend = "Controls: W/A/S/D thrust, X stop, C coast, H hint, pause/resume, R reset, ? help"
    paused_line = if m.paused { "\nPAUSED - send resume or pause to continue." } else { "" }
    "DRIFT SALVAGE   SECTOR ${m.sector.to_str()}/20   HOLD ${count(m).to_str()}/4   SCORE ${score(m).to_str()}   HINTS ${m.hints.to_str()}/3\nGoal: collect all 4 crates (*), return to home dock H and stop there before fuel/time run out.${grid}\nFuel ${m.fuel.to_str()}   Time ${time_left.to_str()}   Drift ${velocity(m.vx)},${velocity(m.vy)}   Queued: ${pending_label(m)}\n${status}${danger_line}${paused_line}${notice_line}\n${legend}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase == "in_progress" and !m.paused {
        speed = if m.sector >= 7 { 200 } else { 350 - 25 * (m.sector - 1) }
        "{\"v\":1,\"subscribe\":[\"time.tick:${speed.to_str()}\"],\"requests\":[]}"
    } else {
        "{}"
    }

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
    points = score(m)
    "{\"fuel\":${m.fuel.to_str()},\"ticks\":${m.ticks.to_str()},\"cargo\":${count(m).to_str()},\"sector\":${m.sector.to_str()},\"hints\":${m.hints.to_str()},\"grade\":\"${grade_for(m)}\",\"app_result\":{\"app_id\":\"drift-salvage\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${points.to_str()},\"summary\":\"sector ${m.sector.to_str()}, ${count(m).to_str()}/4 crates, ${m.phase}\"}}"
}

# D1/D2/D3 + two offset digits + (sector/bank[/hints]) + pending + tape.
# Replay never parses nested JSON or accepts impossible terminal states.
symbol : U64 -> Str
symbol = |i| match List.get(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"), i % 64) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(text) => text
        Err(_) => "A"
    }
    Err(_) => "A"
}

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 65 and b <= 90 { b.to_u64() - 65 }
        else if b >= 97 and b <= 122 { b.to_u64() - 71 }
        else if b >= 48 and b <= 57 { b.to_u64() + 4 }
        else if b == 45 { 62 }
        else if b == 95 { 63 }
        else { 64 }
    Err(_) => 64
}

# D2 is the no-hint form (idle snapshot byte-identical to before);
# D3 adds one hints digit so restoring cannot refund hint uses.
# Legacy D1 still restores. Notice is transient and never stored.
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
    pad = if m.shift < 10 { "0" } else { "" }
    bank = "${symbol(m.bank / 4096)}${symbol(m.bank / 64)}${symbol(m.bank)}"
    if m.hints == 0 {
        "D2${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${m.pending}${m.logbook}"
    } else {
        "D3${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${symbol(m.hints)}${m.pending}${m.logbook}"
    }
}

queue_key : Model, Str -> Model
queue_key = |m, key|
    if m.phase == "in_progress" and control(key) { { ..m, pending: key } } else { m }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    version = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if text == "" {
        init(0)
    } else if List.len(bytes) < 5 or List.len(bytes) > 130 or (version != "D1" and version != "D2" and version != "D3") {
        { ..init(0), notice: "Snapshot rejected (bad format): started fresh at sector 1." }
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 2 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        legacy = version == "D1"
        sector = if legacy { 1 } else { number(bytes, 4) + 1 }
        bank = if legacy { 0 } else { number(bytes, 5) * 4096 + number(bytes, 6) * 64 + number(bytes, 7) }
        hint_count = if version == "D3" { number(bytes, 8) } else { 0 }
        head = if legacy { 5 } else if version == "D3" { 10 } else { 9 }
        played = List.fold(List.drop_first(bytes, head), start(shift, sector, bank), |acc, b| tick(queue_key(acc, RocText.text_of([b]))))
        replayed = queue_key(played, RocText.text_of(List.sublist(bytes, { start: head - 1, len: 1 })))
        m = { ..replayed, hints: hint_count }
        if sector <= 20 and bank < 262144 and hint_count <= 3 and (snapshot(m) == text or (legacy and m.sector == 1 and m.bank == 0 and "D1${RocText.zero_pad(m.shift, 2)}${m.pending}${m.logbook}" == text)) {
            m
        } else {
            { ..init(0), notice: "Snapshot rejected (does not replay): started fresh at sector 1." }
        }
    }
}

# Oracles: modular coordinates, fixed orbits, conserved fuel, scripted route.
coast : Model, Str, U64 -> Model
coast = |m, key, n| List.fold(List.repeat("tick", n), update(m, 1, key), |acc, ev| update(acc, 0, ev))

depart = update(init(0), 1, "d")
east = coast(init(0), "d", 8)
south = coast(coast(east, "x", 1), "s", 4)
west = coast(coast(south, "x", 1), "a", 8)
north = coast(coast(west, "x", 1), "w", 4)
delivered = coast(north, "x", 1)

expect tick(init(0)) == init(0) and Str.contains(update(init(1), 1, "?").notice, "Help:") and Str.contains(update(init(1), 1, "warp").notice, "Unknown command")
expect update(depart, 0, "{\"cap\":\"time.tick\"}") == update(depart, 0, "tick")
expect update(depart, 1, "w") == update(init(0), 1, "w")
expect coast(init(0), "a", 3).pos == 101
expect coast(coast(init(0), "d", 1), "d", 2).pos == 92
expect count(coast(coast(init(0), "d", 1), "d", 2)) == 1
expect coast(init(7), "d", 6).phase == "collision"
expect coast(init(0), "x", 120).phase == "timeout"
expect List.fold(List.repeat("x", 24), init(0), |m, k| coast(m, k, 1)).phase == "out_of_fuel"
expect count(east) == 2 and count(south) == 3 and count(west) == 4
expect north.pos == dock and north.phase == "in_progress"
expect delivered.phase == "docked" and delivered.ticks == 28 and delivered.fuel == 16
expect tick(delivered) == delivered and update(delivered, 1, "reset") == init(0)
expect restore(snapshot(depart)) == depart and restore(snapshot(west)) == west
expect restore(snapshot(delivered)) == delivered and Str.contains(restore("D101...").notice, "Snapshot rejected") and restore("D101...").sector == 1
expect Str.contains(restore("D115?a").notice, "Snapshot rejected") and Str.contains(restore("${snapshot(delivered)}.").notice, "Snapshot rejected")
expect Str.contains(records(delivered), "\"outcome\":\"docked\"")
expect coast(init(0), ">", 8) == east and update(init(0), 1, "brake").pending == "x"
expect update(delivered, 1, "next").sector == 2 and Str.contains(update(init(0), 1, "next").notice, "next is locked") and update(init(0), 1, "next").ticks == 0
expect Str.contains(view(delivered), "[next]") and Str.contains(view({ ..init(0), fuel: 3 }), "LOW FUEL")

# Sector escalation: docking banks 608, next starts sector 2 with
# shifted cargo, less fuel/time, faster clock. Legacy D1 saves load.
expect {
    next = update(delivered, 1, "n")
    next.sector == 2 and next.bank == 608 and next.fuel == 22 and time_for(2) == 110
    and next.remaining == [128, 132, 13, 5] and restore(snapshot(next)) == next
    and Str.contains(wants(next), "time.tick:325")
}
expect restore("D100.${delivered.logbook}") == delivered

# Second pass: verbatim Buttons, canonical aliases, feedback, hints.
expect Str.contains(view(init(0)), "Goal: collect all 4 crates") and Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [stop] [coast] [hint] [help] [reset]")
expect update(init(0), 1, "^").pending == "w" and update(init(0), 1, "<").pending == "a" and update(init(0), 1, "v").pending == "s" and update(init(0), 1, ">").pending == "d" and update(init(0), 1, "stop").pending == "x" and update(init(0), 1, "coast").pending == "c" and update(depart, 1, "tick").ticks == 1
expect update(init(0), 1, " [W] ").pending == "w" and update(init(0), 1, "STOP").pending == "x" and update(init(0), 1, "X stop").pending == "x" and update(delivered, 1, "[next]").sector == 2 and coast(init(0), "EAST", 8) == east
expect Str.contains(update(depart, 1, "warp").notice, "Unknown command") and update(depart, 1, "warp").pending == "d" and update(depart, 1, "warp").fuel == 24 and update(depart, 1, "warp").ticks == 0
expect Str.contains(update(init(0), 1, "tick").notice, "Waiting to launch") and update(init(0), 1, "tick").ticks == 0 and Str.contains(update(depart, 0, "{\"cap\":\"bogus\"}").notice, "unknown host event")
expect coast(init(0), "coast", 1).ticks == 1 and coast(init(0), "coast", 1).fuel == 24 and update(update(init(0), 1, "d"), 1, "coast").pending == "c"
expect Str.contains(update({ ..init(0), vx: 4 }, 1, "d").notice, "saturated") and Str.contains(update(init(0), 1, "stop").notice, "Already stopped")
expect {
    hinted_model = update(init(0), 1, "hint")
    capped_model = List.fold(List.repeat("hint", 4), init(0), |acc, k| update(acc, 1, k))
    hinted_model.hints == 1 and Str.contains(hinted_model.notice, "nearest crate") and capped_model.hints == 3 and Str.contains(capped_model.notice, "No hints left")
    and score({ ..delivered, hints: 2 }) == score(delivered) - 50 and snapshot(hinted_model) == "D300AAAAB." and restore(snapshot(hinted_model)).hints == 1
}
expect snapshot(init(0)) == "D200AAAA." and restore("") == init(0) and Str.contains(restore("D300AAAAE.").notice, "Snapshot rejected")
expect grade_for(delivered) == "S" and Str.contains(view(delivered), "Grade S") and Str.contains(view(delivered), "Buttons: [next] [reset] [help]")
expect {
    crashed_model = coast(init(7), "d", 6)
    crashed_model.phase == "collision" and Str.contains(view(crashed_model), "Buttons: [reset] [help]") and Str.contains(update(crashed_model, 1, "d").notice, "Run over") and Str.contains(update(crashed_model, 1, "help").notice, "Help:")
}
expect Str.contains(view({ ..init(0), pos: 64, pending: "d", ticks: 1 }), "DANGER:") and Str.contains(view(init(0)), "DANGER:") == Bool.False
expect {
    reset_model = update({ ..delivered, sector: 3, bank: 1000, hints: 2 }, 1, "reset")
    reset_model.sector == 3 and reset_model.bank == 1000 and reset_model.fuel == 20 and reset_model.hints == 0 and update(init(7), 1, "reset").shift == 7
}
expect {
    final_model = { ..delivered, sector: 20 }
    Str.contains(view(final_model), "Campaign complete") and Str.contains(view(final_model), "[next]") == Bool.False and Str.contains(update(final_model, 1, "next").notice, "Campaign complete") and update(final_model, 1, "next").sector == 20
}

# Pause freezes tick and unsubscribes wants; resume continues.
expect {
    paused = update(depart, 1, "pause")
    resumed = update(paused, 1, "resume")
    paused.paused
        and tick(paused) == paused
        and update(paused, 1, "tick") == paused
        and wants(paused) == "{}"
        and !resumed.paused
        and update(resumed, 1, "tick").ticks == 1
        and Str.contains(view(init(0)), "Controls:")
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
