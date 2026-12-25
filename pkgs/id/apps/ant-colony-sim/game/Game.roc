import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng

# Ant Colony: pheromone foraging on a 24 by 12 grid.
#
# Twelve ants leave the nest and wander until they find one of three food
# sources placed from the seed. A searching ant marks the way home; an ant
# carrying food marks the way to the food, and each follows the other
# kind of trail. Trails evaporate a little every tick. The colony's score
# is the food stored at the nest. Every number is a whole number, ants
# move in a fixed order, and all randomness comes from the seed, so the
# same seed and the same ticks always give the same colony.

Ant : { x : U64, y : U64, heading : U64, carrying : Bool }

Food : { x : U64, y : U64, left : U64 }

## `to_food` is laid by ants carrying food and `to_home` by searching
## ants, one value per cell in thousandths of a deposit.
Model : {
    seed : U64,
    rng : U64,
    ticks : U64,
    stored : U64,
    ants : List(Ant),
    food : List(Food),
    to_food : List(U64),
    to_home : List(U64),
    outcome : Str,
    scents : U64,
    scent_log : List(Str),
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

width : U64
width = 24

height : U64
height = 12

cell_count : U64
cell_count = 288

nest_x : U64
nest_x = 2

nest_y : U64
nest_y = 6

ant_count : U64
ant_count = 12

source_count : U64
source_count = 3

food_per_source : U64
food_per_source = 40

total_food : U64
total_food = 120

## One deposit, and the most a cell can hold.
deposit : U64
deposit = 1000

trail_cap : U64
trail_cap = 50000

## Each tick a trail loses this many thousandths, rounded up, so a trail
## nobody renews fades to nothing.
evaporation : U64
evaporation = 40

## Every open move gets this weight, so ants still explore off the trail.
base_weight : U64
base_weight = 50

## A carrying ant favours moves that bring it closer to the nest.
home_bias : U64
home_bias = 600

## The run stops here so a snapshot always replays in bounded time.
tick_cap : U64
tick_cap = 20000

## A season is the game: store the goal before it ends for a win and grade.
season_ticks : U64
season_ticks = 3000

season_goal : U64
season_goal = 60

max_steps : U64
max_steps = 1000

## The eight headings clockwise from north.
offsets : List({ dx : I64, dy : I64 })
offsets = [
    { dx: 0, dy: -1 },
    { dx: 1, dy: -1 },
    { dx: 1, dy: 0 },
    { dx: 1, dy: 1 },
    { dx: 0, dy: 1 },
    { dx: -1, dy: 1 },
    { dx: -1, dy: 0 },
    { dx: -1, dy: -1 },
]

init : U64 -> Model
init = |seed| {
    start = seed % 2147483646 + 1
    placed = List.fold(RocList.indices(source_count), { rng: start, food: [] }, |acc, _i| {
        a = sample(acc.rng, 10)
        b = sample(a.rng, 10)
        { rng: b.rng, food: List.append(acc.food, { x: 12 + a.index, y: 1 + b.index, left: food_per_source }) }
    })
    {
        seed,
        rng: placed.rng,
        ticks: 0,
        stored: 0,
        ants: List.map(RocList.indices(ant_count), |i| { x: nest_x, y: nest_y, heading: i % 8, carrying: Bool.False }),
        food: placed.food,
        to_food: List.repeat(0, cell_count),
        to_home: List.repeat(0, cell_count),
        outcome: "",
        scents: 5,
        scent_log: [],
    }
}

## Park-Miller MINSTD with rejection, so every index is equally likely.
sample : U64, U64 -> { rng : U64, index : U64 }
sample = |rng, range| {
    drawn = Rng.park_miller_draw(rng, range) ?? { state: rng, index: 0 }
    { rng: drawn.state, index: drawn.index }
}

over : Model -> Bool
over = |model| model.ticks >= season_ticks or model.stored == total_food

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" {
        { ..init(model.seed), outcome: "reset" }
    } else if Str.starts_with(trimmed, "scent") {
        scent(model, trimmed)
    } else if trimmed == "tick" {
        advance(model, 1)
    } else if Str.starts_with(trimmed, "step ") {
        count = digits(List.drop_first(Str.to_utf8(trimmed), 5))
        if count.ok and count.value >= 1 and count.value <= max_steps {
            advance(model, count.value)
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "Tick" {
                    advance(model, 1)
                } else {
                    { ..model, outcome: "refused" }
                }

            Err(_) => { ..model, outcome: "refused" }
        }
    }
}

