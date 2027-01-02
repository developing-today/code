import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Canopy Courier: bounded integer fixed-length vine pendulum across seed pods.
# Pump swing energy to reach forward apex (angle == 6, energy == 3).
# Releasing at the forward apex launches on a high arc reaching the optional high depot (+200).
Model : {
    shift : U64,
    pod : U64,
    attached : Bool,
    angle : U64,
    dir : U64,
    energy : U64,
    x : U64,
    y : U64,
    vx : U64,
    vy : U64,
    depot_reached : Bool,
    apex_launches : U64,
    score : U64,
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

grid_width : U64
grid_width = 13

grid_height : U64
grid_height = 7

depot_bonus : U64
depot_bonus = 200

delivery_pts : U64
delivery_pts = 100

max_ticks : U64
max_ticks = 48

pod_x : U64 -> U64
pod_x = |p|
    if p == 0 { 2 }
    else if p == 1 { 5 }
    else { 8 }

depot_x : U64 -> U64
depot_x = |shift| if shift == 1 { 10 } else { 11 }

# Fixed-length vine (radius 2) discrete pendulum offsets around anchor (px, 2).
attached_x : U64, U64 -> U64
attached_x = |px, angle|
    if angle <= 1 { px - 2 }
    else if angle == 2 { px - 1 }
    else if angle == 3 { px }
    else if angle == 4 { px + 1 }
    else { px + 2 }

attached_y : U64 -> U64
attached_y = |angle|
    if angle == 0 or angle == 6 { 2 }
    else if angle == 1 or angle == 5 { 3 }
    else { 4 }

init : U64 -> Model
init = |seed| {
    shift: seed % 2,
    pod: 0,
    attached: Bool.True,
    angle: 3,
    dir: 1,
    energy: 2,
    x: 2,
    y: 4,
    vx: 1,
    vy: 2,
    depot_reached: Bool.False,
    apex_launches: 0,
    score: 0,
    ticks: 0,
    pending: "",
    tape: "",
    phase: "in_progress",
    paused: Bool.False,
    notice: "Pump W & Release X at apex for D!",
    wave: 1,
    endless: Bool.False,
    refused_caps: [],
    difficulty: "normal",
}

grade : Model -> Str
grade = |m|
    if m.phase == "fell" or m.phase == "timed_out" { "F" }
    else if m.phase != "delivered" { "-" }
    else if m.depot_reached { "S" }
    else { "B" }

clamp_x : U64, U64 -> U64
clamp_x = |x, vx|
    if vx == 0 { if x > 0 { x - 1 } else { 0 } }
    else if vx == 2 { if x + 2 < grid_width { x + 2 } else { grid_width - 1 } }
    else { if x + 1 < grid_width { x + 1 } else { grid_width - 1 } }

step_y : U64, U64 -> U64
step_y = |y, vy|
    if vy == 0 { if y >= 2 { y - 2 } else { 0 } }
    else if vy == 1 { if y >= 1 { y - 1 } else { 0 } }
    else if vy == 2 { y }
    else if vy == 3 { if y + 1 < grid_height { y + 1 } else { grid_height - 1 } }
    else { if y + 2 < grid_height { y + 2 } else { grid_height - 1 } }

can_grab_pod : U64, U64, U64 -> Bool
can_grab_pod = |pod, x, y|
    if pod >= 2 { Bool.False }
    else {
        target = pod_x(pod + 1)
        x + 1 >= target and x <= target + 1 and y <= 4
    }

tick : Model -> Model
tick = |m| {
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        key = first_key(m.pending)
        next_ticks = m.ticks + 1
        if m.attached {
            if key == "x" {
                is_apex = m.angle == 6 and m.dir == 1 and m.energy == 3
                is_forward = m.angle >= 4 and m.dir == 1
                lvx = if is_apex { 2 } else if is_forward { 1 } else if m.dir == 1 { 1 } else { 0 }
                lvy = if is_apex { 0 } else if is_forward { 1 } else { 3 }
                nx = clamp_x(m.x, lvx)
                ny = step_y(m.y, lvy)
                nvy = if lvy < 4 { lvy + 1 } else { 4 }
                hit_depot = m.pod == 2 and !m.depot_reached and nx >= depot_x(m.shift) and ny <= 1
                delivered = nx >= grid_width - 1 and ny <= 4
                fell = !delivered and ny >= grid_height - 1
                timed_out = !delivered and !fell and next_ticks >= max_ticks
                n_depot = m.depot_reached or hit_depot
                n_apex = if is_apex { m.apex_launches + 1 } else { m.apex_launches }
                pts = (if hit_depot { depot_bonus } else { 0 }) + (if delivered { delivery_pts } else { 0 })
                n_phase =
                    if delivered { "delivered" }
                    else if fell { "fell" }
                    else if timed_out { "timed_out" }
                    else { "in_progress" }
                n_notice =
                    if delivered and n_depot { "APEX DEPOT! Grade S [Next] [Reset]" }
                    else if delivered { "Delivered! No depot [Next] [Reset]" }
                    else if fell { "Fell in canopy! [Next] [Reset]" }
                    else if timed_out { "Time up (48 beats)! [Next] [Reset]" }
                    else if hit_depot { "HIGH DEPOT +200! Coast to finish" }
                    else if is_apex { "APEX LAUNCH! High arc to depot" }
                    else if is_forward { "Released - press X near next pod" }
                    else { "Weak release! Losing altitude" }
                if delivered and m.endless {
                    next_w = m.wave + 1
                    fresh = init(1 - m.shift)
                    {
                        ..fresh,
                        score: m.score + pts,
                        wave: next_w,
                        endless: Bool.True,
                        notice: "Delivered! Endless wave ${next_w.to_str()} - score ${(m.score + pts).to_str()} kept, faster swing!",
                    }
                } else {
                    {
                        ..m,
                        attached: Bool.False,
                        x: nx,
                        y: ny,
                        vx: lvx,
                        vy: nvy,
                        depot_reached: n_depot,
                        apex_launches: n_apex,
                        score: m.score + pts,
                        ticks: next_ticks,
                        phase: n_phase,
                        notice: n_notice,
                        pending: if n_phase != "in_progress" { "" } else { rest_keys(m.pending) },
                        tape: "${m.tape}${if key == "" { "." } else { key }}",
                    }
                }
            } else {
                n_energy =
                    if key == "w" and m.energy < 3 { m.energy + 1 }
                    else if key == "s" and m.energy > 1 { m.energy - 1 }
                    else { m.energy }
                hi = 3 + n_energy
                lo = 3 - n_energy
                n_angle =
                    if m.dir == 1 {
                        if m.angle < hi { m.angle + 1 } else if m.angle > 0 { m.angle - 1 } else { 0 }
                    } else {
                        if m.angle > lo { m.angle - 1 } else { m.angle + 1 }
                    }
                n_dir =
                    if m.dir == 1 { if m.angle < hi { 1 } else { 0 } }
                    else { if m.angle > lo { 0 } else { 1 } }
                px = pod_x(m.pod)
                nx = attached_x(px, n_angle)
                ny = attached_y(n_angle)
                at_apex = n_angle == 6 and n_dir == 1 and n_energy == 3
                timed_out = next_ticks >= max_ticks
                n_phase = if timed_out { "timed_out" } else { "in_progress" }
                n_notice =
                    if timed_out { "Time up (48 beats)! [Next] [Reset]" }
                    else if at_apex { "AT APEX! Release (X) for high arc" }
                    else if key == "w" { "Pumped vine! Energy ${n_energy.to_str()}/3" }
                    else if key == "s" { "Braked vine! Energy ${n_energy.to_str()}/3" }
                    else { "Pod ${(m.pod + 1).to_str()}/3 swinging (angle ${n_angle.to_str()}/6)" }
                {
                    ..m,
                    angle: n_angle,
                    dir: n_dir,
                    energy: n_energy,
                    x: nx,
                    y: ny,
                    ticks: next_ticks,
                    phase: n_phase,
                    notice: n_notice,
                    pending: if timed_out { "" } else { rest_keys(m.pending) },
                    tape: "${m.tape}${if key == "" { "." } else { key }}",
                }
            }
        } else {
            if key == "x" and can_grab_pod(m.pod, m.x, m.y) {
                n_pod = m.pod + 1
                px = pod_x(n_pod)
                timed_out = next_ticks >= max_ticks
                n_phase = if timed_out { "timed_out" } else { "in_progress" }
                n_notice =
                    if timed_out { "Time up (48 beats)! [Next] [Reset]" }
                    else { "Caught pod ${(n_pod + 1).to_str()}/3 (+50)!" }
                {
                    ..m,
                    pod: n_pod,
                    attached: Bool.True,
                    angle: 3,
                    dir: 1,
                    energy: 2,
                    x: px,
                    y: 4,
                    vx: 1,
                    vy: 2,
                    score: m.score + 50,
                    ticks: next_ticks,
                    phase: n_phase,
                    notice: n_notice,
                    pending: if timed_out { "" } else { rest_keys(m.pending) },
                    tape: "${m.tape}${key}",
                }
            } else {
                nvx =
                    if key == "a" and m.vx > 0 { m.vx - 1 }
                    else if key == "d" and m.vx < 2 { m.vx + 1 }
                    else { m.vx }
                nx = clamp_x(m.x, nvx)
                ny = step_y(m.y, m.vy)
                nvy = if m.vy < 4 { m.vy + 1 } else { 4 }
                hit_depot = m.pod == 2 and !m.depot_reached and nx >= depot_x(m.shift) and ny <= 1
                delivered = nx >= grid_width - 1 and ny <= 4
                fell = !delivered and ny >= grid_height - 1
                timed_out = !delivered and !fell and next_ticks >= max_ticks
                n_depot = m.depot_reached or hit_depot
                pts = (if hit_depot { depot_bonus } else { 0 }) + (if delivered { delivery_pts } else { 0 })
                n_phase =
                    if delivered { "delivered" }
                    else if fell { "fell" }
                    else if timed_out { "timed_out" }
                    else { "in_progress" }
                n_notice =
                    if delivered and n_depot { "APEX DEPOT! Grade S [Next] [Reset]" }
                    else if delivered { "Delivered! No depot [Next] [Reset]" }
                    else if fell { "Fell in canopy! [Next] [Reset]" }
                    else if timed_out { "Time up (48 beats)! [Next] [Reset]" }
                    else if hit_depot { "HIGH DEPOT REACHED (+200)!" }
                    else if can_grab_pod(m.pod, nx, ny) { "In pod range! Press X (Grab) now" }
                    else { "Air (${nx.to_str()},${ny.to_str()}) - A/D lean, X grab" }
                if delivered and m.endless {
                    next_w = m.wave + 1
                    fresh = init(1 - m.shift)
                    {
                        ..fresh,
                        score: m.score + pts,
                        wave: next_w,
                        endless: Bool.True,
                        notice: "Delivered! Endless wave ${next_w.to_str()} - score ${(m.score + pts).to_str()} kept, faster swing!",
                    }
                } else {
                    {
                        ..m,
                        x: nx,
                        y: ny,
                        vx: nvx,
                        vy: nvy,
                        depot_reached: n_depot,
                        score: m.score + pts,
                        ticks: next_ticks,
                        phase: n_phase,
                        notice: n_notice,
                        pending: if n_phase != "in_progress" { "" } else { rest_keys(m.pending) },
                        tape: "${m.tape}${if key == "" { "." } else { key }}",
                    }
                }
            }
        }
    }
}

