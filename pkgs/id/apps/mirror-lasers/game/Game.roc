import lib.RocJson
import scene.Grid
import sim.DenseGrid
import primitives.Cohort

## A tile is an integer code so snapshots are compact and versionable.
## 0 empty, 1 source, 2 crystal, 3 slash, 4 backslash, 5/6 splitters.
Model : {
    difficulty : Str,
    seed : U64,
    cells : List(U64),
    tick : U64,
    beams : List(U64),
    lit : List(U64),
    solved : Bool,
    hint : U64,
    hints : U64,
    cursor : U64,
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
    refresh({ difficulty: "normal", seed: normalized_seed, cells: opening, tick: 0, beams: [], lit: [], solved: Bool.False, hint: no_cell, hints: 0, cursor: first_optic(opening) })
}

## The cursor starts on the first rotatable optic so Enter is useful at once
## and arrow-key play never begins on a dead cell.
first_optic : List(U64) -> U64
first_optic = |cells| List.first(List.keep_if(all_indices, |index| {
    tile = cell_at(cells, index)
    tile >= mirror_slash and tile <= splitter_left
})) ?? 0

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

## A solved or out-of-rotations board is locked: the result stands until
## reset, previous, or next. A successful rotation also parks the cursor on
## the optic that just turned, so Enter-based play stays where the action is.
rotate_at : Model, U64 -> Model
rotate_at = |model, index| {
    if index >= cell_count or model.solved or out_of_rotations(model) {
        model
    } else {
        tile = cell_at(model.cells, index)
        rotated = rotate_tile(tile)
        if rotated == tile or model.tick == max_u64 {
            model
        } else {
            refresh({ ..model, cells: set_cell(model.cells, index, rotated), tick: model.tick + 1, hint: no_cell, cursor: index })
        }
    }
}

## Par is the number of flipped optics in the stage. Score pays 100 a lit
## crystal, plus a solved bonus that shrinks past par and per hint taken.
par : Model -> U64
par = |model| List.len(stage_for(model.seed).flips)

## The rotation budget is the lose condition: par plus an allowance that
## tightens as the stages advance, so later boards punish wandering sooner.
## Losing is derived from tick and solved, never stored, so snapshots and
## legacy restores need no extra field to reproduce it.
rotation_budget : Model -> U64
rotation_budget = |model| {
    allowance = if stage_number(model.seed) < 4 { 8 } else if stage_number(model.seed) < 8 { 6 } else { 5 }
    par(model) + allowance
}

rotations_left : Model -> U64
rotations_left = |model| if rotation_budget(model) > model.tick { rotation_budget(model) - model.tick } else { 0 }

out_of_rotations : Model -> Bool
out_of_rotations = |model| !model.solved and model.tick >= rotation_budget(model)