## Drop a pheromone lure in a quadrant (scent ne|nw|se|sw, or scent for the
## richest food source): a strong to-food trail blob ants detour to follow.
## Five charges per season; each use is logged for snapshot replay.
scent : Model, Str -> Model
scent = |model, trimmed| {
    if over(model) or model.scents == 0 {
        { ..model, outcome: "refused" }
    } else {
        target = scent_target(model, trimmed)
        cells = List.join(List.map(RocList.indices(5), |dy| List.map(RocList.indices(5), |dx| { x: target.x + dx, y: target.y + dy })))
        trail = List.fold(cells, model.to_food, |t, c| if c.x < width and c.y < height { lay_strong(t, c.y * width + c.x) } else { t })
        { ..model, to_food: trail, scents: model.scents - 1, scent_log: List.append(model.scent_log, "${model.ticks.to_str()}:${scent_code(trimmed)}"), outcome: "scented" }
    }
}

scent_code : Str -> Str
scent_code = |trimmed| {
    if trimmed == "scent nw" { "nw" }
    else if trimmed == "scent sw" { "sw" }
    else if trimmed == "scent ne" { "ne" }
    else if trimmed == "scent se" { "se" }
    else { "auto" }
}

lay_strong : List(U64), U64 -> List(U64)
lay_strong = |trail, index| List.set(trail, index, trail_cap) ?? trail

scent_target : Model, Str -> { x : U64, y : U64 }
scent_target = |model, trimmed| {
    if trimmed == "scent nw" { { x: 4, y: 1 } }
    else if trimmed == "scent sw" { { x: 4, y: 7 } }
    else if trimmed == "scent ne" { { x: 16, y: 1 } }
    else if trimmed == "scent se" { { x: 16, y: 7 } }
    else {
        richest = List.fold(model.food, { x: 16, y: 4, left: 0 }, |best, fd| if fd.left > best.left { fd } else { best })
        { x: if richest.x > 2 { richest.x - 2 } else { 0 }, y: if richest.y > 2 { richest.y - 2 } else { 0 } }
    }
}

grade : Model -> Str
grade = |model| {
    if model.stored >= total_food { "S" }
    else if model.stored >= 90 { "A" }
    else if model.stored >= season_goal { "B" }
    else if model.stored >= 35 { "C" }
    else { "D" }
}

advance : Model, U64 -> Model
advance = |model, count| {
    ran = List.fold(RocList.indices(count), model, |m, _i| tick(m))
    { ..ran, outcome: if over(ran) { "done" } else { "ticked" } }
}

