import lib.RocJson

## Tunnel Digger: dig through soil, pump up the burrowers, drop apples.
##
## The field is 16 by 12 cells; row 0 is open ground and the rest is soil.
## Each level hides burrowers (two on level 1, three on level 2, four on
## level 3) in short tunnels, and four apples sit in the soil.
##
## Every action is one tick: a move (which digs), a pump, or a wait. Within
## a tick, in order:
##
## 1. The digger acts. A move turns to face that way and steps unless an
##    apple or an inflated burrower is in the way. A pump reaches up to three
##    open cells ahead and inflates the first burrower it meets; the fourth
##    pump pops it (200 points, plus 50 per three rows of depth).
## 2. Walking into a burrower that is not inflated loses a life.
## 3. Apples, bottom row first and then left to right: an apple with an open
##    cell below it (and the digger not standing there) wobbles for two ticks,
##    then falls one cell per tick, crushing burrowers and the digger. When it
##    lands it breaks; crushing burrowers with one apple scores 500, 1000,
##    2000, 4000 or 8000 for one to five of them.
## 4. On even ticks each burrower that is not inflated steps one cell closer
##    to the digger through open cells, if it can (up, left, down, right
##    breaks ties). Meeting the digger loses a life.
## 5. Every third tick, burrowers that were not pumped this tick deflate by one.
##
## Losing a life sends the digger and the burrowers back to their starts.
## Clearing every burrower moves on to the next level; clearing level 3 wins.

Enemy : { id : U64, x : U64, y : U64, home_x : U64, home_y : U64, inflate : U64 }

Apple : { id : U64, x : U64, y : U64, state : U64, wob : U64, fell : U64, crushed : U64 }

Model : {
    seed : U64,
    level : U64,
    tick : U64,
    soil : List(Bool),
    enemies : List(Enemy),
    apples : List(Apple),
    px : U64,
    py : U64,
    face : U64,
    lives : U64,
    score : U64,
    phase : Str,
    log : List(U64),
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
    stdio_program : { init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }
    stdio_program = { init, update: |m, line| update(m, 0, line), view }
}

width : U64
width = 16
height : U64
height = 12
start_x : U64
start_x = 8
up : U64
up = 0
down : U64
down = 2

Level : { soil : List(Bool), enemies : List(Enemy), apples : List(Apple) }
Point : { x : U64, y : U64 }
point : U64, U64 -> Point
point = |x, y| { x, y }
cell : U64, U64 -> U64
cell = |x, y| y * width + x

neighbor : U64, U64, U64 -> Try(Point, [Edge])
neighbor = |x, y, d| {
    if d == 0 and y > 0 { Ok(point(x, y - 1)) }
    else if d == 1 and x > 0 { Ok(point(x - 1, y)) }
    else if d == 2 and y + 1 < height { Ok(point(x, y + 1)) }
    else if d == 3 and x + 1 < width { Ok(point(x + 1, y)) }
    else { Err(Edge) }
}

randomize : U64 -> U64
randomize = |v| (((v % 2147483648) * 1103515245) + 12345) % 2147483648
roll : U64, U64, U64 -> U64
roll = |seed, lv, i| randomize(U64.bitwise_xor(randomize(U64.bitwise_xor(randomize(seed), lv)), i)) / 65536

distance : U64, U64 -> U64
distance = |a, b| if a < b { b - a } else { a - b }

soil_solid : List(Bool), U64, U64 -> Bool
soil_solid = |soil, x, y| List.get(soil, cell(x, y)) ?? Bool.True

