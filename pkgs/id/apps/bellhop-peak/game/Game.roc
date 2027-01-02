import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# The courier aims on a ledge, launches, then steers in the air.
# Frame zero is at rest. On 1..3 we climb and on 4.. we descend,
# passing through the bells on the way up. Heights start at one.
Model : {
    x : U64,
    y : U64,
    aim : Str,
    frame : U64,
    bells : U64,
    lives : U64,
    score : U64,
    streak : U64,
    notice : Str,
    paused : Bool,
    show_help : Bool,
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


init : U64 -> Model
init = |_seed| { x: 2, y: 1, aim: ">", frame: 0, bells: 0, lives: 3, score: 0, streak: 0, notice: "Land on * to ring the next bell", paused: Bool.False, show_help: Bool.False, refused_caps: [], difficulty: "normal" }

center : U64 -> U64
center = |n|
    if n == 0 { 2 } else if n == 1 { 6 } else if n == 2 { 10 }
    else if n == 3 { 14 } else if n == 4 { 12 } else { 9 }

# The first two bells have wide chimneys. The upper bells
# require braking on the second and third steps respectively.
ledge : U64, U64 -> Bool
ledge = |n, x| {
    c = center(n)
    radius = if n == 0 { 2 } else if n <= 2 { 1 } else { 0 }
    x >= c - radius and x <= c + radius
}

# A sentinel outside 0..5 means open air.
floor_at : U64, U64 -> U64
floor_at = |x, y|
    if y == 1 and ledge(0, x) { 0 }
    else if y == 3 and ledge(1, x) { 1 }
    else if y == 5 and ledge(2, x) { 2 }
    else if y == 7 and ledge(3, x) { 3 }
    else if y == 9 and ledge(4, x) { 4 }
    else if y == 11 and ledge(5, x) { 5 }
    else { 6 }

over : Model -> Bool
over = |m| m.bells == 5 or m.lives == 0

# Escalation: every bell rung makes the flight tick faster.
tick_ms : Model -> U64
tick_ms = |m| if m.bells >= 5 { 220 } else { 320 - 20 * m.bells }

# Final grade. A win scores 800..1250 (only the first two roofs are
# wide enough for a non-centre landing), so the bands split that range.
grade : Model -> Str
grade = |m|
    if m.bells == 5 {
        if m.score >= 1250 { "S" }
        else if m.score >= 1100 { "A" }
        else if m.score >= 950 { "B" }
        else { "C" }
    } else if m.lives == 0 {
        if m.bells >= 4 { "D" } else { "F" }
    } else { "-" }

tick : Model -> Model
tick = |m|
    if m.frame == 0 or over(m) or m.paused {
        m
    } else {
        x = if m.aim == "<" and m.x > 0 { m.x - 1 }
            else if m.aim == ">" and m.x < 16 { m.x + 1 }
            else { m.x }
        if m.frame <= 3 {
            { ..m, x: x, y: m.y + 1, frame: m.frame + 1 }
        } else if m.y <= 1 {
            {
                ..m, x: center(m.bells), y: 1 + 2 * m.bells,
                lives: m.lives - 1, frame: 0, streak: 0,
                notice: if m.lives <= 1 { "Splash! Out of lives" }
                    else if m.streak > 0 { "Splash! ${(m.lives - 1).to_str()} lives left, streak lost" }
                    else { "Splash! ${(m.lives - 1).to_str()} lives left" },
            }
        } else {
            y = m.y - 1
            land = floor_at(x, y)
            if land == 6 {
                { ..m, x: x, y: y, frame: m.frame + 1 }
            } else if land == m.bells + 1 {
                perfect = x == center(land)
                streak = if perfect { m.streak + 1 } else { 0 }
                points = 100 + (if perfect { 50 * streak } else { 0 })
                {
                    ..m, x: x, y: y, frame: 0, bells: land,
                    score: m.score + points, streak: streak,
                    notice: if perfect { "PERFECT bell! +${points.to_str()} (streak x${streak.to_str()})" }
                        else { "Bell rung! +${points.to_str()}" },
                }
            } else {
                {
                    ..m, x: x, y: y, frame: 0, streak: 0,
                    notice: "Lower ledge - no bell, streak lost. Aim for *",
                }
            }
        }
    }

# Commands are case- and bracket-insensitive and trimmed, so the
# declared button labels ([Left] [Right] [Brake] [Jump] [Pause] [Help]
# [Reset], plus [Resume] while paused) work verbatim or bare, and
# single keys, word aliases, and the same words typed in a text box /
# terminal all mean the same thing. Canonicalisation happens here,
# before any state change, so every alias lands identically.
lower_ascii : Str -> Str
lower_ascii = |text|
    match Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
        Ok(lowered) => lowered
        Err(_) => text
    }

