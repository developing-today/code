import lib.RocJson
import lib.Screen
import graph.Graph
import graph.RunGraph
import live.Seed
import sim.SimSnapshot

# Cells: Interactive Cellular Automaton Lab (up to 38x16, 4 rules, 7 classic patterns).
#
# init(0) / init(1) starts on the canonical 5x5 dead-exterior B3/S23 glider:
#   [[1,0], [2,1], [0,2], [1,2], [2,2]]
# preserving exact Gen 0..4 coordinates, right-edge blinker behavior, and OOB refusal.
#
# Resize (5..38 x 5..16) / "lab" (24x16) / init(seed >= 2) unlocks toroidal wrap toggle,
# 4 rules (life, highlife, seeds, daynight), 7 pattern stamps (glider, lwss, pulsar,
# pentadecathlon, r-pentomino, acorn, gosper-gun), seeded soup, multi-step fast-forward,
# cursor editing, periodicity/extinction detection, Graph.plan pattern export, RunGraph,
# auto_saved persistence, and lossless v2 snapshots (accepting legacy v1 snapshots).

Pt : { x : U64, y : U64 }

Model : {
    cells : List(U8),
    width : U64,
    height : U64,
    generation : U64,
    seed : U64,
    toroidal : Bool,
    rule : Str,
    cursor_x : U64,
    cursor_y : U64,
    peak_population : U64,
    births : U64,
    deaths : U64,
    recent_hashes : List(Str),
    dynamics : Str,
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

min_grid : U64
min_grid = 5

max_width : U64
max_width = 38

max_height : U64
max_height = 16

lab_width : U64
lab_width = 24

lab_height : U64
lab_height = 16

max_hashes : U64
max_hashes = 16

empty_grid : U64, U64 -> List(U8)
empty_grid = |w, h| List.repeat(0, w * h)

glider_5x5 : List(U8)
glider_5x5 =
    List.fold(
        [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }],
        empty_grid(5, 5),
        |acc, pt| set_cell(acc, 5, 5, pt.x, pt.y, 1),
    )

initial_for : U64 -> Model
initial_for = |seed| {
    cells = glider_5x5
    h0 = grid_hash_hex(cells, 5, 5)
    {
        cells: cells,
        width: 5,
        height: 5,
        generation: 0,
        seed: seed,
        toroidal: Bool.False,
        rule: "life",
        cursor_x: 0,
        cursor_y: 0,
        peak_population: 5,
        births: 0,
        deaths: 0,
        recent_hashes: [h0],
        dynamics: "evolving",
        outcome: "",
    }
}

initial : Model
initial = initial_for(0)

