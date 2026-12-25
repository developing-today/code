import lib.RocJson
import scene.Grid
import sim.DenseGrid

## A tile is an integer code so snapshots are compact and versionable.
## 0 empty, 1 source, 2 crystal, 3 slash, 4 backslash, 5/6 splitters.
Model : {
    seed : U64,
    cells : List(U64),
    tick : U64,
    beams : List(U64),
    lit : List(U64),
    solved : Bool,
    hint : U64,
    hints : U64,
}

Trace : { beams : List(U64), lit : List(U64), steps : U64 }
Ray : { cell : U64, direction : U64 }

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
    stdio_program = { init: init, update: |model, event| update(model, 0, event), view: view }
}

board_width = 5
board_height = 5
cell_count = board_width * board_height
max_trace_steps = cell_count * 4 * 4
empty = 0
source = 1
crystal = 2
mirror_slash = 3
mirror_backslash = 4
splitter_right = 5
splitter_left = 6
north = 0
east = 1
south = 2
west = 3
no_cell = cell_count
max_u64 = 18446744073709551615
columns = [0, 1, 2, 3, 4]
rows = [0, 1, 2, 3, 4]

area : Grid.Board
area = { columns: board_width, rows: board_height }

source_cell = 10

## Start from a complete light path, then flip a chosen set of optics.
## Every flip is its own inverse. The construction gives a witness for
## solvability without attaching a solution to the player's records.
Stage : { name : Str, goal : List(U64), flips : List(U64) }

stages : List(Stage)
stages = [
    {
        name: "First Light",
        goal: [0, 0, 3, 0, 2, 0, 0, 0, 0, 0, 1, 5, 3, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0],
        flips: [2],
    },
    {
        name: "Twin Shores",
        goal: [2, 0, 0, 4, 0, 0, 0, 0, 0, 0, 1, 5, 0, 3, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 2],
        flips: [11, 13],
    },
    {
        name: "Left Bank",
        goal: [0, 2, 0, 0, 4, 0, 0, 0, 0, 0, 1, 5, 0, 0, 3, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0],
        flips: [16, 14, 4],
    },
    {
        name: "Underpass",
        goal: [0, 0, 0, 0, 0, 0, 0, 0, 3, 2, 1, 4, 0, 0, 0, 0, 6, 0, 3, 0, 0, 2, 0, 0, 0],
        flips: [11, 16, 8],
    },
    {
        name: "Corner House",
        goal: [0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 1, 0, 0, 6, 4, 0, 0, 0, 0, 0, 2, 0, 0, 0, 3],
        flips: [13, 3, 14, 24],
    },
    {
        name: "Upstream",
        goal: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 4, 0, 0, 2, 0, 5, 0, 2, 0, 0, 4, 0, 3],
        flips: [12, 17, 22, 24],
    },
    {
        name: "High Street",
        goal: [0, 3, 0, 4, 0, 0, 0, 0, 2, 0, 1, 6, 0, 0, 4, 0, 0, 0, 0, 0, 0, 2, 0, 0, 3],
        flips: [11, 1, 3, 14, 24],
    },
    {
        name: "Third Star",
        goal: [0, 0, 2, 0, 0, 2, 0, 6, 0, 0, 1, 0, 6, 0, 4, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0],
        flips: [12, 7, 14],
    },
    {
        name: "Junction",
        goal: [0, 0, 0, 0, 0, 0, 0, 0, 3, 2, 1, 5, 0, 3, 0, 0, 6, 0, 0, 2, 0, 2, 0, 0, 0],
        flips: [11, 16, 13, 8],
    },
    {
        name: "Northbound",
        goal: [2, 0, 0, 4, 0, 0, 0, 0, 0, 0, 1, 0, 5, 6, 2, 0, 0, 0, 0, 0, 0, 0, 4, 0, 2],
        flips: [12, 22, 13, 3],
    },
    {
        name: "Double Bend",
        goal: [0, 0, 2, 0, 0, 2, 0, 6, 0, 0, 1, 4, 0, 0, 0, 0, 6, 3, 0, 0, 0, 4, 0, 0, 2],
        flips: [11, 16, 21, 17, 7],
    },
    {
        name: "Lantern Row",
        goal: [0, 2, 0, 0, 0, 0, 5, 0, 4, 0, 1, 3, 0, 0, 0, 2, 0, 0, 5, 0, 2, 0, 0, 3, 0],
        flips: [11, 6, 8, 18, 23],
    },
]