canonical : Str -> Str
canonical = |key| {
    lowered = lower_ascii(Str.trim(key))
    bytes = Str.to_utf8(lowered)
    if List.len(bytes) > 2 and List.first(bytes) == Ok(91.U8) and List.last(bytes) == Ok(93.U8) {
        match Str.from_utf8(List.drop_last(List.drop_first(bytes, 1), 1)) {
            Ok(inner) => lower_ascii(Str.trim(inner))
            Err(_) => lowered
        }
    } else {
        lowered
    }
}

is_reset : Str -> Bool
is_reset = |cmd| cmd == "reset" or cmd == "restart" or cmd == "again" or cmd == "retry" or cmd == "replay"

is_help : Str -> Bool
is_help = |cmd| cmd == "help" or cmd == "?" or cmd == "h" or cmd == "commands"

is_left : Str -> Bool
is_left = |cmd| cmd == "a" or cmd == "left" or cmd == "west" or cmd == "<" or cmd == "arrowleft"

is_right : Str -> Bool
is_right = |cmd| cmd == "d" or cmd == "right" or cmd == "east" or cmd == ">" or cmd == "arrowright"

is_brake : Str -> Bool
is_brake = |cmd| cmd == "s" or cmd == "brake" or cmd == "stop" or cmd == "straight" or cmd == "|" or cmd == "arrowdown"

is_jump : Str -> Bool
is_jump = |cmd| cmd == "x" or cmd == "w" or cmd == "jump" or cmd == "launch" or cmd == "leap" or cmd == "up" or cmd == "arrowup"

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
id_raw_update = |m, _pid, key| {
    cmd = canonical(key)
    if is_reset(cmd) {
        init(0)
    } else if is_help(cmd) {
        { ..m, show_help: !m.show_help }
    } else if over(m) {
        # Frozen end state: the view offers only [Reset] and [Help].
        m
    } else if cmd == "p" {
        if m.paused {
            { ..m, paused: Bool.False, notice: "Resumed - steer or Brake in the air" }
        } else {
            { ..m, paused: Bool.True, notice: "Flight frozen - Resume when ready" }
        }
    } else if cmd == "pause" {
        if m.paused {
            { ..m, notice: "Already paused - Resume to continue" }
        } else {
            { ..m, paused: Bool.True, notice: "Flight frozen - Resume when ready" }
        }
    } else if cmd == "resume" or cmd == "unpause" {
        if m.paused {
            { ..m, paused: Bool.False, notice: "Resumed - steer or Brake in the air" }
        } else {
            { ..m, notice: "Not paused - Pause freezes the flight" }
        }
    } else if m.paused {
        # Frozen while paused: [Resume] [Reset] [Help] are the buttons.
        m
    } else if is_left(cmd) {
        { ..m, aim: "<", show_help: Bool.False, notice: if m.frame == 0 { "Aim < (left) - Jump when ready" } else { "Steering left" } }
    } else if is_right(cmd) {
        { ..m, aim: ">", show_help: Bool.False, notice: if m.frame == 0 { "Aim > (right) - Jump when ready" } else { "Steering right" } }
    } else if is_brake(cmd) {
        { ..m, aim: "|", show_help: Bool.False, notice: if m.frame == 0 { "Aim | (brake, straight up) - Jump when ready" } else { "Braking - dropping straight" } }
    } else if is_jump(cmd) {
        if m.frame == 0 {
            { ..m, frame: 1, show_help: Bool.False, notice: "Launched! Steer or Brake in the air" }
        } else {
            { ..m, notice: "Already airborne - steer or Brake" }
        }
    } else if cmd == "tick" or cmd == "step" {
        if m.frame == 0 {
            { ..m, notice: "On a ledge - Jump first, tick only flies" }
        } else {
            tick(m)
        }
    } else if List.len(Str.to_utf8(key)) <= 512 {
        match RocJson.decode(Str.trim(key)) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                if m.frame == 0 { { ..m, notice: "On a ledge - Jump first, tick only flies" } } else { tick(m) }
            } else {
                { ..m, notice: "Unknown command - Left Right Brake Jump Pause Help Reset" }
            }
            Err(_) => { ..m, notice: "Unknown command - Left Right Brake Jump Pause Help Reset" }
        }
    } else {
        { ..m, notice: "Command too long - Left Right Brake Jump Pause Help Reset" }
    }
}