## ASCII digits only, one to seven of them.
digits : List(U8) -> { ok : Bool, value : U64 }
digits = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 7 {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

fade : U64 -> U64
fade = |level| level - (level * evaporation + 999) / 1000

lay : List(U64), U64 -> List(U64)
lay = |trail, index| {
    level = List.get(trail, index) ?? 0
    raised = if level + deposit > trail_cap { trail_cap } else { level + deposit }
    List.set(trail, index, raised) ?? trail
}

level_at : List(U64), U64, U64 -> U64
level_at = |trail, x, y| List.get(trail, y * width + x) ?? 0

distance : U64, U64 -> U64
distance = |x, y| {
    dx = if x > nest_x { x - nest_x } else { nest_x - x }
    dy = if y > nest_y { y - nest_y } else { nest_y - y }
    if dx > dy { dx } else { dy }
}

Move : { heading : U64, x : U64, y : U64 }

## The cell one step along a heading, when it is on the grid.
neighbor : U64, U64, U64 -> List(Move)
neighbor = |x, y, heading| {
    off = List.get(offsets, heading) ?? { dx: 0, dy: 0 }
    nx = x.to_i64_wrap() + off.dx
    ny = y.to_i64_wrap() + off.dy
    if nx >= 0 and ny >= 0 and nx < width.to_i64_wrap() and ny < height.to_i64_wrap() {
        [{ heading, x: nx.to_u64_wrap(), y: ny.to_u64_wrap() }]
    } else {
        []
    }
}

## Straight ahead, then half right, then half left.
choices : Ant -> List(Move)
choices = |ant| List.join(List.map([ant.heading, (ant.heading + 1) % 8, (ant.heading + 7) % 8], |h| neighbor(ant.x, ant.y, h)))

food_index : List(Food), U64, U64 -> List(U64)
food_index = |food, x, y| List.keep_if(RocList.indices(List.len(food)), |i| {
    f = List.get(food, i) ?? { x: 0, y: 0, left: 0 }
    f.x == x and f.y == y and f.left > 0
})

Step : { rng : U64, ants : List(Ant), food : List(Food), to_food : List(U64), to_home : List(U64), stored : U64 }

tick : Model -> Model
tick = |model| {
    if over(model) {
        model
    } else {
        start = {
            rng: model.rng,
            ants: [],
            food: model.food,
            to_food: List.map(model.to_food, fade),
            to_home: List.map(model.to_home, fade),
            stored: model.stored,
        }
        done = List.fold(model.ants, start, move_ant)
        { ..model, rng: done.rng, ants: done.ants, food: done.food, to_food: done.to_food, to_home: done.to_home, stored: done.stored, ticks: model.ticks + 1 }
    }
}

move_ant : Step, Ant -> Step
move_ant = |state, ant| {
    here = ant.y * width + ant.x
    marked = if ant.carrying {
        { ..state, to_food: lay(state.to_food, here) }
    } else {
        { ..state, to_home: lay(state.to_home, here) }
    }
    open = choices(ant)
    if List.is_empty(open) {
        { ..marked, ants: List.append(marked.ants, { ..ant, heading: (ant.heading + 4) % 8 }) }
    } else if ant.carrying {
        closer = distance(ant.x, ant.y)
        weights = List.map(open, |m| level_at(marked.to_home, m.x, m.y) + base_weight + (if distance(m.x, m.y) < closer { home_bias } else { 0 }))
        picked = pick(marked.rng, open, weights)
        m = picked.move
        if m.x == nest_x and m.y == nest_y {
            { ..marked, rng: picked.rng, stored: marked.stored + 1, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: (m.heading + 4) % 8, carrying: Bool.False }) }
        } else {
            { ..marked, rng: picked.rng, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: m.heading, carrying: Bool.True }) }
        }
    } else {
        found = List.join(List.map(open, |m| List.map(food_index(marked.food, m.x, m.y), |i| { move: m, source: i })))
        match List.first(found) {
            Ok(hit) => {
                f = List.get(marked.food, hit.source) ?? { x: 0, y: 0, left: 1 }
                food = List.set(marked.food, hit.source, { ..f, left: f.left - 1 }) ?? marked.food
                { ..marked, food, ants: List.append(marked.ants, { x: hit.move.x, y: hit.move.y, heading: (hit.move.heading + 4) % 8, carrying: Bool.True }) }
            }

            Err(_) => {
                weights = List.map(open, |m| level_at(marked.to_food, m.x, m.y) + base_weight)
                picked = pick(marked.rng, open, weights)
                m = picked.move
                { ..marked, rng: picked.rng, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: m.heading, carrying: Bool.False }) }
            }
        }
    }
}

