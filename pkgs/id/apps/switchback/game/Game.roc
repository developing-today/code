import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# One input byte per tick. The low trit chooses the lane change, the
# next triplet selects high gear and the upper six codes request a jump.
# '@' is stationary, 'A' through 'L' are the twelve driving choices.
# Commands are canonicalised (case-insensitive, word aliases) before
# they can touch the choice or the tape, so every spelling of a move
# records the identical tape byte.
Model : {
    mirror : Bool,
    level : U64,
    row : U64,
    x : U64,
    air : U64,
    cooldown : U64,
    stars : U64,
    fallen : Bool,
    choice : U8,
    tape : List(U8),
    combo : U64,
    points : U64,
    hints : U64,
    notice : Str,
    paused : Bool,
    show_help : Bool,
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

init_with : Bool, U64 -> Model
init_with = |mirror, level| {
    mirror: mirror,
    level: level,
    row: 0,
    x: 8,
    air: 0,
    cooldown: 0,
    stars: 0,
    fallen: Bool.False,
    choice: 64,
    tape: [],
    combo: 0,
    points: 0,
    hints: 0,
    notice: "w to launch. Aim for stars (*)",
    paused: Bool.False,
    show_help: Bool.False,
    difficulty: "normal",
    refused_caps: [],
}

init : U64 -> Model
init = |seed| init_with(seed % 2 == 1, 1)

# Two switchbacks with jump lanes on the straights.
centre : Bool, U64 -> U64
centre = |mirror, row| {
    p = row % 32
    x = if p <= 4 { 8 + p } else if p <= 12 { 12 } else if p <= 20 { 24 - p } else if p <= 28 { 4 } else { p - 24 }
    if mirror { 16 - x } else { x }
}

gap : U64 -> Bool
gap = |row| row % 16 == 10 or row % 16 == 11

star : U64 -> Bool
star = |row| row % 4 == 0 and row > 0 and row < 64

over : Model -> Bool
over = |m| m.fallen or m.row == 64

fast : U8 -> Bool
fast = |code| code >= 65 and (code - 65) % 6 >= 3

down : U64 -> U64
down = |n| if n == 0 { 0 } else { n - 1 }

# A launch needs two airborne cells and a landing before or at the goal.
can_jump : Model -> Bool
can_jump = |m| m.cooldown == 0 and m.row <= 61

valid : Model, U8 -> Bool
valid = |m, code| code >= 65 and code <= 76 and (code < 71 or can_jump(m))

# Higher levels recharge the glider more slowly (capped so the jump
# lanes stay reachable) and tick faster; the course itself is fixed.
recharge : Model -> U64
recharge = |m| 9 + (if m.level >= 5 { 4 } else { m.level - 1 })

tick_ms : Model -> U64
tick_ms = |m| {
    base = 300 - 2 * m.row
    cut = 20 * (m.level - 1) + (if m.difficulty == "hard" { 25 } else { 0 })
    boost_ms = if m.difficulty == "easy" { 40 } else { 0 }
    if base + boost_ms <= 90 + cut { 90 } else { base + boost_ms - cut }
}

# Walk each intermediate cell even in high gear. Two cells are airborne,
# then the third must be on the road. A gap is never a valid landing.
step : Model -> Model
step = |m|
    if over(m) {
        m
    } else {
        row = m.row + 1
        c = centre(m.mirror, row)
        fell = m.air == 0 and (gap(row) or m.x + 2 < c or m.x > c + 2)
        earned = if m.air == 0 and star(row) and m.x == c { 1 } else { 0 }
        missed = star(row) and earned == 0
        combo = if earned == 1 { m.combo + 1 } else if missed { 0 } else { m.combo }
        edge = !fell and m.air == 0 and (m.x + 2 == c or m.x == c + 2)
        points = m.points + (if earned == 1 { 20 * combo } else { 0 }) + (if edge { 2 } else { 0 })
        notice =
            if fell and gap(row) { "LOSE - fell in the gap at row ${row.to_str()}! x jumps gaps; reset to retry, next for harder" }
            else if fell { "LOSE - off the edge at row ${row.to_str()}! reset to retry, next for harder" }
            else if row == 64 { "WIN - summit! next for a harder level, reset to ride again" }
            else if earned == 1 { "Star! Combo x${combo.to_str()}" }
            else if missed { "Star missed - combo lost" }
            else if edge { "Edge riding +2" }
            else { m.notice }
        {
            ..m, row: row, air: down(m.air), cooldown: down(m.cooldown),
            fallen: fell, stars: m.stars + earned,
            combo: combo, points: points, notice: notice,
        }
    }

drive : Model, U8 -> Model
drive = |m, code|
    if over(m) or !valid(m, code) {
        m
    } else {
        steering = (code - 65) % 3
        x = if steering == 1 { down(m.x) } else if steering == 2 and m.x < 16 { m.x + 1 } else { m.x }
        jump = code >= 71
        next = step({
            ..m,
            x: x,
            air: if jump { 2 } else { m.air },
            cooldown: if jump { recharge(m) } else { m.cooldown },
            choice: (if fast(code) { 68 } else { 65 }) + steering,
            notice: if jump { "Airborne!" } else { m.notice },
            tape: List.append(m.tape, code),
        })
        if fast(code) { step(next) } else { next }
    }

# Every spelling of a command collapses to one canonical token before
# it is acted on, so aliases can never fork the tape or the snapshot.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "start" or key == "Start" or key == "START" or key == "W start" or key == "fast" or key == "Fast" or key == "FAST" or key == "up" or key == "Up" or key == "UP" { "w" }
    else if key == "s" or key == "S" or key == "slow" or key == "Slow" or key == "SLOW" or key == "down" or key == "Down" or key == "DOWN" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" { "d" }
    else if key == "e" or key == "E" or key == "straight" or key == "Straight" or key == "STRAIGHT" or key == "centre" or key == "center" or key == "Centre" or key == "Center" { "e" }
    else if key == "x" or key == "X" or key == "jump" or key == "Jump" or key == "JUMP" { "x" }
    else if key == "p" or key == "P" or key == "P resume" { "p" }
    else if key == "pause" or key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "resume" or key == "Resume" or key == "RESUME" { "resume" }
    else if key == "help" or key == "Help" or key == "HELP" or key == "h" or key == "H" or key == "?" { "help" }
    else if key == "hint" or key == "Hint" or key == "HINT" { "hint" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "retry" or key == "Retry" or key == "RETRY" or key == "again" or key == "Again" or key == "AGAIN" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" { "next" }
    else if key == "tick" or key == "Tick" or key == "TICK" { "tick" }
    else { key }

# The queued steering applied to the current lane: where the next tick
# actually puts the rider, which is what danger and hints judge.
queued_x : Model -> U64
queued_x = |m|
    if m.choice < 65 { m.x }
    else if (m.choice - 65) % 3 == 1 { down(m.x) }
    else if (m.choice - 65) % 3 == 2 and m.x < 16 { m.x + 1 }
    else { m.x }

hint_text : Model -> Str
hint_text = |m| {
    row = m.row + 1
    c = centre(m.mirror, row)
    steer = if m.x < c { "d (steer right)" } else if m.x > c { "a (steer left)" } else { "e (straight)" }
    if m.choice == 64 { "Hint: w launches; then steer d toward the first star" }
    else if m.choice >= 71 { "Hint: jump armed - tick, then land near the centreline" }
    else if m.air > 0 { "Hint: airborne - line up the landing with a/d" }
    else if gap(row) {
        if can_jump(m) { "Hint: x now - gap on the next row" } else { "Hint: gap next row and the glider is spent - steer for the edge and hope" }
    }
    else if gap(row + 1) { "Hint: advance one row, then x from the JUMP marker" }
    else if star(row) { "Hint: ${steer} - star on the centreline next row" }
    else { "Hint: ${steer} toward the centreline" }
}

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        raw = if List.len(Str.to_utf8(ev)) <= 512 { RocText.trim(ev) } else { "" }
        if Str.starts_with(raw, "difficulty ") {
            raw_d = Str.drop_prefix(raw, "difficulty ")
            match Cohort.parse_difficulty(raw_d) {
                Ok(d) => { ..m_cap, difficulty: d, show_help: Bool.False, notice: "Difficulty: ${d}" }
                Err(_) => { ..m_cap, show_help: Bool.False, notice: "Difficulty must be easy, normal, or hard" }
            }
        } else {
            key = canonical(raw)
            code = m_cap.choice
            if key == "reset" {
                # Reset keeps the setup: same course orientation, level, and difficulty.
                { ..init_with(m_cap.mirror, m_cap.level), difficulty: m_cap.difficulty, refused_caps: m_cap.refused_caps }
            } else if key == "next" {
                if over(m_cap) {
                    level = if m_cap.level >= 9 { 9 } else { m_cap.level + 1 }
                    { ..init_with(m_cap.mirror, level), difficulty: m_cap.difficulty, refused_caps: m_cap.refused_caps, notice: "Level ${level.to_str()} - faster ticks, slower glider recharge. w to launch" }
        } else {
            { ..m, notice: "next unlocks after a WIN or LOSE - finish this run first", show_help: Bool.False }
        }
    } else if key == "help" {
        { ..m, show_help: !m.show_help }
    } else if over(m) {
        # Host ticks after the finish are inert; anything else is told why.
        match RocJson.decode(key) {
            Ok(_) => m
            Err(_) => if key == "tick" { m } else { { ..m, notice: "Run over - next for a harder level, reset to ride again", show_help: Bool.False } }
        }
    } else if key == "pause" {
        if m.paused { { ..m, notice: "Already paused - p or resume to ride", show_help: Bool.False } }
        else { { ..m, paused: Bool.True, show_help: Bool.False, notice: "Paused - p or resume to ride" } }
    } else if key == "resume" {
        if m.paused { { ..m, paused: Bool.False, show_help: Bool.False, notice: "Resumed" } }
        else { { ..m, notice: "Not paused - already riding", show_help: Bool.False } }
    } else if key == "p" {
        { ..m, paused: !m.paused, show_help: Bool.False, notice: if m.paused { "Resumed" } else { "Paused - p or resume to ride" } }
    } else if m.paused {
        match RocJson.decode(key) {
            Ok(_) => m
            Err(_) => if key == "tick" { m } else { { ..m, notice: "Paused - p or resume first (reset restarts)", show_help: Bool.False } }
        }
    } else if code == 64 {
        if key == "w" { { ..m, choice: 65, show_help: Bool.False, notice: "Launched! a/d steer, w/s gears, x jumps gaps" } }
        else if key == "hint" { { ..m, notice: hint_text(m), show_help: Bool.False } }
        else if key == "tick" { { ..m, notice: "Not launched yet - w to launch", show_help: Bool.False } }
        else {
            match RocJson.decode(key) {
                Ok(_) => m
                Err(_) => { ..m, notice: "Not launched yet - w to launch (help lists commands)", show_help: Bool.False }
            }
        }
    } else if key == "hint" {
        # A hint costs 15 points and never touches the choice or tape;
        # the charge is recorded in the snapshot, so restoring cannot
        # refund it. Nine hints per run at most.
        if m.hints >= 9 { { ..m, notice: "No hints left this run (9 used)", show_help: Bool.False } }
        else { { ..m, hints: m.hints + 1, notice: "${hint_text(m)} (-15 pts)", show_help: Bool.False } }
    } else if key == "tick" {
        drive(m, code)
    } else if key == "a" or key == "d" {
        base = code - ((code - 65) % 3)
        { ..m, choice: if key == "a" { base + 1 } else { base + 2 }, show_help: Bool.False, notice: if key == "a" { "Steering left queued for the next tick" } else { "Steering right queued for the next tick" } }
    } else if key == "w" {
        if fast(code) { { ..m, notice: "Already in high gear (two rows per tick)", show_help: Bool.False } }
        else { { ..m, choice: code + 3, show_help: Bool.False, notice: "High gear - two rows per tick, mind the bends" } }
    } else if key == "s" {
        if fast(code) { { ..m, choice: code - 3, show_help: Bool.False, notice: "Low gear - one row per tick" } }
        else { { ..m, notice: "Already in low gear (one row per tick)", show_help: Bool.False } }
    } else if key == "x" {
        if code >= 71 { { ..m, notice: "Jump already armed for the next tick", show_help: Bool.False } }
        else if m.row > 61 { { ..m, notice: "Too late to jump - no room to land before the goal", show_help: Bool.False } }
        else if m.cooldown > 0 { { ..m, notice: "Glider recharging - ready in ${m.cooldown.to_str()} rows", show_help: Bool.False } }
        else { { ..m, choice: code + 6, show_help: Bool.False, notice: "Jump armed - next tick you are airborne for two rows" } }
    } else if key == "e" {
        if (code - 65) % 3 == 0 { { ..m, notice: "Already steering straight", show_help: Bool.False } }
        else { { ..m, choice: code - ((code - 65) % 3), show_help: Bool.False, notice: "Steering straight queued for the next tick" } }
    } else {
        match RocJson.decode(key) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { drive(m_cap, code) } else { m_cap }
            Err(_) => { ..m_cap, notice: "Unknown command - the Buttons row shows exact commands (help explains)", show_help: Bool.False }
        }
    }
        }
    }
}

