import lib.RocCap

# Fish Tank: keep a small aquarium healthy for eight days.
#
# Fish swim back and forth, drift toward the middle of the school and grow
# hungrier every beat. A fish at hunger 40 or more swims to the nearest food
# pellet; a pellet eases its hunger by 40, and a fish that reaches 100
# starves. Fish dirty the water on a fixed schedule; uneaten pellets rot on
# the sand and starved fish foul it more. Plants grow while the water has
# nutrients and clean it as they grow. Very dirty water stresses the fish,
# and well-fed fish in clean water breed. All randomness comes from the
# seed, so the same seed and the same inputs always give the same tank.
Fish : { x : U64, y : U64, dir : U64, hunger : U64 }
Pellet : { x : U64, y : U64, age : U64 }
Model : {
    seed : U64, difficulty : U64, fish : List(Fish), pellets : List(Pellet), plants : List(U64), dirt : U64,
    cleans : U64, cursor : U64, rng : U64, clock : U64, running : Bool, born : U64, died : U64, phase : Str, path : Str,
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

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

columns : U64
columns = 20

## Rows 0 to 6 are water; row 7 is the sand.
water_rows : U64
water_rows = 7

## Eight days of 30 beats.
last_beat : U64
last_beat = 240

day_length : U64
day_length = 30

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

cap : U64 -> U64
cap = |v| if v > 100 { 100 } else { v }

days_cap : U64 -> U64
days_cap = |v| if v > 8 { 8 } else { v }

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

toward : U64, U64 -> U64
toward = |from_value, goal| if goal > from_value { from_value + 1 } else if goal < from_value { from_value - 1 } else { from_value }

## ---- the tank ------------------------------------------------------------------

fish_count : U64 -> U64
fish_count = |difficulty| 2 + 2 * difficulty

## Fish dirty the water every this many beats.
waste_every : U64 -> U64
waste_every = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 10 } else { 8 }

Stocking : { rng : U64, fish : List(Fish), plants : List(U64), placed : U64 }

