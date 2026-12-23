import lib.RocJson
import graph.Graph
import lib.RocList

## Falling Sand Lab: an element sandbox on a 40x20 grid.
##
## Elements: sand, water, oil, fire, wood, acid, wall, and the smoke that
## fire leaves behind. Each tick scans the grid once, bottom row first and
## then upward; within a row the scan runs left to right on even ticks and
## right to left on odd ticks. A cell moved or changed earlier in the same
## tick is skipped, so nothing moves twice.
##
## - Sand falls, or slides down a diagonal; it sinks through liquids.
## - Water, acid and oil fall, slide down diagonals and spread sideways;
##   water and acid sink below oil.
## - Acid next to sand or wood dissolves it, using itself up (one chance in
##   four per tick).
## - Fire burns down from its life count and turns to smoke. It ignites
##   neighbouring oil at once and neighbouring wood one time in two, goes
##   out next to water. It does not move.
## - Smoke rises and fades. Wood and wall stay put.
##
## Every random choice comes from the seed, the tick and the cell index,
## so the same seed and the same inputs always give the same grid.

Blueprint : {
    name : Str,
    seed : U64,
    tick : U64,
    hash : U64,
    grid : List(U64),
}

Model : {
    seed : U64,
    tick : U64,
    grid : List(U64),
    element : U64,
    brush : U64,
    blueprints : List(Blueprint),
    inspect : Str,
}

Scan : { g : List(U64), moved : List(Bool) }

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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- elements ------------------------------------------------------------------

width : U64
width = 40

height : U64
height = 20

empty : U64
empty = 0

sand : U64
sand = 1

water : U64
water = 2

oil : U64
oil = 3

fire : U64
fire = 4

wood : U64
wood = 5

acid : U64
acid = 6

wall : U64
wall = 7

smoke : U64
smoke = 8

## A cell is its element plus 16 times its life (fire and smoke only).
element_of : U64 -> U64
element_of = |c| c % 16

life_of : U64 -> U64
life_of = |c| c / 16

with_life : U64, U64 -> U64
with_life = |e, l| e + 16 * l

names : List(Str)
names = ["erase", "sand", "water", "oil", "fire", "wood", "acid", "wall", "smoke"]

glyphs : List(Str)
glyphs = [" ", ":", "~", "o", "^", "#", "%", "X", "'"]

## Density for falling: a particle moves down into a cell of lower
## density. Fire and smoke count as empty; solids are 9.
density : U64 -> U64
density = |e| {
    if e == empty or e == smoke or e == fire {
        0
    } else if e == oil {
        1
    } else if e == water or e == acid {
        2
    } else if e == sand {
        3
    } else {
        9
    }
}

is_falling : U64 -> Bool
is_falling = |e| e == sand or e == water or e == oil or e == acid

## ---- randomness ----------------------------------------------------------------

modulus : U64
modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

## The random number for one cell on one tick: the top 15 bits of a
## chained linear congruential generator (its low bits cycle too fast).
roll : U64, U64, U64 -> U64
roll = |seed, t, i| lcg(U64.bitwise_xor(lcg(U64.bitwise_xor(lcg(seed % modulus), t % modulus)), i)) / 65536

## ---- scenes --------------------------------------------------------------------

Rect : { e : U64, x0 : U64, y0 : U64, x1 : U64, y1 : U64 }

## Three starting scenes; the seed picks one. Every scene has a wall floor.
scenes : List(List(Rect))
scenes = [
    [
        { e: wood, x0: 6, y0: 14, x1: 17, y1: 14 },
        { e: fire, x0: 6, y0: 13, x1: 6, y1: 13 },
        { e: sand, x0: 9, y0: 2, x1: 13, y1: 6 },
        { e: wall, x0: 24, y0: 12, x1: 24, y1: 18 },
        { e: wall, x0: 35, y0: 12, x1: 35, y1: 18 },
        { e: oil, x0: 26, y0: 4, x1: 33, y1: 6 },
        { e: water, x0: 25, y0: 14, x1: 34, y1: 18 },
    ],
    [
        { e: wall, x0: 4, y0: 8, x1: 15, y1: 8 },
        { e: sand, x0: 6, y0: 1, x1: 13, y1: 7 },
        { e: wall, x0: 22, y0: 13, x1: 22, y1: 18 },
        { e: wall, x0: 37, y0: 13, x1: 37, y1: 18 },
        { e: water, x0: 24, y0: 2, x1: 35, y1: 6 },
        { e: wood, x0: 28, y0: 17, x1: 31, y1: 18 },
    ],
    [
        { e: wall, x0: 8, y0: 10, x1: 8, y1: 18 },
        { e: wall, x0: 31, y0: 10, x1: 31, y1: 18 },
        { e: acid, x0: 9, y0: 15, x1: 30, y1: 18 },
        { e: wood, x0: 14, y0: 6, x1: 25, y1: 7 },
        { e: sand, x0: 16, y0: 1, x1: 23, y1: 4 },
        { e: wall, x0: 0, y0: 12, x1: 0, y1: 18 },
        { e: wall, x0: 7, y0: 12, x1: 7, y1: 18 },
        { e: oil, x0: 1, y0: 13, x1: 6, y1: 18 },
        { e: fire, x0: 3, y0: 12, x1: 3, y1: 12 },
    ],
]