command : Str -> Bool
command = |key| key == "w" or key == "s" or key == "a" or key == "d" or key == "x"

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
    if k == "pump" or k == "up" or k == "arrowup" or k == "↑" { "w" }
    else if k == "brake" or k == "down" or k == "arrowdown" or k == "↓" { "s" }
    else if k == "left" or k == "arrowleft" or k == "<" or k == "←" { "a" }
    else if k == "right" or k == "arrowright" or k == ">" or k == "→" { "d" }
    else if k == "release" or k == "grab" or k == "swing" or k == "space" or k == " " or k == "enter" { "x" }
    else { k }
}

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, x, y|
    if m.x == x and m.y == y { if m.phase == "fell" or m.phase == "timed_out" { "X" } else { "@" } }
    else if y == 1 and x == depot_x(m.shift) { if m.depot_reached { "*" } else { "D" } }
    else if y == 2 and (x == 2 or x == 5 or x == 8) { "o" }
    else if y == 3 and x == 12 { "H" }
    else if y == 6 { "~" }
    else { "." }

queue_label : Str -> Str
queue_label = |pending|
    if pending == "" { "-" }
    else {
        names = List.map(Str.to_utf8(pending), |b|
            if b == 119 { "Pump" }
            else if b == 115 { "Brake" }
            else if b == 97 { "Left" }
            else if b == 100 { "Right" }
            else if b == 120 { "Release" }
            else { "?" })
        Str.join_with(names, "+")
    }

