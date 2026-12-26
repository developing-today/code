import lib.RocJson
import lib.RocText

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
    combo : U64,
    points : U64,
    notice : Str,
    paused : Bool,
    show_help : Bool,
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
    combo: 0,
    points: 0,
    notice: "W to start. Aim for stars (*)",
    paused: Bool.False,
    show_help: Bool.False,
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
        missed = star(row) and earned == 0
        combo = if earned == 1 { m.combo + 1 } else if missed { 0 } else { m.combo }
        edge = !fell and m.air == 0 and (m.x + 2 == c or m.x == c + 2)
        points = m.points + (if earned == 1 { 20 * combo } else { 0 }) + (if edge { 2 } else { 0 })
        notice =
            if fell and gap(row) { "Fell in the gap! X jumps - reset to retry" }
            else if fell { "Off the edge! reset to retry" }
            else if row == 64 { "Summit! reset for a new run" }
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
            cooldown: if jump { 9 } else { m.cooldown },
            choice: (if fast(code) { 68 } else { 65 }) + steering,
            notice: if jump { "Airborne!" } else { m.notice },
            tape: List.append(m.tape, code),
        })
        if fast(code) { step(next) } else { next }
    }

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    key = if List.len(Str.to_utf8(ev)) <= 512 { RocText.trim(ev) } else { "" }
    code = m.choice
    if key == "reset" {
        init(if m.mirror { 1 } else { 0 })
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if over(m) {
        m
    } else if key == "pause" {
        { ..m, paused: Bool.True, show_help: Bool.False }
    } else if key == "resume" {
        { ..m, paused: Bool.False, show_help: Bool.False }
    } else if key == "p" or key == "P" {
        { ..m, paused: !m.paused, show_help: Bool.False }
    } else if m.paused {
        m
    } else if code == 64 {
        if key == "w" { { ..m, choice: 65, show_help: Bool.False } } else { m }
    } else if key == "tick" {
        drive(m, code)
    } else if key == "a" or key == "d" {
        base = code - ((code - 65) % 3)
        { ..m, choice: if key == "a" { base + 1 } else { base + 2 }, show_help: Bool.False }
    } else if key == "w" and !fast(code) {
        { ..m, choice: code + 3, show_help: Bool.False }
    } else if key == "s" and fast(code) {
        { ..m, choice: code - 3, show_help: Bool.False }
    } else if key == "x" and code < 71 and can_jump(m) {
        { ..m, choice: code + 6, show_help: Bool.False }
    } else if key == "e" {
        { ..m, choice: code - ((code - 65) % 3), show_help: Bool.False }
    } else {
        match RocJson.decode(key) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { drive(m, code) } else { m }
            Err(_) => m
        }
    }
}

score : Model -> U64
score = |m| m.row * 10 + m.points - List.len(m.tape)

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
    paused_tag = if m.paused { "   PAUSED" } else { "" }
    controls = "Controls: W start/fast  S slow  A/D steer  E straight  X jump  P pause  ? help  reset"
    buttons =
        if over(m) { "[Reset] [Help]" }
        else if m.paused { "[P resume] [Help] [Reset]" }
        else if m.choice == 64 { "[W start] [P pause] [Help] [Reset]" }
        else { "[A][D][E][W fast][S slow][X jump][P pause][Help][Reset]" }
    status =
        if m.show_help { "Help: stay on road, jump ~ gaps (X), hit * stars. Send ? again to close." }
        else if m.paused { "PAUSED — P/pause resume, reset restart" }
        else { m.notice }
    "SWITCHBACK   ${m.row.to_str()}/64   ${score(m).to_str()} pts   stars ${m.stars.to_str()} combo x${m.combo.to_str()}${paused_tag}\n${board}\nGear ${gear}   Jump ${lift}\n${status}\n${controls}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if over(m) or m.choice == 64 or m.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${(300 - 2 * m.row).to_str()}\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    result = outcome(m)
    points = score(m).to_str()
    row = m.row.to_str()
    paused_json = if m.paused { "true" } else { "false" }
    "{\"row\":${row},\"stars\":${m.stars.to_str()},\"ticks\":${List.len(m.tape).to_str()},\"paused\":${paused_json},\"app_result\":{\"app_id\":\"switchback\",\"result_kind\":\"completion\",\"players\":[\"rider\"],\"score\":${points},\"outcome\":\"${result}\",\"summary\":\"${result} at ${row}/64, ${points} points\"}}"
}

# Recompute the state from at most 64 choices. In particular, a save
# cannot override collision results, spent jump charges or the score.
# A trailing 'P' (byte 80) marks an in-progress paused game.
snapshot : Model -> Str
snapshot = |m| {
    base = List.concat([83, 49, if m.mirror { 49 } else { 48 }, m.choice], m.tape)
    bytes = if m.paused { List.append(base, 80) } else { base }
    RocText.text_of(bytes)
}

restore : Str -> Model
restore = |text| {
    raw_bytes = Str.to_utf8(text)
    raw_len = List.len(raw_bytes)
    is_paused = raw_len >= 5 and (List.get(raw_bytes, raw_len - 1) ?? 0) == 80
    bytes = if is_paused { List.drop_last(raw_bytes, 1) } else { raw_bytes }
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
                resumed = if is_paused and !over(candidate) { { ..candidate, paused: Bool.True } } else { candidate }
                if snapshot(resumed) == text { resumed } else { init(0) }
            }
        }
        Err(_) => init(0)
    }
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
    key = if p < 4 or p >= 28 { "d" } else if p >= 12 and p < 20 { "a" } else if p % 16 == 9 { "x" } else { "e" }
    update(update(m, 1, key), 0, "tick")
})

expect outcome(summit) == "finished" and summit.stars == 15 and summit.combo == 15
expect score(summit) == 2976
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
        and update(paused, 1, "a") == paused
        and wants(paused) == "{}"
        and Str.contains(wants(active), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[P resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("S10APP") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(summit, 1, "pause") == summit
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
        and Str.contains(view(helped), "Help: stay on road")
        and ph.paused
        and ph.show_help
        and Str.contains(view(ph), "Help: stay on road")
        and Str.contains(view(ph), "PAUSED")
        and view(ph) != view(p0)
        and Str.contains(view(active), "Controls: W start/fast")
        and Str.contains(view(active), "[P pause]")
        and Str.contains(view(active), "[Reset]")
        and Str.contains(view(init(0)), "[W start]")
}