fresh_life : U64 -> U64
fresh_life = |e| if e == fire { 10 } else if e == smoke { 6 } else { 0 }

fill_rect : List(U64), Rect -> List(U64)
fill_rect = |grid, r| List.fold(RocList.range(r.y0, r.y1 + 1), grid, |g, y| List.fold(RocList.range(r.x0, r.x1 + 1), g, |h, x| {
    if x < width and y < height { set_at(h, y * width + x, with_life(r.e, fresh_life(r.e))) } else { h }
}))

scene_grid : U64 -> List(U64)
scene_grid = |n| {
    floor = { e: wall, x0: 0, y0: height - 1, x1: width - 1, y1: height - 1 }
    List.fold(List.concat([floor], List.get(scenes, n) ?? []), List.repeat(empty, width * height), fill_rect)
}

init : U64 -> Model
init = |seed| { seed: seed, tick: 0, grid: scene_grid(seed % List.len(scenes)), element: sand, brush: 1, blueprints: [], inspect: "" }

## ---- the tick ------------------------------------------------------------------

## The scan order: rows from the bottom up, alternating direction by tick.
scan_order : U64 -> List(U64)
scan_order = |t| {
    xs = if t % 2 == 0 { RocList.range(0, width) } else { List.map(RocList.range(0, width), |k| width - 1 - k) }
    List.fold(List.map(RocList.range(0, height), |k| height - 1 - k), [], |acc, y| List.concat(acc, List.map(xs, |x| y * width + x)))
}

step_grid : List(U64), U64, U64 -> List(U64)
step_grid = |grid, seed, t| {
    done = List.fold(scan_order(t), { g: grid, moved: List.repeat(Bool.False, width * height) }, |st, i| {
        if List.get(st.moved, i) ?? Bool.True { st } else { act(st, seed, t, i) }
    })
    done.g
}

## The neighbour at an offset (dx and dy given plus 1), or Err off the grid.
neighbour : U64, U64, U64 -> Try(U64, [Off])
neighbour = |i, dx, dy| {
    x = i % width + dx
    y = i / width + dy
    if x >= 1 and x <= width and y >= 1 and y <= height { Ok((y - 1) * width + x - 1) } else { Err(Off) }
}

cell_at : Scan, U64 -> U64
cell_at = |st, i| List.get(st.g, i) ?? wall

put : Scan, U64, U64 -> Scan
put = |st, i, c| { g: set_at(st.g, i, c), moved: set_flag(st.moved, i) }

swap : Scan, U64, U64 -> Scan
swap = |st, a, b| {
    ca = cell_at(st, a)
    cb = cell_at(st, b)
    put(put(st, a, cb), b, ca)
}

## Below, left, right and above, as offsets plus 1.
sides : List({ dx : U64, dy : U64 })
sides = [{ dx: 1, dy: 2 }, { dx: 0, dy: 1 }, { dx: 2, dy: 1 }, { dx: 1, dy: 0 }]

act : Scan, U64, U64, U64 -> Scan
act = |st, seed, t, i| {
    c = cell_at(st, i)
    e = element_of(c)
    r = roll(seed, t, i)
    if e == acid {
        target = first_side(st, i, |n| n == sand or n == wood)
        if target < width * height and r % 4 == 0 {
            put(put(st, target, empty), i, empty)
        } else {
            fall(st, i, e, r)
        }
    } else if is_falling(e) {
        fall(st, i, e, r)
    } else if e == fire {
        burn(st, seed, t, i, life_of(c))
    } else if e == smoke {
        drift(st, i, life_of(c), r)
    } else {
        st
    }
}