score : Model -> U64
score = |m| {
    total = m.row * 10 + m.points + (if m.row == 64 { (m.level - 1) * 250 } else { 0 })
    penalty = List.len(m.tape) + m.hints * 15
    base = if total > penalty { total - penalty } else { 0 }
    Cohort.difficulty_score_bonus(base, m.difficulty)
}

grade : Model -> Str
grade = |m|
    if m.row == 64 {
        if m.stars >= 13 { "S" } else if m.stars >= 10 { "A" } else if m.stars >= 7 { "B" } else if m.stars >= 4 { "C" } else { "D" }
    } else if m.fallen {
        if m.row >= 48 { "D" } else { "F" }
    } else { "-" }

outcome : Model -> Str
outcome = |m| if m.fallen { "fell" } else if m.row == 64 { "finished" } else { "in_progress" }

danger_text : Model -> Str
danger_text = |m| {
    row = m.row + 1
    c = centre(m.mirror, row)
    qx = queued_x(m)
    landing = if m.choice >= 71 { m.row + 3 } else if m.air > 0 { m.row + m.air + 1 } else { row }
    lc = centre(m.mirror, landing)
    if over(m) { "Ahead: run over" }
    else if m.choice == 64 { "Ahead: the first bend - launch with w" }
    else if landing != row and landing <= 64 and (gap(landing) or qx + 2 < lc or qx > lc + 2) { "DANGER: landing row ${landing.to_str()} is off the road - steer a/d now" }
    else if m.choice >= 71 or m.air > 0 { "Ahead: airborne over the gap, landing row ${landing.to_str()}" }
    else if gap(row) {
        if can_jump(m) { "DANGER: gap on the next row - x to jump NOW" } else { "DANGER: gap on the next row and the glider is spent" }
    }
    else if gap(row + 1) { "DANGER: gap in two rows - x from the JUMP marker next row" }
    else if qx + 2 < c or qx > c + 2 { "DANGER: queued lane leaves the road next row - steer a/d" }
    else if qx + 2 == c or qx == c + 2 { "DANGER: queued lane rides the edge next row (+2 if you hold it)" }
    else { "Ahead: clear" }
}

