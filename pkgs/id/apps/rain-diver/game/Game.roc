import lib.RocJson

# The drain is at depth 30. Rainwater starts 24 rows below it and
# rises once per beat, even when the diver covers multiple cells.
Model : {
    shift : U64,
    x : U64,
    depth : U64,
    gusts : U64,
    caught : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    boosted : Bool,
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
    shift: seed % 2,
    x: 4,
    depth: 0,
    gusts: 0,
    caught: 0,
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    boosted: Bool.False,
}

shaft : U64, U64, U64 -> Str
shaft = |shift, lane, depth| {
    x = if shift == 1 { 8 - lane } else { lane }
    if depth == 30 { "=" }
    else if depth == 8 or depth == 24 { if x == 2 { "." } else { "#" } }
    else if depth == 16 { if x == 6 { "." } else { "#" } }
    else if x == 4 and depth % 8 == 2 { "^" }
    else if x == 2 and (depth == 5 or depth == 21) { "^" }
    else if x == 6 and (depth == 13 or depth == 27) { "^" }
    else if depth % 8 == 4 and (x == 0 or x == 1 or x == 7 or x == 8) { "#" }
    else if depth % 8 == 7 and (x == 3 or x == 5) { "#" }
    else { "." }
}

step : Model -> Model
step = |m| {
    if m.phase != "in_progress" or m.depth == 30 {
        m
    } else {
        depth = m.depth + 1
        cell = shaft(m.shift, m.x, depth)
        collected = cell == "^" and m.gusts < 3
        gusts = if collected { m.gusts + 1 } else { m.gusts }
        phase = if cell == "#" and !m.boosted { "crashed" } else { "in_progress" }
        { ..m, depth: depth, gusts: gusts, phase: phase, caught: if collected { m.caught + 1 } else { m.caught } }
    }
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        key = m.pending
        ticks = m.ticks + 1
        x = if key == "a" and m.x > 0 { m.x - 1 } else if key == "d" and m.x < 8 { m.x + 1 } else { m.x }
        boost = key == "x" and m.gusts > 0
        gusts = if boost { m.gusts - 1 } else { m.gusts }
        first = step({ ..m, x: x, gusts: gusts, boosted: boost })
        end_pos = if boost { step(step(first)) } else if key == "s" { step(first) } else { first }
        phase =
            if end_pos.phase == "crashed" { "crashed" }
            else if ticks == 24 { "flooded" }
            else if end_pos.depth == 30 { if end_pos.gusts > 0 { "landed" } else { "grounded" } }
            else { "in_progress" }
        { ..end_pos, ticks: ticks, phase: phase, pending: ".", tape: "${m.tape}${m.pending}" }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

score : Model -> U64
score = |m| {
    bonus = if m.phase == "landed" { 5 * (24 - m.ticks) } else { 0 }
    10 * m.depth + 25 * m.gusts + 10 * m.caught + bonus
}

hint : Model -> Str
hint = |m|
    if m.phase == "landed" { "Soft landing! Reset for a dive" }
    else if m.phase == "flooded" { "Exit flooded. Reset to retry" }
    else if m.phase == "crashed" { "Hit a grate! Reset to retry" }
    else if m.phase == "grounded" { "No landing gust! Reset to retry" }
    else if m.ticks == 0 { "Gather ^ and land with one gust" }
    else if m.gusts == 0 { "Find ^ before the exit!" }
    else if m.depth >= 25 { "Save a gust for landing at =" }
    else { "X blasts through # for 3 rows" }

row : Model, U64 -> Str
row = |m, depth| {
    cells = List.map_with_index(List.repeat("", 9), |_z, x|
        if m.x == x and m.depth == depth {
            if m.phase == "crashed" { "!" } else if m.boosted { "V" } else { "v" }
        } else { shaft(m.shift, x, depth) })
    line = Str.join_with(cells, " ")
    pad = if depth < 10 { "0" } else { "" }
    "${pad}${depth.to_str()} | ${line} |"
}

view : Model -> Str
view = |m| {
    top = if m.depth < 22 { m.depth } else { 22 }
    rows = List.map_with_index(List.repeat("", 9), |_z, i| row(m, top + i))
    grid = Str.join_with(rows, "\n")
    left = 24 - m.ticks
    "RAIN DIVER   ${m.depth.to_str()}/30   ${score(m).to_str()} pts\n${grid}\nGusts ${m.gusts.to_str()}/3  Flood in ${left.to_str()}  Next ${m.pending}\n${hint(m)}\nAD steer  W drift  S dive  X gust"
}

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    depth = m.depth.to_str()
    "{\"depth\":${depth},\"gusts\":${m.gusts.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${points},\"app_result\":{\"app_id\":\"rain-diver\",\"result_kind\":\"completion\",\"players\":[\"diver\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"Depth ${depth}, ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and command(key) { { ..m, pending: key } } else { m }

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
    else if m.phase != "in_progress" or List.len(Str.to_utf8(key)) > 512 { m }
    else if command(key) { queue(m, key) }
    else if key == "tick" or key == "time.tick" or clock(key) { tick(m) }
    else { m }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:510\"],\"requests\":[]}" }

# Canonical replay has a version tag, course digit, queued key and
# one byte per completed beat. No externally supplied score or timer.
snapshot : Model -> Str
snapshot = |m| "R1${m.shift.to_str()}${m.pending}${m.tape}"

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

play : Model, Str -> Model
play = |start, tape|
    List.fold(Str.to_utf8(tape), start, |m, b| tick(queue(m, as_text([b]))))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 4 or List.len(bytes) > 28 {
        init(0)
    } else {
        shift = match U64.from_str(as_text(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        played = play(init(shift), as_text(List.drop_first(bytes, 4)))
        m = queue(played, as_text(List.sublist(bytes, { start: 3, len: 1 })))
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
expect restore("R10.s?") == init(0) and restore("R12.s") == init(0) and restore("R20.s") == init(0)

finish : Model
finish = play(init(0), "sssxsssxssxsss")

expect finish.phase == "landed" and finish.depth == 30 and finish.gusts == 1 and finish.ticks == 14
expect finish.caught == 4 and score(finish) == 415
expect play(init(0), "sssws").depth == 8
expect play(init(0), "ssss").phase == "crashed" and play(init(0), "sssx").depth == 9
expect play(init(0), "sssxsssx").gusts == 1
expect play(init(0), "sssxsssxssxsss").phase == play(init(1), "sssxsssxssxsss").phase
expect play(init(0), "sssxsssxssxsx").phase == "grounded"
expect play(init(0), "w......x.....x.....x....").phase == "flooded"