## The first neighbour (below, left, right, above) whose element passes,
## or width * height when none does.
first_side : Scan, U64, (U64 -> Bool) -> U64
first_side = |st, i, wanted| List.fold(sides, width * height, |found, d| {
    if found < width * height {
        found
    } else {
        match neighbour(i, d.dx, d.dy) {
            Ok(j) => if wanted(element_of(cell_at(st, j))) { j } else { found }
            Err(_) => found
        }
    }
})

## Down, then the two lower diagonals (the roll picks which first), then
## for liquids the two sides into empty space or smoke.
fall : Scan, U64, U64, U64 -> Scan
fall = |st, i, e, r| {
    first = if r % 2 == 0 { 0 } else { 2 }
    second = 2 - first
    downs = [{ dx: 1, dy: 2 }, { dx: first, dy: 2 }, { dx: second, dy: 2 }]
    level = if e == sand { [] } else { [{ dx: first, dy: 1 }, { dx: second, dy: 1 }] }
    d = density(e)
    target = List.fold(List.concat(downs, level), width * height, |found, off| {
        if found < width * height {
            found
        } else {
            match neighbour(i, off.dx, off.dy) {
                Ok(j) => {
                    there = element_of(cell_at(st, j))
                    open = if off.dy == 1 { there == empty or there == smoke } else { density(there) < d }
                    if open { j } else { found }
                }
                Err(_) => found
            }
        }
    })
    if target < width * height { swap(st, i, target) } else { st }
}

## Fire ignites oil and (one time in two) wood around it, goes out next
## to water or when its life runs out. It does not move.
burn : Scan, U64, U64, U64, U64 -> Scan
burn = |st, seed, t, i, l| {
    lit = List.fold(sides, { st: st, quench: Bool.False }, |acc, d| { match neighbour(i, d.dx, d.dy) {
        Ok(j) => {
            n = element_of(cell_at(acc.st, j))
            if n == water {
                { st: acc.st, quench: Bool.True }
            } else if n == oil {
                { st: put(acc.st, j, with_life(fire, 6)), quench: acc.quench }
            } else if n == wood and roll(seed, t, j) % 2 == 0 {
                { st: put(acc.st, j, with_life(fire, 12)), quench: acc.quench }
            } else {
                acc
            }
        }
        Err(_) => acc
    } })
    if lit.quench or l <= 1 {
        put(lit.st, i, with_life(smoke, 6))
    } else {
        put(lit.st, i, with_life(fire, l - 1))
    }
}

## Smoke fades and rises straight up or up a diagonal into empty space.
drift : Scan, U64, U64, U64 -> Scan
drift = |st, i, l, r| {
    if l <= 1 {
        put(st, i, empty)
    } else {
        aged = put(st, i, with_life(smoke, l - 1))
        first = if r % 2 == 0 { 0 } else { 2 }
        target = List.fold([{ dx: 1, dy: 0 }, { dx: first, dy: 0 }, { dx: 2 - first, dy: 0 }], width * height, |found, off| {
            if found < width * height {
                found
            } else {
                match neighbour(i, off.dx, off.dy) {
                    Ok(j) => if element_of(cell_at(aged, j)) == empty { j } else { found }
                    Err(_) => found
                }
            }
        })
        if target < width * height { swap(aged, i, target) } else { aged }
    }
}

advance : Model, U64 -> Model
advance = |model, n| List.fold(RocList.range(0, n), model, |m, _k| { ..m, tick: m.tick + 1, grid: step_grid(m.grid, m.seed, m.tick) })