glyph : Model, U64, U64 -> Str
glyph = |m, x, y| {
    n = floor_at(x, y)
    if m.x == x and m.y == y { "@" }
    else if n == 6 { " " }
    else if n == 0 or x != center(n) { "=" }
    else if n <= m.bells { "+" }
    else if n == m.bells + 1 { "*" }
    else { "o" }
}

rows : List(U64)
rows = [12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]

status : Model -> Str
status = |m|
    if m.bells == 5 { "Summit reached! Grade ${grade(m)} - Reset to replay" }
    else if m.lives == 0 { "Out of lives. Grade ${grade(m)} - Reset to retry" }
    else if m.paused { "PAUSED" }
    else if m.frame == 0 { "On a ledge - aim, then Jump" }
    else if m.frame <= 3 { "Rising" }
    else { "Falling" }

# Next-step hint. A jump to the next roof lasts four horizontal steps
# (three rising, one falling onto it), so a centre landing is: head
# toward * for `dist` steps, then Brake for the rest. More than four
# columns away cannot be reached in one jump at all.
hint : Model -> Str
hint = |m|
    if m.bells == 5 {
        "All 5 bells rung. Grade ${grade(m)} at ${m.score.to_str()} pts (1250 is perfect) - Reset / again to replay."
    } else if m.lives == 0 {
        "The surf wins at ${m.bells.to_str()}/5 bells, grade ${grade(m)}. Reset / again to retry - centre landings build the streak."
    } else if m.paused {
        "Paused - Resume to continue, Reset to restart, Help for controls."
    } else {
        target = center(m.bells + 1)
        dist = if target >= m.x { target - m.x } else { m.x - target }
        dir = if target > m.x { "right" } else if target < m.x { "left" } else { "straight" }
        need = if target > m.x { ">" } else if target < m.x { "<" } else { "|" }
        aim_warn = if m.aim == need { "" } else { " Aim is ${m.aim} - switch first!" }
        if m.frame == 0 {
            if dist > 4 {
                "Next bell * is ${dist.to_str()} ${dir} - too far for one jump (max 4). Re-centre: jump toward this ledge centre and Brake to land back on it.${aim_warn}"
            } else if dist == 0 {
                "Next bell * is straight above - Brake, then Jump and drop on centre for PERFECT.${aim_warn}"
            } else if dist == 4 {
                "Next bell * is 4 ${dir} - aim ${dir}, Jump, no braking: land centre for PERFECT.${aim_warn}"
            } else {
                "Next bell * is ${dist.to_str()} ${dir} - aim ${dir}, Jump, Brake after ${dist.to_str()} tick(s) to drop on centre for PERFECT.${aim_warn}"
            }
        } else if m.frame > 3 and m.y <= 2 {
            "Danger: water below! Steer for any ledge - a lower roof beats a splash and a lost life."
        } else if dist == 0 {
            "Over * - Brake to drop straight on centre."
        } else {
            "Next bell * is ${dist.to_str()} ${dir} - steer ${dir}, then Brake over centre.${aim_warn}"
        }
    }

# Declared buttons, verbatim: every label shown works as a command in
# the state that shows it.
buttons : Model -> Str
buttons = |m|
    if over(m) { "[Reset] [Help]" }
    else if m.paused { "[Resume] [Reset] [Help]" }
    else { "[Left] [Right] [Brake] [Jump] [Pause] [Help] [Reset]" }

danger : Model -> Str
danger = |m|
    if m.bells == 5 { "none - summit held; Reset to chase a better grade" }
    else if m.lives == 0 { "the surf took the last life - Reset to retry" }
    else if m.paused { "flight frozen - Resume when ready, Reset to restart" }
    else if m.frame > 3 and m.y <= 2 { "water below - catch any roof or splash and lose a life (${m.lives.to_str()} left)" }
    else { "miss every roof and splash (${m.lives.to_str()} lives left); each bell speeds the tick up" }