## A move chosen with probability in proportion to its weight.
pick : U64, List(Move), List(U64) -> { rng : U64, move : Move }
pick = |rng, moves, weights| {
    total = List.fold(weights, 0, |acc, w| acc + w)
    drawn = sample(rng, total)
    walked = List.fold(RocList.indices(List.len(moves)), { left: drawn.index, chosen: 0, found: Bool.False }, |acc, i| {
        w = List.get(weights, i) ?? 0
        if acc.found {
            acc
        } else if acc.left < w {
            { ..acc, chosen: i, found: Bool.True }
        } else {
            { ..acc, left: acc.left - w }
        }
    })
    { rng: drawn.rng, move: List.get(moves, walked.chosen) ?? { heading: 0, x: nest_x, y: nest_y } }
}

food_left : Model -> U64
food_left = |model| List.fold(model.food, 0, |acc, f| acc + f.left)

carrying : Model -> U64
carrying = |model| List.len(List.keep_if(model.ants, |a| a.carrying))

## One character per cell: N nest, A an ant with food, a a searching ant,
## * food, : a strong food trail, . a strong home trail.
cell_char : Model, U64, U64 -> Str
cell_char = |model, x, y| {
    ants_here = List.keep_if(model.ants, |a| a.x == x and a.y == y)
    if x == nest_x and y == nest_y {
        "N"
    } else if List.any(ants_here, |a| a.carrying) {
        "A"
    } else if !List.is_empty(ants_here) {
        "a"
    } else if !List.is_empty(food_index(model.food, x, y)) {
        "*"
    } else if level_at(model.to_food, x, y) >= 2000 {
        ":"
    } else if level_at(model.to_home, x, y) >= 2000 {
        "."
    } else {
        " "
    }
}

status : Model -> Str
status = |model| {
    if model.stored == total_food {
        "All food stored after ${model.ticks.to_str()} ticks — grade ${grade(model)}"
    } else if model.ticks >= season_ticks {
        if model.stored >= season_goal {
            "Season won: ${model.stored.to_str()}/${total_food.to_str()} stored — grade ${grade(model)}. Reset for a new season."
        } else {
            "Season lost: ${model.stored.to_str()}/${season_goal.to_str()} goal — grade ${grade(model)}. Reset and scent earlier."
        }
    } else {
        "${carrying(model).to_str()} ants carrying food · goal ${season_goal.to_str()} by tick ${season_ticks.to_str()} · scent charges ${model.scents.to_str()}"
    }
}

view : Model -> Str
view = |model| {
    header = "Ant Colony  tick ${model.ticks.to_str()}  stored ${model.stored.to_str()}/${total_food.to_str()}  food left ${food_left(model).to_str()}"
    border = "+${Str.join_with(List.repeat("-", width), "")}+"
    grid = List.map(RocList.indices(height), |y| "|${Str.join_with(List.map(RocList.indices(width), |x| cell_char(model, x, y)), "")}|")
    lines = List.concat(List.concat([header, border], grid), [border, status(model), "N nest  * food  a ant  A ant with food  : food trail  . home trail", "[Tick] [Step 50] [Scent] [Reset]  (scent ne|nw|se|sw drops a lure; text box/terminal accept step N)"])
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The ants move on the host's tick clock; "tick" and "step N" also work.
wants : Model -> Str
wants = |model| if over(model) { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: num(model.ticks) },
        { key: "stored", value: num(model.stored) },
        { key: "food_total", value: num(total_food) },
        { key: "food_left", value: num(food_left(model)) },
        { key: "carrying", value: num(carrying(model)) },
        { key: "nest", value: RocJson.Array([num(nest_x), num(nest_y)]) },
        { key: "food", value: RocJson.Array(List.map(model.food, |f| RocJson.Array([num(f.x), num(f.y), num(f.left)]))) },
        { key: "ants", value: RocJson.Array(List.map(model.ants, |a| RocJson.Array([num(a.x), num(a.y), num(a.heading), RocJson.Bool(a.carrying)]))) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "scents_left", value: num(model.scents) },
        { key: "season_goal", value: num(season_goal) },
        { key: "grade", value: RocJson.String(grade(model)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("ant-colony-sim") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("observer")]) },
                { key: "score", value: num(model.stored) },
                { key: "outcome", value: RocJson.String(if over(model) { "done" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("Colony stored ${model.stored.to_str()} of ${total_food.to_str()} food in ${model.ticks.to_str()} ticks") },
            ]),
        },
    ]),
)

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the last outcome, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Str.concat(snapshot_body(snap_model), Str.concat(outcome_marker, snap_model.outcome))

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Str.split_on(snap_text, outcome_marker)
    snap_body = List.first(snap_parts) ?? ""
    if List.len(snap_parts) == 2 {
        snap_restored = restore_body(snap_body)
        if snapshot_body(snap_restored) == snap_body {
            { ..snap_restored, outcome: List.last(snap_parts) ?? "" }
        } else {
            snap_restored
        }
    } else {
        restore_body(snap_text)
    }
}