## ---- input ---------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = lower(List.get(args, 0) ?? "")
        nums = List.map(List.drop_first(args, 1), |a| match U64.from_str(a) { Ok(v) => v Err(_) => 1000000 })
        arg = |k| List.get(nums, k) ?? 1000000
        count = List.len(args)
        if command == "tick" and count == 1 {
            { ..advance(model, 1), inspect: "" }
        } else if command == "tick" and count == 2 and arg(0) >= 1 and arg(0) <= 500 {
            { ..advance(model, arg(0)), inspect: "" }
        } else if command == "pick" and count == 2 {
            k = element_index(lower(List.get(args, 1) ?? ""))
            if k < 8 and k != model.element { { ..model, element: k, inspect: "" } } else { model }
        } else if command == "brush" and count == 2 and arg(0) >= 1 and arg(0) <= 3 and arg(0) != model.brush {
            { ..model, brush: arg(0), inspect: "" }
        } else if command == "paint" and count == 3 and arg(0) < width and arg(1) < height {
            { ..paint(model, arg(0), arg(1), model.element), inspect: "" }
        } else if command == "rect" and count == 5 and arg(0) <= arg(2) and arg(1) <= arg(3) and arg(2) < width and arg(3) < height {
            changed = fill_rect(model.grid, { e: model.element, x0: arg(0), y0: arg(1), x1: arg(2), y1: arg(3) })
            { ..model, grid: changed, inspect: "" }
        } else if command == "clear" and count == 1 {
            { ..model, grid: List.repeat(empty, width * height), inspect: "" }
        } else if command == "reset" and count == 1 {
            init(model.seed)
        } else if command == "new" and count == 2 and arg(0) < 1000000 {
            init(arg(0))
        } else if command == "graph" and count == 1 {
            { ..model, inspect: if model.inspect == "graph" { "" } else { "graph" } }
        } else if command == "blueprint" {
            handle_blueprint(model, List.drop_first(args, 1))
        } else {
            model
        }
    }
}

max_blueprints : U64
max_blueprints = 16

handle_blueprint : Model, List(Str) -> Model
handle_blueprint = |model, args| {
    sub = lower(List.get(args, 0) ?? "")
    name = Str.trim(Str.join_with(List.drop_first(args, 1), " "))
    if sub == "list" and List.len(args) == 1 {
        { ..model, inspect: "blueprints" }
    } else if sub == "export" {
        if name == "" {
            { ..model, inspect: "graph" }
        } else if List.any(model.blueprints, |bp| bp.name == name) {
            { ..model, inspect: "graph:${name}" }
        } else {
            model
        }
    } else if sub == "save" and name != "" {
        bp : Blueprint
        bp = { name: name, seed: model.seed, tick: model.tick, hash: grid_hash(model.grid), grid: model.grid }
        kept = List.keep_if(model.blueprints, |existing| existing.name != name)
        updated = List.append(kept, bp)
        capped = if List.len(updated) > max_blueprints {
            List.drop_first(updated, List.len(updated) - max_blueprints)
        } else {
            updated
        }
        { ..model, blueprints: capped, inspect: "" }
    } else if sub == "load" and name != "" {
        match List.find_first(model.blueprints, |bp| bp.name == name) {
            Ok(bp) => { ..model, grid: bp.grid, tick: bp.tick, inspect: "" }
            Err(_) => model
        }
    } else if sub == "delete" and name != "" {
        next_bps = List.keep_if(model.blueprints, |bp| bp.name != name)
        if List.len(next_bps) == List.len(model.blueprints) { model } else { { ..model, blueprints: next_bps, inspect: "" } }
    } else {
        model
    }
}

## The element for a name, or 8 when unknown (smoke cannot be picked).
element_index : Str -> U64
element_index = |name| List.fold(RocList.range(0, 8), 8, |found, k| if found == 8 and (List.get(names, k) ?? "") == name { k } else { found })

## Host ticks advance one step. A primary click, press or drag paints with
## the current element and brush; a secondary one erases. x and y are the
## grid column and row.
update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if string_field(doc, "cap") == "time.tick" {
            { ..advance(model, 1), inspect: "" }
        } else {
            event = string_field(doc, "event")
            button = string_field(doc, "button")
            valid = string_field(doc, "type") == "pointer" and (event == "release" or event == "press" or event == "drag") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y") and (button == "primary" or button == "secondary")
            x = number_field(doc, "x")
            y = number_field(doc, "y")
            if valid and x < width and y < height {
                { ..paint(model, x, y, if button == "primary" { model.element } else { empty }), inspect: "" }
            } else {
                model
            }
        }
    }
    Err(_) => model
}

## Paint a square of side 1, 3 or 5 (brush 1, 2 or 3) centred on x, y.
paint : Model, U64, U64, U64 -> Model
paint = |model, x, y, e| {
    reach = model.brush - 1
    x0 = if x >= reach { x - reach } else { 0 }
    y0 = if y >= reach { y - reach } else { 0 }
    { ..model, grid: fill_rect(model.grid, { e, x0, y0, x1: x + reach, y1: y + reach }) }
}

## ---- views -----------------------------------------------------------------------