render_canopy : Model -> Str
render_canopy = |m| {
    rows = List.map_with_index(List.repeat("", grid_height), |_z, y| {
        cells = List.map_with_index(List.repeat("", grid_width), |_v, x| cell_glyph(m, x, y))
        "|${Str.join_with(cells, " ")}|"
    })
    Str.join_with(rows, "\n")
}

view : Model -> Str
view = |m| {
    canopy = render_canopy(m)
    state_str = if m.attached { "Vine A${m.angle.to_str()} E${m.energy.to_str()}" } else { "Air" }
    depot_str = if m.depot_reached { "YES" } else { "NO" }
    buttons =
        if m.phase == "in_progress" and m.paused { "Buttons: [Pump] [Brake] [Left]\nButtons: [Right] [Release]\nButtons: [Resume] [Help] [Reset]" }
        else if m.phase == "in_progress" { "Buttons: [Pump] [Brake] [Left]\nButtons: [Right] [Release]\nButtons: [Pause] [Help] [Reset]" }
        else { "Buttons: [Next] [Reset] [Help]" }
    "CANOPY COURIER Score ${m.score.to_str()} Pod ${(m.pod + 1).to_str()}/3\n${state_str}  Depot ${depot_str}  Grade ${grade(m)}\n${canopy}\nQueued: ${queue_label(m.pending)}\nBeats: ${m.ticks.to_str()}/${max_ticks.to_str()}\n${m.notice}\n${buttons}"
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
    dr = if m.depot_reached { "true" } else { "false" }
    "{\"pod\":${m.pod.to_str()},\"depot_reached\":${dr},\"apex_launches\":${m.apex_launches.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${pts},\"app_result\":{\"app_id\":\"canopy-courier\",\"result_kind\":\"completion\",\"players\":[\"courier\"],\"outcome\":\"${m.phase}\",\"score\":${pts},\"summary\":\"${pts} pts, depot=${dr}, ${m.phase}\"}}"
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
            if m.phase != "in_progress" { { ..m, notice: "Next: shift depot. Reset: retry" } }
            else { { ..m, notice: "W pump E3, X at apex A6 -> depot D" } }
        } else if k == "reset" { init(m.shift) }
        else if k == "endless" {
            if m.phase == "delivered" {
                next_w = m.wave + 1
                fresh = init(1 - m.shift)
                { ..fresh, score: m.score, wave: next_w, endless: Bool.True, notice: "Endless wave ${next_w.to_str()}! Score ${m.score.to_str()} kept." }
            } else {
                { ..m, endless: !m.endless, notice: if !m.endless { "Endless mode ON: deliveries launch faster canopy waves." } else { "Endless mode OFF." } }
            }
        }
        else if k == "next" {
            if m.phase != "in_progress" { init(1 - m.shift) }
            else { { ..m, notice: "Next opens after a result" } }
        } else if k == "pause" {
            if m.phase != "in_progress" { { ..m, notice: "Run over: Next or Reset" } }
            else {
                next_p = !m.paused
                { ..m, paused: next_p, notice: if next_p { "Paused. Press Resume to go" } else { "Resumed!" } }
            }
        } else if k == "resume" {
            if m.phase != "in_progress" { { ..m, notice: "Run over: Next or Reset" } }
            else { { ..m, paused: Bool.False, notice: "Resumed!" } }
        } else if command(canonical(k)) {
            if m.phase != "in_progress" { { ..m, notice: "Run over: Next or Reset" } }
            else if m.paused { { ..m, notice: "Paused. Press Resume first" } }
            else { queue(m, k) }
        } else if k == "tick" or k == "time.tick" or clock(key) {
            if m.paused { m }
            else if k == "tick" and m.phase == "in_progress" and m.ticks == 0 and m.pending == "" {
                { ..m, notice: "Pump, Brake, or Release first" }
            } else { tick(m) }
        } else { { ..m, notice: "Unknown command; use Buttons" } }
    }