outcome_marker : Str
outcome_marker = "\n#outcome "

## The run depends only on the seed and the tick count, so a snapshot
## holds just those and restore replays the ticks.
snapshot_body : Model -> Str
snapshot_body = |model| "ant-colony v2 seed ${model.seed.to_str()} tick ${model.ticks.to_str()} scents ${if List.is_empty(model.scent_log) { "none" } else { Str.join_with(model.scent_log, ",") }}"

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(RocText.trim(text), " ")
    seed = digits_any(List.get(words, 3) ?? "")
    ticks = digits_any(List.get(words, 5) ?? "")
    v1 = List.len(words) == 6 and List.get(words, 1) == Ok("v1")
    v2 = List.len(words) == 8 and List.get(words, 1) == Ok("v2") and List.get(words, 6) == Ok("scents")
    shape = (v1 or v2) and List.get(words, 0) == Ok("ant-colony") and List.get(words, 2) == Ok("seed") and List.get(words, 4) == Ok("tick")
    if shape and seed.ok and ticks.ok and ticks.value <= tick_cap {
        events = if v2 { List.keep_if(Str.split_on(List.get(words, 7) ?? "", ","), |e| e != "" and e != "none") } else { [] }
        replayed = List.fold(RocList.indices(ticks.value + 1), init(seed.value), |m, t| {
            scented = List.fold(events, m, |acc, e| {
                parts = Str.split_on(e, ":")
                at = digits_any(List.get(parts, 0) ?? "")
                if at.ok and at.value == t { scent(acc, "scent ${List.get(parts, 1) ?? "auto"}") } else { acc }
            })
            if t < ticks.value { tick(scented) } else { scented }
        })
        if replayed.ticks == ticks.value { { ..replayed, outcome: "" } } else { init(0) }
    } else {
        init(0)
    }
}

## ASCII digits only, one to twenty of them, no overflow.
digits_any : Str -> { ok : Bool, value : U64 }
digits_any = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 19 {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "ant-colony-sim attempted to encode an invalid JSON value"
    }

string_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_string(found) {
                Ok(text) => text
                Err(_) => ""
            }

        Err(_) => ""
    }

# --- tests -----------------------------------------------------------------
# Golden values come from an independent Python model of the same rules.

seed0 : Model
seed0 = init(0)

expect seed0.food == [{ x: 12, y: 4, left: 40 }, { x: 17, y: 7, left: 40 }, { x: 12, y: 3, left: 40 }] and seed0.rng == 407355683
expect List.len(seed0.ants) == 12 and List.all(seed0.ants, |a| a.x == 2 and a.y == 6 and !a.carrying)
expect init(1).food == [{ x: 13, y: 8, left: 40 }, { x: 16, y: 7, left: 40 }, { x: 16, y: 6, left: 40 }]

