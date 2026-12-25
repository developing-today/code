import lib.RocJson
import lib.RocText

# Three laps of the festival route. Both karts read the same pre-tick
# state for drafting. Finishing together is a tie, even at different speeds.
Kart : { row : U64, lane : U64, fuel : U64, skid : Bool, input : U8 }
Model : { a : Kart, b : Kart, tape : List(U8), cpu : Bool }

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
init = |_seed| { a: start, b: start, tape: [], cpu: Bool.True }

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

## Solo play: kart B is driven by the CPU until a human touches IJKL/M.
## It picks the reachable lane with the safest road ahead (fuel breaks
## ties), runs high gear only on a clear stretch, and boosts down a
## clear straight. It is quick, but it skids like anyone else.
lane_score : Kart, U64 -> I64
lane_score = |car, lane| {
    rows = List.map_with_index(List.repeat("", 6), |_z, i| i + 1)
    List.fold(rows, 0, |acc, ahead| {
        ground = tile(car.row + ahead, lane)
        near = if ahead <= 2 { 3 } else { 1 }
        if ground == "#" { acc - 40 * near }
        else if ground == "~" { acc - 12 * near }
        else if ground == "*" { acc + 6 }
        else { acc + 1 }
    })
}

cpu_code : Kart -> U8
cpu_code = |car| {
    lanes = List.keep_if([0, 1, 2], |lane| lane + 1 >= car.lane and car.lane + 1 >= lane)
    best = List.fold(lanes, car.lane, |acc, lane| if lane_score(car, lane) > lane_score(car, acc) { lane } else { acc })
    turn = if best < car.lane { 1 } else if best > car.lane { 2 } else { 0 }
    clear = lane_score(car, best) >= 0
    gear = if clear { 3 } else { 0 }
    boost = if clear and car.fuel >= 2 and turn == 0 { 6 } else { 0 }
    65 + turn + gear + boost
}

valid : Kart, U8 -> Bool
valid = |car, code| code >= 65 and code <= 76 and (code < 71 or (car.fuel > 0 and !car.skid))