view : Model -> Str
view = |m| {
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| "${s}${glyph(m, x, y)}")
        "${acc}\n|${line}|"
    })
    paused_note = if m.paused { "  PAUSED" } else { "" }
    help_line = if m.show_help { "\nHelp: Goal - ring all 5 bells (*) before 3 splashes. Left/Right (a/d) steer, Brake (s) drops straight, Jump (x/w) launches from a ledge, Pause (p) freezes, Help (?) toggles this, Reset restarts. Words, keys and button labels all work, any case. Centre landings are PERFECT: 100 + 50 x streak. Each bell speeds the tick up. Missing every roof costs a life; a lower roof keeps your bells but loses the streak." } else { "" }
    "BELLHOP PEAK   ${m.bells.to_str()}/5 bells   ${m.score.to_str()} pts${paused_note}\nGOAL: ring 5 bells before 3 splashes - centre = PERFECT\nDANGER: ${danger(m)}\nLives ${m.lives.to_str()}   Streak x${m.streak.to_str()}   Aim ${m.aim}   Tick ${tick_ms(m).to_str()}ms (faster each bell)${board}\n|~~~~~~~~~~~~~~~~~|\n${status(m)} - ${m.notice}\nHint: ${hint(m)}${help_line}\nButtons: ${buttons(m)}  (a/d/s/x/w/p/? or words work too)"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

# Only subscribe while airborne: on a ledge a tick does nothing, and
# unsubscribing lets a manual tick/step report that instead of the
# automatic tick silently overwriting the notice while aiming.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if over(m) or m.paused or m.frame == 0 { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(m).to_str()}\"],\"requests\":[]}" }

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
    outcome = if m.bells == 5 { "won" } else if m.lives == 0 { "lost" } else { "in_progress" }
    paused_json = if m.paused { "true" } else { "false" }
    summary = if over(m) { "${m.bells.to_str()} of 5 bells rung, grade ${grade(m)}" } else { "${m.bells.to_str()} of 5 bells rung" }
    "{\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()},\"paused\":${paused_json},\"grade\":\"${grade(m)}\",\"app_result\":{\"app_id\":\"bellhop-peak\",\"result_kind\":\"completion\",\"players\":[\"courier\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}}"
}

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
    paused_field = if m.paused { ",\"paused\":true" } else { "" }
    "{\"v\":2,\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"aim\":\"${m.aim}\",\"frame\":${m.frame.to_str()},\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()},\"score\":${m.score.to_str()},\"streak\":${m.streak.to_str()},\"notice\":\"${m.notice}\"${paused_field}}"
}

snapshot_v1 = |m| "{\"v\":1,\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"aim\":\"${m.aim}\",\"frame\":${m.frame.to_str()},\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()}}"

# Best reachable score after b bells: every bell perfect, streaks
# 1..b, so 100b + 50(1+...+b). A forged snapshot cannot bank more.
max_score : U64 -> U64
max_score = |b| 100 * b + 25 * b * (b + 1)

# Only notices this game itself generates may round-trip, so a forged
# snapshot cannot inject a fake Buttons row or result into the view.
notice_ok : Str -> Bool
notice_ok = |notice|
    Str.starts_with(notice, "Land on *")
        or Str.starts_with(notice, "Aim ")
        or Str.starts_with(notice, "Steering ")
        or Str.starts_with(notice, "Braking")
        or Str.starts_with(notice, "Launched!")
        or Str.starts_with(notice, "Already airborne")
        or Str.starts_with(notice, "Already paused")
        or Str.starts_with(notice, "On a ledge")
        or Str.starts_with(notice, "Unknown command")
        or Str.starts_with(notice, "Command too long")
        or Str.starts_with(notice, "Not paused")
        or Str.starts_with(notice, "Flight frozen")
        or Str.starts_with(notice, "Resumed")
        or Str.starts_with(notice, "Splash!")
        or Str.starts_with(notice, "PERFECT bell!")
        or Str.starts_with(notice, "Bell rung!")
        or Str.starts_with(notice, "Lower ledge")