level_layout : U64, U64 -> Level
level_layout = |seed, lv| {
    soil = List.map(range(0, width * height), |i| i >= width)
    caves = List.fold(range(0, lv + 1), { soil, enemies: [] }, |acc, e| {
        r = roll(seed, lv, e)
        y = List.get([9.U64, 5, 7, 3], e) ?? 0
        x0 = r % (width - 5)
        x = x0 + 1 + (r / 128) % 2
        tunnel = List.fold(range(x0, x0 + 4), acc.soil, |current, tx| set_bool(current, cell(tx, y), Bool.False))
        { soil: tunnel, enemies: List.append(acc.enemies, { id: e, x, y, home_x: x, home_y: y, inflate: 0 }) }
    })
    apples = List.fold(range(0, 200), [], |acc, k| {
        r = roll(seed, lv, 100 + k)
        x = r % width
        y = 2 + (r / 16) % 7
        if List.len(acc) < 4 and soil_solid(caves.soil, x, y) and soil_solid(caves.soil, x, y + 1) and
            soil_solid(caves.soil, x, y - 1) and List.all(acc, |a| distance(a.x, x) + distance(a.y, y) > 1) {
            List.append(acc, { id: List.len(acc), x, y, state: 0, wob: 0, fell: 0, crushed: 0 })
        } else { acc }
    })
    { soil: caves.soil, enemies: caves.enemies, apples }
}

init : U64 -> Model
init = |seed| {
    safe = seed % 1000000
    map = level_layout(safe, 1)
    { seed: safe, level: 1, tick: 0, soil: map.soil, enemies: map.enemies, apples: map.apples,
      px: start_x, py: 0, face: down, lives: 3, score: 0, phase: "play", log: [] }
}

apple_at : Model, U64, U64 -> Bool
apple_at = |m, x, y| List.any(m.apples, |a| a.x == x and a.y == y)
enemy_at : Model, U64, U64 -> Bool
enemy_at = |m, x, y| List.any(m.enemies, |e| e.x == x and e.y == y)
caught : Model -> Bool
caught = |m| List.any(m.enemies, |e| e.x == m.px and e.y == m.py and e.inflate == 0)

die : Model -> Model
die = |m| {
    lives = if m.lives == 0 { 0 } else { m.lives - 1 }
    { ..m, lives, px: start_x, py: 0, face: down, phase: if lives == 0 { "over" } else { m.phase },
      enemies: List.map(m.enemies, |e| { ..e, x: e.home_x, y: e.home_y, inflate: 0 }) }
}

pump_target : Model, U64, U64, U64 -> Try(Enemy, [NoHit])
pump_target = |m, x, y, remaining| {
    if remaining == 0 { Err(NoHit) }
    else { match neighbor(x, y, m.face) {
        Err(_) => Err(NoHit)
        Ok(p) => if soil_solid(m.soil, p.x, p.y) or apple_at(m, p.x, p.y) {
            Err(NoHit)
        } else {
            match List.get(List.keep_if(m.enemies, |e| e.x == p.x and e.y == p.y), 0) {
                Ok(hit) => Ok(hit)
                Err(_) => pump_target(m, p.x, p.y, remaining - 1)
            }
        }
    } }
}

player_action : Model, U64 -> { model : Model, pumped : U64 }
player_action = |m, action| {
    if action < 4 {
        turned = { ..m, face: action }
        moved = match neighbor(m.px, m.py, action) {
            Err(_) => turned
            Ok(p) => if apple_at(m, p.x, p.y) or List.any(m.enemies, |e| e.x == p.x and e.y == p.y and e.inflate > 0) {
                turned
            } else { { ..turned, px: p.x, py: p.y, soil: set_bool(m.soil, cell(p.x, p.y), Bool.False) } }
        }
        { model: moved, pumped: 999 }
    } else if action == 4 {
        match pump_target(m, m.px, m.py, 3) {
            Err(_) => { model: m, pumped: 999 }
            Ok(hit) => if hit.inflate == 3 {
                { model: { ..m, enemies: List.keep_if(m.enemies, |e| e.id != hit.id), score: m.score + 200 + 50 * (hit.y / 3) }, pumped: hit.id }
            } else {
                { model: { ..m, enemies: List.map(m.enemies, |e| if e.id == hit.id { { ..e, inflate: e.inflate + 1 } } else { e }) }, pumped: hit.id }
            }
        }
    } else { { model: m, pumped: 999 } }
}

