# Three drowned chambers share one receding tide. The keeper must
# carry each chamber's pearl out through its eastern arch.
Model : {
    room : U64,
    x : U64,
    y : U64,
    raised : Bool,
    pearl : Bool,
    switched : Bool,
    tape : Str,
    score : U64,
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

court : List(Str)
court = [
    "###########",
    "#..B#..*..#",
    "#.#.#.###.#",
    "#...~~..#>#",
    "###.#.#.###",
    "#...#...###",
    "###########",
]

cloister : List(Str)
cloister = [
    "###########",
    "#o..#.*...#",
    "#.#.#+###.#",
    "#.#..~~.#>#",
    "#.###.#.###",
    "#....B#.###",
    "###########",
]

spire : List(Str)
spire = [
    "###########",
    "#...+..B###",
    "#o###.#####",
    "#...#~~~->#",
    "###.#.#.###",
    "#...#*+o###",
    "###########",
]

enter : U64, Str, U64, Str -> Model
enter = |room, tape, score, notice| {
    room: room, x: 1, y: 3,
    raised: Bool.False, pearl: Bool.False, switched: Bool.False,
    tape: tape, score: score, notice: notice,
}

init : U64 -> Model
init = |_seed| enter(1, "", 0, "Reach B to lift the paths under ~")

turns : Model -> U64
turns = |m| List.len(Str.to_utf8(m.tape))

won : Model -> Bool
won = |m| m.room == 3 and m.x == 9 and m.y == 3

over : Model -> Bool
over = |m| won(m) or turns(m) >= 96

bells : Model -> U64
bells = |m| if m.raised { m.room } else { m.room - 1 }

pearls : Model -> U64
pearls = |m| if m.pearl { m.room } else { m.room - 1 }

letter : U8 -> Str
letter = |byte| match Str.from_utf8([byte]) {
    Ok(s) => s
    Err(_) => ""
}

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    lines = if m.room == 1 { court } else if m.room == 2 { cloister } else { spire }
    raw = match List.get(lines, y) {
        Err(_) => "#"
        Ok(line) => match List.get(Str.to_utf8(line), x) {
            Err(_) => "#"
            Ok(byte) => letter(byte)
        }
    }
    if raw == "~" and m.raised { "=" }
    else if raw == "B" and m.raised { "b" }
    else if raw == "*" and m.pearl { "." }
    else if raw == "+" and m.switched { "-" }
    else if raw == "-" and m.switched { "+" }
    else { raw }
}

# On recall, restore the gate alignment for that bell. In the
# spire the keeper must pass the first switch to reach the bell.
recall : Model -> Model
recall = |m|
    if !m.raised { enter(m.room, m.tape, m.score, "Back at the western arch") }
    else if m.room == 1 { { ..m, x: 3, y: 1 } }
    else if m.room == 2 { { ..m, x: 5, y: 5, switched: Bool.False } }
    else { { ..m, x: 7, y: 1, switched: Bool.True } }

step : Model, U64, U64 -> Model
step = |m, x, y| {
    ground = tile(m, x, y)
    if ground == "#" or ground == "~" or ground == "+" {
        m
    } else if ground == ">" {
        if !m.pearl or !m.raised { m }
        else if m.room < 3 { enter(m.room + 1, m.tape, m.score, "Through the arch - a new chamber") }
        else { { ..m, x: x, y: y, notice: "Three pearls home!" } }
    } else {
        found = ground == "*" and !m.pearl
        {
            ..m, x: x, y: y,
            pearl: m.pearl or ground == "*",
            switched: if ground == "o" { !m.switched } else { m.switched },
            score: if found { m.score + 100 } else { m.score },
            notice: if found { "Pearl secured! +100 - carry it to >" }
                else if ground == "o" { "Gates swap: + shut, - open" }
                else { m.notice },
        }
    }
}

# Every room has a solid outer ring. The keeper is always inside it.
act : Model, Str -> Model
act = |m, key|
    if key == "w" { step(m, m.x, m.y - 1) }
    else if key == "s" { step(m, m.x, m.y + 1) }
    else if key == "a" { step(m, m.x - 1, m.y) }
    else if key == "d" { step(m, m.x + 1, m.y) }
    else if key == "x" and tile(m, m.x, m.y) == "B" {
        { ..m, raised: Bool.True, score: m.score + 50, notice: "Bell rung! +50 - sunken paths rise" }
    }
    else if key == "z" { recall(m) }
    else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if over(m) { m }
    else {
        next = act(m, key)
        if next == m { m } else { { ..next, tape: "${m.tape}${key}" } }
    }

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]

points : Model -> U64
points = |m| m.score + (if won(m) { (96 - turns(m)) * 2 } else { 0 })