stage_number : U64 -> U64
stage_number = |seed| seed % List.len(stages)

stage_for : U64 -> Stage
stage_for = |seed| List.get(stages, stage_number(seed)) ?? { name: "", goal: [], flips: [] }

init : U64 -> Model
init = |seed| {
    normalized_seed = seed % max_u64
    stage = stage_for(normalized_seed)
    opening = List.fold(stage.flips, stage.goal, |tiles, i| set_cell(tiles, i, rotate_tile(cell_at(tiles, i))))
    refresh({ seed: normalized_seed, cells: opening, tick: 0, beams: [], lit: [], solved: Bool.False, hint: no_cell, hints: 0 })
}

## Recompute all rays in stable order. A branch is visited at most once per
## (cell,direction), and the explicit step ceiling keeps corrupt levels bounded.
trace_cells : List(U64), U64, U64 -> Trace
trace_cells = |cells, start, direction| {
    trace_rays(cells, [{ cell: start, direction }], [], [], [], 0)
}

trace_rays : List(U64), List(Ray), List(U64), List(U64), List(U64), U64 -> Trace
trace_rays = |cells, pending, seen, beams, lit, steps| {
    if List.len(pending) == 0 or steps >= max_trace_steps {
        { beams: beams, lit: lit, steps: steps }
    } else {
        ray = List.first(pending) ?? { cell: source_cell, direction: east }
        remaining = List.drop_first(pending, 1)
        next = next_cell(ray.cell, ray.direction)
        if next == no_cell {
            trace_rays(cells, remaining, seen, beams, lit, steps + 1)
        } else {
            marker = next * 4 + ray.direction
            if List.any(seen, |prior| prior == marker) {
                trace_rays(cells, remaining, seen, beams, lit, steps + 1)
            } else {
                tile = cell_at(cells, next)
                seen_next = List.append(seen, marker)
                beams_next = append_unique(beams, next)
                lit_next = if tile == crystal { append_unique(lit, next) } else { lit }
                dirs = exits(tile, ray.direction)
                branches = List.map(dirs, |outgoing| { cell: next, direction: outgoing })
                trace_rays(cells, List.concat(remaining, branches), seen_next, beams_next, lit_next, steps + 1)
            }
        }
    }
}

next_cell : U64, U64 -> U64
next_cell = |index, direction| match Grid.at(area, index) {
    Err(_) => no_cell
    Ok(cell) => match Grid.step(area, cell, scene_direction(direction), Grid.Edges.Stop) {
        Err(_) => no_cell
        Ok(next) => match Grid.index(area, next) {
            Err(_) => no_cell
            Ok(next_index) => next_index
        }
    }
}

scene_direction : U64 -> Grid.Direction
scene_direction = |direction| match direction {
    0 => Grid.Direction.North
    1 => Grid.Direction.East
    2 => Grid.Direction.South
    _ => Grid.Direction.West
}

exits : U64, U64 -> List(U64)
exits = |tile, direction| {
    if tile == mirror_slash {
        [reflect_slash(direction)]
    } else if tile == mirror_backslash {
        [reflect_backslash(direction)]
    } else if tile == splitter_right {
        [direction, turn_right(direction)]
    } else if tile == splitter_left {
        [direction, turn_left(direction)]
    } else {
        [direction]
    }
}

reflect_slash : U64 -> U64
reflect_slash = |direction| match direction {
    0 => east
    1 => north
    2 => west
    _ => south
}

reflect_backslash : U64 -> U64
reflect_backslash = |direction| match direction {
    0 => west
    1 => south
    2 => east
    _ => north
}

turn_right : U64 -> U64
turn_right = |direction| (direction + 1) % 4

turn_left : U64 -> U64
turn_left = |direction| (direction + 3) % 4

cell_at : List(U64), U64 -> U64
cell_at = |cells, index| match DenseGrid.from_cells(board_width, board_height, cell_count, cells) {
    Err(_) => empty
    Ok(grid) => match DenseGrid.get(grid, index % board_width, index / board_width) {
        Err(_) => empty
        Ok(value) => value
    }
}

set_cell : List(U64), U64, U64 -> List(U64)
set_cell = |cells, index, value| match DenseGrid.from_cells(board_width, board_height, cell_count, cells) {
    Err(_) => cells
    Ok(grid) => match DenseGrid.set(grid, index % board_width, index / board_width, value) {
        Err(_) => cells
        Ok(changed) => DenseGrid.values(changed)
    }
}