replace_apple : Model, Apple -> Model
replace_apple = |m, next| { ..m, apples: List.map(m.apples, |a| if a.id == next.id { next } else { a }) }
remove_apple : Model, Apple, U64 -> Model
remove_apple = |m, apple, bonus| { ..m, apples: List.keep_if(m.apples, |a| a.id != apple.id), score: m.score + bonus }
bonus_for : U64 -> U64
bonus_for = |n| List.get([0.U64, 500, 1000, 2000, 4000, 8000], if n > 5 { 5 } else { n }) ?? 0

apple_tick : Model, Apple -> { model : Model, killed : Bool }
apple_tick = |m, a| {
    by = a.y + 1
    clear = by < height and !soil_solid(m.soil, a.x, by) and !apple_at(m, a.x, by)
    player = m.px == a.x and m.py == by
    if a.state == 0 {
        { model: if clear and !player { replace_apple(m, { ..a, state: 1, wob: 2 }) } else { m }, killed: Bool.False }
    } else if a.state == 1 {
        { model: replace_apple(m, { ..a, wob: a.wob - 1, state: if a.wob == 1 { 2 } else { 1 } }), killed: Bool.False }
    } else if clear {
        left = List.keep_if(m.enemies, |e| e.x != a.x or e.y != by)
        moved = { ..a, y: by, fell: a.fell + 1, crushed: a.crushed + List.len(m.enemies) - List.len(left) }
        next = { ..m, enemies: left }
        { model: if player { remove_apple(next, moved, bonus_for(moved.crushed)) } else { replace_apple(next, moved) }, killed: player }
    } else {
        { model: remove_apple(m, a, if a.fell > 0 { bonus_for(a.crushed) } else { 0 }), killed: Bool.False }
    }
}

apples_stage : Model -> { model : Model, killed : Bool }
apples_stage = |m| {
    order = List.fold(range(0, height), [], |all, row| {
        y = height - 1 - row
        List.fold(range(0, width), all, |acc, x|
            List.concat(acc, List.keep_if(m.apples, |a| a.x == x and a.y == y)))
    })
    List.fold(order, { model: m, killed: Bool.False }, |acc, a| if acc.killed { acc } else { apple_tick(acc.model, a) })
}

Dist : { values : List(U64), queue : List(Point) }
distances : Model -> List(U64)
distances = |m| {
    start = point(m.px, m.py)
    values = set_at(List.repeat(999, width * height), cell(start.x, start.y), 0)
    walk(m, { values, queue: [start] }, 0)
}

walk : Model, Dist, U64 -> List(U64)
walk = |m, search, cursor| match List.get(search.queue, cursor) {
    Err(_) => search.values
    Ok(p) => {
        base = List.get(search.values, cell(p.x, p.y)) ?? 999
        next = List.fold([0.U64, 1, 2, 3], search, |acc, d| match neighbor(p.x, p.y, d) {
            Err(_) => acc
            Ok(n) => {
                idx = cell(n.x, n.y)
                if (List.get(acc.values, idx) ?? 999) == 999 and !soil_solid(m.soil, n.x, n.y) and !apple_at(m, n.x, n.y) {
                    { values: set_at(acc.values, idx, base + 1), queue: List.append(acc.queue, n) }
                } else { acc }
            }
        })
        walk(m, next, cursor + 1)
    }
}

chase : Model -> Model
chase = |m| {
    dist = distances(m)
    List.fold(m.enemies, m, |state, e| {
        if e.inflate > 0 { state }
        else {
            here = List.get(dist, cell(e.x, e.y)) ?? 999
            best = List.fold([0.U64, 1, 2, 3], { x: e.x, y: e.y, steps: here }, |choice, d|
                match neighbor(e.x, e.y, d) {
                    Err(_) => choice
                    Ok(n) => {
                        next = List.get(dist, cell(n.x, n.y)) ?? 999
                        if next < choice.steps and !enemy_at(state, n.x, n.y) { { x: n.x, y: n.y, steps: next } }
                        else { choice }
                    }
                })
            { ..state, enemies: List.map(state.enemies, |cur| if cur.id == e.id { { ..cur, x: best.x, y: best.y } } else { cur }) }
        }
    })
}