# All arithmetic bounds follow from the highest possible takeoff at
# height 9, a rise of three, and at most eleven free-fall steps above water.
# Score/streak must be reachable for the bells rung (legacy v1 saves
# carry neither field, so they are exempt and restore as before): each
# bell paid at least 100 in multiples of 50, never more than max_score,
# streak cannot exceed bells, and a win (bells 3..5 land centre-only,
# so the summit landing is always PERFECT) scores 800..1250, streak >= 1.
valid : Model, Bool -> Bool
valid = |m, legacy| {
    facing = m.aim == "<" or m.aim == ">" or m.aim == "|"
    score_ok = legacy
        or (m.score % 50 == 0
            and m.score >= 100 * m.bells
            and m.score <= max_score(m.bells)
            and m.streak <= m.bells
            and (m.bells < 5 or (m.streak >= 1 and m.score >= 800)))
    bounded = m.x <= 16 and m.y >= 1 and m.y <= 12 and m.lives <= 3 and m.bells <= 5 and m.frame <= 15 and m.score <= 2000 and m.streak <= 5 and score_ok and notice_ok(m.notice)
    if !bounded or !facing {
        Bool.False
    } else if m.bells == 5 {
        !m.paused and m.frame == 0 and m.lives > 0 and floor_at(m.x, m.y) == 5
    } else if m.lives == 0 {
        !m.paused and m.frame == 0 and m.x == center(m.bells) and m.y == 1 + m.bells * 2
    } else if m.frame <= 1 {
        floor_at(m.x, m.y) <= m.bells
    } else {
        takeoff_limit = 1 + m.bells * 2
        if m.frame <= 4 {
            m.y >= m.frame and m.y <= takeoff_limit + m.frame - 1
        } else {
            m.y + m.frame <= takeoff_limit + 7 and floor_at(m.x, m.y) == 6
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if List.len(Str.to_utf8(text)) > 260 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                paused_ok = !RocJson.has_key(doc, "paused") or match RocJson.get_bool(doc, "paused") {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
                paused = RocJson.get_bool_or(doc, "paused", Bool.False)
                m = {
                    x: RocJson.get_number_u64_or(doc, "x", 255),
                    y: RocJson.get_number_u64_or(doc, "y", 255),
                    aim: RocJson.get_string_or(doc, "aim", ""),
                    frame: RocJson.get_number_u64_or(doc, "frame", 255),
                    bells: RocJson.get_number_u64_or(doc, "bells", 255),
                    lives: RocJson.get_number_u64_or(doc, "lives", 255),
                    score: RocJson.get_number_u64_or(doc, "score", 0),
                    streak: RocJson.get_number_u64_or(doc, "streak", 0),
                    notice: RocJson.get_string_or(doc, "notice", "Land on * to ring the next bell"),
                    paused,
                    show_help: Bool.False,
                    refused_caps: [],
                    difficulty: "normal",
                }
                legacy = !m.paused and snapshot_v1(m) == text
                if paused_ok and valid(m, legacy) and (snapshot(m) == text or legacy) { m } else { init(0) }
            }
        }
    }

## A non-negative integer field; 255 when absent or not a U64.


# Oracles: exact flight geometry and state equality through resume.
play : Model, List(Str) -> Model
play = |m, keys| List.fold(keys, m, |state, key| update(state, 1, key))

jump : List(Str)
jump = ["x", "tick", "tick", "tick", "tick"]

third : Model
third = play(play(play(init(0), jump), jump), jump)

route : List(Str)
route = ["a", "x", "tick", "tick", "s", "tick", "tick", "a", "w", "tick", "tick", "tick", "s", "tick"]

summit : Model
summit = play(third, route)

expect play(init(0), ["x", "tick"]) == play(init(0), ["w", "{\"cap\":\"time.tick\"}"])
expect play(init(0), ["x", "tick", "x"]).frame == 2
expect third.bells == 3 and third.x == 14 and third.y == 7
expect summit.bells == 5 and summit.lives == 3 and summit.x == 9
expect third.score == 600 and summit.score == 1250 and summit.streak == 5
expect Str.contains(view(summit), "1250 pts")
expect wants(third) == "{}" and Str.contains(wants(play(third, ["x"])), "time.tick:260")
expect Str.contains(records(summit), "\"outcome\":\"won\"")
expect play(summit, ["a", "tick", "x"]) == summit
expect play(summit, ["reset"]) == init(0)

# Leaving the highest narrow ledge to the right falls into water.
miss : List(Str)
miss = List.concat(["d", "x"], List.repeat("tick", 15))

expect play(third, miss).lives == 2 and play(third, miss).x == 14
expect play(play(play(third, miss), miss), miss).lives == 0
expect restore("bad save") == init(0)
expect restore(snapshot({ ..third, x: 80 })) == init(0)
expect restore(snapshot({ ..third, y: 12, frame: 1 })) == init(0)
expect restore(snapshot(summit)) == summit
expect List.fold(List.concat(miss, route), third, |m, key| restore(snapshot(update(m, 1, key)))) == { ..summit, lives: 2, score: 950, streak: 2, notice: "PERFECT bell! +200 (streak x2)" }

# Oracle: pause freezes flight ticks and controls, drops time.tick subscription,
# persists across snapshot/restore with strict bool validation, and reset clears it.
expect {
    flying = play(init(0), ["x", "tick"])
    paused = update(flying, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    p_snap = snapshot(paused)
    bad_num = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":123")
    bad_str = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":\"true\"")
    bad_null = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":null")
    forged_won = snapshot({ ..summit, paused: Bool.True })
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "a") == paused
        and wants(paused) == "{}"
        and Str.contains(wants(flying), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and Str.contains(view(paused), "Buttons:")
        and Str.contains(records(paused), "\"paused\":true")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(p_snap) == paused
        and restore(bad_num) == init(0)
        and restore(bad_str) == init(0)
        and restore(bad_null) == init(0)
        and restore(forged_won) == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(summit, 1, "pause") == summit
}

