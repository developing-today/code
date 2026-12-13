import lib.RocCap

# Three ghost racers run the same six sectors. Every intermediate
# cell counts even at boost speed. Cars can pass through each other.
Pilot : { lane : U64, row : U64, gates : U64, hits : U64, power : U64 }

Model : {
    seed : U64, difficulty : U64, driver : Pilot, amber : Pilot, blue : Pilot,
    turns : U64, phase : Str, path : Str,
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

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| {
    ms = if m.difficulty == 1 { 720 } else if m.difficulty == 3 { 420 } else { 540 }
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)
}

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if m.turns > 0 and RocCap.is_beat(key) { step(m, "w") }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, key) }

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    result = "{\"app_id\":\"comet-rally\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":\"${m.phase}\",\"summary\":\"Comet Rally ${m.phase} on ${level(m)}, ${points} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${points},\"p1\":${points},\"turns\":${m.turns.to_str()},\"app_result\":${result}}"
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, key| update(state, 1, as_text([key])))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
snapshot : Model -> Str
snapshot = |m| "CR1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(as_text(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 53 {
        init(0)
    } else {
        start = init(digit(bytes, 3))
        difficulty = digit(bytes, 4)
        if difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play({ ..start, difficulty: difficulty }, as_text(List.drop_first(bytes, 5)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}


car : U64 -> Pilot
car = |lane| { lane: lane, row: 0, gates: 0, hits: 0, power: 1 }

init : U64 -> Model
init = |seed| {
    seed: seed % 2, difficulty: 2, driver: car(2), amber: car(1), blue: car(3),
    turns: 0, phase: "in_progress", path: "",
}

gate : U64, U64 -> U64
gate = |seed, row| {
    sector = (row / 8) % 4
    lane = if sector == 0 { 1 } else if sector == 2 { 3 } else { 2 }
    if seed == 0 { lane } else { 4 - lane }
}

cell : U64, U64, U64 -> Str
cell = |seed, row, lane|
    if row > 48 { " " }
    else if row == 48 { "=" }
    else if row % 8 == 4 { if gate(seed, row) == lane { "*" } else { "#" } }
    else if row % 8 == 6 and gate(seed, row) == lane { "+" }
    else { "." }

cross : U64, Pilot -> Pilot
cross = |seed, p|
    if p.row == 48 or p.hits == 3 { p }
    else {
        row = p.row + 1
        glyph = cell(seed, row, p.lane)
        power =
            if glyph == "#" { 0 }
            else if glyph == "+" and p.power < 2 { p.power + 1 }
            else { p.power }
        gates = if glyph == "*" { p.gates + 1 } else { p.gates }
        hits = if glyph == "#" { p.hits + 1 } else { p.hits }
        { ..p, row: row, gates: gates, hits: hits, power: power }
    }

drive : U64, Pilot, Str -> Pilot
drive = |seed, p, key| {
    lane =
        if key == "a" and p.lane > 0 { p.lane - 1 }
        else if key == "d" and p.lane < 4 { p.lane + 1 }
        else { p.lane }
    boost = key == "x" and p.power > 0
    speed = if boost { 4 } else if key == "s" { 1 } else { 2 }
    start = { ..p, lane: lane, power: if boost { p.power - 1 } else { p.power } }
    List.fold(List.repeat("", speed), start, |acc, _z| cross(seed, acc))
}

# Both pilots steer toward the next gate. Amber and Blue differ in the
# sectors where they save power. Hard leaves only one unboosted sector.
rival : Model, Pilot, U64 -> Pilot
rival = |m, p, team| {
    lane = gate(m.seed, p.row)
    sector = p.row / 8
    sprint =
        if m.difficulty == 1 { Bool.False }
        else if m.difficulty == 2 { sector % 2 == team }
        else { sector != 1 + team * 2 }
    key =
        if p.lane < lane { "d" }
        else if p.lane > lane { "a" }
        else if sprint and p.row % 8 == 4 and p.power > 0 { "x" }
        else if m.difficulty == 1 and (m.turns + team) % 3 == 1 { "s" }
        else { "w" }
    drive(m.seed, p, key)
}

step : Model, Str -> Model
step = |m, key|
    if key == "a" or key == "d" or key == "w" or key == "s" or (key == "x" and m.driver.power > 0) {
        driver = drive(m.seed, m.driver, key)
        amber = rival(m, m.amber, 0)
        blue = rival(m, m.blue, 1)
        phase =
            if driver.hits == 3 { "lost" }
            else if driver.row == 48 { "won" }
            else if amber.row == 48 or blue.row == 48 { "lost" }
            else { "in_progress" }
        {
            ..m, driver: driver, amber: amber, blue: blue,
            phase: phase, turns: m.turns + 1, path: "${m.path}${key}",
        }
    } else { m }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 48 - m.turns + (3 - m.driver.hits) * 20 } else { 0 }
    m.driver.row * 5 + m.driver.gates * 50 + bonus
}

