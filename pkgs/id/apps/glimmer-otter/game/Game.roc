# A seven-breath dive in a river that never stops moving.
Model : {
    x : U64,
    y : U64,
    air : U64,
    steps : U64,
    braced : Bool,
    marsh : Bool,
    pool : Bool,
    rapids : Bool,
    tape : Str,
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

delta : List(Str)
delta = [
    "#################",
    "#...~~~..#~>~*~H#",
    "#...~*>..#~~##~.#",
    "#...^#~..#^~##..#",
    "#...~~>...^~##..#",
    "#####~###..######",
    "#..~>~~...~....##",
    "#..~~*~~~<~....##",
    "#..~#~~###.###.##",
    "#..~~~~~.......##",
    "#################",
]

init : U64 -> Model
init = |_seed| {
    x: 1, y: 6, air: 7, steps: 0, braced: Bool.False,
    marsh: Bool.False, pool: Bool.False, rapids: Bool.False,
    tape: "",
}

shells : Model -> U64
shells = |m| {
    west = if m.marsh { 1 } else { 0 }
    north = if m.pool { 1 } else { 0 }
    east = if m.rapids { 1 } else { 0 }
    west + north + east
}

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    raw = match List.get(delta, y) {
        Err(_) => "#"
        Ok(row) => match List.get(Str.to_utf8(row), x) {
            Err(_) => "#"
            Ok(b) => letter(b)
        }
    }
    if raw != "*" { raw }
    else if (y == 7 and m.marsh) or (y == 2 and m.pool) or (y == 1 and m.rapids) { "~" }
    else { "*" }
}

won : Model -> Bool
won = |m| m.x == 15 and m.y == 1 and shells(m) == 3

over : Model -> Bool
over = |m| m.air == 0 or m.steps >= 96 or won(m)

dry : Str -> Bool
dry = |cell| cell == "." or cell == "H"

# Currents move once per stroke, even when a second current lies
# immediately downstream. The enclosing rocks keep arithmetic in bounds.
swim : Model, Str -> Model
swim = |m, key| {
    nx = if key == "a" { m.x - 1 } else if key == "d" { m.x + 1 } else { m.x }
    ny = if key == "w" { m.y - 1 } else if key == "s" { m.y + 1 } else { m.y }
    water = tile(m, nx, ny)
    if water == "#" {
        m
    } else {
        px = if water == ">" { nx + 1 } else if water == "<" { nx - 1 } else { nx }
        py = if water == "^" { ny - 1 } else if water == "v" { ny + 1 } else { ny }
        drift = !m.braced and tile(m, px, py) != "#"
        x = if drift { px } else { nx }
        y = if drift { py } else { ny }
        ground = tile(m, x, y)
        cost = if m.braced and (px != nx or py != ny) { 2 } else { 1 }
        air = if dry(ground) { 7 } else if m.air <= cost { 0 } else { m.air - cost }
        pickup = ground == "*" and air > 0
        {
            ..m, x: x, y: y, air: air, steps: m.steps + 1, braced: Bool.False,
            marsh: m.marsh or (pickup and y == 7),
            pool: m.pool or (pickup and y == 2),
            rapids: m.rapids or (pickup and y == 1),
            tape: "${m.tape}${key}",
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if over(m) { m }
    else if key == "x" and !m.braced { { ..m, braced: Bool.True, tape: "${m.tape}x" } }
    else if key == "w" or key == "a" or key == "s" or key == "d" { swim(m, key) }
    else { m }

view : Model -> Str
view = |m| {
    grid = List.map_with_index(delta, |row, y| {
        cells = List.map_with_index(Str.to_utf8(row), |_b, x|
            if x == m.x and y == m.y {
                if m.air == 0 { "X" } else if dry(tile(m, x, y)) { "O" } else { "@" }
            } else { tile(m, x, y) })
        Str.join_with(cells, " ")
    })
    board = Str.join_with(grid, "\n")
    hint = if won(m) { "Home with all three! reset to play" }
        else if m.air == 0 { "Out of air!  reset to try again" }
        else if m.steps == 96 { "Nightfall!  reset to try again" }
        else if m.braced { "Braced for your next stroke" }
        else if m.air <= 2 { "Low air! Reach dry ground ." }
        else if shells(m) == 3 { "Take the pearls home to H" }
        else { "Find 3 pearls * and reach home H" }
    left = 96 - m.steps
    "GLIMMER OTTER   ${left.to_str()} steps to dusk\nAir ${m.air.to_str()}/7   Pearls ${shells(m).to_str()}/3   . refills\n${board}\n${hint}\nWASD move  X resist current +1 air"
}

records : Model -> Str
records = |m| {
    outcome = if won(m) { "won" } else if over(m) { "lost" } else { "in_progress" }
    count = shells(m).to_str()
    points = shells(m) * 100 + m.air
    "{\"pearls\":${count},\"air\":${m.air.to_str()},\"steps\":${m.steps.to_str()},\"app_result\":{\"app_id\":\"glimmer-otter\",\"result_kind\":\"completion\",\"players\":[\"otter\"],\"score\":${points.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${count} of 3 pearls recovered\"}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

letter : U8 -> Str
letter = |b| match Str.from_utf8([b]) {
    Ok(s) => s
    Err(_) => ""
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, b| update(prior, 1, letter(b)))

snapshot : Model -> Str
snapshot = |m| "GO1${m.tape}"

# Only canonical tapes are valid. This catches a blocked move, unknown
# byte, unsupported version or any input beyond a terminal position.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 3 or n > 195 {
        init(0)
    } else {
        replayed = List.fold(List.drop_first(bytes, 3), init(0), |prior, b| update(prior, 1, letter(b)))
        if snapshot(replayed) == text { replayed } else { init(0) }
    }
}

bank : Model
bank = play(init(0), "dddsddw")

ready : Model
ready = play(bank, "ddwwaawwx")

den : Model
den = play(ready, "aadssdddwwdddd")

expect play(init(0), "aw") == init(0)
expect play(init(0), "ddd").x == 5 and play(init(0), "ddd").air == 5
expect play(init(0), "ddxd").x == 4 and play(init(0), "ddxd").air == 4
expect play(init(0), "dddswsws").air == 0
expect bank.air == 7 and bank.marsh and shells(bank) == 1
expect ready.braced and play(ready, "x") == ready
expect play(ready, "a").air == 5 and play(ready, "aa").pool
expect won(den) and den.steps == 29 and den.air == 7
expect play(den, "xas") == den and update(den, 1, "reset") == init(0)
expect play(restore(snapshot(ready)), "aadssdddwwdddd") == den
expect restore(snapshot(den)) == den
expect restore("GO1aw") == init(0) and restore("GO2d") == init(0)