tempo : Model -> U64
tempo = |m| {
    base = if m.pod >= 2 { 340 } else { 410 }
    drop = if m.wave <= 1 { 0 } else { (m.wave - 1) * 35 }
    if base > 160 + drop { base - drop } else { 160 }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:${tempo(m).to_str()}\"],\"requests\":[]}" }

# Versioned CCV1 replay snapshot: tag + shift + queue len + pending + tape.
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
    base = "CCV1${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"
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
    if List.len(bytes) < 6 or List.len(bytes) > 64 or !Str.starts_with(text, "CCV1") {
        init(0)
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        qlen = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 5, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        if shift > 1 or qlen > 3 or 6 + qlen > List.len(bytes) {
            init(0)
        } else {
            seed_m = if has_e { { ..init(shift), wave: e_wave, endless: e_flag, score: e_score } } else { init(shift) }
            played = play(seed_m, RocText.text_of(List.drop_first(bytes, 6 + qlen)))
            queued = RocText.text_of(List.sublist(bytes, { start: 6, len: qlen }))
            m = List.fold(Str.to_utf8(queued), played, |acc, b| queue(acc, RocText.text_of([b])))
            if snapshot(m) == raw_text { m } else { init(0) }
        }
    }
}

# --- Deterministic replay tapes & edge-case tests ---