stock : U64, Stocking -> Stocking
stock = |difficulty, s|
    if List.len(s.fish) < fish_count(difficulty) {
        x = sample(s.rng, columns)
        y = sample(x.rng, water_rows)
        d = sample(y.rng, 2)
        h = sample(d.rng, 30)
        stock(difficulty, { ..s, rng: h.rng, fish: List.append(s.fish, { x: x.index, y: y.index, dir: d.index, hunger: h.index }) })
    } else if s.placed < 2 {
        c = sample(s.rng, columns)
        if (List.get(s.plants, c.index) ?? 1) == 0 {
            stock(difficulty, { ..s, rng: c.rng, plants: List.set(s.plants, c.index, 1) ?? s.plants, placed: s.placed + 1 })
        } else {
            stock(difficulty, { ..s, rng: c.rng })
        }
    } else { s }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    stocked = stock(difficulty, { rng: s + 1, fish: [], plants: List.repeat(0, columns), placed: 0 })
    {
        seed: s, difficulty, fish: stocked.fish, pellets: [], plants: stocked.plants, dirt: 10, cleans: 3, cursor: columns / 2,
        rng: stocked.rng, clock: 0, running: Bool.False, born: 0, died: 0, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- a beat --------------------------------------------------------------------

## Pellets sink a row every other beat and rot after 20 beats on the sand.
Sinking : { pellets : List(Pellet), dirt : U64 }

sink : Model -> Model
sink = |m| {
    sunk = List.fold(m.pellets, { pellets: [], dirt: m.dirt }, |acc, p|
        if p.y < water_rows - 1 {
            { ..acc, pellets: List.append(acc.pellets, { ..p, y: (if m.clock % 2 == 0 { p.y + 1 } else { p.y }) }) }
        } else if p.age + 1 >= 20 {
            { ..acc, dirt: cap(acc.dirt + 3) }
        } else {
            { ..acc, pellets: List.append(acc.pellets, { ..p, age: p.age + 1 }) }
        })
    { ..m, pellets: sunk.pellets, dirt: sunk.dirt }
}

Swim : { rng : U64, fish : List(Fish), pellets : List(Pellet), dirt : U64, died : U64 }

nearest : List(Pellet), U64, U64 -> Pellet
nearest = |pellets, x, y| {
    head = List.first(pellets) ?? { x, y, age: 0 }
    List.fold(pellets, head, |best, p| if gap(p.x, x) + gap(p.y, y) < gap(best.x, x) + gap(best.y, y) { p } else { best })
}

## The index of the first pellet on x, y, or the length when there is none.
pellet_at : List(Pellet), U64, U64 -> U64
pellet_at = |pellets, x, y| {
    hits = List.keep_if(List.map_with_index(pellets, |p, i| if p.x == x and p.y == y { i } else { List.len(pellets) }), |i| i < List.len(pellets))
    List.first(hits) ?? List.len(pellets)
}

without : List(Pellet), U64 -> List(Pellet)
without = |pellets, k| List.concat(List.take_first(pellets, k), List.drop_first(pellets, k + 1))

swim_one : U64, U64, Swim, Fish, U64 -> Swim
swim_one = |clock, middle, acc, f, i| {
    hunger = f.hunger + 1 + (if acc.dirt >= 80 { 2 } else { 0 })
    if hunger >= 100 {
        { ..acc, dirt: cap(acc.dirt + 10), died: acc.died + 1 }
    } else {
        moved =
            if hunger >= 40 and !List.is_empty(acc.pellets) {
                p = nearest(acc.pellets, f.x, f.y)
                if p.x != f.x { { rng: acc.rng, x: toward(f.x, p.x), y: f.y, dir: f.dir } }
                else { { rng: acc.rng, x: f.x, y: toward(f.y, p.y), dir: f.dir } }
            } else {
                turn = sample(acc.rng, 12)
                dir0 = if turn.index == 0 { 1 - f.dir } else { f.dir }
                across =
                    if (clock + i) % 2 == 0 {
                        if dir0 == 0 {
                            if f.x + 1 < columns { { x: f.x + 1, dir: dir0 } } else { { x: f.x - 1, dir: 1 } }
                        } else {
                            if f.x > 0 { { x: f.x - 1, dir: dir0 } } else { { x: f.x + 1, dir: 0 } }
                        }
                    } else { { x: f.x, dir: dir0 } }
                drift = sample(turn.rng, 4)
                y =
                    if drift.index == 0 { toward(f.y, middle) }
                    else if drift.index == 1 { if f.y > 0 { f.y - 1 } else { f.y + 1 } }
                    else { f.y }
                { rng: drift.rng, x: across.x, y, dir: across.dir }
            }
        k = pellet_at(acc.pellets, moved.x, moved.y)
        ate = k < List.len(acc.pellets)
        fed = if ate { if hunger > 40 { hunger - 40 } else { 0 } } else { hunger }
        {
            ..acc,
            rng: moved.rng,
            pellets: (if ate { without(acc.pellets, k) } else { acc.pellets }),
            fish: List.append(acc.fish, { x: moved.x, y: moved.y, dir: moved.dir, hunger: fed }),
        }
    }
}

swim : Model -> Model
swim = |m| {
    n = List.len(m.fish)
    middle = if n == 0 { 0 } else { List.fold(m.fish, 0, |sum, f| sum + f.y) / n }
    swum = List.fold(
        List.map_with_index(m.fish, |f, i| { f, i }),
        { rng: m.rng, fish: [], pellets: m.pellets, dirt: m.dirt, died: m.died },
        |acc, entry| swim_one(m.clock, middle, acc, entry.f, entry.i),
    )
    { ..m, rng: swum.rng, fish: swum.fish, pellets: swum.pellets, dirt: swum.dirt, died: swum.died }
}

## Waste, plant growth, plant cleaning and breeding, on their schedules.
seasons : Model -> Model
seasons = |m| {
    t = m.clock
    wasted = if t % waste_every(m.difficulty) == 0 { cap(m.dirt + List.len(m.fish) / 2 + 1) } else { m.dirt }
    grown =
        if t % 15 == 0 and wasted >= 5 { List.map(m.plants, |h| if h > 0 and h < 5 { h + 1 } else { h }) }
        else { m.plants }
    green = List.fold(grown, 0, |sum, h| sum + h) / 3
    cleaned = if t % 10 == 0 { if wasted > green { wasted - green } else { 0 } } else { wasted }
    healthy = List.keep_if(m.fish, |f| f.hunger < 30)
    breeds = t % 40 == 0 and t > 0 and List.len(m.fish) < 12 and cleaned < 40 and List.len(healthy) >= 2
    parent = List.first(healthy) ?? { x: 0, y: 0, dir: 0, hunger: 0 }
    {
        ..m,
        dirt: cleaned,
        plants: grown,
        fish: (if breeds { List.append(m.fish, { x: parent.x, y: parent.y, dir: 0, hunger: 20 }) } else { m.fish }),
        born: (if breeds { m.born + 1 } else { m.born }),
    }
}

tick : Model -> Model
tick = |m| {
    after = seasons(swim(sink(m)))
    stepped = { ..after, clock: m.clock + 1 }
    if stepped.clock >= last_beat or List.is_empty(stepped.fish) { { ..stepped, phase: "ended" } } else { stepped }
}

## ---- play ----------------------------------------------------------------------

plant_count : Model -> U64
plant_count = |m| List.count_if(m.plants, |h| h > 0)

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if key == "n" { if m.running { m } else { tick({ ..m, path: "${m.path}n" }) } }
    else if key == "p" { { ..m, running: !m.running, path: "${m.path}p" } }
    else if key == "v" { if m.path == "" { start(m.seed, 1 + m.difficulty % 3) } else { m } }
    else if key == "a" { if m.cursor > 0 { { ..m, cursor: m.cursor - 1, path: "${m.path}a" } } else { m } }
    else if key == "d" { if m.cursor + 1 < columns { { ..m, cursor: m.cursor + 1, path: "${m.path}d" } } else { m } }
    else if key == "f" {
        if List.len(m.pellets) < 6 { { ..m, pellets: List.append(m.pellets, { x: m.cursor, y: 0, age: 0 }), path: "${m.path}f" } } else { m }
    } else if key == "g" {
        if (List.get(m.plants, m.cursor) ?? 1) == 0 and plant_count(m) < 8 {
            { ..m, plants: List.set(m.plants, m.cursor, 1) ?? m.plants, path: "${m.path}g" }
        } else { m }
    } else if key == "c" {
        if m.cleans > 0 { { ..m, dirt: (if m.dirt > 30 { m.dirt - 30 } else { 0 }), cleans: m.cleans - 1, path: "${m.path}c" } } else { m }
    } else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)