finish_step : Model, Model, U64 -> Model
finish_step = |before, current, a| { ..current, tick: before.tick + 1, log: List.append(before.log, a) }

act : Model, U64 -> Model
act = |m, action| {
    if m.phase != "play" { m }
    else {
        aimed = player_action(m, action)
        if caught(aimed.model) { finish_step(m, die(aimed.model), action) }
        else {
            falling = apples_stage(aimed.model)
            if falling.killed { finish_step(m, die(falling.model), action) }
            else {
                chased = if m.tick % 2 == 0 { chase(falling.model) } else { falling.model }
                if m.tick % 2 == 0 and caught(chased) { finish_step(m, die(chased), action) }
                else {
                    state = if m.tick % 3 == 2 {
                        { ..chased, enemies: List.map(chased.enemies, |e| if e.id != aimed.pumped and e.inflate > 0 { { ..e, inflate: e.inflate - 1 } } else { e }) }
                    } else { chased }
                    after = finish_step(m, state, action)
                    if !List.is_empty(after.enemies) { after }
                    else if after.level == 3 { { ..after, phase: "won" } }
                    else {
                        level = after.level + 1
                        field_next = level_layout(after.seed, level)
                        { ..after, level, px: start_x, py: 0, face: down,
                          soil: field_next.soil, enemies: field_next.enemies, apples: field_next.apples }
                    }
                }
            }
        }
    }
}

pointer : Model, RocJson -> Model
pointer = |m, value| {
    x = number_field(value, "x")
    y = number_field(value, "y")
    button = string_field(value, "button")
    if string_field(value, "event") != "release" or !has_numeric_field(value, "x") or !has_numeric_field(value, "y") or x >= width or y >= height {
        m
    } else if button == "secondary" or (button == "primary" and x == m.px and y == m.py) { act(m, 4) }
    else if button == "primary" {
        d = if distance(x, m.px) >= distance(y, m.py) { if x > m.px { 3 } else { 1 } }
            else { if y > m.py { 2 } else { 0 } }
        act(m, d)
    } else { m }
}

update : Model, U64, Str -> Model
update = |m, _seat, raw| {
    if raw == " " {
        act(m, 4)
    } else {
        text = lower(Str.trim(raw))
        match text {
            "w" | "up" | "\u(1b)[a" => act(m, 0)
            "a" | "left" | "\u(1b)[d" => act(m, 1)
            "s" | "down" | "\u(1b)[b" => act(m, 2)
            "d" | "right" | "\u(1b)[c" => act(m, 3)
            "p" | "pump" => act(m, 4)
            "." | "wait" => act(m, 5)
            "restart" | "reset" => init(m.seed)
            _ => match Str.split_on(text, " ") {
                ["new", seed_text] => match U64.from_str(seed_text) {
                    Ok(seed) => if seed < 1000000 { init(seed) } else { m }
                    Err(_) => m
                }
                _ => match RocJson.decode(text) {
                    Ok(value) => if string_field(value, "type") == "pointer" { pointer(m, value) }
                        else if string_field(value, "cap") == "time.tick" { act(m, 5) } else { m }
                    Err(_) => m
                }
            }
        }
    }
}

rows_text : Model -> List(Str)
rows_text = |m| {
    dirt = List.map(m.soil, |s| if s { "#" } else { " " })
    fruit = List.fold(m.apples, dirt, |grid, a| set_str(grid, cell(a.x, a.y), if a.state == 0 { "a" } else { "A" }))
    monsters = List.fold(m.enemies, fruit, |grid, e| set_str(grid, cell(e.x, e.y), if e.inflate == 0 { "e" } else { e.inflate.to_str() }))
    grid = set_str(monsters, cell(m.px, m.py), "@")
    List.map(range(0, height), |y| Str.join_with(List.sublist(grid, { start: y * width, len: width }), ""))
}