init : U64 -> Model
init = |seed|
    if seed <= 1 {
        initial_for(seed)
    } else {
        make_soup(
            {
                ..initial_for(seed),
                width: lab_width,
                height: lab_height,
                cells: empty_grid(lab_width, lab_height),
                toroidal: Bool.True,
            },
            35,
            seed,
        )
    }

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
        cnt = clamp(opt_u64_field(cmd, "count") ?? 1, 1, 100)
        step_n(model, cnt)
    } else if kind == "Clear" {
        clear_model(model)
    } else if kind == "Reset" {
        { ..initial_for(model.seed), outcome: "reset" }
    } else if kind == "SetLive" {
        match read_coords(model, cmd) {
            Ok(pt) => edit_cell(model, pt.x, pt.y, 1, "set")
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if kind == "SetDead" {
        match read_coords(model, cmd) {
            Ok(pt) => edit_cell(model, pt.x, pt.y, 0, "set")
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if kind == "Toggle" {
        match read_coords(model, cmd) {
            Ok(pt) => {
                cur = cell_at(model.cells, model.width, model.height, pt.x, pt.y)
                edit_cell(model, pt.x, pt.y, if cur == 1 { 0 } else { 1 }, "toggled")
            }
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if kind == "Resize" {
        w = clamp(opt_u64_field(cmd, "width") ?? lab_width, min_grid, max_width)
        h = clamp(opt_u64_field(cmd, "height") ?? lab_height, min_grid, max_height)
        resize_model(model, w, h)
    } else if kind == "SetBoundary" {
        tor = match RocJson.as_bool(field(cmd, "toroidal")) {
            Ok(b) => b
            Err(_) => !model.toroidal
        }
        { ..model, toroidal: tor, outcome: if tor { "wrap-on" } else { "wrap-off" } }
    } else if kind == "SetRule" {
        set_rule(model, string_field(cmd, "rule"))
    } else if kind == "Stamp" {
        pat = string_field(cmd, "pattern")
        ox = opt_u64_field(cmd, "x") ?? 1
        oy = opt_u64_field(cmd, "y") ?? 1
        stamp_pattern(model, pat, ox, oy)
    } else if kind == "Soup" {
        dens = clamp(opt_u64_field(cmd, "density") ?? 35, 5, 90)
        s = opt_u64_field(cmd, "seed") ?? (if model.seed >= 2 { model.seed } else { 42 })
        make_soup(model, dens, s)
    } else {
        { ..model, outcome: "refused" }
    }
}

apply_text : Model, Str -> Model
apply_text = |model, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "step" {
        step_n(model, 1)
    } else if Str.starts_with(trimmed, "step ") {
        n_str = Str.drop_prefix(trimmed, "step ")
        match U64.from_str(n_str) {
            Ok(n) => step_n(model, clamp(n, 1, 100))
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if trimmed == "clear" {
        clear_model(model)
    } else if trimmed == "reset" {
        { ..initial_for(model.seed), outcome: "reset" }
    } else if trimmed == "lab" {
        resize_model(model, lab_width, lab_height)
    } else if Str.starts_with(trimmed, "resize ") {
        parts = split_two_u64(Str.drop_prefix(trimmed, "resize "))
        match parts {
            Ok(pair) => resize_model(model, clamp(pair.a, min_grid, max_width), clamp(pair.b, min_grid, max_height))
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if trimmed == "wrap on" {
        { ..model, toroidal: Bool.True, outcome: "wrap-on" }
    } else if trimmed == "wrap off" {
        { ..model, toroidal: Bool.False, outcome: "wrap-off" }
    } else if Str.starts_with(trimmed, "rule ") {
        set_rule(model, Str.drop_prefix(trimmed, "rule "))
    } else if Str.starts_with(trimmed, "stamp ") {
        stamp_pattern(model, Str.drop_prefix(trimmed, "stamp "), 1, 1)
    } else if trimmed == "soup" {
        make_soup(model, 35, if model.seed >= 2 { model.seed } else { 42 })
    } else if Str.starts_with(trimmed, "soup ") {
        d_str = Str.drop_prefix(trimmed, "soup ")
        match U64.from_str(d_str) {
            Ok(d) => make_soup(model, clamp(d, 5, 90), if model.seed >= 2 { model.seed } else { 42 })
            Err(_) => { ..model, outcome: "refused" }
        }
    } else if trimmed == "h" or ev == "\u(001b)[D" {
        { ..model, cursor_x: if model.cursor_x > 0 { model.cursor_x - 1 } else { 0 }, outcome: "cursor" }
    } else if trimmed == "l" or ev == "\u(001b)[C" {
        { ..model, cursor_x: if model.cursor_x + 1 < model.width { model.cursor_x + 1 } else { model.width - 1 }, outcome: "cursor" }
    } else if trimmed == "k" or ev == "\u(001b)[A" {
        { ..model, cursor_y: if model.cursor_y > 0 { model.cursor_y - 1 } else { 0 }, outcome: "cursor" }
    } else if trimmed == "j" or ev == "\u(001b)[B" {
        { ..model, cursor_y: if model.cursor_y + 1 < model.height { model.cursor_y + 1 } else { model.height - 1 }, outcome: "cursor" }
    } else if ev == " " {
        cur = cell_at(model.cells, model.width, model.height, model.cursor_x, model.cursor_y)
        edit_cell(model, model.cursor_x, model.cursor_y, if cur == 1 { 0 } else { 1 }, "toggled")
    } else {
        { ..model, outcome: "refused" }
    }
}

clear_model : Model -> Model
clear_model = |model| {
    cells = empty_grid(model.width, model.height)
    {
        ..model,
        cells: cells,
        generation: 0,
        peak_population: 0,
        births: 0,
        deaths: 0,
        recent_hashes: [grid_hash_hex(cells, model.width, model.height)],
        dynamics: "extinct",
        outcome: "cleared",
    }
}

edit_cell : Model, U64, U64, U8, Str -> Model
edit_cell = |model, x, y, val, out| {
    next_cells = set_cell(model.cells, model.width, model.height, x, y, val)
    pop = count_live(next_cells)
    {
        ..model,
        cells: next_cells,
        peak_population: if pop > model.peak_population { pop } else { model.peak_population },
        recent_hashes: [grid_hash_hex(next_cells, model.width, model.height)],
        dynamics: if pop == 0 { "extinct" } else { "evolving" },
        outcome: out,
    }
}

resize_model : Model, U64, U64 -> Model
resize_model = |model, new_w, new_h| {
    fresh = empty_grid(new_w, new_h)
    copied = List.fold(range_u64(0, if model.height < new_h { model.height } else { new_h }), fresh, |acc_y, y|
        List.fold(range_u64(0, if model.width < new_w { model.width } else { new_w }), acc_y, |acc_x, x| {
            v = cell_at(model.cells, model.width, model.height, x, y)
            if v == 1 { set_cell(acc_x, new_w, new_h, x, y, 1) } else { acc_x }
        }))
    pop = count_live(copied)
    {
        ..model,
        cells: copied,
        width: new_w,
        height: new_h,
        cursor_x: clamp(model.cursor_x, 0, new_w - 1),
        cursor_y: clamp(model.cursor_y, 0, new_h - 1),
        peak_population: if pop > model.peak_population { pop } else { model.peak_population },
        recent_hashes: [grid_hash_hex(copied, new_w, new_h)],
        dynamics: if pop == 0 { "extinct" } else { "evolving" },
        outcome: "resized-${new_w.to_str()}x${new_h.to_str()}",
    }
}

set_rule : Model, Str -> Model
set_rule = |model, rule|
    if rule == "life" or rule == "highlife" or rule == "seeds" or rule == "daynight" {
        { ..model, rule: rule, outcome: "rule-${rule}" }
    } else {
        { ..model, outcome: "refused" }
    }

make_soup : Model, U64, U64 -> Model
make_soup = |model, density, seed| {
    rng0 = Seed.from_u64(SimSnapshot.mix_seed(seed, model.width * 31 + model.height * 17 + density))
    res = List.fold(range_u64(0, model.width * model.height), { rng: rng0, cells: [] }, |acc, _i| {
        draw = match Seed.bounded(acc.rng, 100) {
            Ok(d) => d
            Err(_) => { seed: acc.rng, value: 99 }
        }
        bit = if draw.value < density { 1 } else { 0 }
        { rng: draw.seed, cells: List.append(acc.cells, bit) }
    })
    pop = count_live(res.cells)
    {
        ..model,
        cells: res.cells,
        seed: seed,
        generation: 0,
        peak_population: pop,
        births: 0,
        deaths: 0,
        recent_hashes: [grid_hash_hex(res.cells, model.width, model.height)],
        dynamics: if pop == 0 { "extinct" } else { "evolving" },
        outcome: "soup-${density.to_str()}",
    }
}

# --- 7 Classic Curated Patterns --------------------------------------------

pattern_spec : Str -> Try({ min_w : U64, min_h : U64, pts : List(Pt) }, {})
pattern_spec = |name|
    if name == "glider" {
        Ok({ min_w: 5, min_h: 5, pts: [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }] })
    } else if name == "lwss" {
        Ok({
            min_w: 10,
            min_h: 8,
            pts: [
                { x: 1, y: 0 }, { x: 4, y: 0 },
                { x: 0, y: 1 },
                { x: 0, y: 2 }, { x: 4, y: 2 },
                { x: 0, y: 3 }, { x: 1, y: 3 }, { x: 2, y: 3 }, { x: 3, y: 3 },
            ],
        })
    } else if name == "r-pentomino" {
        Ok({ min_w: 12, min_h: 12, pts: [{ x: 1, y: 0 }, { x: 2, y: 0 }, { x: 0, y: 1 }, { x: 1, y: 1 }, { x: 1, y: 2 }] })
    } else if name == "acorn" {
        Ok({
            min_w: 16,
            min_h: 12,
            pts: [{ x: 1, y: 0 }, { x: 3, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 4, y: 2 }, { x: 5, y: 2 }, { x: 6, y: 2 }],
        })
    } else if name == "pentadecathlon" {
        Ok({
            min_w: 16,
            min_h: 10,
            pts: [
                { x: 2, y: 0 }, { x: 7, y: 0 },
                { x: 0, y: 1 }, { x: 1, y: 1 }, { x: 3, y: 1 }, { x: 4, y: 1 }, { x: 5, y: 1 }, { x: 6, y: 1 }, { x: 8, y: 1 }, { x: 9, y: 1 },
                { x: 2, y: 2 }, { x: 7, y: 2 },
            ],
        })
    } else if name == "pulsar" {
        Ok({
            min_w: 17,
            min_h: 15,
            pts: pulsar_points,
        })
    } else if name == "gosper-gun" {
        Ok({
            min_w: 38,
            min_h: 14,
            pts: [
                # Left square
                { x: 0, y: 4 }, { x: 0, y: 5 }, { x: 1, y: 4 }, { x: 1, y: 5 },
                # Left emitter
                { x: 10, y: 4 }, { x: 10, y: 5 }, { x: 10, y: 6 },
                { x: 11, y: 3 }, { x: 11, y: 7 },
                { x: 12, y: 2 }, { x: 12, y: 8 },
                { x: 13, y: 2 }, { x: 13, y: 8 },
                { x: 14, y: 5 },
                { x: 15, y: 3 }, { x: 15, y: 7 },
                { x: 16, y: 4 }, { x: 16, y: 5 }, { x: 16, y: 6 },
                { x: 17, y: 5 },
                # Right emitter
                { x: 20, y: 2 }, { x: 20, y: 3 }, { x: 20, y: 4 },
                { x: 21, y: 2 }, { x: 21, y: 3 }, { x: 21, y: 4 },
                { x: 22, y: 1 }, { x: 22, y: 5 },
                { x: 24, y: 0 }, { x: 24, y: 1 }, { x: 24, y: 5 }, { x: 24, y: 6 },
                # Right square
                { x: 34, y: 2 }, { x: 34, y: 3 }, { x: 35, y: 2 }, { x: 35, y: 3 },
            ],
        })
    } else {
        Err({})
    }

pulsar_points : List(Pt)
pulsar_points = {
    q = [
        { x: 2, y: 0 }, { x: 3, y: 0 }, { x: 4, y: 0 },
        { x: 0, y: 2 }, { x: 0, y: 3 }, { x: 0, y: 4 },
        { x: 5, y: 2 }, { x: 5, y: 3 }, { x: 5, y: 4 },
        { x: 2, y: 5 }, { x: 3, y: 5 }, { x: 4, y: 5 },
    ]
    List.fold(q, [], |acc, p|
        List.concat(acc, [
            { x: p.x, y: p.y },
            { x: 12 - p.x, y: p.y },
            { x: p.x, y: 12 - p.y },
            { x: 12 - p.x, y: 12 - p.y },
        ]))
}

stamp_pattern : Model, Str, U64, U64 -> Model
stamp_pattern = |model, name, ox, oy|
    match pattern_spec(name) {
        Err(_) => { ..model, outcome: "refused" }
        Ok(spec) => {
            w = if model.width < spec.min_w { spec.min_w } else { model.width }
            h = if model.height < spec.min_h { spec.min_h } else { model.height }
            base = empty_grid(w, h)
            placed = List.fold(spec.pts, base, |acc, pt| {
                px = ox + pt.x
                py = oy + pt.y
                if px < w and py < h { set_cell(acc, w, h, px, py, 1) } else { acc }
            })
            pop = count_live(placed)
            {
                ..model,
                cells: placed,
                width: w,
                height: h,
                generation: 0,
                peak_population: pop,
                births: 0,
                deaths: 0,
                recent_hashes: [grid_hash_hex(placed, w, h)],
                dynamics: "evolving",
                outcome: "stamped-${name}",
            }
        }
    }

# --- Simulation Step & Periodicity Detector --------------------------------

read_coords : Model, RocJson -> Try(Pt, {})
read_coords = |model, cmd|
    match opt_i64_field(cmd, "x") {
        Err(_) => Err({})
        Ok(xi) =>
            match opt_i64_field(cmd, "y") {
                Err(_) => Err({})
                Ok(yi) =>
                    if xi >= 0 and xi < model.width.to_i64_wrap() and yi >= 0 and yi < model.height.to_i64_wrap() {
                        Ok({ x: xi.to_u64_wrap(), y: yi.to_u64_wrap() })
                    } else {
                        Err({})
                    }
            }
    }

step_n : Model, U64 -> Model
step_n = |model, count|
    if count == 0 {
        model
    } else {
        step_n(step_once(model), count - 1)
    }

step_once : Model -> Model
step_once = |model| {
    total = model.width * model.height
    res = List.fold(range_u64(0, total), { cells: [], b: 0, d: 0 }, |acc, idx| {
        x = idx % model.width
        y = idx // model.width
        alive = cell_at(model.cells, model.width, model.height, x, y) == 1
        n = count_neighbors(model, x, y)
        next_alive = rule_next(model.rule, alive, n)
        bit = if next_alive { 1 } else { 0 }
        {
            cells: List.append(acc.cells, bit),
            b: acc.b + (if !alive and next_alive { 1 } else { 0 }),
            d: acc.d + (if alive and !next_alive { 1 } else { 0 }),
        }
    })
    pop = count_live(res.cells)
    h_hex = grid_hash_hex(res.cells, model.width, model.height)
    dyn = detect_dynamics(pop, h_hex, model.recent_hashes)
    next_hashes = push_hash(model.recent_hashes, h_hex)
    {
        ..model,
        cells: res.cells,
        generation: model.generation + 1,
        peak_population: if pop > model.peak_population { pop } else { model.peak_population },
        births: model.births + res.b,
        deaths: model.deaths + res.d,
        recent_hashes: next_hashes,
        dynamics: dyn,
        outcome: "stepped",
    }
}

rule_next : Str, Bool, U64 -> Bool
rule_next = |rule, alive, n|
    if rule == "highlife" {
        if alive { n == 2 or n == 3 } else { n == 3 or n == 6 }
    } else if rule == "seeds" {
        !alive and n == 2
    } else if rule == "daynight" {
        if alive { n == 3 or n == 4 or n == 6 or n == 7 or n == 8 } else { n == 3 or n == 6 or n == 7 or n == 8 }
    } else {
        n == 3 or (n == 2 and alive)
    }

detect_dynamics : U64, Str, List(Str) -> Str
detect_dynamics = |pop, current_hash, history|
    if pop == 0 {
        "extinct"
    } else {
        len = List.len(history)
        found = find_period(history, current_hash, len, 0)
        if found == 0 {
            "evolving"
        } else if found == 1 {
            "still-life"
        } else {
            "oscillator-p${found.to_str()}"
        }
    }

find_period : List(Str), Str, U64, U64 -> U64
find_period = |history, needle, len, idx|
    if idx >= len {
        0
    } else {
        # Search backwards from end of history so we find shortest period
        pos = len - 1 - idx
        match List.get(history, pos) {
            Ok(h) => if h == needle { idx + 1 } else { find_period(history, needle, len, idx + 1) }
            Err(_) => 0
        }
    }

push_hash : List(Str), Str -> List(Str)
push_hash = |history, h| {
    appended = List.append(history, h)
    if List.len(appended) > max_hashes {
        List.drop_first(appended, List.len(appended) - max_hashes)
    } else {
        appended
    }
}

count_neighbors : Model, U64, U64 -> U64
count_neighbors = |model, x, y| {
    xi = x.to_i64_wrap()
    yi = y.to_i64_wrap()
    wi = model.width.to_i64_wrap()
    hi = model.height.to_i64_wrap()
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
        if model.toroidal {
            wx = ((nx + wi) % wi).to_u64_wrap()
            wy = ((ny + hi) % hi).to_u64_wrap()
            if cell_at(model.cells, model.width, model.height, wx, wy) == 1 { acc + 1 } else { acc }
        } else if nx >= 0 and nx < wi and ny >= 0 and ny < hi {
            if cell_at(model.cells, model.width, model.height, nx.to_u64_wrap(), ny.to_u64_wrap()) == 1 { acc + 1 } else { acc }
        } else {
            acc
        }
    })
}

cell_at : List(U8), U64, U64, U64, U64 -> U8
cell_at = |cells, w, h, x, y|
    if x < w and y < h {
        match List.get(cells, y * w + x) {
            Ok(v) => v
            Err(_) => 0
        }
    } else {
        0
    }

set_cell : List(U8), U64, U64, U64, U64, U8 -> List(U8)
set_cell = |cells, w, h, x, y, val|
    if x < w and y < h {
        match List.set(cells, y * w + x, val) {
            Ok(updated) => updated
            Err(_) => cells
        }
    } else {
        cells
    }

count_live : List(U8) -> U64
count_live = |cells| List.fold(cells, 0, |acc, b| if b == 1 { acc + 1 } else { acc })

live_coords : Model -> List(Pt)
live_coords = |model|
    List.fold(range_u64(0, model.width * model.height), [], |acc, idx| {
        x = idx % model.width
        y = idx // model.width
        if cell_at(model.cells, model.width, model.height, x, y) == 1 {
            List.append(acc, { x: x, y: y })
        } else {
            acc
        }
    })

cells_to_str : List(U8), U64, U64 -> Str
cells_to_str = |cells, w, h| {
    bytes = List.map(range_u64(0, w * h), |idx|
        match List.get(cells, idx) {
            Ok(v) => if v == 1 { 35 } else { 46 }
            Err(_) => 46
        })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

grid_hash_hex : List(U8), U64, U64 -> Str
grid_hash_hex = |cells, w, h| {
    h0 = SimSnapshot.fnv1a64(cells)
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([h0, w, h]))
}

# --- View ------------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    scr_w = if model.width + 2 < 28 { 28 } else { model.width + 2 }
    scr_h = model.height + 4
    wrap_lbl = if model.toroidal { "wrap" } else { "dead" }
    header = "Cells g${model.generation.to_str()} ${model.rule}/${wrap_lbl} ${model.dynamics}"
    s0 = Screen.put_text(Screen.new(scr_w, scr_h), 0, 0, header, plain)
    s1 = List.fold(range_u64(0, model.height), s0, |screen, y| {
        row = Str.join_with(List.map(range_u64(0, model.width), |x| {
            alive = cell_at(model.cells, model.width, model.height, x, y) == 1
            if alive { "#" } else { "." }
        }), "")
        Screen.put_text(screen, 0, y + 1, row, plain)
    })
    last = if model.outcome == "" { "ready" } else { model.outcome }
    s2 = Screen.put_text(s1, 0, model.height + 1, "pop=${count_live(model.cells).to_str()} pk=${model.peak_population.to_str()} b=${model.births.to_str()} d=${model.deaths.to_str()}", plain)
    Screen.render_json(Screen.put_text(s2, 0, model.height + 2, "last=${last}", plain))
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, RunGraph & Pattern Graph Export ------------------------------

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    h_hex = grid_hash_hex(model.cells, model.width, model.height)
    run_id = "cells-s${model.seed.to_str()}-g${model.generation.to_str()}"
    if model.generation > 0 and model.dynamics != "evolving" {
        ops = [
            Document(
                "id.cells-pattern/v1:${h_hex}",
                "{\"schema\":\"id.cells-pattern/v1\",\"width\":${model.width.to_str()},\"height\":${model.height.to_str()},\"rule\":\"${model.rule}\",\"toroidal\":${if model.toroidal { "true" } else { "false" }},\"dynamics\":\"${model.dynamics}\",\"generation\":${model.generation.to_str()},\"cells\":\"${cells_to_str(model.cells, model.width, model.height)}\"}",
            ),
            TextProperty("$0", "schema", "id.cells-pattern/v1"),
            TextProperty("$0", "app_id", "cells"),
            TextProperty("$0", "rule", model.rule),
            TextProperty("$0", "dynamics", model.dynamics),
            IntProperty("$0", "generation", U64.to_i64_wrap(model.generation)),
        ]
        match Graph.plan(ops) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "cells",
            build_sha256: "cells-v2",
            seed: model.seed,
            cohort: model.rule,
            offline: Bool.True,
            started_at: model.generation,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |model| {
    live = live_coords(model)
    live_json = List.map(live, |pt| RocJson.Array([RocJson.Number(pt.x.to_str()), RocJson.Number(pt.y.to_str())]))
    pop = List.len(live)
    milestone = model.dynamics != "evolving" or (model.generation > 0 and model.generation % 10 == 0)
    encode_or_crash(
        RocJson.Object([
            { key: "generation", value: RocJson.Number(model.generation.to_str()) },
            { key: "live", value: RocJson.Array(live_json) },
            { key: "width", value: RocJson.Number(model.width.to_str()) },
            { key: "height", value: RocJson.Number(model.height.to_str()) },
            { key: "outcome", value: RocJson.String(model.outcome) },
            { key: "run_schema", value: RocJson.String("id.run/v1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "toroidal", value: RocJson.Bool(model.toroidal) },
            { key: "rule", value: RocJson.String(model.rule) },
            { key: "population", value: RocJson.Number(pop.to_str()) },
            { key: "peak_population", value: RocJson.Number(model.peak_population.to_str()) },
            { key: "births", value: RocJson.Number(model.births.to_str()) },
            { key: "deaths", value: RocJson.Number(model.deaths.to_str()) },
            { key: "dynamics", value: RocJson.String(model.dynamics) },
            { key: "persistence_hint", value: RocJson.String("auto_saved") },
            { key: "autosave_milestone", value: RocJson.Bool(milestone) },
            { key: "state_hash", value: RocJson.String(grid_hash_hex(model.cells, model.width, model.height)) },
            { key: "graph_proposal", value: RocJson.String(graph_proposal_json(model)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("cells") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("observer")]) },
                    { key: "score", value: RocJson.Number(model.generation.to_str()) },
                    { key: "outcome", value: RocJson.String("gen_${model.generation.to_str()}") },
                    { key: "leaderboard_eligible", value: RocJson.Bool(Bool.True) },
                    { key: "summary", value: RocJson.String("Cells ${model.rule} gen ${model.generation.to_str()} (${pop.to_str()} live, ${model.dynamics})") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| "{}"

# --- Snapshot / Restore (v2 lossless + legacy v1 5x5 accepted) -------------

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("2") },
        { key: "width", value: RocJson.Number(model.width.to_str()) },
        { key: "height", value: RocJson.Number(model.height.to_str()) },
        { key: "generation", value: RocJson.Number(model.generation.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "toroidal", value: RocJson.Bool(model.toroidal) },
        { key: "rule", value: RocJson.String(model.rule) },
        { key: "cursor_x", value: RocJson.Number(model.cursor_x.to_str()) },
        { key: "cursor_y", value: RocJson.Number(model.cursor_y.to_str()) },
        { key: "peak_population", value: RocJson.Number(model.peak_population.to_str()) },
        { key: "births", value: RocJson.Number(model.births.to_str()) },
        { key: "deaths", value: RocJson.Number(model.deaths.to_str()) },
        { key: "recent_hashes", value: RocJson.Array(List.map(model.recent_hashes, |h| RocJson.String(h))) },
        { key: "dynamics", value: RocJson.String(model.dynamics) },
        { key: "cells", value: RocJson.String(cells_to_str(model.cells, model.width, model.height)) },
        { key: "outcome", value: RocJson.String(model.outcome) },
    ]),
)

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) =>
                match opt_u64_field(doc, "v") {
                    Err(_) => initial
                    Ok(ver) =>
                        if ver == 1 {
                            restore_v1(doc)
                        } else if ver == 2 {
                            restore_v2(doc)
                        } else {
                            initial
                        }
                }
        }
    }

restore_v1 : RocJson -> Model
restore_v1 = |doc| {
    raw = string_field(doc, "cells")
    bytes = Str.to_utf8(raw)
    valid = List.len(bytes) == 25 and List.all(bytes, |b| b == 35 or b == 46)
    if !valid {
        initial
    } else {
        gen = opt_u64_field(doc, "generation") ?? 0
        cells = List.map(bytes, |b| if b == 35 { 1 } else { 0 })
        pop = count_live(cells)
        {
            ..initial,
            cells: cells,
            generation: gen,
            peak_population: pop,
            recent_hashes: [grid_hash_hex(cells, 5, 5)],
            dynamics: if pop == 0 { "extinct" } else { "evolving" },
            outcome: string_field(doc, "outcome"),
        }
    }
}

restore_v2 : RocJson -> Model
restore_v2 = |doc| {
    w = clamp(opt_u64_field(doc, "width") ?? 5, min_grid, max_width)
    h = clamp(opt_u64_field(doc, "height") ?? 5, min_grid, max_height)
    raw = string_field(doc, "cells")
    bytes = Str.to_utf8(raw)
    valid = List.len(bytes) == w * h and List.all(bytes, |b| b == 35 or b == 46)
    if !valid {
        initial
    } else {
        cells = List.map(bytes, |b| if b == 35 { 1 } else { 0 })
        raw_rule = string_field(doc, "rule")
        rule = if raw_rule == "highlife" or raw_rule == "seeds" or raw_rule == "daynight" { raw_rule } else { "life" }
        tor = match RocJson.as_bool(field(doc, "toroidal")) {
            Ok(b) => b
            Err(_) => Bool.False
        }
        hashes = List.take_first(
            List.keep_if(
                List.map(array_field(doc, "recent_hashes"), |item|
                    match RocJson.as_string(item) {
                        Ok(s) => s
                        Err(_) => ""
                    }),
                |s| s != "",
            ),
            max_hashes,
        )
        raw_dyn = string_field(doc, "dynamics")
        dyn = if raw_dyn == "" { "evolving" } else { raw_dyn }
        {
            cells: cells,
            width: w,
            height: h,
            generation: opt_u64_field(doc, "generation") ?? 0,
            seed: opt_u64_field(doc, "seed") ?? 0,
            toroidal: tor,
            rule: rule,
            cursor_x: clamp(opt_u64_field(doc, "cursor_x") ?? 0, 0, w - 1),
            cursor_y: clamp(opt_u64_field(doc, "cursor_y") ?? 0, 0, h - 1),
            peak_population: opt_u64_field(doc, "peak_population") ?? count_live(cells),
            births: opt_u64_field(doc, "births") ?? 0,
            deaths: opt_u64_field(doc, "deaths") ?? 0,
            recent_hashes: if List.is_empty(hashes) { [grid_hash_hex(cells, w, h)] } else { hashes },
            dynamics: dyn,
            outcome: string_field(doc, "outcome"),
        }
    }
}

# --- Helpers ---------------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, stop| range_go(start, stop, [])

range_go : U64, U64, List(U64) -> List(U64)
range_go = |cur, stop, acc|
    if cur >= stop { acc } else { range_go(cur + 1, stop, List.append(acc, cur)) }

split_two_u64 : Str -> Try({ a : U64, b : U64 }, {})
split_two_u64 = |text| {
    bytes = Str.to_utf8(text)
    res = List.fold(bytes, { seen: Bool.False, left: [], right: [] }, |acc, ch|
        if ch == 32 and !acc.seen {
            { ..acc, seen: Bool.True }
        } else if !acc.seen {
            { ..acc, left: List.append(acc.left, ch) }
        } else {
            { ..acc, right: List.append(acc.right, ch) }
        })
    match (Str.from_utf8(res.left), Str.from_utf8(res.right)) {
        (Ok(ls), Ok(rs)) =>
            match (U64.from_str(ls), U64.from_str(rs)) {
                (Ok(a), Ok(b)) => Ok({ a: a, b: b })
                _ => Err({})
            }
        _ => Err({})
    }
}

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

array_field = |value, key|
    match RocJson.as_array(field(value, key)) {
        Ok(items) => items
        Err(_) => []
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

expect live_coords(g0) == [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }]
expect live_coords(g1) == [{ x: 0, y: 1 }, { x: 2, y: 1 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }]
expect live_coords(g2) == [{ x: 2, y: 1 }, { x: 0, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g3) == [{ x: 1, y: 1 }, { x: 2, y: 2 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g4) == [{ x: 2, y: 1 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }, { x: 3, y: 3 }]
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

expect live_coords(edge_blinker) == [{ x: 3, y: 2 }, { x: 4, y: 2 }]
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":5,\"y\":0}").outcome == "refused"
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":-1,\"y\":2}").outcome == "refused"
expect restore(snapshot(g2)) == g2
expect restore("<<<bad>>>") == initial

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
    text_step.generation == 1 and live_coords(text_step) == live_coords(g1) and
    same_checkpoint(text_clear, json_clear) and
    text_clear.generation == 0 and live_coords(text_clear) == [] and text_clear.outcome == "cleared" and
    same_checkpoint(text_reset, json_reset) and
    text_reset.generation == 0 and live_coords(text_reset) == live_coords(g0) and text_reset.outcome == "reset" and
    same_checkpoint(text_after_reset, json_after_reset) and
    text_after_reset.generation == 1 and live_coords(text_after_reset) == live_coords(g1)
}

# Legacy v1 snapshot compatibility
v1_cells = "{\"v\":1,\"generation\":3,\"cells\":\"......#.....##..##.......\",\"outcome\":\"stepped\"}"
expect restore(v1_cells).generation == 3 and restore(v1_cells).width == 5

# Lab features: resize 24x16, rules, toroidal wrap, stamps, periodicity detector, Graph.plan export
lab0 = init(99)
expect lab0.width == 24 and lab0.height == 16 and lab0.toroidal == Bool.True and count_live(lab0.cells) > 0
expect Str.contains(records(lab0), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(lab0), "\"result_kind\":\"completion\"")

# Pulsar period-3 oscillator detection & Graph.plan export
puls0 = update(init(1), 1, "stamp pulsar")
puls3 = update(puls0, 1, "step 3")
expect puls3.dynamics == "oscillator-p3"
expect Str.contains(records(puls3), "id.cells-pattern/v1")

# Gosper Glider Gun emits new cells cleanly after 30 generations
gun0 = update(init(1), 1, "stamp gosper-gun")
gun30 = update(gun0, 1, "step 30")
expect count_live(gun30.cells) > count_live(gun0.cells)
expect restore(snapshot(gun30)) == gun30

# Toroidal right-edge blinker wraps across x = 4 -> 0
toro_blinker = update(
    update(
        update(
            update(
                update(
                    update(init(1), 1, "{\"kind\":\"Clear\"}"),
                    1,
                    "{\"kind\":\"SetBoundary\",\"toroidal\":true}",
                ),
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
expect live_coords(toro_blinker) == [{ x: 0, y: 2 }, { x: 3, y: 2 }, { x: 4, y: 2 }]
