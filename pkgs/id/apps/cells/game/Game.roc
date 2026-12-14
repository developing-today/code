import lib.RocJson
import lib.Screen

# Cells: Conway's Game of Life (B3/S23 Moore-8 dead-exterior) on a 5x5 grid.
#
# Starts at generation 0 with the canonical glider:
#   [[1,0], [2,1], [0,2], [1,2], [2,2]]
# Exterior cells outside 0..4 are strictly dead (no toroidal wraparound).

Model : {
    cells : List(U8),
    generation : U64,
    outcome : Str,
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

grid_size : U64
grid_size = 5

grid_len : U64
grid_len = 25

empty_cells : List(U8)
empty_cells = List.repeat(0, grid_len)

glider_cells : List(U8)
glider_cells =
    List.fold(
        [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }],
        empty_cells,
        |acc, pt| set_cell(acc, pt.x, pt.y, 1),
    )

initial : Model
initial = {
    cells: glider_cells,
    generation: 0,
    outcome: "",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json(model, cmd)
            Err(_) => apply_text(model, ev)
        }
    }

apply_json : Model, RocJson -> Model
apply_json = |model, cmd| {
    kind = string_field(cmd, "kind")
    if kind == "Step" {
        step_model(model)
    } else if kind == "Clear" {
        { cells: empty_cells, generation: 0, outcome: "cleared" }
    } else if kind == "Reset" {
        { ..initial, outcome: "reset" }
    } else if kind == "SetLive" {
        match read_coords(cmd) {
            Ok(pt) => { ..model, cells: set_cell(model.cells, pt.x, pt.y, 1), outcome: "set" }
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if kind == "SetDead" {
        match read_coords(cmd) {
            Ok(pt) => { ..model, cells: set_cell(model.cells, pt.x, pt.y, 0), outcome: "set" }
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if kind == "Toggle" {
        match read_coords(cmd) {
            Ok(pt) => {
                cur = cell_at(model.cells, pt.x, pt.y)
                next_val = if cur == 1 { 0 } else { 1 }
                { ..model, cells: set_cell(model.cells, pt.x, pt.y, next_val), outcome: "toggled" }
            }

            Err(_) => { ..model, outcome: "refused" }
        }
    } else {
        { ..model, outcome: "refused" }
    }
}

apply_text : Model, Str -> Model
apply_text = |model, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "step" {
        step_model(model)
    } else if trimmed == "clear" {
        { cells: empty_cells, generation: 0, outcome: "cleared" }
    } else if trimmed == "reset" {
        { ..initial, outcome: "reset" }
    } else {
        { ..model, outcome: "refused" }
    }
}

read_coords : RocJson -> Try({ x : U64, y : U64 }, {})
read_coords = |cmd|
    match opt_i64_field(cmd, "x") {
        Err(_) => Err({})
        Ok(xi) =>
            match opt_i64_field(cmd, "y") {
                Err(_) => Err({})
                Ok(yi) =>
                    if xi >= 0 and xi < 5 and yi >= 0 and yi < 5 {
                        Ok({ x: xi.to_u64_wrap(), y: yi.to_u64_wrap() })
                    } else {
                        Err({})
                    }
            }
    }

step_model : Model -> Model
step_model = |model| {
    next_cells = List.map(indices_25, |idx| {
        x = idx % grid_size
        y = idx / grid_size
        alive = cell_at(model.cells, x, y) == 1
        neighbors = count_neighbors(model.cells, x, y)
        if neighbors == 3 or (neighbors == 2 and alive) { 1 } else { 0 }
    })
    {
        cells: next_cells,
        generation: model.generation + 1,
        outcome: "stepped",
    }
}

count_neighbors : List(U8), U64, U64 -> U64
count_neighbors = |cells, x, y| {
    xi = x.to_i64_wrap()
    yi = y.to_i64_wrap()
    offsets = [
        { dx: -1, dy: -1 },
        { dx: 0, dy: -1 },
        { dx: 1, dy: -1 },
        { dx: -1, dy: 0 },
        { dx: 1, dy: 0 },
        { dx: -1, dy: 1 },
        { dx: 0, dy: 1 },
        { dx: 1, dy: 1 },
    ]
    List.fold(offsets, 0, |acc, off| {
        nx = xi + off.dx
        ny = yi + off.dy
        if nx >= 0 and nx < 5 and ny >= 0 and ny < 5 {
            if cell_at(cells, nx.to_u64_wrap(), ny.to_u64_wrap()) == 1 { acc + 1 } else { acc }
        } else {
            acc
        }
    })
}

cell_at : List(U8), U64, U64 -> U8
cell_at = |cells, x, y|
    if x < grid_size and y < grid_size {
        match List.get(cells, y * grid_size + x) {
            Ok(v) => v
            Err(_) => 0
        }
    } else {
        0
    }

set_cell : List(U8), U64, U64, U8 -> List(U8)
set_cell = |cells, x, y, val|
    if x < grid_size and y < grid_size {
        match List.set(cells, y * grid_size + x, val) {
            Ok(updated) => updated
            Err(_) => cells
        }
    } else {
        cells
    }

indices_5 : List(U64)
indices_5 = [0, 1, 2, 3, 4]

indices_25 : List(U64)
indices_25 = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24]

live_coords : List(U8) -> List({ x : U64, y : U64 })
live_coords = |cells|
    List.fold(indices_25, [], |acc, idx| {
        x = idx % grid_size
        y = idx / grid_size
        if cell_at(cells, x, y) == 1 {
            List.append(acc, { x: x, y: y })
        } else {
            acc
        }
    })

cells_to_str : List(U8) -> Str
cells_to_str = |cells| {
    bytes = List.map(indices_25, |idx|
        match List.get(cells, idx) {
            Ok(v) => if v == 1 { 35 } else { 46 }
            Err(_) => 46
        })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => "........................."
    }
}

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    s0 = Screen.put_text(Screen.new(24, 8), 0, 0, "Cells / ${model.generation.to_str()}", plain)
    s1 = List.fold(indices_5, s0, |screen, y| {
        row = Str.join_with(List.map(indices_5, |x| if cell_at(model.cells, x, y) == 1 { "#" } else { "." }), "")
        Screen.put_text(screen, 0, y + 1, row, plain)
    })
    last = if model.outcome == "" { "ready" } else { model.outcome }
    s2 = Screen.put_text(s1, 0, 6, "step | clear | reset", plain)
    Screen.render_json(Screen.put_text(s2, 0, 7, "last=${last}", plain))
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    live = live_coords(model.cells)
    live_json = List.map(live, |pt| RocJson.Array([RocJson.Number(pt.x.to_str()), RocJson.Number(pt.y.to_str())]))
    encode_or_crash(
        RocJson.Object([
            { key: "generation", value: RocJson.Number(model.generation.to_str()) },
            { key: "live", value: RocJson.Array(live_json) },
            { key: "width", value: RocJson.Number(grid_size.to_str()) },
            { key: "height", value: RocJson.Number(grid_size.to_str()) },
            { key: "outcome", value: RocJson.String(model.outcome) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("cells") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("observer")]) },
                    { key: "score", value: RocJson.Number(model.generation.to_str()) },
                    { key: "outcome", value: RocJson.String("gen_${model.generation.to_str()}") },
                    { key: "summary", value: RocJson.String("Cells generation ${model.generation.to_str()} (${List.len(live).to_str()} live)") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "generation", value: RocJson.Number(model.generation.to_str()) },
        { key: "cells", value: RocJson.String(cells_to_str(model.cells)) },
        { key: "outcome", value: RocJson.String(model.outcome) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => initial
        Ok(doc) =>
            match opt_u64_field(doc, "v") {
                Err(_) => initial
                Ok(ver) =>
                    if ver != 1 {
                        initial
                    } else {
                        raw = string_field(doc, "cells")
                        bytes = Str.to_utf8(raw)
                        valid = List.len(bytes) == grid_len and List.all(bytes, |b| b == 35 or b == 46)
                        if !valid {
                            initial
                        } else {
                            gen = match opt_u64_field(doc, "generation") {
                                Ok(n) => n
                                Err(_) => 0
                            }
                            cells = List.map(bytes, |b| if b == 35 { 1 } else { 0 })
                            {
                                cells: cells,
                                generation: gen,
                                outcome: string_field(doc, "outcome"),
                            }
                        }
                    }
            }
    }

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "cells attempted to encode an invalid JSON value"
    }

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

opt_u64_field : RocJson, Str -> Try(U64, {})
opt_u64_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match U64.from_str(text) {
                        Ok(n) => Ok(n)
                        Err(_) => Err({})
                    }

                Err(_) => Err({})
            }

        Err(_) => Err({})
    }