append_unique : List(U64), U64 -> List(U64)
append_unique = |items, value|
    if List.any(items, |prior| prior == value) { items }
    else { List.append(items, value) }

## The index list is explicit so traversal and serialization never depend on
## map or hash iteration order.
all_indices : List(U64)
all_indices = List.fold(rows, [], |found, y|
    List.concat(found, List.map(columns, |x| y * board_width + x)))

targets_in : List(U64) -> List(U64)
targets_in = |cells| List.keep_if(all_indices, |index| cell_at(cells, index) == crystal)

all_lit : List(U64), List(U64) -> Bool
all_lit = |cells, lit| {
    target_cells = targets_in(cells)
    List.len(target_cells) > 0 and List.all(target_cells, |index| List.any(lit, |cell| cell == index))
}

refresh : Model -> Model
refresh = |model| {
    traced = trace_cells(model.cells, source_cell, east)
    { ..model, beams: traced.beams, lit: traced.lit, solved: all_lit(model.cells, traced.lit) }
}

lit_targets : Model -> List(U64)
lit_targets = |model| model.lit

rotate_tile : U64 -> U64
rotate_tile = |tile|
    if tile == mirror_slash { mirror_backslash }
    else if tile == mirror_backslash { mirror_slash }
    else if tile == splitter_right { splitter_left }
    else if tile == splitter_left { splitter_right }
    else { tile }

rotate_at : Model, U64 -> Model
rotate_at = |model, index| {
    if index >= cell_count {
        model
    } else {
        tile = cell_at(model.cells, index)
        rotated = rotate_tile(tile)
        if rotated == tile or model.tick == max_u64 {
            model
        } else {
            refresh({ ..model, cells: set_cell(model.cells, index, rotated), tick: model.tick + 1, hint: no_cell })
        }
    }
}

## Par is the number of flipped optics in the stage. Score pays 100 a lit
## crystal, plus a solved bonus that shrinks past par and per hint taken.
par : Model -> U64
par = |model| List.len(stage_for(model.seed).flips)

score : Model -> U64
score = |model| {
    lit_points = 100 * List.len(model.lit)
    over = if model.tick > par(model) { model.tick - par(model) } else { 0 }
    docked = 25 * over + 50 * model.hints
    bonus = if !model.solved { 0 } else if docked >= 500 { 0 } else { 500 - docked }
    lit_points + bonus
}

grade : Model -> Str
grade = |model|
    if !model.solved { "" }
    else if model.tick <= par(model) and model.hints == 0 { "S" }
    else if model.tick <= par(model) + 2 { "A" }
    else if model.tick <= par(model) + 5 { "B" }
    else { "C" }

## A hint names the first optic that differs from the stage's solution;
## it costs 50 points of solved bonus instead of leaving the player stuck.
take_hint : Model -> Model
take_hint = |model| {
    goal = stage_for(model.seed).goal
    wrong = List.keep_if(all_indices, |i| cell_at(model.cells, i) != cell_at(goal, i))
    match List.first(wrong) {
        Ok(i) => { ..model, hint: i, hints: model.hints + 1 }
        Err(_) => model
    }
}

update : Model, U64, Str -> Model
update = |model, _player, event| {
    if event == "reset" {
        init(model.seed)
    } else if event == "next" {
        init(if model.seed >= max_u64 - 1 { 0 } else { model.seed + 1 })
    } else if event == "hint" {
        take_hint(model)
    } else if event == "previous" {
        init(if model.seed == 0 { List.len(stages) - 1 } else { model.seed - 1 })
    } else {
        parts = Str.split_on(event, ":")
        command = List.get(parts, 0) ?? ""
        index_text = List.get(parts, 1) ?? ""
        index = parse_u64(index_text, no_cell)
        if command == "rotate" { rotate_at(model, index) } else { model }
    }
}

parse_u64 : Str, U64 -> U64
parse_u64 = |text, fallback| match U64.from_str(text) {
    Ok(value) => value
    Err(_) => fallback
}

snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "format", value: RocJson.String("mirror-lasers-v1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |tile| RocJson.Number(tile.to_str()))) },
    { key: "hint", value: RocJson.Number(model.hint.to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        format = RocJson.get_string_or(doc, "format", "")
        seed = number_field(doc, "seed", max_u64)
        tick = number_field(doc, "tick", max_u64)
        cells = array_numbers(RocJson.get_or_null(doc, "cells"))
        hint = number_field(doc, "hint", no_cell)
        hints = number_field(doc, "hints", 0)
        if format != "mirror-lasers-v1" or seed == max_u64 or tick == max_u64 or !valid_cells(cells) {
            init(0)
        } else {
            refresh({ seed: seed, cells: cells, tick: tick, beams: [], lit: [], solved: Bool.False, hint: if hint < cell_count { hint } else { no_cell }, hints: hints })
        }
    }
}

valid_cells : List(U64) -> Bool
valid_cells = |cells| {
    sources = List.len(List.keep_if(cells, |tile| tile == source))
    crystals = List.len(List.keep_if(cells, |tile| tile == crystal))
    List.len(cells) == cell_count and List.all(cells, |tile| tile <= splitter_left) and sources == 1 and crystals > 0
        and cell_at(cells, source_cell) == source
}

number_field : RocJson, Str, U64 -> U64
number_field = |doc, key, fallback| match RocJson.as_number(RocJson.get_or_null(doc, key)) {
    Ok(text) => parse_u64(text, fallback)
    Err(_) => fallback
}

array_numbers : RocJson -> List(U64)
array_numbers = |value| match RocJson.as_array(value) {
    Ok(items) => List.map(items, |item| match RocJson.as_number(item) {
        Ok(text) => parse_u64(text, no_cell)
        Err(_) => no_cell
    })
    Err(_) => []
}

encode : RocJson -> Str
encode = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
}

records : Model -> Str
records = |model| encode(RocJson.Object([
    { key: "stage", value: RocJson.Number((stage_number(model.seed) + 1).to_str()) },
    { key: "stage_count", value: RocJson.Number(List.len(stages).to_str()) },
    { key: "stage_name", value: RocJson.String(stage_for(model.seed).name) },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |tile| RocJson.Number(tile.to_str()))) },
    { key: "beams", value: RocJson.Array(List.map(model.beams, |index| RocJson.Number(index.to_str()))) },
    { key: "lit", value: RocJson.Array(List.map(model.lit, |index| RocJson.Number(index.to_str()))) },
    { key: "solved", value: RocJson.Bool(model.solved) },
    { key: "score", value: RocJson.Number(score(model).to_str()) },
    { key: "par", value: RocJson.Number(par(model).to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "snapshot", value: RocJson.String(snapshot(model)) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("mirror-lasers") },
        { key: "result_kind", value: RocJson.String("puzzle") },
        { key: "outcome", value: RocJson.String(if model.solved { "solved" } else { "in_progress" }) },
        { key: "summary", value: RocJson.String(if model.solved { "Every crystal is lit" } else { "Route the beam to every crystal" }) },
    ]) },
]))

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| {
    rows_text = List.map(rows, |y| Str.join_with(List.map(columns, |x| render_cell(model, y * board_width + x)), " "))
    status = if model.solved { "Solved — every crystal is lit · grade ${grade(model)}" } else { "Rotate a mirror with rotate:<cell>" }
    stage = stage_for(model.seed)
    crystals = List.len(targets_in(model.cells))
    hint_line = if model.hint < cell_count { "\nHint: rotate cell ${model.hint.to_str()} (row ${(model.hint / board_width + 1).to_str()}, column ${(model.hint % board_width + 1).to_str()})" } else { "" }
    "${stage.name} · ${(stage_number(model.seed) + 1).to_str()}/${List.len(stages).to_str()} · ${model.tick.to_str()} rotations · par ${par(model).to_str()} · crystals ${List.len(model.lit).to_str()}/${crystals.to_str()} · score ${score(model).to_str()} · ${status}\n${Str.join_with(rows_text, "\n")}${hint_line}\nControls: rotate:0-24 | previous | hint | reset | next\nLegend: S source  T unlit  * lit  / B mirrors  > < splitters  o beam"
}