count_of : List(U64), U64 -> U64
count_of = |grid, e| List.len(List.keep_if(grid, |c| element_of(c) == e))

rows_text : List(U64) -> List(Str)
rows_text = |grid| List.map(RocList.range(0, height), |y| Str.join_with(List.map(RocList.range(0, width), |x| List.get(glyphs, element_of(List.get(grid, y * width + x) ?? 0)) ?? "?"), ""))

## A 32-bit FNV-1a hash of the cells, for replay checks.
grid_hash : List(U64) -> U64
grid_hash = |grid| List.fold(grid, 2166136261, |h, c| U64.bitwise_xor(h, c) * 16777619 % 4294967296)

counts_json : List(U64) -> RocJson
counts_json = |grid| RocJson.Object(List.map(RocList.range(1, 9), |e| { key: List.get(names, e) ?? "?", value: RocJson.Number(count_of(grid, e).to_str()) }))

blueprint_json : Blueprint -> RocJson
blueprint_json = |bp| RocJson.Object([
    { key: "schema", value: RocJson.String("id.sand-blueprint/v1") },
    { key: "name", value: RocJson.String(bp.name) },
    { key: "seed", value: RocJson.Number(bp.seed.to_str()) },
    { key: "tick", value: RocJson.Number(bp.tick.to_str()) },
    { key: "width", value: RocJson.Number(width.to_str()) },
    { key: "height", value: RocJson.Number(height.to_str()) },
    { key: "hash", value: RocJson.Number(bp.hash.to_str()) },
    { key: "counts", value: counts_json(bp.grid) },
    { key: "rows", value: json_strings(rows_text(bp.grid)) },
    { key: "grid", value: json_strings(hex_rows(bp.grid)) },
])

blueprint_ops : Blueprint, U64 -> List(Graph.Operation)
blueprint_ops = |bp, base_idx| {
    ref = "$${base_idx.to_str()}"
    doc_json = encode(blueprint_json(bp))
    base = [
        Document("falling-sand-lab:blueprint:${bp.name}", doc_json),
        TextProperty(ref, "schema", "id.sand-blueprint/v1"),
        TextProperty(ref, "app_id", "falling-sand-lab"),
        TextProperty(ref, "name", bp.name),
        IntProperty(ref, "seed", U64.to_i64_wrap(bp.seed)),
        IntProperty(ref, "tick", U64.to_i64_wrap(bp.tick)),
        IntProperty(ref, "hash", U64.to_i64_wrap(bp.hash)),
        Link(ref, "created_by", "falling-sand-lab", "sand-blueprint", Bool.False),
    ]
    List.fold(RocList.range(1, 9), base, |acc, e| {
        n = count_of(bp.grid, e)
        if n > 0 {
            ename = List.get(names, e) ?? "unknown"
            List.append(acc, Link(ref, "uses_element", "element:${ename}", n.to_str(), Bool.False))
        } else {
            acc
        }
    })
}

export_targets : Model, Str -> List(Blueprint)
export_targets = |model, target_name| {
    if target_name != "" {
        List.keep_if(model.blueprints, |bp| bp.name == target_name)
    } else if List.is_empty(model.blueprints) {
        [{ name: "current", seed: model.seed, tick: model.tick, hash: grid_hash(model.grid), grid: model.grid }]
    } else {
        model.blueprints
    }
}

graph_records_json : Model, Str -> Str
graph_records_json = |model, target_name| {
    bps = export_targets(model, target_name)
    ops = List.fold(bps, [], |acc, bp| List.concat(acc, blueprint_ops(bp, List.len(acc))))
    match Graph.plan(ops) {
        Ok(json) => json
        Err(_) => "{\"operations\":[]}"
    }
}

blueprints_view : Model -> Str
blueprints_view = |model| {
    head = "BLUEPRINTS (${List.len(model.blueprints).to_str()}/${max_blueprints.to_str()})"
    items =
        if List.is_empty(model.blueprints) {
            ["  (none saved yet)"]
        } else {
            List.map(model.blueprints, |bp| {
                cells = List.fold(RocList.range(1, 9), 0.U64, |acc, e| acc + count_of(bp.grid, e))
                "  ${bp.name}  seed=${bp.seed.to_str()} tick=${bp.tick.to_str()} hash=${bp.hash.to_str()} cells=${cells.to_str()}"
            })
        }
    help = "blueprint save <name>, blueprint load <name>, blueprint export [name], blueprint delete <name>, graph"
    Str.join_with(List.concat([head], List.concat(items, [help])), "\n")
}