row_text : Model, U64 -> Str
row_text = |m, row| {
    c = centre(m.mirror, row)
    line = List.map_with_index(List.repeat("", 17), |_z, x|
        if row == m.row and x == m.x {
            if m.fallen { "X" } else if m.cooldown >= 7 { "^" } else { "@" }
        } else if x + 2 < c or x > c + 2 or row > 64 {
            " "
        } else if gap(row) {
            "~"
        } else if row == 64 {
            "="
        } else if x == c and star(row) {
            "*"
        } else if x + 2 == c or x == c + 2 {
            "|"
        } else {
            "."
        })
    label = if row > 64 { "" } else if row == 64 { "GOAL" } else if gap(row) { "GAP" } else if row % 16 == 9 { "JUMP" } else { row.to_str() }
    road = Str.join_with(line, "")
    "  ${road}  ${label}"
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 10), |_z, i| row_text(m, m.row + 9 - i))
    board = Str.join_with(rows, "\n")
    gear = if m.choice == 64 { "N" } else if fast(m.choice) { "2" } else { "1" }
    lift = if m.choice >= 71 { "armed" } else if m.row > 61 { "landing" } else if can_jump(m) { "ready" } else { m.cooldown.to_str() }
    paused_tag = if m.paused { "   PAUSED" } else { "" }
    next_level = if m.level >= 9 { 9 } else { m.level + 1 }
    banner =
        if m.row == 64 { "WIN - grade ${grade(m)}, ${score(m).to_str()} pts. next = level ${next_level.to_str()} harder, reset = ride level ${m.level.to_str()} again\n" }
        else if m.fallen { "LOSE - grade ${grade(m)}, fell at row ${m.row.to_str()}/64, ${score(m).to_str()} pts. reset = retry level ${m.level.to_str()}, next = harder\n" }
        else { "" }
    controls = "Controls: w launch/high gear  s low gear  a/d steer  e straight  x jump  hint (-15)  p pause  help  reset (keeps level)  next (harder, after WIN/LOSE)"
    buttons =
        if over(m) { "Buttons: [next] [reset] [help]" }
        else if m.paused { "Buttons: [p] [help] [reset]" }
        else if m.choice == 64 { "Buttons: [w] [hint] [p] [help] [reset]" }
        else { "Buttons: [a] [d] [e] [w] [s] [x] [hint] [p] [help] [reset]" }
    status =
        if m.show_help { "Help: stay on the road (| edges), x jumps ~ gaps from JUMP rows, * stars build combo. Steer before the tick; high gear crosses two rows. hint costs 15. Send help again to close." }
        else if m.paused { "PAUSED - p/resume to ride, reset restarts this level" }
        else { m.notice }
    "SWITCHBACK level ${m.level.to_str()}   ${m.row.to_str()}/64   ${score(m).to_str()} pts   stars ${m.stars.to_str()} combo x${m.combo.to_str()} hints ${m.hints.to_str()}${paused_tag}\nGOAL: reach row 64 alive - stars +combo, edge +2, tick -1, hint -15\n${banner}${board}\nGear ${gear}   Jump ${lift}   tick ${tick_ms(m).to_str()}ms\n${danger_text(m)}\n${status}\n${controls}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if over(m) or m.choice == 64 or m.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(m).to_str()}\"],\"requests\":[]}" }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    result = outcome(m)
    points = score(m).to_str()
    row = m.row.to_str()
    paused_json = if m.paused { "true" } else { "false" }
    "{\"row\":${row},\"level\":${m.level.to_str()},\"stars\":${m.stars.to_str()},\"hints\":${m.hints.to_str()},\"grade\":\"${grade(m)}\",\"ticks\":${List.len(m.tape).to_str()},\"paused\":${paused_json},\"app_result\":{\"app_id\":\"switchback\",\"result_kind\":\"completion\",\"players\":[\"rider\"],\"score\":${points},\"outcome\":\"${result}\",\"summary\":\"${result} grade ${grade(m)} level ${m.level.to_str()} at ${row}/64, ${points} points\"}}"
}