# Declared buttons work verbatim, and keys / words / symbols / arrows,
# in any case with surrounding space, are the same commands.
expect {
    paused_ledge = play(init(0), ["Jump", "Pause"])
    play(init(0), ["Left"]).aim == "<"
        and play(init(0), ["Right"]).aim == ">"
        and play(init(0), ["Brake"]).aim == "|"
        and play(init(0), ["Jump"]).frame == 1
        and play(init(0), ["A"]).aim == "<"
        and play(init(0), ["D"]).aim == ">"
        and play(init(0), ["S"]).aim == "|"
        and play(init(0), ["X"]).frame == 1
        and play(init(0), ["W"]).frame == 1
        and play(init(0), ["  launch  "]).frame == 1
        and play(init(0), ["ArrowLeft"]).aim == "<"
        and play(init(0), ["<"]).aim == "<"
        and play(init(0), ["STOP"]).aim == "|"
        and paused_ledge.paused
        and Str.contains(view(paused_ledge), "[Resume] [Reset] [Help]")
        and !update(paused_ledge, 1, "Resume").paused
        and update(paused_ledge, 1, "Reset") == init(0)
        and update(paused_ledge, 1, "Help").show_help
        and play(init(0), ["Help"]).show_help
        and update(third, 1, "Reset") == init(0)
}

# Invalid or inapplicable input explains itself instead of going silent.
expect {
    Str.contains(play(init(0), ["bogus"]).notice, "Unknown command")
        and Str.contains(play(init(0), ["tick"]).notice, "Jump first")
        and Str.contains(play(init(0), ["step"]).notice, "Jump first")
        and play(init(0), ["Jump", "Jump"]).frame == 1
        and Str.contains(play(init(0), ["Jump", "Jump"]).notice, "Already airborne")
        and Str.contains(update(init(0), 1, "resume").notice, "Not paused")
        and play(init(0), ["Pause", "Pause"]).paused
        and Str.contains(play(init(0), ["Pause", "Pause"]).notice, "Already paused")
        and Str.contains(play(init(0), ["{\"cap\":\"nope\"}"]).notice, "Unknown command")
}