view : Model -> Str
view = |model| {
    if model.inspect == "blueprints" {
        blueprints_view(model)
    } else if model.inspect == "graph" {
        graph_records_json(model, "")
    } else if Str.starts_with(model.inspect, "graph:") {
        target = match Str.from_utf8(List.drop_first(Str.to_utf8(model.inspect), 6)) {
            Ok(s) => s
            Err(_) => ""
        }
        graph_records_json(model, target)
    } else {
        head = "FALLING SAND LAB seed=${model.seed.to_str()} tick=${model.tick.to_str()} - painting ${List.get(names, model.element) ?? "?"}, brush ${model.brush.to_str()}"
        edge = "+${Str.join_with(List.repeat("-", width), "")}+"
        body = List.map(rows_text(model.grid), |row| "|${row}|")
        tally = Str.join_with(List.map(RocList.range(1, 9), |e| "${List.get(glyphs, e) ?? "?"} ${List.get(names, e) ?? "?"} ${count_of(model.grid, e).to_str()}"), "  ")
        help = "tick [n], pick <sand|water|oil|fire|wood|acid|wall|erase>, brush 1-3, paint x y, rect x0 y0 x1 y1, blueprint <save|load|list|export|delete>, graph, clear, reset, new <seed>"
        Str.join_with(List.concat(List.concat([head, edge], body), [edge, tally, help]), "\n")
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The lab runs on the host's tick clock.
wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    graph_val = match RocJson.decode(graph_records_json(model, "")) {
        Ok(v) => v
        Err(_) => RocJson.Object([{ key: "operations", value: RocJson.Array([]) }])
    }
    encode(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("falling-sand-lab") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "tick", value: RocJson.Number(model.tick.to_str()) },
            { key: "width", value: RocJson.Number(width.to_str()) },
            { key: "height", value: RocJson.Number(height.to_str()) },
            { key: "element", value: RocJson.String(List.get(names, model.element) ?? "?") },
            { key: "brush", value: RocJson.Number(model.brush.to_str()) },
            { key: "counts", value: counts_json(model.grid) },
            { key: "hash", value: RocJson.Number(grid_hash(model.grid).to_str()) },
            { key: "rows", value: json_strings(rows_text(model.grid)) },
            { key: "blueprints", value: RocJson.Array(List.map(model.blueprints, blueprint_json)) },
            { key: "graph_records", value: graph_val },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("falling-sand-lab") },
                    { key: "result_kind", value: RocJson.String("sandbox") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String("in_progress") },
                    { key: "summary", value: RocJson.String("tick ${model.tick.to_str()}, ${count_of(model.grid, sand).to_str()} sand, ${count_of(model.grid, water).to_str()} water") },
                ]),
            },
        ]),
    )
}

## ---- snapshot and restore ------------------------------------------------------

hex_digits : List(U8)
hex_digits = Str.to_utf8("0123456789abcdef")

hex_cell : U64 -> List(U8)
hex_cell = |c| [List.get(hex_digits, c / 16 % 16) ?? 48, List.get(hex_digits, c % 16) ?? 48]

hex_rows : List(U64) -> List(Str)
hex_rows = |grid| List.map(RocList.range(0, height), |y| { match Str.from_utf8(List.fold(RocList.range(0, width), [], |acc, x| List.concat(acc, hex_cell(List.get(grid, y * width + x) ?? 0)))) {
    Ok(t) => t
    Err(_) => ""
} })

hex_value : U8 -> U64
hex_value = |b| if b >= 48 and b <= 57 { b.to_u64() - 48 } else if b >= 97 and b <= 102 { b.to_u64() - 87 } else { 99 }

## Cells from hex rows, or Err when the text is not a valid grid.
grid_from_hex : List(Str) -> Try(List(U64), [Bad])
grid_from_hex = |rows| {
    bytes = List.fold(rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))
    if List.len(rows) != height or List.len(bytes) != width * height * 2 {
        Err(Bad)
    } else {
        cells = List.map(RocList.range(0, width * height), |i| hex_value(List.get(bytes, 2 * i) ?? 0) * 16 + hex_value(List.get(bytes, 2 * i + 1) ?? 0))
        if List.all(cells, |c| c < 256 and element_of(c) <= smoke and (life_of(c) == 0 or element_of(c) == fire or element_of(c) == smoke)) { Ok(cells) } else { Err(Bad) }
    }
}

