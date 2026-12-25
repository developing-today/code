import lib.Pointer
import lib.RocJson
import lib.RocText
import kit.Tape

# Shore markers occupy rows 0 and 8. A ferry in the adjacent water
# cell rides with the dock until the pilot rows away or drops anchor.
Model : {
    shift : U64,
    x : U64,
    y : U64,
    rescued : U64,
    aboard : U64,
    trips : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    overload : Bool,
    streak : U64,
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

# Both pontoons reverse after four two-beat steps.
dock : U64, U64 -> U64
dock = |t, y| {
    p = (t / 2) % 8
    offset = if p <= 4 { p } else { 8 - p }
    if y == 1 { 11 - offset } else { 3 + offset }
}

init : U64 -> Model
init = |seed| {
    shift: seed % 16,
    x: dock(seed % 16, 7),
    y: 7,
    rescued: 0,
    aboard: 0,
    trips: 4,
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    overload: Bool.False,
    streak: 0,
}

island : U64, U64 -> Bool
island = |x, y| y == 4 and x >= 5 and x <= 9

# The arrows in the current frame are the drift for the next stroke.
flow : U64, U64 -> Str
flow = |y, ticks|
    if y == 2 or (y == 3 and ticks >= 32) or (y == 4 and ticks >= 96) { ">" }
    else if y == 6 or (y == 5 and ticks >= 64) { "<" }
    else { "" }

tied : Model -> Bool
tied = |m| (m.y == 1 or m.y == 7) and m.x == dock(m.shift + m.ticks, m.y)

slide : U64, U64, Str -> U64
slide = |x, y, direction|
    if direction == "<" and x > 0 and !island(x - 1, y) { x - 1 }
    else if direction == ">" and x < 14 and !island(x + 1, y) { x + 1 }
    else { x }

# Resolve the stroke before applying drift. Check rocks twice, so a
# stroke assisted by the tide cannot jump over the end of the island.
row : Model -> { x : U64, y : U64 }
row = |m| {
    key = m.pending
    if key == "z" {
        { x: m.x, y: m.y }
    } else if tied(m) and (key == "." or key == "x") {
        { x: dock(m.shift + m.ticks + 1, m.y), y: m.y }
    } else {
        y =
            if key == "w" and m.y > 1 and !island(m.x, m.y - 1) { m.y - 1 }
            else if key == "s" and m.y < 7 and !island(m.x, m.y + 1) { m.y + 1 }
            else { m.y }
        direction = if key == "a" { "<" } else if key == "d" { ">" } else { "" }
        x = slide(m.x, y, direction)
        { x: slide(x, y, flow(y, m.ticks)), y: y }
    }
}

tick : Model -> Model
tick = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        pos = row(m)
        serve = m.pending == "x" and tied(m)
        load = serve and m.y == 7 and m.rescued + m.aboard < 5
        overload = load and m.aboard == 2
        unload = serve and m.y == 1 and m.aboard > 0
        aboard = if unload or overload { 0 } else if load { m.aboard + 1 } else { m.aboard }
        rescued = if unload { m.rescued + m.aboard } else { m.rescued }
        trips = if unload or overload { m.trips - 1 } else { m.trips }
        ticks = m.ticks + 1
        phase =
            if rescued == 5 { "rescued" }
            else if rescued + 2 * trips < 5 { "stranded" }
            else if ticks == 120 { "flooded" }
            else { "in_progress" }
        {
            ..m,
            x: pos.x,
            y: pos.y,
            rescued: rescued,
            aboard: aboard,
            trips: trips,
            ticks: ticks,
            pending: ".",
            tape: "${m.tape}${m.pending}",
            phase: phase,
            overload: overload or (m.overload and m.pending == "."),
            streak: if overload { 0 } else if unload { m.streak + 1 } else { m.streak },
        }
    }

command : Str -> Bool
command = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "z"

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and command(key) { { ..m, pending: key } } else { m }

clock : Str -> Bool
clock = |ev|
    match RocJson.decode(ev) {
        Ok(doc) =>
            match RocJson.get(doc, "cap") {
                Ok(cap) =>
                    match RocJson.as_string(cap) {
                        Ok(name) => name == "time.tick"
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }

## 100 a rescue, a streak bonus for clean consecutive landings
## (25 for the second in a row, 50 for the third), plus the
## flood/trip bonus for saving everyone.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "rescued" { 120 - m.ticks + 25 * m.trips } else { 0 }
    streak_bonus = if m.streak >= 2 { 25 * m.streak * (m.streak - 1) / 2 } else { 0 }
    100 * m.rescued + streak_bonus + bonus
}

## On-screen buttons (last view line): [<] [^] [v] [>] [Dock X]
## [Anchor Z] [Reset], so nav and docking need no keyboard.
button_key : U64 -> Str
button_key = |x|
    if x < 4 { "a" }
    else if x < 8 { "w" }
    else if x < 12 { "s" }
    else if x < 16 { "d" }
    else if x < 25 { "x" }
    else if x < 36 { "z" }
    else if x < 43 { "reset" }
    else { "" }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" and (tap.y == 13 or tap.y == 14) {
            update(m, 0, button_key(tap.x))
        } else {
            m
        }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.shift) }
    else if command(key) { queue(m, key) }
    else if key == "tick" or clock(key) { tick(m) }
    else if Str.contains(key, "{") { pointer(m, key) }
    else { m }

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    t = m.shift + m.ticks
    drift = flow(y, m.ticks)
    if m.x == x and m.y == y { "@" }
    else if y == 0 { if x == dock(t, 1) { "H" } else { "=" } }
    else if y == 8 { if x == dock(t, 7) { "P" } else { "=" } }
    else if island(x, y) { "#" }
    else if drift != "" { drift }
    else if (x + 2 * y + t / 2) % 5 == 0 { "~" }
    else { " " }
}