opt_i64_field : RocJson, Str -> Try(I64, {})
opt_i64_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match I64.from_str(text) {
                        Ok(n) => Ok(n)
                        Err(_) => Err({})
                    }

                Err(_) => Err({})
            }

        Err(_) => Err({})
    }

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    match Str.from_utf8(trimmed) {
        Ok(s) => s
        Err(_) => ""
    }
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

# --- tests -----------------------------------------------------------------

g0 = init(1)
g1 = update(g0, 1, "{\"kind\":\"Step\",\"event\":\"s1\"}")
g2 = update(g1, 1, "{\"kind\":\"Step\",\"event\":\"s2\"}")
g3 = update(g2, 1, "{\"kind\":\"Step\",\"event\":\"s3\"}")
g4 = update(g3, 1, "{\"kind\":\"Step\",\"event\":\"s4\"}")

expect live_coords(g0.cells) == [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }]
expect live_coords(g1.cells) == [{ x: 0, y: 1 }, { x: 2, y: 1 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }]
expect live_coords(g2.cells) == [{ x: 2, y: 1 }, { x: 0, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g3.cells) == [{ x: 1, y: 1 }, { x: 2, y: 2 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g4.cells) == [{ x: 2, y: 1 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }, { x: 3, y: 3 }]
expect g4.generation == 4

# Dead-exterior right-edge blinker test
edge_blinker = update(
    update(
        update(
            update(
                update(init(1), 1, "{\"kind\":\"Clear\"}"),
                1,
                "{\"kind\":\"SetLive\",\"x\":4,\"y\":1}",
            ),
            1,
            "{\"kind\":\"SetLive\",\"x\":4,\"y\":2}",
        ),
        1,
        "{\"kind\":\"SetLive\",\"x\":4,\"y\":3}",
    ),
    1,
    "{\"kind\":\"Step\"}",
)

expect live_coords(edge_blinker.cells) == [{ x: 3, y: 2 }, { x: 4, y: 2 }]
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":5,\"y\":0}").outcome == "refused"
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":-1,\"y\":2}").outcome == "refused"
expect restore(snapshot(g2)) == g2
expect restore("<<<bad>>>") == initial