## The complete state: seed, tick, brush, element and every cell, with the
## grid hash as a check. Blue-prints are appended only when non-empty so
## legacy snapshots keep their exact canonical encoding.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "element", value: RocJson.Number(model.element.to_str()) },
        { key: "brush", value: RocJson.Number(model.brush.to_str()) },
        { key: "grid", value: json_strings(hex_rows(model.grid)) },
        { key: "hash", value: RocJson.Number(grid_hash(model.grid).to_str()) },
    ]
    fields = if List.is_empty(model.blueprints) {
        base
    } else {
        List.append(base, { key: "blueprints", value: RocJson.Array(List.map(model.blueprints, blueprint_json)) })
    }
    encode(RocJson.Object(fields))
}

decode_blueprints : RocJson -> List(Blueprint)
decode_blueprints = |doc| match RocJson.as_array(field(doc, "blueprints")) {
    Ok(items) => List.fold(items, [], |acc, item| {
        name = string_field(item, "name")
        match grid_from_hex(strings_field(item, "grid")) {
            Ok(g) =>
                if name != "" and grid_hash(g) == number_field(item, "hash") {
                    List.append(acc, { name: name, seed: number_field(item, "seed"), tick: number_field(item, "tick"), hash: grid_hash(g), grid: g })
                } else {
                    acc
                }
            Err(_) => acc
        }
    })
    Err(_) => []
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        element = number_field(doc, "element")
        brush = number_field(doc, "brush")
        well_formed = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and has_numeric_field(doc, "tick") and element < 8 and brush >= 1 and brush <= 3
        match grid_from_hex(strings_field(doc, "grid")) {
            Ok(grid) =>
                if well_formed and grid_hash(grid) == number_field(doc, "hash") {
                    { seed: number_field(doc, "seed"), tick: number_field(doc, "tick"), grid, element, brush, blueprints: decode_blueprints(doc), inspect: "" }
                } else {
                    init(0)
                }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_flag : List(Bool), U64 -> List(Bool)
set_flag = |list, i| match List.set(list, i, Bool.True) {
    Ok(next) => next
    Err(_) => list
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))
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
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, Str, U64, U64 -> Str
click = |button, event, x, y| "{\"type\":\"pointer\",\"event\":\"${event}\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

host_tick : Str
host_tick = "{\"cap\":\"time.tick\"}"

hash_at : U64, U64 -> U64
hash_at = |seed, ticks| grid_hash(advance(init(seed), ticks).grid)

## Grid hashes match an independent reference simulation of the same rules
## (the Python model this app was designed against).
expect hash_at(0, 0) == 3585495984 and hash_at(1, 0) == 3458627909 and hash_at(2, 0) == 2725731301
expect hash_at(0, 1) == 2907724413
expect hash_at(0, 10) == 2922710592
expect hash_at(0, 40) == 548005838 and hash_at(0, 60) == 1405485328
expect hash_at(2, 40) == 3665180538
expect hash_at(1, 60) == 758519125

## The same seed and inputs give the same state; ticks by command and by
## host event agree.
expect init(5) == init(5) and advance(init(5), 12) == advance(init(5), 12)
expect play(init(1), ["tick 3"]) == play(init(1), [host_tick, host_tick, "tick"])

## Without fire or acid, sand and water are conserved.
expect {
    m = advance(init(1), 60)
    count_of(m.grid, sand) == 56 and count_of(m.grid, water) == 60 and count_of(m.grid, wall) == 64
}

## Sand falls through water; fire burns wood and oil and leaves smoke;
## acid dissolves sand.
expect {
    m0 = play(init(0), ["clear", "pick water", "rect 10 15 12 19", "pick sand", "paint 11 14"])
    m = advance(m0, 5)
    element_of(List.get(m.grid, 19 * width + 11) ?? 0) == sand and count_of(m.grid, water) == 15
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick wood", "rect 5 18 30 18", "pick fire", "paint 5 17"])
    m = advance(m0, 120)
    count_of(m0.grid, wood) == 26 and count_of(m.grid, wood) == 0 and count_of(m.grid, fire) == 0
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 2 15 2 19", "rect 9 15 9 19", "rect 2 19 9 19", "pick oil", "rect 3 16 8 18", "pick fire", "paint 3 15"])
    m1 = advance(m0, 1)
    m = advance(m0, 40)
    count_of(m1.grid, smoke) + count_of(m1.grid, fire) > 1 and count_of(m.grid, oil) == 0
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick acid", "rect 10 15 20 18", "pick sand", "rect 12 5 18 8"])
    m = advance(m0, 80)
    count_of(m0.grid, sand) == 28 and count_of(m.grid, sand) < 28 and count_of(m.grid, acid) < 44
}

## Water next to fire puts it out.
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick fire", "paint 10 18", "pick water", "paint 11 18"])
    m = advance(m0, 1)
    element_of(List.get(m.grid, 18 * width + 10) ?? 0) == smoke
}