hint : Model -> Str
hint = |m|
    if won(m) { "Three pearls home!  reset to replay" }
    else if over(m) { "High tide!  reset to try again" }
    else if tile(m, m.x, m.y) == "B" { "Press x to raise the sunken path" }
    else if m.room == 3 and m.pearl and m.switched { "Step on o to open the last gate" }
    else if m.pearl { "Carry the pearl to >" }
    else if m.room == 2 and !m.switched { "Visit o in the northwest to open +" }
    else if !m.raised { "Reach B to lift the paths under ~" }
    else { "Cross the raised path = to find *" }

view : Model -> Str
view = |m| {
    grid = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            glyph = if m.x == x and m.y == y { "@" } else { tile(m, x, y) }
            if x == 0 { glyph } else { "${s} ${glyph}" }
        })
        "${acc}\n${line}"
    })
    name = if m.room == 1 { "Salt Court" } else if m.room == 2 { "Cloister" } else { "Sea Spire" }
    water = 3 - bells(m)
    left = 96 - turns(m)
    "TIDAL ABBEY  ${m.room.to_str()}/3  ${name}   ${points(m).to_str()} pts\nWater ${water.to_str()}  Pearls ${pearls(m).to_str()}/3  Tide turns ${left.to_str()}${grid}\n${m.notice}\n${hint(m)}\no swaps + shut and - open gates\nwasd move   x ring   z checkpoint"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    outcome = if won(m) { "won" } else if over(m) { "lost" } else { "in_progress" }
    water = 3 - bells(m)
    count = pearls(m).to_str()
    "{\"room\":${m.room.to_str()},\"water\":${water.to_str()},\"bells\":${bells(m).to_str()},\"pearls\":${count},\"turns\":${turns(m).to_str()},\"app_result\":{\"app_id\":\"tidal-abbey\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${points(m).to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${count} of 3 pearls, water level ${water.to_str()}\"}}"
}

# Replay a bounded list of accepted moves. Canonical comparison rejects
# blocked inputs, unknown versions, and any tail after the tide or win.
snapshot : Model -> Str
snapshot = |m| "TA1${m.tape}"

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, byte| update(prior, 1, letter(byte)))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 3 or n > 147 {
        init(0)
    } else {
        candidate = List.fold(List.drop_first(bytes, 3), init(0), |prior, byte| update(prior, 1, letter(byte)))
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

# Trace each route from the western entry to the eastern arch.
at_bell : Model
at_bell = play(init(0), "ddww")

second : Model
second = play(at_bell, "xssddwwddddss")

third : Model
third = play(second, "wwssssddddxwwwwddddss")

last_pearl : Model
last_pearl = play(third, "wwddddddxaassss")

finished : Model
finished = play(last_pearl, "ddwwdd")

recalled : Model
recalled = play(last_pearl, "ddz")

flooded : Model
flooded = List.fold(List.repeat("da", 72), init(0), |m, pair| play(m, pair))

expect play(init(0), "ad") == update(init(0), 1, "d")
expect play(init(0), "ddd") == play(init(0), "dd")
expect play(at_bell, "xssz") == { ..at_bell, raised: Bool.True, tape: "ddwwxssz", score: 50, notice: "Bell rung! +50 - sunken paths rise" }
expect tile(play(at_bell, "x"), 4, 3) == "="
expect second.room == 2 and bells(second) == 1 and pearls(second) == 1
expect tile(second, 5, 2) == "+" and tile(play(second, "ww"), 5, 2) == "-"
expect third.room == 3 and bells(third) == 2 and pearls(third) == 2
expect last_pearl.pearl and last_pearl.switched and tile(last_pearl, 8, 3) == "+"
expect recalled.pearl and recalled.switched and recalled.x == 7 and recalled.y == 1
expect !play(last_pearl, "dd").switched and tile(play(last_pearl, "dd"), 8, 3) == "-"
expect over(flooded) and !won(flooded) and play(flooded, "d") == flooded
expect restore(snapshot(flooded)) == flooded
expect won(finished) and turns(finished) == 59
expect points(finished) == 524 and second.score == 150
expect Str.contains(view(finished), "524 pts")
expect Str.contains(records(finished), "\"outcome\":\"won\"")
expect play(finished, "az") == finished and update(finished, 1, "reset") == init(0)
expect restore(snapshot(last_pearl)) == last_pearl
expect play(restore(snapshot(last_pearl)), "ddwwdd") == finished
expect restore(snapshot(finished)) == finished
expect restore("TA2dd") == init(0) and restore("TA1ddd") == init(0)
expect restore("${snapshot(finished)}s") == init(0)