## 100 for every fish, 50 for every fry born, 10 for every plant level and
## a point for every percent of clean water.
points : Model -> U64
points = |m| 100 * List.len(m.fish) + 50 * m.born + 10 * List.fold(m.plants, 0, |sum, h| sum + h) + 100 - m.dirt

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

## A fish shows the way it swims (> or <), or } when it is hungry; a pellet is
## *. Dirty water shows dots. Plants show their height in the sand.
cell : Model, U64, U64 -> Str
cell = |m, x, y| {
    here = List.keep_if(m.fish, |f| f.x == x and f.y == y)
    when_empty = if m.dirt >= 50 and (x + y) % 3 == 0 { "." } else { " " }
    match List.first(here) {
        Ok(f) => if f.hunger >= 40 { "}" } else if f.dir == 0 { ">" } else { "<" }
        Err(_) => if List.any(m.pellets, |p| p.x == x and p.y == y) { "*" } else { when_empty }
    }
}

tank : Model -> Str
tank = |m| {
    pointer = Str.join_with(List.map(indices(columns), |x| if x == m.cursor { "v" } else { " " }), "")
    water = List.map(indices(water_rows), |y| "|${Str.join_with(List.map(indices(columns), |x| cell(m, x, y)), "")}|")
    sand = Str.join_with(List.map(m.plants, |h| if h == 0 { "_" } else { h.to_str() }), "")
    Str.join_with(List.concat(List.prepend(water, " ${pointer}"), ["|${sand}|"]), "\n")
}

notice : Model -> Str
notice = |m|
    if m.phase == "ended" {
        if List.is_empty(m.fish) { "Every fish is gone. Reset to try again." } else { "Eight days are up. Well kept!" }
    }
    else if m.dirt >= 80 { "The water is filthy and the fish are stressed. C changes some water." }
    else if List.any(m.fish, |f| f.hunger >= 70) { "Some fish are starving. F drops food." }
    else if m.running { "The tank is running. P pauses." }
    else if m.clock == 0 { "Feed with F, plant with G, then P starts the clock." }
    else { "Paused. P runs, N steps a beat." }

