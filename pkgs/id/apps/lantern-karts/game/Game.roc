import lib.RocJson

# Three laps of the festival route. Both karts read the same pre-tick
# state for drafting. Finishing together is a tie, even at different speeds.
Kart : { row : U64, lane : U64, fuel : U64, skid : Bool, input : U8 }
Model : { a : Kart, b : Kart, tape : List(U8) }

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

start : Kart
start = { row: 0, lane: 1, fuel: 0, skid: Bool.False, input: 64 }

init : U64 -> Model
init = |_seed| { a: start, b: start, tape: [] }

over : Model -> Bool
over = |m| m.a.row == 72 or m.b.row == 72

winner : Model -> Str
winner = |m|
    if !over(m) { "in_progress" }
    else if m.a.row == m.b.row { "draw" }
    else if m.a.row == 72 { "A" }
    else { "B" }

# This is both the paint map and the rule map. Tildes are the outside
# of each hairpin. Only the marked lane is safe at full speed.
tile : U64, U64 -> Str
tile = |row, lane| {
    p = row % 24
    if row > 72 { " " }
    else if p == 0 { "=" }
    else if p == 8 { if lane == 0 { ">" } else { "~" } }
    else if p == 16 { if lane == 2 { "<" } else { "~" } }
    else if (p == 4 and lane == 0) or (p == 12 and lane == 1) or (p == 20 and lane == 2) { "#" }
    else if (p % 12 == 2 and lane == 2) or (p % 12 == 6 and lane == 0) or (p % 12 == 10 and lane == 1) { "*" }
    else { "." }
}

charge : U64 -> U64
charge = |fuel| if fuel < 3 { fuel + 1 } else { 3 }

step : Kart, Bool -> Kart
step = |car, speeding|
    if car.skid or car.row == 72 {
        car
    } else {
        row = car.row + 1
        ground = tile(row, car.lane)
        skid = ground == "#" or (speeding and ground == "~")
        fuel = if ground == "*" { charge(car.fuel) } else { car.fuel }
        { ..car, row: row, skid: skid, fuel: fuel }
    }

# Input bytes: '@' parked, 'A' through 'L' encode three steering
# choices times two gears times two boost states.
fast : U8 -> Bool
fast = |code| code >= 65 and (code - 65) % 6 >= 3

move : Kart, Kart, U8 -> Kart
move = |car, other, code| {
    turn = (code - 65) % 3
    lane = if turn == 1 and car.lane > 0 { car.lane - 1 } else if turn == 2 and car.lane < 2 { car.lane + 1 } else { car.lane }
    ready = { ..car, lane: lane, input: if fast(code) { 68 } else { 65 } }
    if car.skid {
        { ..ready, skid: Bool.False }
    } else {
        draft = car.row + 1 == other.row and car.lane == other.lane
        boost = code >= 71 and car.fuel > 0
        spent = if boost { car.fuel - 1 } else { car.fuel }
        fuel = if draft { charge(spent) } else { spent }
        first = step({ ..ready, fuel: fuel }, fast(code) or boost)
        second = if fast(code) { step(first, Bool.True) } else { first }
        if boost { step(step(second, Bool.True), Bool.True) } else { second }
    }
}

valid : Kart, U8 -> Bool
valid = |car, code| code >= 65 and code <= 76 and (code < 71 or (car.fuel > 0 and !car.skid))

race : Model, U8, U8 -> Model
race = |m, a, b|
    if over(m) or !valid(m.a, a) or !valid(m.b, b) {
        m
    } else {
        {
            a: move(m.a, m.b, a),
            b: move(m.b, m.a, b),
            tape: List.append(List.append(m.tape, a), b),
        }
    }

steer : Kart, Str -> Kart
steer = |car, key| {
    code = car.input
    base = code - ((code - 65) % 3)
    next =
        if key == "a" or key == "j" { base + 1 }
        else if key == "d" or key == "l" { base + 2 }
        else if (key == "w" or key == "i") and !fast(code) { code + 3 }
        else if (key == "s" or key == "k") and fast(code) { code - 3 }
        else if (key == "x" or key == "m") and code < 71 and car.fuel > 0 and !car.skid { code + 6 }
        else { code }
    { ..car, input: next }
}

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    key = if List.len(Str.to_utf8(ev)) <= 512 { trim_ascii(ev) } else { "" }
    if key == "reset" {
        init(0)
    } else if over(m) {
        m
    } else if m.a.input == 64 {
        if key == "w" or key == "i" {
            a = { ..start, input: if key == "w" { 68 } else { 65 } }
            b = { ..start, input: if key == "i" { 68 } else { 65 } }
            { ..m, a: a, b: b }
        } else {
            m
        }
    } else if key == "tick" {
        race(m, m.a.input, m.b.input)
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        { ..m, a: steer(m.a, key) }
    } else if key == "i" or key == "j" or key == "k" or key == "l" or key == "m" {
        { ..m, b: steer(m.b, key) }
    } else {
        match RocJson.decode(key) {
            Ok(doc) => if string_field(doc, "cap") == "time.tick" { race(m, m.a.input, m.b.input) } else { m }
            Err(_) => m
        }
    }
}