hint : Model -> Str
hint = |m|
    if m.phase == "rescued" { "All five safe! Reset to sail again." }
    else if m.phase == "flooded" { "Flood! Reset to try again." }
    else if m.phase == "stranded" { "Too few trips left. Reset to retry." }
    else if m.overload { "Overload! Lost a trip. X to reload." }
    else if tied(m) and m.y == 1 and m.aboard > 0 { "X to land all passengers at H" }
    else if tied(m) and m.y == 7 and m.aboard == 2 and m.rescued < 3 { "Full! Row to H. X risks overload." }
    else if tied(m) and m.y == 7 and m.aboard + m.rescued < 5 { "X boards one at P. Two seats." }
    else if m.aboard > 0 { "Line up below H then X to land" }
    else { "Return above P then X to board" }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_v, y| {
        cells = List.map_with_index(List.repeat("", 15), |_u, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "|${line}|"
    })
    grid = Str.join_with(rows, "\n")
    left = 120 - m.ticks
    tide = m.ticks / 32 + 1
    "NIGHT FERRYMAN    Safe ${m.rescued.to_str()}/5   Score ${score(m).to_str()}\n${grid}\nAboard ${m.aboard.to_str()}/2   Trips ${m.trips.to_str()}   Tide ${tide.to_str()}   Streak ${m.streak.to_str()}\nFlood in ${left.to_str()}   Next ${m.pending}\n${hint(m)}\nWASD row  X dock  Z anchor\n[<] [^] [v] [>] [Dock X] [Anchor Z] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase == "in_progress" {
        "{\"v\":1,\"subscribe\":[\"time.tick:500\"],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    }

records : Model -> Str
records = |m| {
    "{\"rescued\":${m.rescued.to_str()},\"aboard\":${m.aboard.to_str()},\"trips\":${m.trips.to_str()},\"ticks\":${m.ticks.to_str()},\"app_result\":{\"app_id\":\"night-ferryman\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${score(m).to_str()},\"summary\":\"${m.rescued.to_str()}/5 safe, ${m.phase}\"}}"
}

# A canonical replay is at most 125 bytes, including the format tag,
# two-digit tide offset and queued command. No score or position fields.
snapshot : Model -> Str
snapshot = |m| {
    pad = if m.shift < 10 { "0" } else { "" }
    "N1${pad}${m.shift.to_str()}${m.pending}${m.tape}"
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |acc, key| tick(queue(acc, key)))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 125 {
        init(0)
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 2 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        played = play(init(shift), RocText.text_of(List.drop_first(bytes, 5)))
        m = queue(played, RocText.text_of(List.sublist(bytes, { start: 4, len: 1 })))
        if snapshot(m) == text { m } else { init(0) }
    }
}

loaded = play(init(0), "xx")
spilled = play(loaded, "x")
first_trip = play(loaded, "wwwwwwdddddx")
second_trip = play(first_trip, "ssssssaaa.xxwwawwwwddddx")
last_trip = play(second_trip, "ss.ssssaaaaaaxwwwwwwdddx")

expect tick(init(0)) == init(0) and update(init(1), 1, "?") == init(1)
expect update(queue(init(0), "x"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "x")
expect update(queue(init(0), "a"), 1, "x") == queue(init(0), "x")
expect loaded.aboard == 2 and loaded.x == 4 and tied(loaded)
expect spilled.aboard == 0 and spilled.trips == 3 and spilled.overload
expect play(spilled, "xxx").phase == "stranded"
expect play(loaded, "w.").x == 2 and play(loaded, "wz").x == 3
expect play(loaded, "wwddw").y == 5 and play(loaded, "wwdwd").x == 4
expect first_trip.rescued == 2 and first_trip.ticks == 14
expect second_trip.rescued == 4 and second_trip.ticks == 38
expect last_trip.phase == "rescued" and last_trip.ticks == 62 and last_trip.trips == 1
expect Str.contains(records(last_trip), "\"score\":658") and last_trip.streak == 3 and score(first_trip) == 200
expect tick(last_trip) == last_trip and update(last_trip, 1, "reset") == init(0)
expect List.fold(List.repeat(".", 119), play(init(0), "x"), |m, _v| tick(m)).phase == "flooded"
expect restore(snapshot(queue(play(init(13), "x.w"), "z"))) == queue(play(init(13), "x.w"), "z")
expect restore(snapshot(last_trip)) == last_trip and restore("${snapshot(last_trip)}.") == init(0)
expect queue(init(0), "x") == update(init(0), 0, Pointer.click("primary", 20, 14)) and update(init(0), 0, Pointer.click("primary", 1, 14)).pending == "a" and update(play(init(0), "x"), 0, Pointer.click("primary", 40, 14)) == init(0)
expect Str.contains(view(init(0)), "[Dock X]") and Str.contains(view(init(0)), "Score 0")
expect restore("N100.x?") == init(0) and restore("N116.x") == init(0) and restore("N200.x") == init(0)