view : Model -> Str
view = |m| {
    day = days_cap(m.clock / day_length + 1)
    status = "Fish ${List.len(m.fish).to_str()}  Born ${m.born.to_str()}  Lost ${m.died.to_str()}  Dirt ${m.dirt.to_str()}%  Water changes ${m.cleans.to_str()}  Food ${List.len(m.pellets).to_str()}"
    hint =
        if m.phase != "in_progress" { "Reset to try again" }
        else if m.path == "" { "A/D move  F feed  G plant  C change water  P run  N step  V level" }
        else { "A/D move  F feed  G plant  C change water  P run  N step" }
    "FISH TANK  ${level(m)}  day ${day.to_str()} of 8  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${status}\n${tank(m)}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"fish-tank-sim\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Fish Tank ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"fish\":${List.len(m.fish).to_str()},\"born\":${m.born.to_str()},\"lost\":${m.died.to_str()},\"dirt\":${m.dirt.to_str()},\"ticks\":${m.clock.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the tank beat by beat.
snapshot : Model -> Str
snapshot = |m| "FT1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("FT1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

planted : Model -> List(U64)
planted = |m| List.keep_if(indices(columns), |c| (List.get(m.plants, c) ?? 0) > 0)

## Seed 0 on Normal: two more plants, then three pellets every 25 beats.
route_zero : Str
route_zero = "aaaagddddddddgp${beats(20)}${repeat("fddfddfaaaa${beats(25)}", 8)}fddfddfaaaa${beats(20)}"

expect {
    out = play(init(0), route_zero)
    out.phase == "ended" and out.clock == 240 and List.len(out.fish) == 7 and out.born == 4 and out.died == 3
    and out.dirt == 4 and points(out) == 1196 and restore(snapshot(out)) == out
}
## Left alone, every fish starves.
expect {
    out = play(init(0), "p${beats(239)}")
    out.phase == "ended" and out.clock == 96 and out.died == 6 and out.dirt == 85 and points(out) == 115
}
expect {
    m = init(0)
    List.len(m.fish) == 6 and List.first(m.fish) == Ok({ x: 10, y: 6, dir: 1, hunger: 6 }) and List.last(m.fish) == Ok({ x: 11, y: 0, dir: 1, hunger: 16 })
    and planted(m) == [7, 16] and m.rng == 2064876628
}
expect List.len(start(0, 1).fish) == 4 and planted(start(0, 1)) == [8, 13] and start(0, 1).rng == 2136927794
expect List.len(start(0, 3).fish) == 8 and planted(start(0, 3)) == [6, 13] and start(0, 3).rng == 1105724094
expect List.first(init(5).fish) == Ok({ x: 5, y: 6, dir: 0, hunger: 6 }) and List.first(init(37).fish) == Ok({ x: 17, y: 3, dir: 1, hunger: 4 })
expect {
    out = play(init(0), "nnnnn")
    List.map(out.fish, |f| f.x) == [11, 2, 13, 8, 11, 13] and List.map(out.fish, |f| f.hunger) == [11, 9, 21, 13, 19, 21]
    and out.dirt == 13 and out.rng == 1444510476
}
expect {
    out = play(init(0), "fn")
    out.pellets == [{ x: 10, y: 1, age: 0 }] and List.first(out.fish) == Ok({ x: 9, y: 6, dir: 1, hunger: 7 })
}
expect play(init(0), "ffffffff").path == "ffffff"
expect planted(play(init(0), "gaaagdddddddddg")) == [7, 10, 16] and play(init(0), "gaaagdddddddddg").path == "gaaaddddddddd"
expect play(init(0), "cccc").dirt == 0 and play(init(0), "cccc").path == "ccc"
expect play(init(0), repeat("d", 15)).cursor == 19 and play(init(0), "pn").clock == 0 and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("FT1") == init(0) and restore("FT1994") == init(0) and restore("FT1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "f") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Fish 6  Born 0  Lost 0  Dirt 10%")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1196")