line : Kart, Str, Kart, Str, U64 -> Str
line = |car, name, rival, rival_name, ahead| {
    row = car.row + ahead
    cells = List.map([0, 1, 2], |lane|
        if ahead == 0 and lane == car.lane { name }
        else if row == rival.row and lane == rival.lane { rival_name }
        else { tile(row, lane) })
    road = Str.join_with(cells, " ")
    "| ${road} |"
}

lap : U64 -> Str
lap = |row| if row < 24 { "1" } else if row < 48 { "2" } else { "3" }

panel : Kart, Str -> Str
panel = |car, name| {
    gear = if car.skid { "!" } else if car.input == 64 { "N" } else if fast(car.input) { "2" } else { "1" }
    boost = if car.input >= 71 { "+" } else { "*" }
    "${name} L${lap(car.row)} ${car.row.to_str()} G${gear} ${boost}${car.fuel.to_str()}"
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, i| {
        left = line(m.a, "A", m.b, "B", 8 - i)
        right = line(m.b, "B", m.a, "A", 8 - i)
        "  ${left}       ${right}"
    })
    board = Str.join_with(rows, "\n")
    a = panel(m.a, "A")
    b = panel(m.b, "B")
    status =
        if over(m) { if winner(m) == "draw" { "Tie! reset to race again" } else { "${winner(m)} wins! reset to race again" } }
        else if m.a.input == 64 { "W or I starts both. 3 laps of 24" }
        else { "# skid   ~ slow   * boost fuel" }
    "LANTERN KARTS   ${List.len(m.tape).to_str()} inputs\n${a}   ${b}\n${board}\n WASD + X        IJKL + M\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if over(m) or m.a.input == 64 { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:300\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    result = winner(m)
    a = m.a.row.to_str()
    b = m.b.row.to_str()
    "{\"a\":${a},\"b\":${b},\"app_result\":{\"app_id\":\"lantern-karts\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${result}\",\"summary\":\"${result} after A ${a}/72, B ${b}/72\"}}"
}

# Save a version, both pending controls and two bytes per completed
# tick. Each kart moves at least once per two ticks, so 144 ticks suffice.
snapshot : Model -> Str
snapshot = |m| bytes_to_str(List.concat([75, 49, m.a.input, m.b.input], m.tape), "")

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(code) => code
    Err(_) => 0
}

with_input : Kart, U8 -> Kart
with_input = |car, code| { ..car, input: code }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    a = byte_at(bytes, 2)
    b = byte_at(bytes, 3)
    n = List.len(bytes)
    if n < 4 or n > 292 or n % 2 != 0 {
        init(0)
    } else {
        tape = List.drop_first(bytes, 4)
        indices = List.map_with_index(tape, |_z, i| i)
        m = List.fold(indices, init(0), |prior, i|
            if i % 2 == 0 { race(prior, byte_at(tape, i), byte_at(tape, i + 1)) } else { prior })
        candidate = if over(m) or !valid(m.a, a) or !valid(m.b, b) { m } else { { ..m, a: with_input(m.a, a), b: with_input(m.b, b) } }
        if snapshot(candidate) == text { candidate } else { init(0) }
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

# Oracles for symmetric input, simultaneous drafting, and cell-by-cell
# boost. Both drivers see the other kart before either one moves.
expect run(["tick"]) == init(0)
expect run(["w", "i", "a", "l", "tick"]) == run(["i", "w", "l", "a", "{\"cap\":\"time.tick\"}"])
expect run(["w", "tick", "tick"]).b.fuel == 1
expect run(["w", "d", "tick"]).a.fuel == 1
expect run(["w", "d", "tick", "x", "tick"]).a.row == 6
expect run(["w", "a", "tick", "tick"]).a.skid
expect run(["w", "a", "tick", "tick", "tick"]).a.row == 4
expect run(["w", "tick", "tick", "tick", "tick"]).a.skid
expect !run(["w", "tick", "tick", "tick", "s", "tick", "tick"]).a.skid

# Centre lane in high gear takes 12 moves and three skids per lap.
finish : Model
finish = run(List.concat(["w"], List.repeat("tick", 45)))

expect winner(finish) == "A" and List.len(finish.tape) == 90
expect winner(run(List.concat(["i"], List.repeat("tick", 45)))) == "B"
expect winner(run(List.concat(["w", "i"], List.repeat("tick", 45)))) == "draw"
expect update(finish, 1, "tick") == finish and wants(finish) == "{}"
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish
expect restore("K1AAXA") == init(0)
expect restore("K1AAA") == init(0)
expect restore("K1GA") == init(0)
expect restore("K1AAGA") == init(0)
expect {
    pending = run(["i", "w", "l", "tick", "m", "j", "s"])
    restore(snapshot(pending)) == pending
}