view : Model -> Str
view = |m| Str.join_with(List.concat(
    ["TUNNEL DIGGER · level ${m.level.to_str()} · score ${m.score.to_str()} · lives ${m.lives.to_str()}"], rows_text(m)), "\n")

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

numbers : List(U64) -> RocJson
numbers = |vals| RocJson.Array(List.map(vals, |v| RocJson.Number(v.to_str())))

records : Model -> Str
records = |m| encode(RocJson.Object([
    { key: "app_id", value: RocJson.String("tunnel-digger") },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "level", value: RocJson.Number(m.level.to_str()) },
    { key: "score", value: RocJson.Number(m.score.to_str()) },
    { key: "lives", value: RocJson.Number(m.lives.to_str()) },
    { key: "phase", value: RocJson.String(m.phase) },
    { key: "rows", value: RocJson.Array(List.map(rows_text(m), |row| RocJson.String(row))) },
    { key: "digger", value: numbers([m.px, m.py, m.face]) },
    { key: "enemies", value: RocJson.Array(List.map(m.enemies, |e| numbers([e.id, e.x, e.y, e.inflate]))) },
    { key: "apples", value: RocJson.Array(List.map(m.apples, |a| numbers([a.id, a.x, a.y, a.state, a.wob, a.fell, a.crushed]))) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tunnel-digger") },
        { key: "result_kind", value: RocJson.String("score") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "outcome", value: RocJson.String(if m.phase == "play" { "in_progress" } else if m.phase == "won" { "won" } else { "lost" }) },
        { key: "summary", value: RocJson.String("level ${m.level.to_str()} · tick ${m.tick.to_str()}") },
    ]) },
]))

wants : Model -> Str
wants = |m| if m.phase == "play" { "{\"subscribe\":[\"time.tick:400\"]}" } else { "{\"subscribe\":[]}" }

snapshot : Model -> Str
snapshot = |m| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(m.seed.to_str()) },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "score", value: RocJson.Number(m.score.to_str()) },
    { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, |a| a.to_str()), "")) },
]))

restore : Str -> Model

restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ok = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and number_field(doc, "seed") < 1000000
        replayed = if ok { replay(number_field(doc, "seed"), string_field(doc, "actions")) } else { Err(Bad) }
        match replayed {
            Ok(m) => if m.tick == number_field(doc, "tick") and m.score == number_field(doc, "score") { m } else { init(0) }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## Plays a string of action digits from a fresh game; Err if a character is
## not an action or the game ended before the actions ran out.
replay : U64, Str -> Try(Model, [Bad])
replay = |seed, digits| List.fold(Str.to_utf8(digits), Ok(init(seed)), |acc, b| {
    match acc {
        Ok(m) => if m.phase == "play" and b >= 48 and b <= 53 { Ok(act(m, b.to_u64() - 48)) } else { Err(Bad) }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_str : List(Str), U64, Str -> List(Str)
set_str = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))

## ---- deterministic test oracle -------------------------------------------------

run : U64, Str -> Model
run = |seed, digits| match replay(seed, digits) {
    Ok(m) => m
    Err(_) => init(999999)
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

winning_runs : List({ seed : U64, actions : Str, score : U64, lives : U64 })
winning_runs = [
    { seed: 3, actions: "111111122222222111111122444422233333333444422222222234444001001114444121111222244442222444422224444014444000014444", score: 2500, lives: 1 },
    { seed: 6, actions: "12222222244440003344442222444422232234444001114444111111122222222111111122444422234444223333444400003334444", score: 2550, lives: 2 },
    { seed: 7, actions: "2222222444422222244442222234444222444401111144441122222111224444222222444401144440000333334444", score: 2650, lives: 1 },
]

## Seed 0's first level, as the reference model lays it out.
expect rows_text(init(0)) == [
    "        @       ",
    "################",
    "####a###########",
    "#a############a#",
    "################",
    "####  e ########",
    "################",
    "################",
    "########a#######",
    "# e  ###########",
    "################",
    "################",
]

## Every level of the first 20 seeds has its burrowers on open cells and four
## apples resting on soil with soil above and below.
expect List.all(range(0, 20), |seed| List.all(range(1, 4), |level| {
    lay = level_layout(seed, level)
    solid = |x, y| List.get(lay.soil, y * width + x) ?? Bool.False
    List.len(lay.enemies) == level + 1 and List.len(lay.apples) == 4 and List.all(lay.enemies, |e| !(solid(e.x, e.y))) and List.all(lay.apples, |a| solid(a.x, a.y) and solid(a.x, a.y - 1) and solid(a.x, a.y + 1))
}))

## Digging down then pumping inflates the burrower below; the fourth pump
## pops it for 250 points (row 5).
expect {
    m = run(0, "22112244")
    List.map(m.enemies, |e| e.inflate) == [0, 2] and m.score == 0
}
expect {
    m = run(0, "2211224444")
    List.len(m.enemies) == 1 and m.score == 250 and m.lives == 3 and m.tick == 10
}

## An inflated burrower stays put and deflates by one every third tick.
expect {
    m = run(0, "221122455")
    List.map(m.enemies, |e| e.inflate) == [0, 0] and List.map(m.enemies, |e| e.y) == [9, 5]
}

## Digging under an apple and stepping aside drops it on the burrower.
expect {
    m = run(0, "11122212551104")
    m.score == 500 and m.lives == 3 and List.len(m.enemies) == 1 and List.len(m.apples) == 3 and m.px == 2 and m.py == 3
}

## The digger cannot walk into an apple.
expect {
    m = run(0, "11122210")
    m.px == 4 and m.py == 3 and m.face == up
}

## Waiting in the burrower's path costs a life and resets the field.
expect {
    m = run(0, "1112221233555555")
    m.lives == 2 and m.px == start_x and m.py == 0 and m.tick == 16 and List.map(m.enemies, |e| e.x) == [2, 6]
}

## The reference bot's runs clear all three levels.
expect List.all(winning_runs, |w| {
    m = run(w.seed, w.actions)
    m.phase == "won" and m.score == w.score and m.lives == w.lives and m.level == 3 and Str.contains(records(m), "\"outcome\":\"won\"")
})

## A snapshot mid-run restores to the same game, and both go on identically.
expect {
    m = run(6, "22112244441")
    back = restore(snapshot(m))
    back == m and records(act(back, down)) == records(act(m, down))
}

## A snapshot whose score or actions were changed restores a fresh game.
expect {
    m = run(0, "2211224444")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"score\":250"), "\"score\":900")
    bad_action = Str.join_with(Str.split_on(good, "2211224444"), "2211224449")
    restore(good) == m and restore(forged) == init(0) and restore(bad_action) == init(0)
}

## Text commands, host ticks and clicks are actions; the digger ignores
## clicks off the field and input once the game is over.
expect {
    typed = play(init(0), ["s", "down", "a", "LEFT", "pump", "."])
    typed.log == [2, 2, 1, 1, 4, 5] and typed.px == 6 and typed.py == 2
}
expect {
    arrows = play(init(0), ["\u(1b)[B", "\u(1b)[D", "\u(1b)[C", "\u(1b)[A", " "])
    arrows.log == [2, 1, 3, 0, 4] and arrows.px == 7 and arrows.py == 0
}
expect {
    m = play(init(0), [click("primary", 8, 5), click("primary", 2, 2), click("secondary", 0, 0), "{\"v\":1,\"cap\":\"time.tick\"}", click("primary", 30, 2)])
    m.log == [2, 1, 4, 5] and m.px == 7 and m.py == 1
}
expect {
    over = run(0, "1112221233555555")
    dead = { ..over, lives: 1 }
    gone = die(dead)
    gone.phase == "over" and update(gone, 0, "s") == gone and Str.contains(wants(gone), "[]") and Str.contains(wants(init(0)), "time.tick")
}
expect play(init(0), ["new 5"]) == init(5) and play(run(5, "22"), ["restart"]) == init(5) and play(init(0), ["dance", "new x", "new 2000000"]) == init(0)