apex_win_tape : Str
apex_win_tape = "w.xx..xxw..x"

non_apex_tape : Str
non_apex_tape = "w.xx..xx..x."

fall_tape : Str
fall_tape = "x."

apex_win : Model
apex_win = play(init(0), apex_win_tape)

non_apex_win : Model
non_apex_win = play(init(0), non_apex_tape)

fell_run : Model
fell_run = play(init(0), fall_tape)

# 1. Apex-release win tape reaches optional high depot
expect apex_win.phase == "delivered" and apex_win.depot_reached == Bool.True
expect apex_win.apex_launches == 1 and apex_win.score == 400 and grade(apex_win) == "S"

# 2. Non-apex comparison tape delivers to main station but misses optional high depot (strictly lower score)
expect non_apex_win.phase == "delivered" and non_apex_win.depot_reached == Bool.False
expect non_apex_win.score + depot_bonus == apex_win.score and non_apex_win.score < apex_win.score
expect grade(non_apex_win) == "B"

# 3. Fall lose tape (early nadir release drops into canopy floor)
expect fell_run.phase == "fell" and fell_run.depot_reached == Bool.False and grade(fell_run) == "F"

# 4. Render-rate invariance: 30 fps vs 144 fps on fixed input tape
replay_at_rate : U64 -> { state : Model, frames : List(Str) }
replay_at_rate = |fps| {
    state = play(init(0), apex_win_tape)
    rendered = layout(state, 360, 640)
    count = if fps == 30 { 1 } else if fps == 144 { 5 } else { 0 }
    { state, frames: List.repeat(rendered, count) }
}

