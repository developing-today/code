import lib.RocJson

# One input byte per tick. The low trit chooses the lane change, the
# next triplet selects high gear and the upper six codes request a jump.
# '@' is stationary, 'A' through 'L' are the twelve driving choices.
Model : {
    mirror : Bool,
    row : U64,
    x : U64,
    air : U64,
    cooldown : U64,
    stars : U64,
    fallen : Bool,
    choice : U8,
    tape : List(U8),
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
init = |seed| {
    mirror: seed % 2 == 1,
    row: 0,
    x: 8,
    air: 0,
    cooldown: 0,
    stars: 0,
    fallen: Bool.False,
    choice: 64,
    tape: [],
}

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
        { ..m, row: row, air: down(m.air), cooldown: down(m.cooldown), fallen: fell, stars: m.stars + earned }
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
            cooldown: if jump { 9 } else { m.cooldown },
            choice: if fast(code) { 68 } else { 65 },
            tape: List.append(m.tape, code),
        })
        if fast(code) { step(next) } else { next }
    }

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    key = if List.len(Str.to_utf8(ev)) <= 512 { trim_ascii(ev) } else { "" }
    code = m.choice
    if key == "reset" {
        init(if m.mirror { 1 } else { 0 })
    } else if over(m) {
        m
    } else if code == 64 {
        if key == "w" { { ..m, choice: 65 } } else { m }
    } else if key == "tick" {
        drive(m, code)
    } else if key == "a" or key == "d" {
        base = code - ((code - 65) % 3)
        { ..m, choice: if key == "a" { base + 1 } else { base + 2 } }
    } else if key == "w" and !fast(code) {
        { ..m, choice: code + 3 }
    } else if key == "s" and fast(code) {
        { ..m, choice: code - 3 }
    } else if key == "x" and code < 71 and can_jump(m) {
        { ..m, choice: code + 6 }
    } else {
        match RocJson.decode(key) {
            Ok(doc) => if string_field(doc, "cap") == "time.tick" { drive(m, code) } else { m }
            Err(_) => m
        }
    }
}

score : Model -> U64
score = |m| m.row * 10 + m.stars * 20 - List.len(m.tape)

outcome : Model -> Str
outcome = |m| if m.fallen { "fell" } else if m.row == 64 { "finished" } else { "in_progress" }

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
    status = if m.fallen { "Fell! reset to retry" } else if m.row == 64 { "Summit! reset for a new run" } else if m.choice == 64 { "W to start. Aim for stars (*)" } else { "A/D steer W/S gear X jump gaps" }
    "SWITCHBACK   ${m.row.to_str()}/64   ${score(m).to_str()} pts\n${board}\nGear ${gear}   Jump ${lift}\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if over(m) or m.choice == 64 { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:300\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    result = outcome(m)
    points = score(m).to_str()
    row = m.row.to_str()
    "{\"row\":${row},\"stars\":${m.stars.to_str()},\"ticks\":${List.len(m.tape).to_str()},\"app_result\":{\"app_id\":\"switchback\",\"result_kind\":\"completion\",\"players\":[\"rider\"],\"score\":${points},\"outcome\":\"${result}\",\"summary\":\"${result} at ${row}/64, ${points} points\"}}"
}

# Recompute the state from at most 64 choices. In particular, a save
# cannot override collision results, spent jump charges or the score.
snapshot : Model -> Str
snapshot = |m| bytes_to_str(List.concat([83, 49, if m.mirror { 49 } else { 48 }, m.choice], m.tape), "")

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    match List.get(bytes, 3) {
        Ok(pending) => {
            tape = List.drop_first(bytes, 4)
            side = match List.get(bytes, 2) {
                Ok(value) => value
                Err(_) => 48
            }
            if List.len(tape) > 64 or pending < 64 or pending > 76 or (pending == 64 and !List.is_empty(tape)) {
                init(0)
            } else {
                replay = List.fold(tape, init(if side == 49 { 1 } else { 0 }), drive)
                candidate = if over(replay) or !valid(replay, pending) { replay } else { { ..replay, choice: pending } }
                if snapshot(candidate) == text { candidate } else { init(0) }
            }
        }
        Err(_) => init(0)
    }
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

field = |value, name|
    match RocJson.get(value, name) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, name|
    match RocJson.as_string(field(value, name)) {
        Ok(text) => text
        Err(_) => ""
    }

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

# Rule oracles: three straight ticks overshoot the edge. A pit needs two
# cells of airtime. Following the centreline collects all fifteen stars.
expect run(["tick"]) == init(0)
expect run(["w", "tick"]) == run(["w", "{\"cap\":\"time.tick\"}"])
expect run(["w", "tick", "tick", "tick"]).fallen
expect run(["w", "w", "tick", "s", "d", "tick"]).row == 3
expect run(["w", "x", "a", "reset"]) == init(0)

summit : Model
summit = List.fold(List.repeat("", 64), run(["w"]), |m, _z| {
    p = m.row % 32
    key = if p < 4 or p >= 28 { "d" } else if p >= 12 and p < 20 { "a" } else if p % 16 == 9 { "x" } else { "" }
    update(update(m, 1, key), 0, "tick")
})

expect outcome(summit) == "finished" and summit.stars == 15 and score(summit) == 876
expect update(summit, 1, "tick") == summit and wants(summit) == "{}"
expect restore(snapshot(summit)) == summit
expect restore("S10A?") == init(0)
expect restore("S10AAAAA") == init(0)
expect restore("S10GG") == init(0)
expect restore(snapshot(init(1))) == init(1)
expect {
    ramp = run(["w", "d", "tick", "d", "tick", "d", "tick", "d", "tick", "tick", "tick", "tick", "tick", "tick"])
    update(ramp, 0, "tick").fallen and !update(update(ramp, 1, "x"), 0, "tick").fallen
}
expect {
    pending = run(["w", "d", "tick", "x", "w", "d"])
    restore(snapshot(pending)) == pending
}
