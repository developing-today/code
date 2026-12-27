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
    if m.phase == "in_progress" and (command(key) or key == ".") { { ..m, pending: key } } else { m }

## Word, arrow, symbol and capital aliases all canonicalise to the
## existing tape tokens (w/a/s/d/x/z/.), so snapshots and replay are
## unchanged whichever spelling the player or button deck sends.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "arrowup" or key == "north" or key == "North" or key == "^" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "arrowdown" or key == "south" or key == "South" or key == "v" or key == "V" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "ArrowLeft" or key == "arrowleft" or key == "west" or key == "West" or key == "<" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "arrowright" or key == "east" or key == "East" or key == ">" { "d" }
    else if key == "x" or key == "X" or key == "dock" or key == "Dock" or key == "DOCK" or key == "Dock X" or key == "board" or key == "Board" or key == "land" or key == "Land" or key == "enter" or key == "Enter" or key == "space" or key == "Space" { "x" }
    else if key == "z" or key == "Z" or key == "anchor" or key == "Anchor" or key == "ANCHOR" or key == "Anchor Z" { "z" }
    else if key == "." or key == "wait" or key == "Wait" or key == "WAIT" { "." }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "Restart" or key == "RESTART" or key == "r" or key == "R" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" or key == "continue" or key == "Continue" { "next" }
    else { "" }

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

## 100 a rescue, 10 per passenger aboard (live feedback; lost on
## overload, banked into the 100 on landing), a streak bonus for
## clean consecutive landings (25 for the second in a row, 50 for
## the third), plus the flood/trip bonus for saving everyone.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "rescued" { 120 - m.ticks + 25 * m.trips } else { 0 }
    streak_bonus = if m.streak >= 2 { 25 * m.streak * (m.streak - 1) / 2 } else { 0 }
    100 * m.rescued + 10 * m.aboard + streak_bonus + bonus
}

## On-screen buttons (last view line, word labels so the default
## controls deck can drive them): [Left] [Up] [Down] [Right]
## [Dock] [Anchor] [Reset] [Next]. Ranges include each trailing
## space. Reset replays this seed; Next starts seed+1 (the pontoon
## offset advances, wrapping 15 to 0) with the same setup.
button_key : U64 -> Str
button_key = |x|
    if x < 7 { "a" }
    else if x < 12 { "w" }
    else if x < 19 { "s" }
    else if x < 27 { "d" }
    else if x < 34 { "x" }
    else if x < 43 { "z" }
    else if x < 51 { "reset" }
    else if x < 57 { "next" }
    else { "" }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" and tap.y == 14 {
            update(m, 0, button_key(tap.x))
        } else {
            m
        }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    action = canonical(key)
    if action == "reset" { init(m.shift) }
    else if action == "next" { init(m.shift + 1) }
    else if command(action) or action == "." { queue(m, action) }
    else if key == "tick" or clock(key) { tick(m) }
    else if Str.contains(key, "{") { pointer(m, key) }
    else { m }
}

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
hint = |m| {
    left = 120 - m.ticks
    if m.phase == "rescued" { "All five safe! Next for seed+1, Reset to replay." }
    else if m.phase == "flooded" { "Flood! Next for seed+1, Reset to retry." }
    else if m.phase == "stranded" { "Too few trips left. Next or Reset." }
    else if m.overload { "Overload! Lost a trip. X to reload." }
    else if tied(m) and m.y == 1 and m.aboard > 0 { "X to land all passengers at H" }
    else if m.ticks >= 100 { "Flood soon: ${left.to_str()} beats left!" }
    else if tied(m) and m.y == 7 and m.aboard == 2 and m.rescued < 3 { "Full! Row to H. X risks overload." }
    else if tied(m) and m.y == 7 and m.aboard + m.rescued < 5 { "X boards one at P. Two seats." }
    else if m.rescued + 2 * m.trips == 5 { "No spare seats! Every trip must land full." }
    else if (m.ticks >= 28 and m.ticks < 32) or (m.ticks >= 60 and m.ticks < 64) or (m.ticks >= 92 and m.ticks < 96) { "Tide rising: a new current is coming!" }
    else if m.y == 1 and m.aboard > 0 { "Not tied to H: line up below H, then X" }
    else if m.y == 7 and m.aboard < 2 and m.rescued + m.aboard < 5 { "Not tied to P: line up above P, then X" }
    else if m.aboard > 0 { "Line up below H then X to land" }
    else { "Return above P then X to board" }
}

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
    "NIGHT FERRYMAN    Safe ${m.rescued.to_str()}/5   Score ${score(m).to_str()}\n${grid}\nAboard ${m.aboard.to_str()}/2   Trips ${m.trips.to_str()}   Tide ${tide.to_str()}   Streak ${m.streak.to_str()}\nFlood in ${left.to_str()}   Queued ${m.pending}\n${hint(m)}\nWASD/arrows row  X dock  Z anchor  . wait\n[Left] [Up] [Down] [Right] [Dock] [Anchor] [Reset] [Next]"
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
expect queue(init(0), "x") == update(init(0), 0, Pointer.click("primary", 30, 14)) and update(init(0), 0, Pointer.click("primary", 1, 14)).pending == "a" and update(play(init(0), "x"), 0, Pointer.click("primary", 46, 14)) == init(0) and update(play(init(0), "x"), 0, Pointer.click("primary", 54, 14)) == init(1)
expect update(init(0), 0, Pointer.click("primary", 30, 13)) == init(0)
expect Str.contains(view(init(0)), "[Left] [Up] [Down] [Right] [Dock] [Anchor] [Reset] [Next]") and Str.contains(view(init(0)), "Score 0")
expect update(init(0), 0, "Up") == queue(init(0), "w") and update(init(0), 0, "ArrowLeft") == queue(init(0), "a") and update(init(0), 0, "DOWN") == queue(init(0), "s") and update(init(0), 0, ">") == queue(init(0), "d") and update(init(0), 0, "Dock") == queue(init(0), "x") and update(init(0), 0, "Anchor") == queue(init(0), "z")
expect update(queue(init(0), "w"), 0, "wait").pending == "." and tick(update(init(0), 0, "Up")).tape == "w" and snapshot(tick(update(init(0), 0, "Up"))) == "N100.w"
expect score(loaded) == 20 and score(spilled) == 0
expect update(last_trip, 0, "Next") == init(1) and update(last_trip, 0, "n") == init(1) and update(init(15), 0, "next") == init(0)
expect Str.contains(view(List.fold(List.repeat(".", 99), play(init(0), "x"), |m, _v| tick(m))), "Flood soon")
expect restore("N100.x?") == init(0) and restore("N116.x") == init(0) and restore("N200.x") == init(0)