# Both public command shapes must witness the same simulation, not just the
# same display. Each boundary also has a numerical or lifecycle oracle.
same_checkpoint : Model, Model -> Bool
same_checkpoint = |text_state, structured_state|
    snapshot(text_state) == snapshot(structured_state) and
    records(text_state) == records(structured_state)

expect {
    start = init(1)
    text_step = update(start, 1, "\tstep\r\n")
    json_step = update(start, 1, "{\"kind\":\"Step\"}")
    text_clear = update(text_step, 1, "clear")
    json_clear = update(json_step, 1, "{\"kind\":\"Clear\"}")
    text_reset = update(text_clear, 1, "reset")
    json_reset = update(json_clear, 1, "{\"kind\":\"Reset\"}")
    text_after_reset = update(text_reset, 1, "step")
    json_after_reset = update(json_reset, 1, "{\"kind\":\"Step\"}")

    same_checkpoint(text_step, json_step) and
    text_step.generation == 1 and live_coords(text_step.cells) == live_coords(g1.cells) and
    same_checkpoint(text_clear, json_clear) and
    text_clear.generation == 0 and live_coords(text_clear.cells) == [] and text_clear.outcome == "cleared" and
    same_checkpoint(text_reset, json_reset) and
    text_reset.generation == 0 and live_coords(text_reset.cells) == live_coords(g0.cells) and text_reset.outcome == "reset" and
    same_checkpoint(text_after_reset, json_after_reset) and
    text_after_reset.generation == 1 and live_coords(text_after_reset.cells) == live_coords(g1.cells)
}