# Goal, next-bell hint with brake timing, aim warning, grade, buttons.
expect {
    edge = { ..init(0), x: 9, y: 5, bells: 2 }
    Str.contains(view(init(0)), "GOAL: ring 5 bells before 3 splashes")
        and Str.contains(view(init(0)), "[Left] [Right] [Brake] [Jump] [Pause] [Help] [Reset]")
        and Str.contains(view(init(0)), "Next bell * is 4 right")
        and Str.contains(view(init(0)), "Tick 320ms")
        and Str.contains(view(third), "Next bell * is 2 left")
        and Str.contains(view(third), "Brake after 2 tick")
        and Str.contains(view(third), "Aim is > - switch first")
        and Str.contains(view(edge), "too far for one jump")
        and Str.contains(view(edge), "Re-centre")
        and grade(summit) == "S"
        and grade({ ..summit, score: 800 }) == "C"
        and Str.contains(view(summit), "Grade S")
        and Str.contains(view(summit), "[Reset] [Help]")
        and Str.contains(records(summit), "\"grade\":\"S\"")
}

# Win to completion using only button labels and tick.
expect {
    jump_words = ["Jump", "tick", "tick", "tick", "tick"]
    won_words = play(play(play(play(init(0), jump_words), jump_words), jump_words), ["Left", "Jump", "tick", "tick", "Brake", "tick", "tick", "Left", "Jump", "tick", "tick", "tick", "Brake", "tick"])
    won_words.bells == 5
        and won_words.lives == 3
        and won_words.score == 1250
        and Str.contains(records(won_words), "\"outcome\":\"won\"")
        and update(won_words, 1, "Replay") == init(0)
}

# Lose to completion: three splashes from the third bell.
expect {
    miss_words = List.concat(["Right", "Jump"], List.repeat("tick", 15))
    lost = play(play(play(third, miss_words), miss_words), miss_words)
    lost.lives == 0
        and lost.bells == 3
        and Str.contains(lost.notice, "Out of lives")
        and Str.contains(records(lost), "\"outcome\":\"lost\"")
        and Str.contains(view(lost), "Grade F")
        and Str.contains(view(lost), "[Reset] [Help]")
        and !Str.contains(view(lost), "[Jump]")
        and wants(lost) == "{}"
        and update(lost, 1, "again") == init(0)
}

# Legacy v1 snapshots still restore, feedback notices round-trip in v2,
# and the off-centre re-centre jump the hint describes really lands.
expect {
    bogus = play(init(0), ["bogus"])
    edge = { ..init(0), x: 9, y: 5, bells: 2 }
    recentred = play(edge, ["Right", "Jump", "tick", "Brake", "tick", "tick", "tick", "tick", "tick"])
    restore(snapshot_v1(third)) == { ..third, score: 0, streak: 0, notice: "Land on * to ring the next bell" }
        and restore(snapshot(bogus)) == bogus
        and recentred.x == 10
        and recentred.y == 5
        and recentred.bells == 2
        and recentred.frame == 0
}

# Bracketed button labels typed verbatim are the same commands, and
# the view declares GOAL / DANGER / state-aware Buttons rows.
expect {
    play(init(0), ["[Left]"]).aim == "<"
        and play(init(0), [" [ jump ] "]).frame == 1
        and play(init(0), ["[BRAKE]"]).aim == "|"
        and play(init(0), ["[?]"]).show_help
        and Str.contains(view(init(0)), "GOAL: ring 5 bells before 3 splashes")
        and Str.contains(view(init(0)), "DANGER: miss every roof and splash (3 lives left)")
        and Str.contains(view(init(0)), "Buttons: [Left] [Right] [Brake] [Jump] [Pause] [Help] [Reset]")
        and Str.contains(view(summit), "Buttons: [Reset] [Help]")
        and Str.contains(view(summit), "DANGER: none")
        and update(summit, 1, "[Reset]") == init(0)
}

# Forged snapshots cannot bank unreachable score/streak or inject a
# notice; genuine summit and mid-climb saves still round-trip.
expect {
    restore(snapshot({ ..init(0), score: 1250 })) == init(0)
        and restore(snapshot({ ..summit, score: 2000 })) == init(0)
        and restore(snapshot({ ..summit, score: 700 })) == init(0)
        and restore(snapshot({ ..summit, streak: 0 })) == init(0)
        and restore(snapshot({ ..third, streak: 5 })) == init(0)
        and restore(snapshot({ ..third, score: 625 })) == init(0)
        and restore(snapshot({ ..third, notice: "Buttons: [Cheat]" })) == init(0)
        and restore(snapshot(summit)) == summit
        and restore(snapshot(third)) == third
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
