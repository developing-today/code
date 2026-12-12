# Cross two moving fault lines, guide the three miners back to the lift.
# Horizontal coordinates wrap for the faults only. Each legal action costs
# air, so a snapshot can be a short replay with no externally supplied grid.
Model : {
    shift : U64,
    pos : U64,
    opened : List(Bool),
    air : U64,
    saved : U64,
    turns : U64,
    phase : Str,
    path : Str,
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
    shift: seed % 13,
    pos: 0,
    opened: List.repeat(Bool.False, 117),
    air: 74,
    saved: 0,
    turns: 0,
    phase: "in_progress",
    path: "",
}

# The two slip planes are open tunnels. Solid seams force detours.
seam : U64 -> Bool
seam = |p| p == 16 or p == 17 or p == 47 or p == 48 or (p >= 70 and p <= 72) or p == 100 or p == 101

miner : U64 -> Bool
miner = |p| p == 5 or p == 64 or p == 105

tank : U64 -> Bool
tank = |p| p == 54 or p == 114

dug : Model, U64 -> Bool
dug = |m, p|
    match List.get(m.opened, p) {
        Ok(open) => open
        Err(_) => Bool.False
    }

tunnel : Model, U64 -> Bool
tunnel = |m, p| p == 0 or (p >= 26 and p <= 38) or (p >= 78 and p <= 90) or dug(m, p)

fault : U64, U64, U64 -> Bool
fault = |p, shift, t| p == 26 + ((t + shift) % 13) or p == 78 + ((22 + shift - (t % 13)) % 13)

destination : U64, Str -> U64
destination = |p, key|
    if key == "w" and p >= 13 { p - 13 }
    else if key == "s" and p < 104 { p + 13 }
    else if key == "a" and p % 13 != 0 { p - 1 }
    else if key == "d" and p % 13 != 12 { p + 1 }
    else { p }

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    p = destination(m.pos, key)
    if key == "reset" {
        init(m.shift)
    } else if m.phase != "in_progress" or seam(p) or (p == m.pos and key != "x") {
        m
    } else {
        t = m.turns + 1
        hit = fault(p, m.shift, m.turns) or fault(p, m.shift, t)
        cost = if tunnel(m, p) { 1 } else { 2 }
        enough = m.air >= cost
        fresh = enough and !hit and !dug(m, p)
        bonus = if fresh and tank(p) { 12 } else { 0 }
        air = if enough { m.air - cost + bonus } else { 0 }
        saved = if fresh and miner(p) { m.saved + 1 } else { m.saved }
        phase =
            if hit { "crushed" }
            else if p == 0 and saved == 3 { "rescued" }
            else if air == 0 { "out_of_air" }
            else { "in_progress" }
        opened = match List.set(m.opened, p, Bool.True) {
            Ok(cells) => cells
            Err(_) => m.opened
        }
        { ..m, pos: p, turns: t, opened: opened, air: air, saved: saved, phase: phase, path: "${m.path}${key}" }
    }
}

tile : Model, U64 -> Str
tile = |m, p|
    if p == m.pos { if m.phase == "crushed" { "!" } else { "@" } }
    else if p == 0 { "H" }
    else if fault(p, m.shift, m.turns) { "O" }
    else if fault(p, m.shift, m.turns + 1) { "+" }
    else if seam(p) { "#" }
    else if tunnel(m, p) { "." }
    else if miner(p) { "M" }
    else if tank(p) { "T" }
    else { ":" }

view : Model -> Str
view = |m| {
    grid = List.fold(
        List.map_with_index(m.opened, |_v, i| i),
        "",
        |acc, p| {
            gap = if p % 13 == 0 { "\n " } else { " " }
            "${acc}${gap}${tile(m, p)}"
        },
    )
    hint =
        if m.phase == "rescued" { "All aboard! Reset to play again." }
        else if m.phase == "crushed" { "Fault closed! Try reset." }
        else if m.phase == "out_of_air" { "Out of air! Try reset." }
        else if m.saved == 3 { "Return to H before air runs out!" }
        else { "Find 3 miners M then return home H" }
    "FAULTLINE   AIR ${m.air.to_str()}   CREW ${m.saved.to_str()}/3${grid}\n${hint}\nWASD dig  X wait  T air  # rock\nAvoid O and its next spot +"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    bonus = if m.phase == "rescued" { 100 + m.air } else { 0 }
    score = 100 * m.saved + bonus
    "{\"air\":${m.air.to_str()},\"saved\":${m.saved.to_str()},\"turns\":${m.turns.to_str()},\"app_result\":{\"app_id\":\"faultline\",\"result_kind\":\"completion\",\"players\":[\"guide\"],\"outcome\":\"${m.phase}\",\"score\":${score.to_str()},\"summary\":\"${m.saved.to_str()}/3 miners, ${m.phase}\"}}"
}

# F1, two decimal digits of fault offset, then one ASCII byte per action.
# The canonical replay check rejects unknown commands and post-game tails.
snapshot : Model -> Str
snapshot = |m| {
    pad = if m.shift < 10 { "0" } else { "" }
    "F1${pad}${m.shift.to_str()}${m.path}"
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 4 or List.len(bytes) > 102 {
        init(0)
    } else {
        shift = match U64.from_str(as_text(List.sublist(bytes, { start: 2, len: 2 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        m = List.fold(List.drop_first(bytes, 4), init(shift), |acc, b| update(acc, 1, as_text([b])))
        if snapshot(m) == text { m } else { init(0) }
    }
}

run : Model, List(Str) -> Model
run = |m, moves| List.fold(moves, m, |acc, key| update(acc, 1, key))

# Oracle: the map geometry and the two fault schedules. Crossing at (0,2)
# on turn 2 is safe, waiting there until the next wrap is fatal.
expect run(init(0), ["a", "w", "tick", "?"]) == init(0)
expect run(init(0), ["s", "d", "d", "d"]).pos == 15
expect run(init(0), ["d", "a", "d"]).air == 70
expect run(init(0), ["s", "s"]).phase == "in_progress"
expect run(init(0), ["s", "s", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x"]).phase == "crushed"
expect run(init(0), List.repeat("x", 74)).phase == "out_of_air"
expect run(init(0), ["d", "d", "s", "s"]).phase == "in_progress"
expect run(init(0), ["s", "s", "s", "s", "d", "d", "a", "d"]).air == 73

# The perimeter crosses the sliding lanes on turns 14, 30, 34 and 38.
first_leg = run(run(init(0), List.repeat("d", 12)), List.repeat("s", 4))
last_leg = run(run(first_leg, List.repeat("a", 11)), List.repeat("s", 4))
home = run(update(last_leg, 1, "a"), List.repeat("w", 8))

expect first_leg.saved == 2 and last_leg.saved == 3
expect home.phase == "rescued" and home.turns == 40 and home.pos == 0
expect update(home, 1, "d") == home and update(home, 1, "reset") == init(0)
expect restore(snapshot(last_leg)) == last_leg and restore(snapshot(home)) == home
expect restore(snapshot(run(init(12), ["d", "x"]))) == run(init(12), ["d", "x"])
expect restore("F113d") == init(0) and restore("F101!") == init(0)
expect restore("${snapshot(home)}x") == init(0)
expect Str.contains(records(home), "\"outcome\":\"rescued\"")
