import lib.RocJson
import lib.RocText
import kit.Tape

# Sideways momentum is 0 left, 1 still, 2 right. The two paths share a
# tilt and flipper pulse. Resolve both contacts before charging a round.
Marble : { x : U64, y : U64, roll : U64, up : Bool }
Step : { ball : Marble, points : U64, drained : Bool }
Model : {
    shift : U64,
    a : Marble,
    b : Marble,
    rounds : U64,
    score : U64,
    cool : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    notice : Str,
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

serve : U64 -> Marble
serve = |x| { x: x, y: 1, roll: 1, up: Bool.False }

init : U64 -> Model
init = |seed| {
    shift: seed % 2,
    a: serve(4),
    b: serve(10),
    rounds: 3,
    score: 0,
    cool: 0,
    ticks: 0,
    pending: "",
    tape: "",
    phase: "in_progress",
    notice: "S to serve. Flip X from row 7",
}

pin : U64, U64, U64 -> Str
pin = |shift, x, y|
    if y == 0 and (x == 5 or x == 9) { "*" }
    else if (y == 3 and x == 4) or (y == 5 and x == 8) { ">" }
    else if (y == 3 and x == 10) or (y == 5 and x == 6) { "<" }
    else if y == 4 and (x == 1 or x == 13) { "^" }
    else if shift == 1 and y == 4 and (x == 6 or x == 8) { "^" }
    else { "." }

roll : U64, Str -> U64
roll = |v, key|
    if key == "a" and v > 0 { v - 1 }
    else if key == "d" and v < 2 { v + 1 }
    else if key == "s" { 1 }
    else { v }

advance : U64, Marble, Str, Bool -> Step
advance = |shift, ball, key, flip| {
    v = roll(ball.roll, key)
    bounce = (ball.x == 0 and v == 0) or (ball.x == 14 and v == 2)
    side = if bounce { 2 - v } else { v }
    x = if side == 0 { ball.x - 1 } else if side == 2 { ball.x + 1 } else { ball.x }
    y = if ball.up and ball.y > 0 { ball.y - 1 } else { ball.y + 1 }
    hit = pin(shift, x, y)
    vx = if hit == ">" { 2 } else if hit == "<" { 0 } else { side }
    up = y == 8 or hit == "^" or (ball.up and y > 0)
    points = if y == 8 and flip { 2 } else if hit == "." { 0 } else { 1 }
    { ball: { x: x, y: y, roll: vx, up: up }, points: points, drained: y == 8 and !flip }
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        key = first_key(m.pending)
        flip = key == "x" and m.cool == 0
        a = advance(m.shift, m.a, key, flip)
        b = advance(m.shift, m.b, key, flip)
        drain = a.drained or b.drained
        rounds = if drain { m.rounds - 1 } else { m.rounds }
        points = m.score + a.points + b.points
        ticks = m.ticks + 1
        cool = if drain { 0 } else if flip { 6 } else if m.cool > 0 { m.cool - 1 } else { 0 }
        phase =
            if rounds == 0 { "drained" }
            else if points >= 16 { "jackpot" }
            else if ticks == 64 { "closed" }
            else { "in_progress" }
        notice =
            if phase == "drained" { "Drained out! [Next] other table  [Reset]" }
            else if phase == "closed" { "Pier closed. [Next] other table  [Reset]" }
            else if phase == "jackpot" { "Jackpot! [Next] other table  [Reset]" }
            else if a.drained and b.drained { "Twin drain! One round lost" }
            else if drain { "Drain! One round lost" }
            else if flip and (a.ball.y == 8 or b.ball.y == 8) { "Saved! Two points per catch" }
            else if (a.ball.y == 7 and !a.ball.up) or (b.ball.y == 7 and !b.ball.up) { "Flip X now to save the round" }
            else if flip { "Early flip! Wait for row 7" }
            else { "Pins +1   Catches +2 each" }
        next_pair = drain and phase == "in_progress"
        {
            ..m,
            a: if next_pair { serve(4) } else { a.ball },
            b: if next_pair { serve(10) } else { b.ball },
            rounds: rounds,
            score: points,
            cool: cool,
            ticks: ticks,
            phase: phase,
            notice: notice,
            pending: rest_keys(m.pending),
            tape: "${m.tape}${if key == "" { "." } else { key }}",
        }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "s" or key == "x"

# Inputs queue three deep so a tilt+flip between beats is not dropped;
# the tape still records one canonical key per beat.
first_key : Str -> Str
first_key = |pending| RocText.text_of(List.take_first(Str.to_utf8(pending), 1))

rest_keys : Str -> Str
rest_keys = |pending| RocText.text_of(List.drop_first(Str.to_utf8(pending), 1))

canonical : Str -> Str
canonical = |key|
    if key == "left" { "a" }
    else if key == "right" { "d" }
    else if key == "down" or key == "brake" { "s" }
    else if key == "flip" or key == "enter" or key == " " { "x" }
    else { key }

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    a = m.a.x == x and m.a.y == y
    b = m.b.x == x and m.b.y == y
    if a and b { "8" }
    else if a { "A" }
    else if b { "B" }
    else if y == 8 { if m.cool == 6 { "=" } else { "~" } }
    else { pin(m.shift, x, y) }
}

heading : Marble -> Str
heading = |ball| {
    dx = if ball.roll == 0 { "<" } else if ball.roll == 2 { ">" } else { "|" }
    dy = if ball.up { "^" } else { "v" }
    "${dx}${dy}"
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, y| {
        cells = List.map_with_index(List.repeat("", 15), |_v, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "${y.to_str()}|${line}|"
    })
    grid = Str.join_with(rows, "\n")
    left = 64 - m.ticks
    flip = if m.cool == 0 { "ready" } else { m.cool.to_str() }
    queued = if m.pending == "" { "-" } else { m.pending }
    "PINWHEEL PIER   ${m.score.to_str()}/16   Rounds ${m.rounds.to_str()}\n${grid}\nA ${heading(m.a)}  B ${heading(m.b)}   Flip ${flip}   Time ${left.to_str()}\n${m.notice}\n[<][Brake][>] tilt/brake  [Flip] flip  A/D/arrows tilt  S brake  X/space flip  queued ${queued}"
}

records : Model -> Str
records = |m| {
    points = m.score.to_str()
    "{\"rounds\":${m.rounds.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${points},\"app_result\":{\"app_id\":\"pinwheel-pier\",\"result_kind\":\"completion\",\"players\":[\"roller\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"${points} points, ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key| {
    k = canonical(key)
    if m.phase == "in_progress" and command(k) and List.len(Str.to_utf8(m.pending)) < 3 {
        { ..m, pending: "${m.pending}${k}" }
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
update = |m, _pid, key|
    if key == "reset" { init(m.shift) }
    else if key == "next" and m.phase != "in_progress" { init(1 - m.shift) }
    else if m.phase != "in_progress" or List.len(Str.to_utf8(key)) > 512 { m }
    else if command(canonical(key)) { queue(m, key) }
    else if key == "tick" or key == "time.tick" or clock(key) { tick(m) }
    else { m }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:430\"],\"requests\":[]}" }

# Canonical replay has a version tag, course digit, queued key and
# one byte per completed beat. No externally supplied score or timer.
snapshot : Model -> Str
snapshot = |m| "P2${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| tick(queue(m, key)))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 4 or List.len(bytes) > 71 {
        init(0)
    } else if Str.starts_with(text, "P1") {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4)))
        pending = RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))
        m = if pending == "." { played } else { queue(played, pending) }
        if "P1${m.shift.to_str()}${if m.pending == "" { "." } else { m.pending }}${m.tape}" == text { m } else { init(0) }
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        qlen = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4 + qlen)))
        queued = RocText.text_of(List.sublist(bytes, { start: 4, len: qlen }))
        m = List.fold(Str.to_utf8(queued), played, |acc, b| queue(acc, RocText.text_of([b])))
        if snapshot(m) == text { m } else { init(0) }
    }
}

expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(init(1), 1, "?") == init(1)
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect update(finish, 1, "a") == finish and tick(finish) == finish and wants(finish) == "{}"
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}.") == init(0)
expect restore("P10.s?") == init(0) and restore("P12.s") == init(0) and restore("P20.s") == init(0)
expect restore("P10.s") == play(init(0), "s") and restore("P10..") == play(init(0), ".")
expect {
    queued = queue(queue(play(init(0), "s"), "left"), "flip")
    queued.pending == "ax" and restore(snapshot(queued)) == queued
}
expect update(finish, 1, "next") == init(1) and update(init(0), 1, "next") == init(0)
expect Str.contains(view(init(0)), "[Flip]")

finish : Model
finish = play(init(0), "s.....x...............x")

expect finish.phase == "jackpot" and finish.rounds == 3 and finish.ticks == 23 and finish.score == 16
expect play(init(0), "s......").rounds == 2 and play(init(0), "s......").score == 4
expect play(init(0), "s.....x").score == 8 and play(init(0), "s.....x").cool == 6
expect play(init(0), "s....xx").rounds == 2
expect play(init(0), "s....................").phase == "drained"
expect play(init(0), "a").a.x == 3 and play(init(0), "a").b.x == 9
expect play(init(0), "as").a.x == 3
expect advance(0, { x: 1, y: 3, roll: 1, up: Bool.False }, ".", Bool.False).ball.up
