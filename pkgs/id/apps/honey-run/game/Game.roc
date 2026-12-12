import lib.RocJson

# A chain is the ordered list of fresh blooms since the last deposit.
Model : {
    shift : U64,
    x : U64,
    y : U64,
    blooms : List(U64),
    honey : U64,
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

init : U64 -> Model
init = |seed| {
    shift: seed % 2,
    x: 6,
    y: 5,
    blooms: [],
    honey: 0,
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    notice: "Fly B to * then meet H above",
}

flower : U64, U64 -> Bool
flower = |x, y|
    if y == 2 { x == 1 or x == 4 or x == 6 or x == 8 or x == 10 }
    else if y == 4 { x == 2 or x == 6 or x == 8 or x == 11 }
    else { y == 5 and (x == 4 or x == 9) }

hive : U64, U64 -> U64
hive = |shift, ticks| {
    p = (ticks / 2) % 8
    x = if p <= 4 { 4 + p } else { 12 - p }
    if shift == 0 { x } else { 12 - x }
}

wasp : U64, U64, U64, U64 -> Bool
wasp = |shift, ticks, x, y| {
    p = (ticks + shift * 12) % 24
    col = if p <= 12 { p } else { 24 - p }
    (y == 3 and x == col) or (y == 6 and x == 12 - col)
}

spent : Model, U64, U64 -> Bool
spent = |m, x, y| List.any(m.blooms, |p| p == y * 13 + x)

pollen : List(U64) -> U64
pollen = |blooms| {
    n = List.len(blooms)
    n * (n + 1) / 2
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        ticks = m.ticks + 1
        key = m.pending
        x = if key == "a" and m.x > 0 { m.x - 1 } else if key == "d" and m.x < 12 { m.x + 1 } else { m.x }
        y = if key == "w" and m.y > 0 { m.y - 1 } else if key == "s" and m.y < 6 { m.y + 1 } else { m.y }
        landed = (m.x != x or m.y != y) and flower(x, y)
        sting = wasp(m.shift, ticks, x, y)
        repeat_bloom = landed and spent(m, x, y)
        unload = y == 0 and x == hive(m.shift, ticks) and List.len(m.blooms) > 0
        blooms =
            if sting or repeat_bloom or unload { [] }
            else if landed { List.append(m.blooms, y * 13 + x) }
            else { m.blooms }
        honey = if unload { m.honey + pollen(m.blooms) } else { m.honey }
        phase = if honey >= 10 { "harvested" } else if ticks == 48 { "dusk" } else { "in_progress" }
        notice =
            if phase == "harvested" { "Honey ready! Reset to fly again" }
            else if phase == "dusk" { "Dusk fell. Reset for another run" }
            else if sting { "Wasp! Lost your pollen" }
            else if repeat_bloom { "Spent bloom! Chain broken" }
            else if unload { "Honey banked! Flowers refreshed" }
            else if pollen(blooms) + honey >= 10 { "Enough pollen! Catch H above" }
            else { "* fresh   - spent   ! wasp" }
        {
            ..m,
            x: x,
            y: y,
            ticks: ticks,
            blooms: blooms,
            honey: honey,
            phase: phase,
            notice: notice,
            pending: ".",
            tape: "${m.tape}${m.pending}",
        }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    home = y == 0 and x == hive(m.shift, m.ticks)
    if m.x == x and m.y == y { if home { "@" } else { "B" } }
    else if home { "H" }
    else if y == 0 and x >= 4 and x <= 8 { "=" }
    else if wasp(m.shift, m.ticks, x, y) { "!" }
    else if flower(x, y) { if spent(m, x, y) { "-" } else { "*" } }
    else { "." }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "harvested" { 48 - m.ticks } else { 0 }
    m.honey * 10 + bonus
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 7), |_z, y| {
        cells = List.map_with_index(List.repeat("", 13), |_v, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "| ${line} |"
    })
    grid = Str.join_with(rows, "\n")
    left = 48 - m.ticks
    load = pollen(m.blooms)
    chain = List.len(m.blooms)
    "HONEY RUN   Honey ${m.honey.to_str()}/10   ${score(m).to_str()} pts\n${grid}\nChain ${chain.to_str()}   Pollen ${load.to_str()}   Dusk ${left.to_str()}\n${m.notice}\nWASD fly   X hover   Next ${m.pending}"
}

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    honey = m.honey.to_str()
    "{\"honey\":${honey},\"ticks\":${m.ticks.to_str()},\"score\":${points},\"app_result\":{\"app_id\":\"honey-run\",\"result_kind\":\"completion\",\"players\":[\"bee\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"${honey} honey, ${m.phase}\"}}"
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
    else { "{\"v\":1,\"subscribe\":[\"time.tick:460\"],\"requests\":[]}" }

# Canonical replay has a version tag, course digit, queued key and
# one byte per completed beat. No externally supplied score or timer.
snapshot : Model -> Str
snapshot = |m| "H1${m.shift.to_str()}${m.pending}${m.tape}"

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
    if List.len(bytes) < 4 or List.len(bytes) > 52 {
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
expect restore("H10.s?") == init(0) and restore("H12.s") == init(0) and restore("H20.s") == init(0)

finish : Model
finish = play(init(0), "wddwwaaww...")

expect finish.phase == "harvested" and finish.ticks == 12 and finish.honey == 10 and score(finish) == 136
expect play(init(0), "wddaa").blooms == []
expect pollen(play(init(0), "wxx").blooms) == 1
expect pollen(play(init(0), "wddwwaa").blooms) == 10
expect play(init(0), "ww....").blooms == []
expect List.fold(List.repeat("", 47), play(init(0), "x"), |m, _z| tick(m)).phase == "dusk"