score : Model -> U64
score = |model| {
    lit_points = 100 * List.len(model.lit)
    over = if model.tick > par(model) { model.tick - par(model) } else { 0 }
    ## Cap both dock terms: the bonus already floors at zero past 500, and
    ## capping keeps a restored huge tick or hint count from overflowing.
    over_capped = if over > 20 { 20 } else { over }
    hints_capped = if model.hints > 10 { 10 } else { model.hints }
    docked = 25 * over_capped + 50 * hints_capped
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

## A hint names the first optic that differs from the stage's solution and
## parks the cursor on it, so Enter acts on the hint immediately. It costs
## 50 points of solved bonus instead of leaving the player stuck. Pressing
## Hint again while one is already shown is free, and a finished board
## (solved or out of rotations) takes no hints at all.
take_hint : Model -> Model
take_hint = |model| {
    if model.solved or out_of_rotations(model) or model.hint < cell_count or model.hints == max_u64 {
        model
    } else {
        goal = stage_for(model.seed).goal
        wrong = List.keep_if(all_indices, |i| cell_at(model.cells, i) != cell_at(goal, i))
        match List.first(wrong) {
            Ok(i) => { ..model, hint: i, hints: model.hints + 1, cursor: i }
            Err(_) => model
        }
    }
}

## Word, capital, and arrow aliases from the on-screen button row and
## keyboards canonicalise to the existing tape tokens, so a replay recorded
## with "Next", "↑", or "ENTER" lands on exactly the same state (and
## snapshot) as one recorded with the canonical tokens.
canonical_event : Str -> Str
canonical_event = |event|
    if event == "up" or event == "Up" or event == "UP" or event == "↑" { "up" }
    else if event == "down" or event == "Down" or event == "DOWN" or event == "↓" { "down" }
    else if event == "left" or event == "Left" or event == "LEFT" or event == "←" { "left" }
    else if event == "right" or event == "Right" or event == "RIGHT" or event == "→" { "right" }
    else if event == "enter" or event == "Enter" or event == "ENTER" or event == "return" or event == "Return" or event == "space" or event == "Space" or event == " " { "enter" }
    else if event == "hint" or event == "Hint" or event == "HINT" { "hint" }
    else if event == "reset" or event == "Reset" or event == "RESET" or event == "restart" or event == "Restart" or event == "RESTART" { "reset" }
    else if event == "next" or event == "Next" or event == "NEXT" { "next" }
    else if event == "previous" or event == "Previous" or event == "PREVIOUS" or event == "prev" or event == "Prev" { "previous" }
    else { event }

## Arrow movement clamps at the board edge instead of wrapping, and a
## finished board ignores the cursor as firmly as it ignores rotations.
move_cursor : Model, U64 -> Model
move_cursor = |model, direction| {
    if model.solved or out_of_rotations(model) or model.cursor >= cell_count {
        model
    } else {
        moved =
            if direction == north { if model.cursor >= board_width { model.cursor - board_width } else { model.cursor } }
            else if direction == south { if model.cursor + board_width < cell_count { model.cursor + board_width } else { model.cursor } }
            else if direction == west { if model.cursor % board_width > 0 { model.cursor - 1 } else { model.cursor } }
            else { if model.cursor % board_width < board_width - 1 { model.cursor + 1 } else { model.cursor } }
        { ..model, cursor: moved }
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw_event| {
    event = canonical_event(raw_event)
    if event == "reset" {
        init(model.seed)
    } else if event == "next" {
        init(if model.seed >= max_u64 - 1 { 0 } else { model.seed + 1 })
    } else if event == "hint" {
        take_hint(model)
    } else if event == "previous" {
        init(if model.seed == 0 { List.len(stages) - 1 } else { model.seed - 1 })
    } else if event == "up" {
        move_cursor(model, north)
    } else if event == "down" {
        move_cursor(model, south)
    } else if event == "left" {
        move_cursor(model, west)
    } else if event == "right" {
        move_cursor(model, east)
    } else if event == "enter" {
        rotate_at(model, model.cursor)
    } else {
        parts = Str.split_on(event, ":")
        command = List.get(parts, 0) ?? ""
        index_text = List.get(parts, 1) ?? ""
        index = parse_u64(index_text, no_cell)
        if List.any(["rotate", "Rotate", "ROTATE", "turn", "Turn", "flip", "Flip"], |name| name == command) { rotate_at(model, index) } else { model }
    }
}

parse_u64 : Str, U64 -> U64
parse_u64 = |text, fallback| match U64.from_str(text) {
    Ok(value) => value
    Err(_) => fallback
}

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| encode(RocJson.Object([
    { key: "format", value: RocJson.String("mirror-lasers-v1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |tile| RocJson.Number(tile.to_str()))) },
    { key: "hint", value: RocJson.Number(model.hint.to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "cursor", value: RocJson.Number(model.cursor.to_str()) },
]))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        format = RocJson.get_string_or(doc, "format", "")
        seed = number_field(doc, "seed", max_u64)
        tick = number_field(doc, "tick", max_u64)
        cells = array_numbers(RocJson.get_or_null(doc, "cells"))
        hint = number_field(doc, "hint", no_cell)
        hints = number_field(doc, "hints", 0)
        ## Cursor is additive: a legacy snapshot without it restores with
        ## the cursor on the first optic, exactly where init would put it.
        cursor = number_field(doc, "cursor", no_cell)
        if format != "mirror-lasers-v1" or seed == max_u64 or tick == max_u64 or !valid_cells(cells) {
            init(0)
        } else {
            refresh({ difficulty: "normal", seed: seed, cells: cells, tick: tick, beams: [], lit: [], solved: Bool.False, hint: if hint < cell_count { hint } else { no_cell }, hints: hints, cursor: if cursor < cell_count { cursor } else { first_optic(cells) } })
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
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| encode(RocJson.Object([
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
    { key: "budget", value: RocJson.Number(rotation_budget(model).to_str()) },
    { key: "rotations_left", value: RocJson.Number(rotations_left(model).to_str()) },
    { key: "lost", value: RocJson.Bool(out_of_rotations(model)) },
    { key: "cursor", value: RocJson.Number(model.cursor.to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "snapshot", value: RocJson.String(snapshot(model)) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("mirror-lasers") },
        { key: "result_kind", value: RocJson.String("puzzle") },
        { key: "outcome", value: RocJson.String(if model.solved { "solved" } else if out_of_rotations(model) { "lost" } else { "in_progress" }) },
        { key: "summary", value: RocJson.String(if model.solved { "Every crystal is lit" } else if out_of_rotations(model) { "Out of rotations with crystals still dark" } else { "Route the beam to every crystal" }) },
    ]) },
]))

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| {
    rows_text = List.map(rows, |y| Str.join_with(List.map(columns, |x| render_cell(model, y * board_width + x)), " "))
    stage = stage_for(model.seed)
    crystals = List.len(targets_in(model.cells))
    dark = if crystals > List.len(model.lit) { crystals - List.len(model.lit) } else { 0 }
    left = rotations_left(model)
    status =
        if model.solved { "Solved — every crystal is lit · grade ${grade(model)} · Next for the following stage" }
        else if out_of_rotations(model) { "Lost — out of rotations with ${dark.to_str()} crystal(s) still dark · Reset to retry this stage or Next to skip it" }
        else if left <= 2 { "Goal: light every crystal (${dark.to_str()} still dark) · Warning: only ${left.to_str()} rotation(s) left before this stage is lost" }
        else { "Goal: light every crystal (${dark.to_str()} still dark) · ${left.to_str()} rotations left" }
    cursor_tile = cell_at(model.cells, model.cursor)
    cursor_action = if cursor_tile >= mirror_slash and cursor_tile <= splitter_left { "Enter rotates it" } else { "move onto a mirror or splitter, then Enter" }
    cursor_line = "Cursor: cell ${model.cursor.to_str()} (row ${(model.cursor / board_width + 1).to_str()}, column ${(model.cursor % board_width + 1).to_str()}) · ${cursor_action}"
    hint_line = if model.hint < cell_count { "\nHint: rotate cell ${model.hint.to_str()} (row ${(model.hint / board_width + 1).to_str()}, column ${(model.hint % board_width + 1).to_str()})" } else { "" }
    "${stage.name} · ${(stage_number(model.seed) + 1).to_str()}/${List.len(stages).to_str()} · rotations ${model.tick.to_str()}/${rotation_budget(model).to_str()} · par ${par(model).to_str()} · crystals ${List.len(model.lit).to_str()}/${crystals.to_str()} · score ${score(model).to_str()}\n${status}\n${Str.join_with(rows_text, "\n")}\n${cursor_line}${hint_line}\n[Up] [Down] [Left] [Right] [Enter] [Hint] [Previous] [Reset] [Next]\nControls: rotate:0-24 | up/down/left/right | enter | previous | hint | reset | next\nLegend: S source  T unlit  * lit  / B mirrors  > < splitters  o beam  (x) cursor"
}

render_cell : Model, U64 -> Str
render_cell = |model, index| {
    tile = cell_at(model.cells, index)
    glyph =
        if tile == source { "S" }
        else if tile == crystal { if List.any(model.lit, |lit| lit == index) { "*" } else { "T" } }
        else if tile == mirror_slash { "/" }
        else if tile == mirror_backslash { "B" }
        else if tile == splitter_right { ">" }
        else if tile == splitter_left { "<" }
        else if List.any(model.beams, |beam| beam == index) { "o" }
        else { "." }
    if index == model.cursor { "(${glyph})" } else { glyph }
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

## Oracle: controls, button row, goal, and symbol legends match accepted
## commands and render cleanly without ANSI escapes.
expect {
    v = view(init(0))
    Str.contains(v, "[Up] [Down] [Left] [Right] [Enter] [Hint] [Previous] [Reset] [Next]")
    and Str.contains(v, "Controls: rotate:0-24 | up/down/left/right | enter | previous | hint | reset | next")
    and Str.contains(v, "Legend: S source  T unlit  * lit  / B mirrors  > < splitters  o beam  (x) cursor")
    and Str.contains(v, "Goal: light every crystal (1 still dark)")
    and Str.contains(v, "Cursor: cell 2")
    and !Str.contains(v, "\u(001b)")
}

## Button-row play to completion and on to the next stage: Twin Shores
## starts with the cursor on cell 3, so Down, Down, Enter turns cell 13,
## Left, Left, Enter turns cell 11, and Next deals stage three fresh.
expect {
    start = init(1)
    played = List.fold(["Down", "Down", "Enter", "Left", "Left", "Enter"], start, |m, event| update(m, 1, event))
    dealt = update(played, 1, "Next")
    start.cursor == 3 and played.solved and played.tick == 2
    and dealt == init(2) and !dealt.solved and dealt.tick == 0
    and update(dealt, 1, "Previous") == start
}

## Aliases canonicalise to the tape tokens: capitals, arrows, and word
## forms land on identical state and snapshots as the canonical events.
## A repeated Hint is free, and a solved board is locked against play.
expect {
    fresh = init(0)
    hinted = update(fresh, 1, "HINT")
    solved = update(fresh, 1, "Rotate:2")
    hinted == update(fresh, 1, "hint") and update(hinted, 1, "Hint") == hinted
    and snapshot(update(fresh, 1, "↓")) == snapshot(update(fresh, 1, "down"))
    and snapshot(update(fresh, 1, "ENTER")) == snapshot(solved)
    and solved.solved and update(solved, 1, "rotate:11") == solved
    and update(solved, 1, "hint") == solved and update(solved, 1, "Left") == solved
    and update(solved, 1, "Restart") == fresh
}

## The rotation budget is the lose condition: First Light allows par 1
## plus 8, warns with two rotations left, then locks the board unsolved
## until Reset retries the same stage or Next moves on (seed + 1).
expect {
    fresh = init(0)
    warned = List.fold(["rotate:11", "rotate:11", "rotate:11", "rotate:11", "rotate:11", "rotate:11", "rotate:11"], fresh, |m, event| update(m, 1, event))
    lost = List.fold(["rotate:11", "rotate:11"], warned, |m, event| update(m, 1, event))
    rotation_budget(fresh) == 9 and rotations_left(warned) == 2
    and Str.contains(view(warned), "Warning: only 2 rotation(s) left")
    and out_of_rotations(lost) and !lost.solved and lost.tick == 9
    and Str.contains(view(lost), "Lost — out of rotations")
    and Str.contains(records(lost), "\"outcome\":\"lost\"")
    and update(lost, 1, "rotate:2") == lost and update(lost, 1, "hint") == lost
    and update(lost, 1, "Enter") == lost and restore(snapshot(lost)) == lost
    and update(lost, 1, "Reset") == fresh and update(lost, 1, "Next") == init(1)
}

## Legacy snapshots carry no cursor field; restore parks the cursor on the
## first optic, matching init, and play continues from there.
expect {
    legacy = "{\"format\":\"mirror-lasers-v1\",\"seed\":0,\"tick\":0,\"cells\":[0,0,4,0,2,0,0,0,0,0,1,5,3,0,0,0,0,0,0,0,0,2,0,0,0],\"hint\":25,\"hints\":0}"
    restored = restore(legacy)
    restored == init(0) and update(restored, 1, "Enter").solved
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

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