render_cell : Model, U64 -> Str
render_cell = |model, index| {
    tile = cell_at(model.cells, index)
    if tile == source { "S" }
    else if tile == crystal { if List.any(model.lit, |lit| lit == index) { "*" } else { "T" } }
    else if tile == mirror_slash { "/" }
    else if tile == mirror_backslash { "B" }
    else if tile == splitter_right { ">" }
    else if tile == splitter_left { "<" }
    else if List.any(model.beams, |beam| beam == index) { "o" }
    else { "." }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Oracle: seed-zero lights only the splitter-side crystal until cell 2 is rotated.
expect lit_targets(init(0)) == [21]
expect {
    opened = update(init(0), 1, "rotate:2")
    opened.lit == [21, 4] and opened.solved
}
## Every opening in the sequence, including odd seeds, needs at least one
## real move. Exercise the same rotate command as the input adapters.
expect List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], |seed| {
    initial = init(seed)
    stage = stage_for(seed)
    finished = List.fold(stage.flips, initial, |m, i| update(m, 1, "rotate:${i.to_str()}"))
    next = update(finished, 1, "next")
    !initial.solved and finished.solved and finished.cells == stage.goal and
        finished.tick == List.len(stage.flips) and
        update(finished, 1, "reset") == initial and
        !next.solved and next.tick == 0 and next.cells != initial.cells and
        update(next, 1, "previous") == initial
})
expect update(init(0), 1, "previous") == init(List.len(stages) - 1)
expect update(init(max_u64 - 1), 1, "next") == init(0)
expect init(0).cells == init(List.len(stages)).cells
expect update(init(0), 1, "rotate:99") == init(0)
expect update(init(0), 1, "unrecognized") == init(0)
expect Str.contains(records(update(init(0), 1, "rotate:2")), "\"result_kind\":\"puzzle\"")

## Exact canonical JSON is the replay oracle; restore must retain subsequent play.
expect {
    script = ["rotate:2", "rotate:12", "rotate:11"]
    first = List.fold(script, init(0), |model, event| update(model, 1, event))
    second = List.fold(script, init(0), |model, event| update(model, 1, event))
    snapshot(first) == snapshot(second)
}
expect {
    checkpoint = update(init(0), 1, "rotate:2")
    restored = restore(snapshot(checkpoint))
    continued = update(restored, 1, "rotate:12")
    direct = update(checkpoint, 1, "rotate:12")
    restored == checkpoint and snapshot(continued) == snapshot(direct)
}

## Bounded seed sweep oracle: every generated level has one source, crystals,
## legal tiles, in-bounds lit cells, and a canonical restore.
expect List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |seed| {
    model = init(seed)
    traced = trace_cells(model.cells, source_cell, east)
    List.len(model.cells) == cell_count and valid_cells(model.cells) and
        traced.steps <= max_trace_steps and
        List.all(model.lit, |index| cell_at(model.cells, index) == crystal) and
        restore(snapshot(model)) == model
})
expect snapshot(restore(snapshot(init(max_u64)))) == snapshot(init(0))

## A closed four-mirror loop must terminate inside the fixed ray-state budget.
loop_cells = set_cell(set_cell(set_cell(set_cell(set_cell(
    List.repeat(empty, cell_count), 7, source), 8, mirror_backslash), 18, mirror_slash),
    16, mirror_backslash), 6, mirror_slash)
loop_trace = trace_cells(loop_cells, 7, east)
expect loop_trace.steps <= max_trace_steps

expect restore("not a snapshot") == init(0)

## Arcade scoring: par, live crystal points, hint cost, solved grade.
expect {
    fresh = init(0)
    hinted = update(fresh, 1, "hint")
    clean = update(fresh, 1, "rotate:2")
    assisted = update(hinted, 1, "rotate:2")
    par(fresh) == 1 and score(fresh) == 100 and hinted.hint == 2 and hinted.hints == 1
    and clean.solved and score(clean) == 700 and grade(clean) == "S"
    and assisted.solved and score(assisted) == 650 and assisted.hint == no_cell
    and restore(snapshot(hinted)) == hinted
    and Str.contains(view(hinted), "Hint: rotate cell 2")
}

## Oracle: controls and symbol legends match accepted commands and render cleanly without ANSI escapes.
expect {
    v = view(init(0))
    Str.contains(v, "Controls: rotate:0-24 | previous | hint | reset | next")
    and Str.contains(v, "Legend: S source  T unlit  * lit  / B mirrors  > < splitters  o beam")
    and Str.contains(v, "Rotate a mirror with rotate:<cell>")
    and !Str.contains(v, "\u(001b)")
}

## Oracle: invalid/out-of-range commands leave state unchanged; reset after hint/moves matches init.
expect {
    fresh = init(3)
    dirty = update(update(fresh, 1, "hint"), 1, "rotate:11")
    update(fresh, 1, "rotate:abc") == fresh
    and update(fresh, 1, "rotate:-1") == fresh
    and update(fresh, 1, "rotate:25") == fresh
    and update(fresh, 1, "help") == fresh
    and update(dirty, 1, "reset") == fresh
}