## Brushes and pointer painting.
expect {
    m = play(init(0), ["clear", "brush 2", "pick wood", "paint 0 0"])
    count_of(m.grid, wood) == 4
}
expect {
    m = play(init(0), ["clear", "brush 3", "pick wall"])
    painted = update(m, 0, click("primary", "drag", 20, 10))
    erased = update(painted, 0, click("secondary", "release", 20, 10))
    count_of(painted.grid, wall) == 25 and count_of(erased.grid, wall) == 0
}

## Illegal input leaves the state unchanged.
expect {
    m = init(2)
    List.all(["", "tick 0", "tick 501", "pick smoke", "pick sand", "brush 4", "brush 1", "paint 40 0", "paint 0 20", "rect 5 5 4 6", "new x", "fly", click("middle", "release", 1, 1), click("primary", "release", 40, 1), click("primary", "hover", 1, 1), "{bad"], |bad| update(m, 0, bad) == m)
}

## Snapshot and restore round-trip, and a restored lab continues exactly.
expect {
    m = play(init(2), ["tick 25", "pick fire", "brush 2", "paint 20 9"])
    back = restore(snapshot(m))
    back == m and advance(back, 30) == advance(m, 30) and snapshot(advance(back, 30)) == snapshot(advance(m, 30))
}
expect restore("{}") == init(0)
expect {
    m = advance(init(1), 5)
    doc = |h| encode(
        RocJson.Object([
            { key: "version", value: RocJson.Number("1") },
            { key: "seed", value: RocJson.Number("1") },
            { key: "tick", value: RocJson.Number("5") },
            { key: "element", value: RocJson.Number("1") },
            { key: "brush", value: RocJson.Number("1") },
            { key: "grid", value: json_strings(hex_rows(m.grid)) },
            { key: "hash", value: RocJson.Number(h.to_str()) },
        ]),
    )
    restore(doc(grid_hash(m.grid) + 1)) == init(0) and restore(doc(grid_hash(m.grid))) == m
}

## The view frames the grid and tallies the elements.
expect {
    v = view(init(1))
    Str.contains(v, "FALLING SAND LAB seed=1 tick=0") and Str.contains(v, ": sand 56") and Str.contains(v, "~ water 60") and Str.contains(v, "|XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX|")
}

## Blueprint save/load/list/delete and ID-graph triple export.
expect {
    m0 = play(init(0), ["clear", "pick sand", "rect 5 5 6 6", "blueprint save pile\"1"])
    m1 = play(m0, ["clear", "blueprint load pile\"1"])
    exported = view(update(m0, 0, "blueprint export pile\"1"))
    listed = view(update(m0, 0, "blueprint list"))
    rec = records(m0)
    deleted = update(m0, 0, "blueprint delete pile\"1")
    List.len(m0.blueprints) == 1 and
        count_of(m1.grid, sand) == 4 and
        Str.contains(listed, "BLUEPRINTS (1/16)") and
        Str.contains(exported, "\"op\":\"document\"") and
        Str.contains(exported, "\"op\":\"link\"") and
        Str.contains(exported, "uses_element") and
        Str.contains(exported, "pile\\\"1") and
        Str.contains(rec, "\"blueprints\":[") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[") and
        List.is_empty(deleted.blueprints)
}
expect {
    m0 = play(init(1), ["blueprint save demo", "tick 3"])
    back = restore(snapshot(m0))
    List.len(back.blueprints) == 1 and back.tick == m0.tick and grid_hash(back.grid) == grid_hash(m0.grid)
}
expect {
    gview = view(update(init(1), 0, "graph"))
    Str.contains(gview, "falling-sand-lab:blueprint:current") and Str.contains(gview, "id.sand-blueprint/v1")
}