one : Model
one = update(seed0, 1, "tick")
expect one.ticks == 1 and List.first(one.ants) == Ok({ x: 2, y: 5, heading: 0, carrying: Bool.False })
expect level_at(one.to_home, 2, 6) == 12000

hundred : Model
hundred = update(update(seed0, 1, "step 50"), 1, "step 50")
expect hundred.ticks == 100 and hundred.stored == 7 and food_left(hundred) == 105 and carrying(hundred) == 8
expect List.first(hundred.ants) == Ok({ x: 7, y: 9, heading: 2, carrying: Bool.False })

forty_two : Model
forty_two = List.fold(RocList.indices(4), init(42), |m, _i| update(m, 1, "step 50"))
expect forty_two.stored == 19 and food_left(forty_two) == 92 and carrying(forty_two) == 9
expect List.first(forty_two.ants) == Ok({ x: 3, y: 6, heading: 4, carrying: Bool.True })

# Food is conserved: what is left, carried and stored is all there was.
expect food_left(hundred) + carrying(hundred) + hundred.stored == total_food
expect food_left(forty_two) + carrying(forty_two) + forty_two.stored == total_food

# Host ticks and text ticks are the same step.
expect update(seed0, 1, "{\"v\":1,\"cap\":\"time.tick\"}").ants == one.ants

# Snapshots restore by replay, and the run continues identically.
expect snapshot_body(hundred) == "ant-colony v2 seed 0 tick 100 scents none"
expect restore_body(snapshot_body(hundred)) == { ..hundred, outcome: "" }
expect update(restore_body(snapshot_body(hundred)), 1, "step 7").ants == update(hundred, 1, "step 7").ants
expect restore_body("ant-colony v1 seed 0 tick 20001") == init(0)
expect restore_body("ant-colony v2 seed 0 tick 3") == init(0) and restore_body("nonsense") == init(0) and restore_body("") == init(0)

# Bad commands change nothing but the outcome.
expect update(hundred, 1, "step 0").outcome == "refused" and update(hundred, 1, "step 1001").ants == hundred.ants
expect update(hundred, 1, "jump").outcome == "refused" and update(hundred, 1, "jump").ticks == 100
expect update(hundred, 1, "reset").ticks == 0 and update(hundred, 1, "reset").food == seed0.food

# Evaporation always reaches zero, and deposits stop at the cap.
expect fade(1) == 0 and fade(1000) == 960 and fade(25) == 24
expect List.get(List.fold(RocList.indices(60), List.repeat(0, 2), |t, _i| lay(t, 1)), 1) == Ok(trail_cap)

expect Str.contains(view(seed0), "Ant Colony  tick 0  stored 0/120  food left 120")
expect Str.contains(view(seed0), "|  N")
expect Str.contains(records(hundred), "\"stored\":7") and Str.contains(records(hundred), "\"app_id\":\"ant-colony-sim\"")
expect wants(seed0) == "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}"

# Lane RF: scent lure spends a charge, lays trail, replays via snapshot;
# season ends at season_ticks with a win/lose grade; buttons declared.
expect {
    scented = update(seed0, 1, "scent ne")
    scented.scents == 4 and scented.outcome == "scented" and
        level_at(scented.to_food, 18, 3) == trail_cap and
        Str.contains(view(seed0), "[Scent]")
}
expect {
    played = update(update(seed0, 1, "scent"), 1, "step 50")
    restore_body(snapshot_body(played)) == { ..played, outcome: "" } and
        restore_body("ant-colony v1 seed 0 tick 100") == { ..hundred, outcome: "" }
}
expect {
    season = List.fold(RocList.indices(3), seed0, |m, _i| update(m, 1, "step 1000"))
    season.ticks <= season_ticks and over(season) and
        (Str.contains(view(season), "Season won") or Str.contains(view(season), "Season lost") or Str.contains(view(season), "All food stored"))
}