tile : Model, U64, U64 -> Str
tile = |m, row, lane| {
    surface = cell(m.seed, row, lane)
    if m.driver.row == row and m.driver.lane == lane { "@" }
    else if surface != "." { surface }
    else if m.amber.row == row and m.amber.lane == lane { "A" }
    else if m.blue.row == row and m.blue.lane == lane { "B" }
    else { surface }
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_v, i| {
        row = m.driver.row + 8 - i
        cells = List.map_with_index(List.repeat("", 5), |_z, lane| tile(m, row, lane))
        road = Str.join_with(cells, " ")
        "|${road}|"
    })
    board = Str.join_with(rows, "\n")
    hint =
        if m.phase == "won" { "WIN! First over the line." }
        else if m.driver.hits == 3 { "Hull cracked. Reset to retry." }
        else if m.phase == "lost" { "Outpaced. Reset to retry." }
        else { "* gate  + charge  # impact" }
    "COMET RALLY  ${level(m)}  ${score(m).to_str()} pts\n${board}\nYou ${m.driver.row.to_str()}/48  A ${m.amber.row.to_str()}  B ${m.blue.row.to_str()}\nPower ${m.driver.power.to_str()}  Hull ${(3 - m.driver.hits).to_str()}  Gates ${m.driver.gates.to_str()}/6\n${hint}\nA/D steer  W go  S brake  X boost\nV skill before play"
}

# Oracle: one steering change per eight-row sector, then throttle
# to the gate and boost through the charger. Both mirrors finish.
finish : Model
finish = play(init(0), "awxdwxdwxawxawxdwx")
expect finish.phase == "won" and finish.driver.row == 48 and finish.turns == 18 and score(finish) == 730
expect finish.driver.hits == 0 and finish.driver.gates == 6 and finish.driver.power == 1
expect play(init(1), "dwxawxawxdwxdwxawx").phase == "won"
expect play(init(0), "vawxdwxdwxawxawxdwx").amber.row == 44
expect play(init(0), "awxdwxdwxawxawxdwx").amber.row == 42
expect play(init(0), "vvawxdwxdwxawxawxdwx").amber.row < 36
expect play(init(0), "aw").driver.gates == 1 and play(init(0), "awx").driver.power == 1
expect play(init(0), "x").driver.hits == 1 and play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "aaaaaaaaaaaaaaaa").phase == "lost"
expect play(init(0), "aaaaaaaaaaaaaaaa").driver.hits == 3
expect play(init(0), "ssssssssssssssssssssssss").phase == "lost"
expect play(init(0), "ssssssssssssssssssssssss").driver.hits < 3
expect play(init(0), "sv") == play(init(0), "s")
expect play(init(0), "s").driver.row == 1 and play(init(0), "w").driver.row == 2
expect drive(0, car(4), "d").lane == 4 and drive(0, car(0), "a").lane == 0
expect cell(1, 4, 3) == "*" and cell(0, 4, 3) == "#" and cell(0, 6, 1) == "+"
expect tile(init(0), 0, 1) == "A" and tile(init(0), 0, 3) == "B" and tile(init(0), 0, 2) == "@"
expect {
    midway = play(init(1), "vdwxawx")
    restore(snapshot(midway)) == midway and midway.driver.power == 1
}

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvv?") == init(0)
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("CR104") == init(0) and restore("CR152?") == init(0)
expect restore("CR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")