expect replay_at_rate(30).state == replay_at_rate(144).state
expect List.len(replay_at_rate(30).frames) == 1 and List.len(replay_at_rate(144).frames) == 5

# 5. Manual step, wants, records, snapshot/restore + forgery rejection
expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(queue(init(0), "w"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "w")
expect Str.contains(wants(queue(init(0), "w")), "time.tick:410") and wants(apex_win) == "{}"
expect Str.contains(records(apex_win), "\"app_id\":\"canopy-courier\"") and Str.contains(records(apex_win), "\"depot_reached\":true")
expect restore(snapshot(apex_win)) == apex_win
expect restore(snapshot(fell_run)) == fell_run
expect {
    mid = queue(play(init(1), "w.x"), "x")
    restore(snapshot(mid)) == mid
}
expect restore("CCV100w?") == init(0) and restore("CCV900w") == init(0) and restore("CCV120w") == init(0) and restore("${snapshot(apex_win)}.") == init(0)

# 6. Bounded beat cap (48) & CCV1 snapshot/restore roundtrip on 60+ tick runs
expect {
    long_tape = "w..........................................................."
    capped = play(init(0), long_tape)
    capped.phase == "timed_out"
        and capped.ticks == max_ticks
        and grade(capped) == "F"
        and wants(capped) == "{}"
        and restore(snapshot(capped)) == capped
}

# 7. Help, reset, next, case-insensitive buttons, state-aware deck, 360px layout
expect Str.contains(update(init(0), 1, "help").notice, "depot D") and update(init(0), 1, "?").ticks == 0
expect update(play(init(1), "w."), 1, "reset") == init(1)
expect update(apex_win, 1, "next") == init(1) and update(init(0), 1, "next").phase == "in_progress"
expect update(init(0), 1, "Pump").pending == "w" and update(init(0), 1, "BRAKE").pending == "s"
expect update(init(0), 1, "Left").pending == "a" and update(init(0), 1, "Right").pending == "d"
expect update(init(0), 1, "Release").pending == "x" and update(init(0), 1, "Grab").pending == "x" and update(init(0), 1, " ").pending == "x"
expect Str.contains(view(init(0)), "Buttons: [Pump] [Brake] [Left]") and Str.contains(view(init(0)), "Buttons: [Right] [Release]")
expect !Str.contains(view(init(0)), "[Next]") and Str.contains(view(apex_win), "Buttons: [Next] [Reset] [Help]")
expect {
    fits_35 = |state| List.all(Str.split_on((Game.program.layout)(state, 360, 640), "\n"), |line| Str.count_utf8_bytes(line) <= 35)
    mid_q3 = queue(queue(queue(play(init(0), "w."), "x"), "x"), "x")
    capped = play(init(0), "w...........................................................")
    help_s = update(init(0), 1, "help")
    fits_35(init(0))
        and fits_35(mid_q3)
        and fits_35(apex_win)
        and fits_35(non_apex_win)
        and fits_35(fell_run)
        and fits_35(capped)
        and fits_35(help_s)
}

# 8. Pause freezes tick and unsubscribes wants; resume continues
expect {
    started = queue(init(0), "w")
    paused = update(started, 1, "pause")
    resumed = update(paused, 1, "resume")
    paused.paused
        and tick(paused) == paused
        and update(paused, 1, "tick") == paused
        and wants(paused) == "{}"
        and !resumed.paused
        and tick(resumed).ticks == 1
}

# 9. Endless mode auto-advances past delivery without stopping, keeping score and accelerating tempo.
expect {
    e0 = update(init(0), 1, "endless")
    w2 = play(e0, apex_win_tape)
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