digit_byte : U64 -> U8
digit_byte = |n|
    if n >= 9 { 57 } else if n == 8 { 56 } else if n == 7 { 55 } else if n == 6 { 54 }
    else if n == 5 { 53 } else if n == 4 { 52 } else if n == 3 { 51 } else if n == 2 { 50 }
    else if n == 1 { 49 } else { 48 }

digit_value : U8 -> U64
digit_value = |b|
    if b == 57 { 9 } else if b == 56 { 8 } else if b == 55 { 7 } else if b == 54 { 6 }
    else if b == 53 { 5 } else if b == 52 { 4 } else if b == 51 { 3 } else if b == 50 { 2 }
    else if b == 49 { 1 } else { 0 }

# Snapshot v2: "S2" mirror level hints flags choice tape-length tape
# notice. Recompute the state from at most 64 choices: a save cannot
# override collision results, spent jump charges, hints or the score.
# Legacy v1 saves ("S1" mirror choice tape, trailing 'P' for paused)
# still restore, at level 1 with no hints.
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
    flags = (if m.paused { 1 } else { 0 }) + (if m.show_help { 2 } else { 0 })
    tape_len = List.len(m.tape)
    header = [83, 50, if m.mirror { 49 } else { 48 }, digit_byte(m.level), digit_byte(m.hints), digit_byte(flags), m.choice, digit_byte(tape_len / 10), digit_byte(tape_len % 10)]
    RocText.text_of(List.concat(List.concat(header, m.tape), Str.to_utf8(m.notice)))
}

legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
    base = List.concat([83, 49, if m.mirror { 49 } else { 48 }, m.choice], m.tape)
    bytes = if m.paused { List.append(base, 80) } else { base }
    RocText.text_of(bytes)
}

finish_restore : Model, U8, U64, Bool, Bool, Str -> Model
finish_restore = |replay, pending, hints, paused, help, notice| {
    base = { ..replay, hints: hints, show_help: help, notice: notice }
    chosen = if over(base) or !valid(base, pending) { base } else { { ..base, choice: pending } }
    if paused and !over(chosen) { { ..chosen, paused: Bool.True } } else { chosen }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    raw_bytes = Str.to_utf8(text)
    version = List.get(raw_bytes, 1) ?? 0
    if version == 50 {
        mirror_byte = List.get(raw_bytes, 2) ?? 0
        level_byte = List.get(raw_bytes, 3) ?? 0
        hints_byte = List.get(raw_bytes, 4) ?? 0
        flags_byte = List.get(raw_bytes, 5) ?? 0
        pending = List.get(raw_bytes, 6) ?? 0
        tape_len = digit_value(List.get(raw_bytes, 7) ?? 0) * 10 + digit_value(List.get(raw_bytes, 8) ?? 0)
        tape = List.map_with_index(List.repeat("", tape_len), |_z, i| List.get(raw_bytes, 9 + i) ?? 0)
        notice = RocText.text_of(List.drop_first(raw_bytes, 9 + tape_len))
        if List.len(raw_bytes) < 9 + tape_len or tape_len > 64 or (mirror_byte != 48 and mirror_byte != 49)
            or level_byte < 49 or level_byte > 57 or hints_byte < 48 or hints_byte > 57
            or flags_byte < 48 or flags_byte > 51 or pending < 64 or pending > 76
            or (pending == 64 and !List.is_empty(tape)) {
            init(0)
        } else {
            replay = List.fold(tape, init_with(mirror_byte == 49, digit_value(level_byte)), drive)
            candidate = finish_restore(replay, pending, digit_value(hints_byte), flags_byte == 49 or flags_byte == 51, flags_byte >= 50, notice)
            if snapshot(candidate) == text { candidate } else { init(0) }
        }
    } else if version == 49 {
        raw_len = List.len(raw_bytes)
        is_paused = raw_len >= 5 and (List.get(raw_bytes, raw_len - 1) ?? 0) == 80
        bytes = if is_paused { List.drop_last(raw_bytes, 1) } else { raw_bytes }
        mirror_byte = List.get(bytes, 2) ?? 0
        pending = List.get(bytes, 3) ?? 0
        tape = List.drop_first(bytes, 4)
        if List.len(bytes) < 4 or List.len(tape) > 64 or (mirror_byte != 48 and mirror_byte != 49)
            or pending < 64 or pending > 76 or (pending == 64 and !List.is_empty(tape)) {
            init(0)
        } else {
            replay = List.fold(tape, init(if mirror_byte == 49 { 1 } else { 0 }), drive)
            candidate = finish_restore(replay, pending, 0, is_paused, Bool.False, replay.notice)
            if legacy_snapshot(candidate) == text { candidate } else { init(0) }
        }
    } else {
        init(0)
    }
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

# Rule oracles: three straight ticks overshoot the edge. A pit needs two
# cells of airtime. Following the centreline collects all fifteen stars.
expect run(["tick"]).row == 0 and Str.contains(run(["tick"]).notice, "w to launch")
expect run(["w", "tick"]) == run(["w", "{\"cap\":\"time.tick\"}"])
expect run(["w", "tick", "tick", "tick"]).fallen
expect run(["w", "w", "tick", "s", "d", "tick"]).row == 3
expect run(["w", "x", "a", "reset"]) == init(0)

summit : Model
summit = List.fold(List.repeat("", 64), run(["w"]), |m, _z| {
    p = m.row % 32
    key = if p < 4 or p >= 28 { "d" } else if p >= 12 and p < 20 { "a" } else if p % 16 == 9 { "x" } else { "e" }
    update(update(m, 1, key), 0, "tick")
})

expect outcome(summit) == "finished" and summit.stars == 15 and summit.combo == 15
expect score(summit) == 2976 and grade(summit) == "S"
expect Str.contains(view(summit), "WIN") and Str.contains(view(summit), "Buttons: [next] [reset] [help]")
expect update(summit, 1, "tick") == summit and wants(summit) == "{}"
expect restore(snapshot(summit)) == summit
expect restore("S10A?") == init(0)
expect restore("S10AAAAA") == init(0)
expect restore("S10GG") == init(0)
expect restore(snapshot(init(1))) == init(1)
expect {
    ramp = run(["w", "d", "tick", "d", "tick", "d", "tick", "d", "tick", "e", "tick", "tick", "tick", "tick", "tick"])
    update(ramp, 0, "tick").fallen and !update(update(ramp, 1, "x"), 0, "tick").fallen
}
expect {
    pending = run(["w", "d", "tick", "x", "w", "d"])
    restore(snapshot(pending)) == pending
}

# Oracle: WIN/LOSE flow - next raises the level (faster ticks, slower
# recharge), reset keeps the level and orientation, next is locked
# mid-run, and a straight-line LOSE offers both ways back in.
expect {
    level2 = update(summit, 1, "next")
    launched2 = update(level2, 1, "w")
    lost = run(["w", "tick", "tick", "tick"])
    level2.level == 2
        and level2.row == 0
        and update(level2, 1, "reset").level == 2
        and update(run(["w", "tick"]), 1, "next").level == 1
        and Str.contains(update(run(["w", "tick"]), 1, "next").notice, "next unlocks")
        and Str.contains(wants(launched2), "time.tick:280")
        and Str.contains(view(lost), "LOSE")
        and grade(lost) == "F"
        and update(lost, 1, "next").level == 2
        and update(lost, 1, "reset") == init(0)
        and Str.contains(update(lost, 1, "a").notice, "Run over")
}

# Oracle: aliases are canonicalised before the tape - case and word
# spellings record identical state; unknown commands are never silent.
expect {
    run(["W", "D", "tick"]) == run(["w", "d", "tick"])
        and run(["start", "right", "TICK"]) == run(["w", "d", "tick"])
        and run(["W start", "Left", "tick"]).tape == run(["w", "a", "tick"]).tape
        and Str.contains(run(["w", "bogus"]).notice, "Unknown command")
        and run(["w", "bogus"]).tape == run(["w"]).tape
        and Str.contains(run(["a"]).notice, "w to launch")
        and Str.contains(run(["w", "s"]).notice, "Already in low gear")
        and Str.contains(run(["w", "w", "w"]).notice, "Already in high gear")
        and Str.contains(run(["w", "x", "x"]).notice, "already armed")
        and Str.contains(run(["w", "e"]).notice, "Already steering straight")
}

# Oracle: hints cost 15, never move the rider, survive snapshots (no
# refund by restore), and DANGER names the gap before it arrives.
expect {
    ramp = run(["w", "d", "tick", "d", "tick", "d", "tick", "d", "tick"])
    hinted = update(ramp, 1, "hint")
    marker = List.fold(List.repeat("", 5), update(ramp, 1, "e"), |m, _z| update(m, 1, "tick"))
    score(ramp) == 56
        and score(hinted) == 41
        and hinted.hints == 1
        and hinted.row == ramp.row
        and hinted.choice == ramp.choice
        and hinted.tape == ramp.tape
        and restore(snapshot(hinted)) == hinted
        and marker.row == 9
        and Str.contains(view(marker), "DANGER: gap on the next row - x to jump NOW")
        and Str.contains(update(marker, 1, "hint").notice, "x now")
        and Str.contains(view(ramp), "GOAL: reach row 64")
        and Str.contains(view(ramp), "Buttons: [a] [d] [e] [w] [s] [x] [hint] [p] [help] [reset]")
}

# Oracle: legacy v1 snapshots still restore (level 1, no hints), and a
# v2 snapshot preserves level, hints, pause, help and the notice.
expect {
    legacy_summit = legacy_snapshot(summit)
    dressed = update(update(update(update(update(summit, 1, "next"), 1, "w"), 1, "hint"), 1, "pause"), 1, "help")
    restore("S10@") == init(0)
        and restore(legacy_summit) == summit
        and restore("S10AP").paused
        and restore("S10AP").choice == 65
        and dressed.level == 2
        and dressed.hints == 1
        and dressed.paused
        and dressed.show_help
        and restore(snapshot(dressed)) == dressed
}

# Oracle: pause freezes ticks and steering, drops time.tick subscription,
# resumes cleanly, survives snapshot round-trip, and resets cleanly.
expect {
    active = run(["w", "d", "tick"])
    paused = update(active, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and Str.contains(update(paused, 1, "a").notice, "Paused")
        and update(paused, 1, "a").choice == paused.choice
        and wants(paused) == "{}"
        and Str.contains(wants(active), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "Buttons: [p] [help] [reset]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("S10APP") == init(0)
        and update(paused, 1, "reset") == init(0)
        and Str.contains(update(summit, 1, "pause").notice, "Run over")
}

# Oracle: help/legend/button row — help toggles without mutating run state and
# clears on next mutating command.
expect {
    active = run(["w"])
    helped = update(active, 1, "help")
    q_closed = update(helped, 1, "?")
    cleared = update(helped, 1, "d")
    p0 = update(active, 1, "pause")
    ph = update(p0, 1, "help")
    helped.show_help
        and !q_closed.show_help
        and q_closed == active
        and !cleared.show_help
        and cleared.choice == 67
        and Str.contains(view(helped), "Help: stay on the road")
        and ph.paused
        and ph.show_help
        and Str.contains(view(ph), "Help: stay on the road")
        and Str.contains(view(ph), "PAUSED")
        and view(ph) != view(p0)
        and Str.contains(view(active), "Controls: w launch/high gear")
        and Str.contains(view(active), "Buttons: [a]")
        and Str.contains(view(init(0)), "Buttons: [w] [hint] [p] [help] [reset]")
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly to step mode.
expect {
    launched = update(init(0), 0, "w")
    refused = update(launched, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":false,\"error\":\"cap_denied\"}")
    stepped = update(refused, 0, "tick")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":true}")
    Str.contains(wants(launched), "time.tick:300")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(refused.notice, "Step mode")
        and stepped.row == 1
        and Str.contains(wants(granted), "time.tick:300")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields, tick_ms, and score scaling.
expect {
    m_norm = update(update(init(0), 0, "w"), 0, "tick")
    m_hard = update(update(update(init(0), 0, "difficulty hard"), 0, "w"), 0, "tick")
    m_easy = update(update(update(init(0), 0, "difficulty easy"), 0, "w"), 0, "tick")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and tick_ms(m_hard) < tick_ms(m_norm)
        and tick_ms(m_easy) > tick_ms(m_norm)
        and score(m_hard) > score(m_norm)
}

# Oracle (R4.18): Distinct switchback road-racing physics — high gear advances 2 rows/tick, jump clears gaps.
expect {
    low = update(update(init(0), 0, "w"), 0, "tick")
    high = update(update(update(init(0), 0, "w"), 0, "w"), 0, "tick")
    jumped = update(update(update(init(0), 0, "w"), 0, "x"), 0, "tick")
    low.row == 1 and high.row == 2 and jumped.air == 1 and jumped.cooldown > 0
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