race : Model, U8, U8 -> Model
race = |m, a, b|
    if over(m) or !valid(m.a, a) or !valid(m.b, b) {
        m
    } else {
        {
            ..m,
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
    key = if List.len(Str.to_utf8(ev)) <= 512 { RocText.trim(ev) } else { "" }
    if key == "reset" {
        init(0)
    } else if over(m) {
        m
    } else if m.a.input == 64 {
        if key == "w" or key == "i" {
            a = { ..start, input: if key == "w" { 68 } else { 65 } }
            b = { ..start, input: if key == "i" { 68 } else { 65 } }
            { ..m, a: a, b: b, cpu: key == "w" }
        } else {
            m
        }
    } else if key == "tick" {
        race(m, m.a.input, if m.cpu { cpu_code(m.b) } else { m.b.input })
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        { ..m, a: steer(m.a, key) }
    } else if key == "i" or key == "j" or key == "k" or key == "l" or key == "m" {
        { ..m, b: steer(m.b, key), cpu: Bool.False }
    } else {
        match RocJson.decode(key) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { race(m, m.a.input, if m.cpu { cpu_code(m.b) } else { m.b.input }) } else { m }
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

## Arcade score: road covered pays, banked boost fuel pays a little,
## and winning the race banks the quarter's worth.
score : Model, Kart, Str -> U64
score = |m, car, name| car.row * 10 + car.fuel * 25 + (if winner(m) == name { 500 } else { 0 })

panel : Kart, Str -> Str
panel = |car, name| {
    gear = if car.skid { "!" } else if car.input == 64 { "N" } else if fast(car.input) { "2" } else { "1" }
    boost = if car.input >= 71 { "+" } else { "*" }
    "${name} L${lap(car.row)} ${car.row.to_str()} G${gear} ${boost}${car.fuel.to_str()}"
}

view : Model -> Str
view = |m| {
    # Cameras clamp at the flag: near row 72 the view stops scrolling
    # past the finish instead of filling with blank rows beyond it.
    rows = List.map_with_index(List.repeat("", 9), |_z, i| {
        top_a = if m.a.row + 8 > 72 { 72 } else { m.a.row + 8 }
        top_b = if m.b.row + 8 > 72 { 72 } else { m.b.row + 8 }
        left = line(m.a, "A", m.b, "B", top_a - i - m.a.row)
        right = line(m.b, "B", m.a, "A", top_b - i - m.b.row)
        "  ${left}       ${right}"
    })
    board = Str.join_with(rows, "\n")
    a = panel(m.a, "A")
    b = panel(m.b, "B")
    gap = if m.a.row > m.b.row { "A leads by ${(m.a.row - m.b.row).to_str()}" }
        else if m.b.row > m.a.row { "B leads by ${(m.b.row - m.a.row).to_str()}" }
        else { "Dead level" }
    status =
        if over(m) { if winner(m) == "draw" { "Tie! reset to race again" } else { "${winner(m)} wins! reset to race again" } }
        else if m.a.input == 64 { "W starts vs CPU, I starts 2P. 3 laps of 24" }
        else if m.a.row >= 48 or m.b.row >= 48 { "FINAL LAP! ${gap}  # skid  ~ slow  * boost fuel" }
        else { "${gap}  # skid   ~ slow   * boost fuel" }
    "LANTERN KARTS   A ${score(m, m.a, "A").to_str()} pts   B ${score(m, m.b, "B").to_str()} pts${if m.cpu { " (CPU)" } else { "" }}\n${a}   ${b}\n${board}\n WASD + X        IJKL + M\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if over(m) or m.a.input == 64 { "{}" } else {
    # The clock quickens each lap: 300ms, then 260, then 220 on the final.
    ms = if m.a.row >= 48 or m.b.row >= 48 { 220 } else if m.a.row >= 24 or m.b.row >= 24 { 260 } else { 300 }
    "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
}

records : Model -> Str
records = |m| {
    result = winner(m)
    a = m.a.row.to_str()
    b = m.b.row.to_str()
    "{\"a\":${a},\"b\":${b},\"score\":${score(m, m.a, "A").to_str()},\"app_result\":{\"app_id\":\"lantern-karts\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${result}\",\"summary\":\"${result} after A ${a}/72, B ${b}/72\"}}"
}

# Save a version, both pending controls and two bytes per completed
# tick. Each kart moves at least once per two ticks, so 144 ticks suffice.
snapshot : Model -> Str
snapshot = |m| RocText.text_of(List.concat([75, 50, if m.cpu { 49 } else { 48 }, m.a.input, m.b.input], m.tape))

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
    n = List.len(bytes)
    version = byte_at(bytes, 1)
    header = if version == 50 { 5 } else { 4 }
    cpu = version == 50 and byte_at(bytes, 2) == 49
    a = byte_at(bytes, header - 2)
    b = byte_at(bytes, header - 1)
    if byte_at(bytes, 0) != 75 or !(version == 49 or version == 50) or n < header or n > header + 288 or (n - header) % 2 != 0 {
        init(0)
    } else {
        tape = List.drop_first(bytes, header)
        indices = List.map_with_index(tape, |_z, i| i)
        start_model = { ..init(0), cpu: cpu }
        m = List.fold(indices, start_model, |prior, i|
            if i % 2 == 0 { race(prior, byte_at(tape, i), byte_at(tape, i + 1)) } else { prior })
        candidate = if over(m) or (a == 64 and b == 64) { m }
            else if valid(m.a, a) and valid(m.b, b) { { ..m, a: with_input(m.a, a), b: with_input(m.b, b) } }
            else { init(0) }
        # A K1 tape restores as the same race in 2P; its re-snapshot is K2.
        legacy = RocText.text_of(List.concat([75, 49, a, b], candidate.tape))
        if (version == 49 and legacy == text) or snapshot(candidate) == text { candidate } else { init(0) }
    }
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

# Oracles for symmetric input, simultaneous drafting, and cell-by-cell
# boost. Both drivers see the other kart before either one moves.
expect run(["tick"]) == init(0)
expect run(["i", "a", "l", "tick"]) == run(["i", "l", "a", "{\"cap\":\"time.tick\"}"])
expect run(["w", "tick", "tick"]).b.fuel == 1
expect run(["w", "d", "tick"]).a.fuel == 1
expect run(["w", "d", "tick", "x", "tick"]).a.row == 6
expect run(["w", "a", "tick", "tick"]).a.skid
expect run(["w", "a", "tick", "tick", "tick"]).a.row == 4
expect run(["w", "tick", "tick", "tick", "tick"]).a.skid
expect !run(["w", "tick", "tick", "tick", "s", "tick", "tick"]).a.skid

# Centre lane in high gear takes 12 moves and three skids per lap.
# Against the CPU that is a real race to the flag; in 2P the same drive
# beats a slow-gear B, and mirrored drives draw.
finish : Model
finish = run(List.concat(["w"], List.repeat("tick", 60)))

expect over(finish) and winner(finish) == "B" and finish.a.row < 72 and score(finish, finish.b, "B") > score(finish, finish.a, "A")
expect winner(run(List.concat(["w", "j"], List.repeat("tick", 45)))) == "A"
expect winner(run(List.concat(["i"], List.repeat("tick", 45)))) == "B"
expect {
    both = run(List.concat(["i", "w"], List.repeat("tick", 45)))
    # i then w: B fast, A fast, mirrored centre drives draw.
    winner(both) == "draw"
}
expect !run(["i", "tick"]).cpu and run(["w", "tick"]).cpu and !run(["w", "j", "tick"]).cpu
expect update(finish, 1, "tick") == finish and wants(finish) == "{}"
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish
# Finish camera: the flag row is in frame, no blank rows past it; the
# final lap runs on a quicker clock.
expect Str.contains(view(finish), "=") and !Str.contains(view(finish), "|       |")
expect Str.contains(wants({ ..init(0), a: { ..start, row: 50, input: 68 } }), "time.tick:220")
expect Str.contains(wants(run(["w"])), "time.tick:300")
expect restore("K1AAXA") == init(0) and restore(snapshot(finish)) == finish
expect restore("K1AAA") == init(0)
expect restore("K1GA") == init(0)
expect restore("K1AAGA") == init(0)
expect {
    pending = run(["i", "w", "l", "tick", "m", "j", "s"])
    restore(snapshot(pending)) == pending
}
