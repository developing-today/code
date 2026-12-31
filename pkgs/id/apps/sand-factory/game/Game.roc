import lib.RocNum
import util.Workspace
import lib.RocText
import primitives.OptionalCap

# Sand Factory: deterministic 24x14 falling-sand physics, cellular reactions,
# conveyor logistics, four factory contracts, blueprints, and shareable
# ID-graph contraption exports.

grid_w : U64
grid_w = 24

grid_h : U64
grid_h = 14

grid_size : U64
grid_size = 336

# Single-byte ASCII material IDs (all unique; none are digits or RLE delimiters).
m_empty : U8
m_empty = 46 # '.'

m_stone : U8
m_stone = 35 # '#'

m_sand : U8
m_sand = 115 # 's'

m_water : U8
m_water = 126 # '~'

m_fire : U8
m_fire = 94 # '^'

m_steam : U8
m_steam = 83 # 'S'

m_acid : U8
m_acid = 97 # 'a'

m_wood : U8
m_wood = 119 # 'w'

m_oil : U8
m_oil = 111 # 'o'

m_glass : U8
m_glass = 103 # 'g'

m_iron : U8
m_iron = 105 # 'i'

m_lava : U8
m_lava = 76 # 'L'

m_ice : U8
m_ice = 42 # '*'

m_plant : U8
m_plant = 112 # 'p'

m_gold : U8
m_gold = 71 # 'G'

m_conv_r : U8
m_conv_r = 62 # '>'

m_conv_l : U8
m_conv_l = 60 # '<'

m_emit : U8
m_emit = 69 # 'E'

m_hopper : U8
m_hopper = 67 # 'C'

m_furnace : U8
m_furnace = 70 # 'F'

Blueprint : {
    name : Str,
    w : U64,
    h : U64,
    cells : Str,
}

ContractDef : {
    id : U64,
    name : Str,
    summary : Str,
    budget : U64,
    par_ticks : U64,
    emit_mat : U8,
    req_glass : U64,
    req_gold : U64,
    req_steam : U64,
    req_plant : U64,
    req_refined : U64,
    hazard_y : U64,
}

Collected : {
    glass : U64,
    gold : U64,
    steam : U64,
    plant : U64,
    sand : U64,
    water : U64,
    refined : U64,
}

Model : {
    seed : U64,
    grid : List(U8),
    tick : U64,
    mode : Str,
    contract_id : U64,
    phase : Str,
    budget_left : U64,
    score : U64,
    campaign : U64,
    hints : U64,
    collected : Collected,
    cursor_x : U64,
    cursor_y : U64,
    tool : U8,
    brush : U64,
    emit_mat : U8,
    reactions : U64,
    breaches : U64,
    hopper_lost : U64,
    notice : Str,
    blueprints : List(Blueprint),
    undo_grid : List(U8),
    undo_budget : U64,
    has_undo : Bool,
    exported_bp : Str,
    overlay : Str,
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

zero_collected : Collected
zero_collected = { glass: 0, gold: 0, steam: 0, plant: 0, sand: 0, water: 0, refined: 0 }

# Material metadata & parsing helpers

is_valid_mat : U8 -> Bool
is_valid_mat = |b|
    b == m_empty
        or b == m_stone
        or b == m_sand
        or b == m_water
        or b == m_fire
        or b == m_steam
        or b == m_acid
        or b == m_wood
        or b == m_oil
        or b == m_glass
        or b == m_iron
        or b == m_lava
        or b == m_ice
        or b == m_plant
        or b == m_gold
        or b == m_conv_r
        or b == m_conv_l
        or b == m_emit
        or b == m_hopper
        or b == m_furnace

mat_char : U8 -> Str
mat_char = |b| match Str.from_utf8([b]) {
    Ok(s) => s
    Err(_) => "."
}

mat_name : U8 -> Str
mat_name = |b|
    if b == m_empty { "empty" }
    else if b == m_stone { "stone" }
    else if b == m_sand { "sand" }
    else if b == m_water { "water" }
    else if b == m_fire { "fire" }
    else if b == m_steam { "steam" }
    else if b == m_acid { "acid" }
    else if b == m_wood { "wood" }
    else if b == m_oil { "oil" }
    else if b == m_glass { "glass" }
    else if b == m_iron { "iron" }
    else if b == m_lava { "lava" }
    else if b == m_ice { "ice" }
    else if b == m_plant { "plant" }
    else if b == m_gold { "gold" }
    else if b == m_conv_r { "right" }
    else if b == m_conv_l { "left" }
    else if b == m_emit { "emitter" }
    else if b == m_hopper { "hopper" }
    else if b == m_furnace { "furnace" }
    else { "empty" }

mat_cost : U8 -> U64
mat_cost = |b|
    if b == m_empty { 0 }
    else if b == m_stone or b == m_sand or b == m_water or b == m_wood or b == m_glass { 1 }
    else if b == m_fire or b == m_steam or b == m_oil or b == m_iron or b == m_ice or b == m_plant or b == m_conv_r or b == m_conv_l { 2 }
    else if b == m_acid or b == m_lava or b == m_gold { 3 }
    else if b == m_emit or b == m_hopper { 4 }
    else if b == m_furnace { 5 }
    else { 1 }

parse_mat : Str -> Try(U8, [UnknownMaterial])
parse_mat = |raw| {
    tok = trim_ws(raw)
    bytes = Str.to_utf8(tok)
    if List.len(bytes) == 1 {
        b = List.get(bytes, 0) ?? 0
        if is_valid_mat(b) { Ok(b) } else { Err(UnknownMaterial) }
    } else {
        low = to_lower_ascii(tok)
        if low == "empty" or low == "air" or low == "erase" { Ok(m_empty) }
        else if low == "stone" or low == "wall" { Ok(m_stone) }
        else if low == "sand" { Ok(m_sand) }
        else if low == "water" { Ok(m_water) }
        else if low == "fire" or low == "flame" { Ok(m_fire) }
        else if low == "steam" or low == "vapor" { Ok(m_steam) }
        else if low == "acid" { Ok(m_acid) }
        else if low == "wood" { Ok(m_wood) }
        else if low == "oil" { Ok(m_oil) }
        else if low == "glass" { Ok(m_glass) }
        else if low == "iron" or low == "metal" { Ok(m_iron) }
        else if low == "lava" or low == "magma" { Ok(m_lava) }
        else if low == "ice" { Ok(m_ice) }
        else if low == "plant" or low == "seed" { Ok(m_plant) }
        else if low == "gold" or low == "ore" { Ok(m_gold) }
        else if low == "right" or low == "conv_r" or low == "conveyor_r" { Ok(m_conv_r) }
        else if low == "left" or low == "conv_l" or low == "conveyor_l" { Ok(m_conv_l) }
        else if low == "emitter" or low == "emit" { Ok(m_emit) }
        else if low == "hopper" or low == "collector" { Ok(m_hopper) }
        else if low == "furnace" or low == "smelter" or low == "crusher" { Ok(m_furnace) }
        else { Err(UnknownMaterial) }
    }
}

# Built-in blueprints (each 6x4 = 24 chars, row-major)

starter_blueprints : List(Blueprint)
starter_blueprints = [
    {
        name: "smelter",
        w: 6,
        h: 4,
        cells: "G.s.g.>>>FLg###C#g......",
    },
    {
        name: "separator",
        w: 6,
        h: 4,
        cells: "gs.s.gg~~~~ggooooggggggg",
    },
    {
        name: "acid_trap",
        w: 6,
        h: 4,
        cells: "gaaaagg#ii#gg....ggggggg",
    },
]

# Contract definitions (4 escalating factory objectives)

contract_def : U64 -> ContractDef
contract_def = |cid|
    if cid == 1 {
        {
            id: 1,
            name: "Glassworks",
            summary: "Fuse sand with lava or furnace heat and deliver 3 Glass to Hoppers.",
            budget: 60,
            par_ticks: 40,
            emit_mat: m_sand,
            req_glass: 3,
            req_gold: 0,
            req_steam: 0,
            req_plant: 0,
            req_refined: 0,
            hazard_y: 13,
        }
    } else if cid == 2 {
        {
            id: 2,
            name: "Alchemical Refinery",
            summary: "Condense 3 Steam and cultivate 2 Plants inside glass containment.",
            budget: 70,
            par_ticks: 50,
            emit_mat: m_water,
            req_glass: 0,
            req_gold: 0,
            req_steam: 3,
            req_plant: 2,
            req_refined: 0,
            hazard_y: 13,
        }
    } else if cid == 3 {
        {
            id: 3,
            name: "Gold Smelter",
            summary: "Convey Gold Ore into heated Furnaces: 2 Gold and 2 Refined.",
            budget: 80,
            par_ticks: 60,
            emit_mat: m_gold,
            req_glass: 0,
            req_gold: 2,
            req_steam: 0,
            req_plant: 0,
            req_refined: 2,
            hazard_y: 12,
        }
    } else {
        {
            id: 4,
            name: "Perpetual Reactor",
            summary: "Master containment: 2 Glass, 2 Gold, 2 Steam, and 1 Refined.",
            budget: 95,
            par_ticks: 75,
            emit_mat: m_oil,
            req_glass: 2,
            req_gold: 2,
            req_steam: 2,
            req_plant: 0,
            req_refined: 1,
            hazard_y: 11,
        }
    }

# Grid helpers

idx_of : U64, U64 -> U64
idx_of = |x, y| y * grid_w + x

get_cell : List(U8), U64, U64 -> U8
get_cell = |grid, x, y|
    if x >= grid_w or y >= grid_h { m_stone }
    else { List.get(grid, idx_of(x, y)) ?? m_stone }

set_cell : List(U8), U64, U64, U8 -> List(U8)
set_cell = |grid, x, y, val|
    if x >= grid_w or y >= grid_h { grid }
    else {
        match List.set(grid, idx_of(x, y), val) {
            Ok(next) => next
            Err(_) => grid
        }
    }

get_flag : List(U8), U64, U64 -> U8
get_flag = |flags, x, y|
    if x >= grid_w or y >= grid_h { 1 }
    else { List.get(flags, idx_of(x, y)) ?? 1 }

set_flag : List(U8), U64, U64, U8 -> List(U8)
set_flag = |flags, x, y, val|
    if x >= grid_w or y >= grid_h { flags }
    else {
        match List.set(flags, idx_of(x, y), val) {
            Ok(next) => next
            Err(_) => flags
        }
    }

empty_framed_grid : List(U8)
empty_framed_grid =
    List.map_with_index(List.repeat(m_empty, grid_size), |_v, i| {
        x = i % grid_w
        y = i / grid_w
        if y == 0 or y == grid_h - 1 or x == 0 or x == grid_w - 1 { m_stone } else { m_empty }
    })

stamp_rows : List(U8), U64, U64, List(Str) -> List(U8)
stamp_rows = |grid, start_x, start_y, rows|
    List.fold_with_index(rows, grid, |g, row_str, ry| {
        bytes = Str.to_utf8(row_str)
        List.fold_with_index(bytes, g, |g2, b, rx| {
            tx = start_x + rx
            ty = start_y + ry
            if tx > 0 and tx + 1 < grid_w and ty > 0 and ty + 1 < grid_h and is_valid_mat(b) {
                set_cell(g2, tx, ty, b)
            } else {
                g2
            }
        })
    })

# Seed shapes the layout: two static wood baffles on the empty y=2 row at
# seed-derived columns (never x=4, so the emitter feed is never blocked).
seed_obstacles : List(U8), U64 -> List(U8)
seed_obstacles = |grid, seed| {
    x1 = 14 + seed % 8
    x2_raw = 2 + (seed / 8) % 8
    x2 = if x2_raw == 4 { 5 } else { x2_raw }
    set_cell(set_cell(grid, x1, 2, m_wood), x2, 2, m_wood)
}

build_contract_grid : U64, U64 -> List(U8)
build_contract_grid = |seed, cid| {
    base = empty_framed_grid
    jitter = seed % 3
    if cid == 1 {
        # Glassworks: sand emitter above shelf, lava crucible sealed safely, conveyor to hopper.
        layout_rows = [
            "....E...................",
            "........................",
            "....###.................",
            "........................",
            "........................",
            "........................",
            "........#...#...........",
            "........#...#...g...C...",
            "........#LLL#..>>>..#...",
            "........#####..######...",
            "........................",
            "........................",
        ]
        seeded = stamp_rows(base, 0, 1, layout_rows)
        seed_obstacles(if jitter > 0 { set_cell(seeded, 15 + jitter, 6, m_sand) } else { seeded }, seed)
    } else if cid == 2 {
        # Alchemical Refinery: steam collector above lava/water chamber + seed terrace.
        layout_rows = [
            "....E......C............",
            "........................",
            "........................",
            "............p...p.......",
            "...........g#####g......",
            "........................",
            ".....g...g..............",
            ".....g~~~g...g...g......",
            ".....g###g...gLLLg......",
            ".............ggggg......",
            "........................",
            "........................",
        ]
        seeded = stamp_rows(base, 0, 1, layout_rows)
        seed_obstacles(if jitter > 0 { set_cell(seeded, 12 + jitter, 3, m_water) } else { seeded }, seed)
    } else if cid == 3 {
        # Gold Smelter: conveyor rail feeding gold ore toward furnace + lava heat + hopper.
        layout_rows = [
            "....E...................",
            "........................",
            "...G.G..................",
            "...>>>>>>F.g............",
            "...######g#g............",
            ".........C#g............",
            "........................",
            "........ggggg...........",
            "........g...g...........",
            "........g#L#g...........",
            "........ggggg...........",
            "........................",
        ]
        seeded = stamp_rows(base, 0, 1, layout_rows)
        seed_obstacles(if jitter > 0 { set_cell(seeded, 1 + jitter, 3, m_gold) } else { seeded }, seed)
    } else {
        # Perpetual Reactor: glass-walled acid trap, oil reservoir, ice, lava heat, dual hoppers.
        layout_rows = [
            "....E.........C.........",
            "........................",
            "..gaaag.................",
            "..g#i#g....ooo..........",
            "..ggggg...ggggg...***...",
            ".................#####..",
            "...G..s.................",
            "...>>>>FLg..............",
            "...####C#g..............",
            "........................",
            "........................",
            "........................",
        ]
        seeded = stamp_rows(base, 0, 1, layout_rows)
        seed_obstacles(if jitter > 0 { set_cell(seeded, 12 + jitter, 7, m_sand) } else { seeded }, seed)
    }
}

init_contract : U64, U64, List(Blueprint) -> Model
init_contract = |seed, cid, bps| {
    id = seed % 1000000
    safe_cid = if cid < 1 { 1 } else if cid > 4 { 4 } else { cid }
    c = contract_def(safe_cid)
    grid = build_contract_grid(id, safe_cid)
    {
        seed: id,
        grid: grid,
        tick: 0,
        mode: "contract",
        contract_id: safe_cid,
        phase: "in_progress",
        budget_left: c.budget,
        score: 0,
        campaign: 0,
        hints: 0,
        collected: zero_collected,
        cursor_x: 8,
        cursor_y: 6,
        tool: m_sand,
        brush: 1,
        emit_mat: c.emit_mat,
        reactions: 0,
        breaches: 0,
        hopper_lost: 0,
        notice: "Contract ${U64.to_str(safe_cid)}: ${c.name}. ${c.summary} Deadline tick ${U64.to_str(c.par_ticks * 2)}.",
        blueprints: bps,
        undo_grid: grid,
        undo_budget: c.budget,
        has_undo: Bool.False,
        exported_bp: "",
        overlay: "",
    }
}

init : U64 -> Model
init = |seed| init_contract(seed, 1, starter_blueprints)

# Simulation context passed through cellular passes

Sim : {
    grid : List(U8),
    moved : List(U8),
    tick : U64,
    score : U64,
    collected : Collected,
    reactions : U64,
    hopper_lost : U64,
    emit_mat : U8,
    sandbox : Bool,
    req_glass : U64,
    req_gold : U64,
    req_steam : U64,
    req_plant : U64,
    req_refined : U64,
}

# Contract points only for collections that count toward the quota (up to
# the requirement): non-quota / over-quota goods and feedstock score 0, so
# a factory cannot farm points past the contract. Sandbox keeps experiment
# points (unscored in records). Reactions themselves never score.
quota_points : Sim, U64, U64, U64 -> U64
quota_points = |sim, current, req, pts|
    if sim.sandbox or current < req { pts } else { 0 }

is_powder : U8 -> Bool
is_powder = |b| b == m_sand or b == m_gold

# Quota goods must be produced by the factory, not painted in contract mode:
# glass (sand+heat), steam (water+heat), plant (seeded growth), gold (emitter).
is_quota_mat : U8 -> Bool
is_quota_mat = |b| b == m_glass or b == m_steam or b == m_plant or b == m_gold

is_liquid : U8 -> Bool
is_liquid = |b| b == m_water or b == m_oil or b == m_acid or b == m_lava

is_lighter_liquid : U8 -> Bool
is_lighter_liquid = |b| b == m_water or b == m_oil or b == m_acid

is_conveyable : U8 -> Bool
is_conveyable = |b| b == m_sand or b == m_gold or b == m_glass or b == m_ice or b == m_plant or b == m_wood

is_acid_dissolvable : U8 -> Bool
is_acid_dissolvable = |b|
    b == m_wood or b == m_stone or b == m_iron or b == m_plant or b == m_sand or b == m_gold

is_heat_source : U8 -> Bool
is_heat_source = |b| b == m_fire or b == m_lava

collect_into_hopper : Sim, U8 -> { sim : Sim, took : Bool }
collect_into_hopper = |sim, item| {
    col = sim.collected
    if item == m_glass {
        { sim: { ..sim, collected: { ..col, glass: col.glass + 1 }, score: sim.score + quota_points(sim, col.glass, sim.req_glass, 20) }, took: Bool.True }
    } else if item == m_gold {
        { sim: { ..sim, collected: { ..col, gold: col.gold + 1 }, score: sim.score + quota_points(sim, col.gold, sim.req_gold, 25) }, took: Bool.True }
    } else if item == m_steam {
        { sim: { ..sim, collected: { ..col, steam: col.steam + 1 }, score: sim.score + quota_points(sim, col.steam, sim.req_steam, 15) }, took: Bool.True }
    } else if item == m_plant {
        { sim: { ..sim, collected: { ..col, plant: col.plant + 1 }, score: sim.score + quota_points(sim, col.plant, sim.req_plant, 20) }, took: Bool.True }
    } else if item == m_sand {
        { sim: { ..sim, collected: { ..col, sand: col.sand + 1 }, score: sim.score + quota_points(sim, 0, 0, 5) }, took: Bool.True }
    } else if item == m_water {
        { sim: { ..sim, collected: { ..col, water: col.water + 1 }, score: sim.score + quota_points(sim, 0, 0, 5) }, took: Bool.True }
    } else {
        { sim, took: Bool.False }
    }
}

swap_cells : Sim, U64, U64, U64, U64, U8, U8 -> Sim
swap_cells = |sim, x1, y1, x2, y2, v1, v2| {
    g1 = set_cell(sim.grid, x1, y1, v2)
    g2 = set_cell(g1, x2, y2, v1)
    m1 = set_flag(sim.moved, x1, y1, 1)
    m2 = set_flag(m1, x2, y2, 1)
    { ..sim, grid: g2, moved: m2 }
}

move_to_empty : Sim, U64, U64, U64, U64, U8 -> Sim
move_to_empty = |sim, x1, y1, x2, y2, v| swap_cells(sim, x1, y1, x2, y2, v, m_empty)

neighbors4 : U64, U64 -> List({ x : U64, y : U64 })
neighbors4 = |x, y| {
    up = if y > 0 { [{ x, y: y - 1 }] } else { [] }
    left = if x > 0 { [{ x: x - 1, y }] } else { [] }
    right = if x + 1 < grid_w { [{ x: x + 1, y }] } else { [] }
    down = if y + 1 < grid_h { [{ x, y: y + 1 }] } else { [] }
    List.concat(List.concat(up, left), List.concat(right, down))
}

has_adjacent : List(U8), U64, U64, U8 -> Bool
has_adjacent = |grid, x, y, target|
    List.any(neighbors4(x, y), |n| get_cell(grid, n.x, n.y) == target)

has_adjacent_heat : List(U8), U64, U64 -> Bool
has_adjacent_heat = |grid, x, y|
    List.any(neighbors4(x, y), |n| is_heat_source(get_cell(grid, n.x, n.y)))

# Pass 1: Emitters spawn material below every 2 ticks
run_emitters : Sim -> Sim
run_emitters = |sim|
    if sim.tick % 2 != 0 {
        sim
    } else {
        List.fold(range_u64(0, grid_h), sim, |s_row, y|
            List.fold(range_u64(0, grid_w), s_row, |s, x| {
                if get_cell(s.grid, x, y) == m_emit and y + 1 < grid_h {
                    if get_cell(s.grid, x, y + 1) == m_empty {
                        g = set_cell(s.grid, x, y + 1, s.emit_mat)
                        mf = set_flag(s.moved, x, y + 1, 1)
                        { ..s, grid: g, moved: mf }
                    } else { s }
                } else { s }
            }))
    }

# Pass 2 cell handlers

step_conveyor : Sim, U64, U64, U8 -> Sim
step_conveyor = |sim, x, y, cell| {
    if y == 0 { sim }
    else {
        ay = y - 1
        item = get_cell(sim.grid, x, ay)
        if !is_conveyable(item) or get_flag(sim.moved, x, ay) == 1 {
            sim
        } else {
            can_step = if cell == m_conv_r { x + 1 < grid_w } else { x > 0 }
            if !can_step {
                sim
            } else {
                nx = if cell == m_conv_r { x + 1 } else { x - 1 }
                dest = get_cell(sim.grid, nx, ay)
                if dest == m_empty {
                    move_to_empty(sim, x, ay, nx, ay, item)
                } else if dest == m_hopper {
                    res = collect_into_hopper(sim, item)
                    if res.took {
                        g = set_cell(res.sim.grid, x, ay, m_empty)
                        mf = set_flag(res.sim.moved, x, ay, 1)
                        { ..res.sim, grid: g, moved: mf }
                    } else { sim }
                } else if dest == m_furnace and has_adjacent_heat(sim.grid, nx, ay) {
                    if item == m_gold {
                        col = sim.collected
                        g1 = set_cell(sim.grid, x, ay, m_empty)
                        g2 = if ay > 0 and get_cell(g1, nx, ay - 1) == m_empty {
                            set_cell(g1, nx, ay - 1, m_steam)
                        } else { g1 }
                        mf = set_flag(sim.moved, x, ay, 1)
                        {
                            ..sim,
                            grid: g2,
                            moved: mf,
                            collected: { ..col, refined: col.refined + 1, gold: col.gold + 1 },
                            score: sim.score + quota_points(sim, col.gold, sim.req_gold, 25) + quota_points(sim, col.refined, sim.req_refined, 35),
                            reactions: sim.reactions + 1,
                        }
                    } else if item == m_sand {
                        g = set_cell(sim.grid, x, ay, m_glass)
                        mf = set_flag(sim.moved, x, ay, 1)
                        { ..sim, grid: g, moved: mf, reactions: sim.reactions + 1 }
                    } else { sim }
                } else {
                    sim
                }
            }
        }
    }
}

step_hopper : Sim, U64, U64 -> Sim
step_hopper = |sim, x, y| {
    nbrs = neighbors4(x, y)
    hazard = List.any(nbrs, |n| {
        nb = get_cell(sim.grid, n.x, n.y)
        nb == m_acid or nb == m_lava
    })
    if hazard {
        g = set_cell(sim.grid, x, y, m_empty)
        mf = set_flag(sim.moved, x, y, 1)
        { ..sim, grid: g, moved: mf, hopper_lost: sim.hopper_lost + 1, reactions: sim.reactions + 1 }
    } else {
        List.fold(nbrs, { sim, done: Bool.False }, |acc, n| {
            if acc.done {
                acc
            } else {
                nb = get_cell(acc.sim.grid, n.x, n.y)
                res = collect_into_hopper(acc.sim, nb)
                if res.took {
                    g = set_cell(res.sim.grid, n.x, n.y, m_empty)
                    mf = set_flag(res.sim.moved, n.x, n.y, 1)
                    { sim: { ..res.sim, grid: g, moved: mf }, done: Bool.True }
                } else {
                    acc
                }
            }
        }).sim
    }
}

step_furnace : Sim, U64, U64 -> Sim
step_furnace = |sim, x, y| {
    if !has_adjacent_heat(sim.grid, x, y) {
        sim
    } else {
        nbrs = neighbors4(x, y)
        List.fold(nbrs, { sim, done: Bool.False }, |acc, n| {
            if acc.done {
                acc
            } else {
                nb = get_cell(acc.sim.grid, n.x, n.y)
                if nb == m_gold {
                    col = acc.sim.collected
                    g1 = set_cell(acc.sim.grid, n.x, n.y, m_empty)
                    g2 = if y > 0 and get_cell(g1, x, y - 1) == m_empty {
                        set_cell(g1, x, y - 1, m_steam)
                    } else { g1 }
                    mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                    {
                        sim: {
                            ..acc.sim,
                            grid: g2,
                            moved: mf,
                            collected: { ..col, refined: col.refined + 1, gold: col.gold + 1 },
                            score: acc.sim.score + quota_points(acc.sim, col.gold, acc.sim.req_gold, 25) + quota_points(acc.sim, col.refined, acc.sim.req_refined, 35),
                            reactions: acc.sim.reactions + 1,
                        },
                        done: Bool.True,
                    }
                } else if nb == m_sand {
                    has_hopper = has_adjacent(acc.sim.grid, x, y, m_hopper)
                    if has_hopper {
                        col = acc.sim.collected
                        g = set_cell(acc.sim.grid, n.x, n.y, m_empty)
                        mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                        {
                            sim: {
                                ..acc.sim,
                                grid: g,
                                moved: mf,
                                collected: { ..col, glass: col.glass + 1 },
                                score: acc.sim.score + quota_points(acc.sim, col.glass, acc.sim.req_glass, 20),
                                reactions: acc.sim.reactions + 1,
                            },
                            done: Bool.True,
                        }
                    } else {
                        g = set_cell(acc.sim.grid, n.x, n.y, m_glass)
                        mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                        {
                            sim: {
                                ..acc.sim,
                                grid: g,
                                moved: mf,
                                reactions: acc.sim.reactions + 1,
                            },
                            done: Bool.True,
                        }
                    }
                } else {
                    acc
                }
            }
        }).sim
    }
}

try_diag_powder : Sim, U64, U64, U8, Bool -> { sim : Sim, moved : Bool }
try_diag_powder = |sim, x, y, cell, ltr| {
    if y + 1 >= grid_h {
        { sim, moved: Bool.False }
    } else {
        ny = y + 1
        dirs = if ltr { [1, 2] } else { [2, 1] } # 1 = right, 2 = left
        List.fold(dirs, { sim, moved: Bool.False }, |acc, d| {
            if acc.moved {
                acc
            } else if d == 1 and x + 1 < grid_w {
                nx = x + 1
                target = get_cell(acc.sim.grid, nx, ny)
                if target == m_empty or is_lighter_liquid(target) {
                    { sim: swap_cells(acc.sim, x, y, nx, ny, cell, target), moved: Bool.True }
                } else { acc }
            } else if d == 2 and x > 0 {
                nx = x - 1
                target = get_cell(acc.sim.grid, nx, ny)
                if target == m_empty or is_lighter_liquid(target) {
                    { sim: swap_cells(acc.sim, x, y, nx, ny, cell, target), moved: Bool.True }
                } else { acc }
            } else { acc }
        })
    }
}

step_powder : Sim, U64, U64, U8, Bool -> Sim
step_powder = |sim, x, y, cell, ltr| {
    if y + 1 < grid_h {
        below = get_cell(sim.grid, x, y + 1)
        if below == m_empty or is_lighter_liquid(below) {
            swap_cells(sim, x, y, x, y + 1, cell, below)
        } else {
            try_diag_powder(sim, x, y, cell, ltr).sim
        }
    } else { sim }
}

react_lava : Sim, U64, U64 -> { sim : Sim, reacted : Bool }
react_lava = |sim, x, y| {
    List.fold(neighbors4(x, y), { sim, reacted: Bool.False }, |acc, n| {
        if acc.reacted {
            acc
        } else {
            nb = get_cell(acc.sim.grid, n.x, n.y)
            if nb == m_water {
                g1 = set_cell(acc.sim.grid, x, y, m_stone)
                g2 = set_cell(g1, n.x, n.y, m_steam)
                m1 = set_flag(acc.sim.moved, x, y, 1)
                m2 = set_flag(m1, n.x, n.y, 1)
                {
                    sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 },
                    reacted: Bool.True,
                }
            } else if nb == m_sand {
                g = set_cell(acc.sim.grid, n.x, n.y, m_glass)
                mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                {
                    sim: { ..acc.sim, grid: g, moved: mf, reactions: acc.sim.reactions + 1 },
                    reacted: Bool.True,
                }
            } else if nb == m_ice {
                g1 = set_cell(acc.sim.grid, x, y, m_stone)
                g2 = set_cell(g1, n.x, n.y, m_water)
                m1 = set_flag(acc.sim.moved, x, y, 1)
                m2 = set_flag(m1, n.x, n.y, 1)
                {
                    sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 },
                    reacted: Bool.True,
                }
            } else if nb == m_wood or nb == m_oil or nb == m_plant {
                g = set_cell(acc.sim.grid, n.x, n.y, m_fire)
                mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                {
                    sim: { ..acc.sim, grid: g, moved: mf, reactions: acc.sim.reactions + 1 },
                    reacted: Bool.True,
                }
            } else if nb == m_hopper {
                g = set_cell(acc.sim.grid, n.x, n.y, m_empty)
                mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                {
                    sim: { ..acc.sim, grid: g, moved: mf, hopper_lost: acc.sim.hopper_lost + 1, reactions: acc.sim.reactions + 1 },
                    reacted: Bool.True,
                }
            } else {
                acc
            }
        }
    })
}

react_acid : Sim, U64, U64 -> { sim : Sim, reacted : Bool }
react_acid = |sim, x, y| {
    # Slowly dissolves Wood/Stone/Iron/Plant/Sand/Gold, NEVER Glass!
    if (sim.tick + x + y) % 2 != 0 {
        { sim, reacted: Bool.False }
    } else {
        List.fold(neighbors4(x, y), { sim, reacted: Bool.False }, |acc, n| {
            if acc.reacted {
                acc
            } else {
                nb = get_cell(acc.sim.grid, n.x, n.y)
                if nb == m_hopper {
                    g1 = set_cell(acc.sim.grid, x, y, m_empty)
                    g2 = set_cell(g1, n.x, n.y, m_empty)
                    m1 = set_flag(acc.sim.moved, x, y, 1)
                    m2 = set_flag(m1, n.x, n.y, 1)
                    {
                        sim: { ..acc.sim, grid: g2, moved: m2, hopper_lost: acc.sim.hopper_lost + 1, reactions: acc.sim.reactions + 1 },
                        reacted: Bool.True,
                    }
                } else if is_acid_dissolvable(nb) {
                    # Do not dissolve outer containment walls unless bottom breach is checked after;
                    # still allow dissolving interior stone/iron/wood cleanly.
                    is_border = n.x == 0 or n.x == grid_w - 1 or n.y == 0 or n.y == grid_h - 1
                    if is_border and nb == m_stone {
                        acc
                    } else {
                        g1 = set_cell(acc.sim.grid, x, y, m_empty)
                        g2 = set_cell(g1, n.x, n.y, m_empty)
                        m1 = set_flag(acc.sim.moved, x, y, 1)
                        m2 = set_flag(m1, n.x, n.y, 1)
                        {
                            sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 },
                            reacted: Bool.True,
                        }
                    }
                } else {
                    acc
                }
            }
        })
    }
}

react_water : Sim, U64, U64 -> { sim : Sim, reacted : Bool }
react_water = |sim, x, y| {
    List.fold(neighbors4(x, y), { sim, reacted: Bool.False }, |acc, n| {
        if acc.reacted {
            acc
        } else {
            nb = get_cell(acc.sim.grid, n.x, n.y)
            if nb == m_plant {
                spot = List.fold(neighbors4(n.x, n.y), Err(None), |found, pn| match found {
                    Ok(p) => Ok(p)
                    Err(_) => if get_cell(acc.sim.grid, pn.x, pn.y) == m_empty { Ok(pn) } else { Err(None) }
                })
                match spot {
                    Ok(grow) => {
                        g1 = set_cell(acc.sim.grid, x, y, m_empty)
                        g2 = set_cell(g1, grow.x, grow.y, m_plant)
                        m1 = set_flag(acc.sim.moved, x, y, 1)
                        m2 = set_flag(m1, grow.x, grow.y, 1)
                        {
                            sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 },
                            reacted: Bool.True,
                        }
                    }
                    Err(_) => acc
                }
            } else {
                acc
            }
        }
    })
}

step_liquid_flow : Sim, U64, U64, U8, Bool -> Sim
step_liquid_flow = |sim, x, y, cell, ltr| {
    # Downward movement (plus Water sinking beneath Oil)
    down_res = if y + 1 < grid_h {
        below = get_cell(sim.grid, x, y + 1)
        if below == m_empty or (cell == m_water and below == m_oil) {
            { sim: swap_cells(sim, x, y, x, y + 1, cell, below), moved: Bool.True }
        } else {
            { sim, moved: Bool.False }
        }
    } else { { sim, moved: Bool.False } }
    if down_res.moved {
        down_res.sim
    } else {
        dirs = if ltr { [1, 2] } else { [2, 1] }
        # Diagonal down
        diag_res = if y + 1 < grid_h {
            ny = y + 1
            List.fold(dirs, { sim, moved: Bool.False }, |acc, d| {
                if acc.moved { acc }
                else if d == 1 and x + 1 < grid_w and get_cell(acc.sim.grid, x + 1, ny) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x + 1, ny, cell), moved: Bool.True }
                } else if d == 2 and x > 0 and get_cell(acc.sim.grid, x - 1, ny) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x - 1, ny, cell), moved: Bool.True }
                } else { acc }
            })
        } else { { sim, moved: Bool.False } }
        if diag_res.moved {
            diag_res.sim
        } else {
            # Horizontal dispersion
            List.fold(dirs, { sim, moved: Bool.False }, |acc, d| {
                if acc.moved { acc }
                else if d == 1 and x + 1 < grid_w and get_cell(acc.sim.grid, x + 1, y) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x + 1, y, cell), moved: Bool.True }
                } else if d == 2 and x > 0 and get_cell(acc.sim.grid, x - 1, y) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x - 1, y, cell), moved: Bool.True }
                } else { acc }
            }).sim
        }
    }
}

step_fire : Sim, U64, U64 -> Sim
step_fire = |sim, x, y| {
    rx = List.fold(neighbors4(x, y), { sim, hit: Bool.False }, |acc, n| {
        if acc.hit {
            acc
        } else {
            nb = get_cell(acc.sim.grid, n.x, n.y)
            if nb == m_wood or nb == m_oil or nb == m_plant {
                g = set_cell(acc.sim.grid, n.x, n.y, m_fire)
                mf = set_flag(acc.sim.moved, n.x, n.y, 1)
                { sim: { ..acc.sim, grid: g, moved: mf, reactions: acc.sim.reactions + 1 }, hit: Bool.True }
            } else if nb == m_ice {
                g1 = set_cell(acc.sim.grid, x, y, m_steam)
                g2 = set_cell(g1, n.x, n.y, m_water)
                m1 = set_flag(acc.sim.moved, x, y, 1)
                m2 = set_flag(m1, n.x, n.y, 1)
                { sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 }, hit: Bool.True }
            } else if nb == m_water {
                g1 = set_cell(acc.sim.grid, x, y, m_empty)
                g2 = set_cell(g1, n.x, n.y, m_steam)
                m1 = set_flag(acc.sim.moved, x, y, 1)
                m2 = set_flag(m1, n.x, n.y, 1)
                { sim: { ..acc.sim, grid: g2, moved: m2, reactions: acc.sim.reactions + 1 }, hit: Bool.True }
            } else {
                acc
            }
        }
    })
    if rx.hit {
        # Burned fire emits steam occasionally so wood fires produce visible smoke/steam.
        if get_cell(rx.sim.grid, x, y) == m_fire and (sim.tick + x) % 3 == 0 {
            { ..rx.sim, grid: set_cell(rx.sim.grid, x, y, m_steam), moved: set_flag(rx.sim.moved, x, y, 1) }
        } else {
            rx.sim
        }
    } else if (sim.tick + x * 3 + y) % 3 == 0 {
        next_mat = if (sim.tick + x) % 2 == 0 { m_steam } else { m_empty }
        { ..sim, grid: set_cell(sim.grid, x, y, next_mat), moved: set_flag(sim.moved, x, y, 1) }
    } else {
        sim
    }
}

step_steam : Sim, U64, U64, Bool -> Sim
step_steam = |sim, x, y, ltr| {
    if y == 0 {
        if sim.tick % 4 == 0 {
            { ..sim, grid: set_cell(sim.grid, x, y, m_empty), moved: set_flag(sim.moved, x, y, 1) }
        } else { sim }
    } else if get_cell(sim.grid, x, y - 1) == m_empty {
        move_to_empty(sim, x, y, x, y - 1, m_steam)
    } else {
        dirs = if ltr { [1, 2] } else { [2, 1] }
        up_diag = List.fold(dirs, { sim, moved: Bool.False }, |acc, d| {
            if acc.moved { acc }
            else if d == 1 and x + 1 < grid_w and get_cell(acc.sim.grid, x + 1, y - 1) == m_empty {
                { sim: move_to_empty(acc.sim, x, y, x + 1, y - 1, m_steam), moved: Bool.True }
            } else if d == 2 and x > 0 and get_cell(acc.sim.grid, x - 1, y - 1) == m_empty {
                { sim: move_to_empty(acc.sim, x, y, x - 1, y - 1, m_steam), moved: Bool.True }
            } else { acc }
        })
        if up_diag.moved {
            up_diag.sim
        } else {
            List.fold(dirs, { sim, moved: Bool.False }, |acc, d| {
                if acc.moved { acc }
                else if d == 1 and x + 1 < grid_w and get_cell(acc.sim.grid, x + 1, y) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x + 1, y, m_steam), moved: Bool.True }
                } else if d == 2 and x > 0 and get_cell(acc.sim.grid, x - 1, y) == m_empty {
                    { sim: move_to_empty(acc.sim, x, y, x - 1, y, m_steam), moved: Bool.True }
                } else { acc }
            }).sim
        }
    }
}

run_machine_pass : Sim, Bool -> Sim
run_machine_pass = |sim, ltr| {
    xs = if ltr { range_u64(0, grid_w) } else { rev_range_u64(grid_w) }
    ys = range_u64(0, grid_h)
    List.fold(ys, sim, |s_row, y|
        List.fold(xs, s_row, |s, x| {
            if get_flag(s.moved, x, y) == 1 {
                s
            } else {
                cell = get_cell(s.grid, x, y)
                if cell == m_conv_r or cell == m_conv_l {
                    step_conveyor(s, x, y, cell)
                } else if cell == m_hopper {
                    step_hopper(s, x, y)
                } else if cell == m_furnace {
                    step_furnace(s, x, y)
                } else if cell == m_lava {
                    react_lava(s, x, y).sim
                } else if cell == m_acid {
                    react_acid(s, x, y).sim
                } else if cell == m_water {
                    react_water(s, x, y).sim
                } else if cell == m_fire {
                    step_fire(s, x, y)
                } else {
                    s
                }
            }
        }))
}

run_density_pass : Sim, Bool -> Sim
run_density_pass = |sim, ltr| {
    xs = if ltr { range_u64(0, grid_w) } else { rev_range_u64(grid_w) }
    ys = range_u64(0, grid_h)
    List.fold(ys, sim, |s_row, y|
        List.fold(xs, s_row, |s, x| {
            if get_flag(s.moved, x, y) == 1 or y + 1 >= grid_h {
                s
            } else {
                cell = get_cell(s.grid, x, y)
                below = get_cell(s.grid, x, y + 1)
                if get_flag(s.moved, x, y + 1) == 1 {
                    s
                } else if is_powder(cell) and is_lighter_liquid(below) {
                    swap_cells(s, x, y, x, y + 1, cell, below)
                } else if cell == m_water and below == m_oil {
                    swap_cells(s, x, y, x, y + 1, cell, below)
                } else {
                    s
                }
            }
        }))
}

run_gravity_pass : Sim, Bool -> Sim
run_gravity_pass = |sim, ltr| {
    xs = if ltr { range_u64(0, grid_w) } else { rev_range_u64(grid_w) }
    ys = rev_range_u64(grid_h)
    List.fold(ys, sim, |s_row, y|
        List.fold(xs, s_row, |s, x| {
            if get_flag(s.moved, x, y) == 1 {
                s
            } else {
                cell = get_cell(s.grid, x, y)
                if is_powder(cell) {
                    step_powder(s, x, y, cell, ltr)
                } else if is_liquid(cell) {
                    step_liquid_flow(s, x, y, cell, ltr)
                } else {
                    s
                }
            }
        }))
}

run_steam_pass : Sim, Bool -> Sim
run_steam_pass = |sim, ltr| {
    xs = if ltr { range_u64(0, grid_w) } else { rev_range_u64(grid_w) }
    ys = range_u64(0, grid_h)
    List.fold(ys, sim, |s_row, y|
        List.fold(xs, s_row, |s, x| {
            if get_flag(s.moved, x, y) == 1 {
                s
            } else if get_cell(s.grid, x, y) == m_steam {
                step_steam(s, x, y, ltr)
            } else { s }
        }))
}

check_hazard_breach : List(U8), U64 -> Bool
check_hazard_breach = |grid, hazard_y|
    List.any(range_u64(0, grid_h), |y|
        List.any(range_u64(0, grid_w), |x| {
            cell = get_cell(grid, x, y)
            if cell == m_acid or cell == m_lava {
                y >= hazard_y or x == 0 or x == grid_w - 1
            } else {
                Bool.False
            }
        }))

contract_met : Collected, ContractDef -> Bool
contract_met = |col, c|
    col.glass >= c.req_glass
        and col.gold >= c.req_gold
        and col.steam >= c.req_steam
        and col.plant >= c.req_plant
        and col.refined >= c.req_refined

# Arcade-quarter pass: a hard deadline (2x par) so a contract cannot be
# stepped forever, quota progress for feedback, and a per-contract hint.
deadline_ticks : ContractDef -> U64
deadline_ticks = |c| c.par_ticks * 2

quota_total : ContractDef -> U64
quota_total = |c| c.req_glass + c.req_gold + c.req_steam + c.req_plant + c.req_refined

quota_progress : Collected, ContractDef -> U64
quota_progress = |col, c|
    (if col.glass > c.req_glass { c.req_glass } else { col.glass })
        + (if col.gold > c.req_gold { c.req_gold } else { col.gold })
        + (if col.steam > c.req_steam { c.req_steam } else { col.steam })
        + (if col.plant > c.req_plant { c.req_plant } else { col.plant })
        + (if col.refined > c.req_refined { c.req_refined } else { col.refined })

collected_total : Collected -> U64
collected_total = |col| col.glass + col.gold + col.steam + col.plant + col.sand + col.water + col.refined

hint_text_for : Model -> Str
hint_text_for = |m|
    if m.mode == "sandbox" {
        "sandbox has no deadline - try lava+sand for glass, then mode contract for the real quota."
    } else if m.phase == "won" {
        "press next to carry your campaign score into the next contract."
    } else if m.phase == "lost" {
        "press next to retry - campaign score is restored, failed-attempt points are discarded."
    } else if m.contract_id == 1 {
        "heat a furnace with lava beside it, feed it sand, and put a hopper next to the furnace to collect glass."
    } else if m.contract_id == 2 {
        "fire + water makes steam that rises to a hopper; water beside a plant grows more plants - collect both."
    } else if m.contract_id == 3 {
        "conveyor gold ore into a lava-heated furnace; each refine counts as gold and refined."
    } else {
        "combine the earlier rigs behind glass walls - acid and lava must stay above the hazard row."
    }

grade_letter : Model -> Str
grade_letter = |m| {
    c = contract_def(m.contract_id)
    if m.mode == "sandbox" {
        "ungraded"
    } else if m.phase == "lost" {
        "F"
    } else if m.phase == "won" {
        if m.tick <= c.par_ticks and m.hints == 0 and m.budget_left >= 10 { "S" }
        else if m.tick <= c.par_ticks or (m.hints <= 1 and m.budget_left >= 5) { "A" }
        else if m.hints <= 2 { "B" }
        else { "C" }
    } else if m.tick <= c.par_ticks and quota_progress(m.collected, c) * 2 >= quota_total(c) and m.hints == 0 {
        "A (projected)"
    } else if m.hints <= 2 {
        "B (projected)"
    } else {
        "C (projected)"
    }
}

grade_line : Model -> Str
grade_line = |m|
    if m.mode == "sandbox" {
        "GRADE: ungraded - sandbox is unscored; mode contract for a graded quota."
    } else {
        c = contract_def(m.contract_id)
        "GRADE: ${grade_letter(m)} - tick ${U64.to_str(m.tick)}/par ${U64.to_str(c.par_ticks)}, budget ${U64.to_str(m.budget_left)} left, ${U64.to_str(m.hints)} hint(s) used."
    }

danger_line : Model -> Str
danger_line = |m| {
    c = contract_def(m.contract_id)
    if m.mode == "sandbox" {
        "DANGER: none - hazards cannot end a sandbox experiment."
    } else if m.phase == "won" {
        "DANGER: none - contract won; next carries your campaign score onward."
    } else if m.phase == "lost" {
        "DANGER: run lost - next retries with campaign score restored."
    } else if m.tick < deadline_ticks(c) and m.tick + 10 >= deadline_ticks(c) {
        "DANGER: deadline tick ${U64.to_str(deadline_ticks(c))} is ${U64.to_str(deadline_ticks(c) - m.tick)} ticks away - quota ${U64.to_str(quota_progress(m.collected, c))}/${U64.to_str(quota_total(c))}."
    } else if check_hazard_breach(m.grid, c.hazard_y - 1) {
        "DANGER: acid/lava is one row from the hazard line (y>=${U64.to_str(c.hazard_y)}) - contain it in glass now."
    } else if m.budget_left <= 5 {
        "DANGER: budget nearly spent (${U64.to_str(m.budget_left)} left) - erase is free, undo refunds the last edit."
    } else if m.tick > c.par_ticks {
        "DANGER: over par (${U64.to_str(c.par_ticks)}t) - speed bonus gone, deadline tick ${U64.to_str(deadline_ticks(c))} still counts."
    } else {
        "DANGER: none yet - keep acid/lava above y>=${U64.to_str(c.hazard_y)} and meet the quota by tick ${U64.to_str(deadline_ticks(c))}."
    }
}

hint_line : Model -> Str
hint_line = |m|
    if m.mode == "sandbox" {
        "HINT: free in sandbox - type hint."
    } else if m.phase != "in_progress" {
        "HINT: free now - type hint for what next does."
    } else if m.hints > 0 and !Str.starts_with(m.notice, "HINT (-3") {
        "Purchased tip: ${hint_text_for(m)}\nHINT: same tip costs 3 budget each time, ${U64.to_str(m.hints)} used. Hints lower your grade."
    } else {
        "HINT: type hint for a contract tip (costs 3 budget, ${U64.to_str(m.hints)} used; hints lower your grade)."
    }

# Verbatim, state-aware button deck: every label is exactly the command a
# default-controls / text-box / Quake-terminal host should send.
buttons_line : Model -> Str
buttons_line = |m|
    if m.mode == "contract" and m.phase != "in_progress" {
        "Buttons: [next] [reset] [hint] [help] [legend] [blueprints]"
    } else if m.mode == "sandbox" {
        "Buttons: [w] [a] [s] [d] [x] [erase] [step] [run] [undo] [clear] [reset] [mode contract] [help]"
    } else {
        "Buttons: [w] [a] [s] [d] [x] [erase] [step] [run] [undo] [hint] [help] [legend] [reset]"
    }

step_once : Model -> Model
step_once = |m|
    if m.mode == "contract" and m.phase != "in_progress" {
        { ..m, notice: "Contract finished (${m.phase}) - step does nothing. Use next or reset." }
    } else {
        { ..step_once_inner(m), has_undo: Bool.False }
    }

step_once_inner : Model -> Model
step_once_inner = |m| {
    if m.mode == "contract" and m.phase != "in_progress" {
        m
    } else {
        next_tick = m.tick + 1
        ltr = next_tick % 2 == 0
        c0 = contract_def(m.contract_id)
        s0 : Sim
        s0 = {
            grid: m.grid,
            moved: List.repeat(0, grid_size),
            tick: next_tick,
            score: m.score,
            collected: m.collected,
            reactions: m.reactions,
            hopper_lost: m.hopper_lost,
            emit_mat: m.emit_mat,
            sandbox: m.mode == "sandbox",
            req_glass: c0.req_glass,
            req_gold: c0.req_gold,
            req_steam: c0.req_steam,
            req_plant: c0.req_plant,
            req_refined: c0.req_refined,
        }
        s1 = run_emitters(s0)
        s2 = run_machine_pass(s1, ltr)
        s2b = run_density_pass(s2, ltr)
        s2c = run_gravity_pass(s2b, ltr)
        s3 = run_steam_pass(s2c, ltr)
        if m.mode == "sandbox" {
            {
                ..m,
                grid: s3.grid,
                tick: next_tick,
                score: s3.score,
                collected: s3.collected,
                reactions: s3.reactions,
                hopper_lost: s3.hopper_lost,
                notice: "Sandbox tick ${U64.to_str(next_tick)}.",
                overlay: "",
            }
        } else {
            c = contract_def(m.contract_id)
            breached = check_hazard_breach(s3.grid, c.hazard_y)
            lost_hopper = s3.hopper_lost > m.hopper_lost
            next_breaches = if breached { m.breaches + 1 } else { m.breaches }
            if lost_hopper {
                {
                    ..m,
                    grid: s3.grid,
                    tick: next_tick,
                    score: s3.score,
                    collected: s3.collected,
                    reactions: s3.reactions,
                    hopper_lost: s3.hopper_lost,
                    breaches: next_breaches,
                    phase: "lost",
                    notice: "Hazard breach: Hopper destroyed! Use reset to retry.",
                    overlay: "",
                }
            } else if breached {
                {
                    ..m,
                    grid: s3.grid,
                    tick: next_tick,
                    score: s3.score,
                    collected: s3.collected,
                    reactions: s3.reactions,
                    hopper_lost: s3.hopper_lost,
                    breaches: next_breaches,
                    phase: "lost",
                    notice: "Hazard breach! Containment failed. Use reset to retry.",
                    overlay: "",
                }
            } else if contract_met(s3.collected, c) {
                par_bonus = if next_tick <= c.par_ticks { (c.par_ticks - next_tick) * 5 } else { 0 }
                budget_bonus = m.budget_left * 3
                final_score = s3.score + 250 + par_bonus + budget_bonus
                {
                    ..m,
                    grid: s3.grid,
                    tick: next_tick,
                    score: final_score,
                    collected: s3.collected,
                    reactions: s3.reactions,
                    hopper_lost: s3.hopper_lost,
                    phase: "won",
                    notice: "Contract ${U64.to_str(c.id)} complete! +${U64.to_str(250 + par_bonus + budget_bonus)} bonus. Press next to carry ${U64.to_str(final_score)} campaign points onward.",
                    overlay: "",
                }
            } else if next_tick >= deadline_ticks(c) {
                {
                    ..m,
                    grid: s3.grid,
                    tick: next_tick,
                    score: s3.score,
                    collected: s3.collected,
                    reactions: s3.reactions,
                    hopper_lost: s3.hopper_lost,
                    phase: "lost",
                    notice: "Deadline missed at tick ${U64.to_str(next_tick)}/${U64.to_str(deadline_ticks(c))} - quota ${U64.to_str(quota_progress(s3.collected, c))}/${U64.to_str(quota_total(c))}. Press next to retry.",
                    overlay: "",
                }
            } else {
                {
                    ..m,
                    grid: s3.grid,
                    tick: next_tick,
                    score: s3.score,
                    collected: s3.collected,
                    reactions: s3.reactions,
                    hopper_lost: s3.hopper_lost,
                    notice: if collected_total(s3.collected) > collected_total(m.collected) { "Collected! Quota ${U64.to_str(quota_progress(s3.collected, c))}/${U64.to_str(quota_total(c))} at tick ${U64.to_str(next_tick)}/${U64.to_str(deadline_ticks(c))}." } else { "Tick ${U64.to_str(next_tick)}/${U64.to_str(deadline_ticks(c))} (${U64.to_str(s3.reactions)} reactions, quota ${U64.to_str(quota_progress(s3.collected, c))}/${U64.to_str(quota_total(c))})." },
                    overlay: "",
                }
            }
        }
    }
}

step_n : Model, U64 -> Model
step_n = |m, n| {
    clamped = if n < 1 { 1 } else if n > 50 { 50 } else { n }
    List.fold(range_u64(0, clamped), m, |acc, _i| step_once(acc))
}

# Painting, brushes & Bresenham line drawing

paint_single_cost : Model, List(U8), U64, U64, U8 -> { grid : List(U8), cost : U64 }
paint_single_cost = |m, grid, x, y, mat| {
    if x >= grid_w or y >= grid_h {
        { grid, cost: 0 }
    } else {
        existing = get_cell(grid, x, y)
        if existing == mat {
            { grid, cost: 0 }
        } else {
            c = if m.mode == "sandbox" { 0 } else { mat_cost(mat) }
            { grid: set_cell(grid, x, y, mat), cost: c }
        }
    }
}

apply_brush : Model, U64, U64, U8 -> { grid : List(U8), cost : U64 }
apply_brush = |m, cx, cy, mat| {
    r = if m.brush <= 1 { 0 } else { m.brush - 1 }
    min_x = if cx > r { cx - r } else { 0 }
    max_x = if cx + r < grid_w { cx + r } else { grid_w - 1 }
    min_y = if cy > r { cy - r } else { 0 }
    max_y = if cy + r < grid_h { cy + r } else { grid_h - 1 }
    List.fold(range_u64(min_y, max_y + 1), { grid: m.grid, cost: 0 }, |acc_y, y|
        List.fold(range_u64(min_x, max_x + 1), acc_y, |acc, x| {
            res = paint_single_cost(m, acc.grid, x, y, mat)
            { grid: res.grid, cost: acc.cost + res.cost }
        }))
}

paint_at : Model, U8, U64, U64 -> Model
paint_at = |m, mat, x, y| {
    if m.mode == "contract" and m.phase != "in_progress" {
        { ..m, notice: "Contract finished (${m.phase}). Use reset or contract <1-4> to play again." }
    } else if m.mode == "contract" and is_quota_mat(mat) {
        { ..m, notice: "${mat_name(mat)} is a quota good: produce it with your factory, painting it is not allowed in contract mode." }
    } else if x >= grid_w or y >= grid_h {
        { ..m, notice: "Coordinates out of bounds (0..23, 0..13)." }
    } else {
        res = apply_brush(m, x, y, mat)
        if m.mode == "contract" and res.cost > m.budget_left {
            {
                ..m,
                notice: "Insufficient budget (need ${U64.to_str(res.cost)}, have ${U64.to_str(m.budget_left)}).",
                overlay: "",
            }
        } else {
            next_budget = if m.mode == "sandbox" { m.budget_left } else { m.budget_left - res.cost }
            next_emit = if mat == m_emit { m.emit_mat } else { m.emit_mat }
            {
                ..m,
                undo_grid: m.grid,
                undo_budget: m.budget_left,
                has_undo: Bool.True,
                grid: res.grid,
                budget_left: next_budget,
                cursor_x: x,
                cursor_y: y,
                emit_mat: next_emit,
                notice: "Painted ${mat_name(mat)} at (${U64.to_str(x)},${U64.to_str(y)}).",
                overlay: "",
            }
        }
    }
}

line_points : U64, U64, U64, U64 -> List({ x : U64, y : U64 })
line_points = |x1, y1, x2, y2| {
    dx = RocNum.abs_diff(x1, x2)
    dy = RocNum.abs_diff(y1, y2)
    steps = if dx > dy { dx } else { dy }
    if steps == 0 {
        [{ x: x1, y: y1 }]
    } else {
        List.map(range_u64(0, steps + 1), |i| {
            nx = if x2 >= x1 { x1 + (dx * i + steps / 2) / steps }
            else { x1 - (dx * i + steps / 2) / steps }
            ny = if y2 >= y1 { y1 + (dy * i + steps / 2) / steps }
            else { y1 - (dy * i + steps / 2) / steps }
            { x: nx, y: ny }
        })
    }
}

paint_line : Model, U8, U64, U64, U64, U64 -> Model
paint_line = |m, mat, x1, y1, x2, y2| {
    if m.mode == "contract" and (m.phase != "in_progress" or is_quota_mat(mat)) {
        { ..m, notice: "Quota goods must be produced, not painted, in contract mode (and finished contracts are frozen)." }
    } else if x1 >= grid_w or y1 >= grid_h or x2 >= grid_w or y2 >= grid_h {
        { ..m, notice: "Line endpoints out of bounds (0..23, 0..13)." }
    } else {
        pts = line_points(x1, y1, x2, y2)
        res = List.fold(pts, { grid: m.grid, cost: 0 }, |acc, p| {
            step = paint_single_cost(m, acc.grid, p.x, p.y, mat)
            { grid: step.grid, cost: acc.cost + step.cost }
        })
        if m.mode == "contract" and res.cost > m.budget_left {
            {
                ..m,
                notice: "Line needs ${U64.to_str(res.cost)} budget, have ${U64.to_str(m.budget_left)}.",
                overlay: "",
            }
        } else {
            next_budget = if m.mode == "sandbox" { m.budget_left } else { m.budget_left - res.cost }
            {
                ..m,
                undo_grid: m.grid,
                undo_budget: m.budget_left,
                has_undo: Bool.True,
                grid: res.grid,
                budget_left: next_budget,
                cursor_x: x2,
                cursor_y: y2,
                notice: "Drew ${mat_name(mat)} line (${U64.to_str(x1)},${U64.to_str(y1)})->(${U64.to_str(x2)},${U64.to_str(y2)}).",
                overlay: "",
            }
        }
    }
}

# Blueprint management & ID-graph triple export

find_blueprint : List(Blueprint), Str -> Try(Blueprint, [NotFound])
find_blueprint = |bps, name|
    List.fold(bps, Err(NotFound), |acc, bp| match acc {
        Ok(found) => Ok(found)
        Err(_) => if bp.name == name { Ok(bp) } else { Err(NotFound) }
    })

sanitize_bp_name : Str -> Str
sanitize_bp_name = |raw| {
    bytes = List.keep_if(Str.to_utf8(trim_ws(raw)), |b|
        (b >= 97 and b <= 122)
            or (b >= 65 and b <= 90)
            or (b >= 48 and b <= 57)
            or b == 95
            or b == 45)
    RocText.text_of(bytes)
}

load_blueprint : Model, Str -> Model
load_blueprint = |m, raw_name| {
    name = trim_ws(raw_name)
    match find_blueprint(m.blueprints, name) {
        Err(_) => { ..m, notice: "Blueprint not found: ${name}. Try 'blueprints'." }
        Ok(bp) => {
            bp_cost = List.fold(Str.to_utf8(bp.cells), 0, |acc, b| if is_valid_mat(b) and b != m_empty { acc + mat_cost(b) } else { acc })
            bp_has_quota = List.any(Str.to_utf8(bp.cells), is_quota_mat)
            if m.mode == "contract" and (m.phase != "in_progress" or bp_has_quota or bp_cost > m.budget_left) {
                { ..m, notice: "Blueprint '${bp.name}' rejected in contract mode: quota goods must be produced and stamping costs ${U64.to_str(bp_cost)} budget (have ${U64.to_str(m.budget_left)})." }
            } else {
            ox = if m.cursor_x + bp.w <= grid_w { m.cursor_x } else if grid_w > bp.w { grid_w - bp.w } else { 0 }
            oy = if m.cursor_y + bp.h <= grid_h { m.cursor_y } else if grid_h > bp.h { grid_h - bp.h } else { 0 }
            cells = Str.to_utf8(bp.cells)
            next_grid = List.fold(range_u64(0, bp.h), m.grid, |g_row, ry|
                List.fold(range_u64(0, bp.w), g_row, |g, rx| {
                    idx = ry * bp.w + rx
                    b = List.get(cells, idx) ?? m_empty
                    if is_valid_mat(b) { set_cell(g, ox + rx, oy + ry, b) } else { g }
                }))
            {
                ..m,
                undo_grid: m.grid,
                undo_budget: m.budget_left,
                has_undo: Bool.True,
                grid: next_grid,
                budget_left: if m.mode == "sandbox" { m.budget_left } else { m.budget_left - bp_cost },
                notice: "Loaded blueprint '${bp.name}' at (${U64.to_str(ox)},${U64.to_str(oy)})${if m.mode == "sandbox" { "" } else { " for ${U64.to_str(bp_cost)} budget" }}.",
                overlay: "",
            }
            }
        }
    }
}

save_blueprint : Model, Str -> Model
save_blueprint = |m, raw_name| {
    name = sanitize_bp_name(raw_name)
    if Str.count_utf8_bytes(name) == 0 {
        { ..m, notice: "Invalid blueprint name (use letters, digits, _, -)." }
    } else {
        bw = 6
        bh = 4
        ox = if m.cursor_x + bw <= grid_w { m.cursor_x } else { grid_w - bw }
        oy = if m.cursor_y + bh <= grid_h { m.cursor_y } else { grid_h - bh }
        bytes = List.fold(range_u64(0, bh), [], |acc_y, ry|
            List.fold(range_u64(0, bw), acc_y, |acc, rx|
                List.append(acc, get_cell(m.grid, ox + rx, oy + ry))))
        bp : Blueprint
        bp = { name, w: bw, h: bh, cells: RocText.text_of(bytes) }
        upd = List.fold(m.blueprints, { list: [], replaced: Bool.False }, |acc, existing|
            if existing.name == name {
                { list: List.append(acc.list, bp), replaced: Bool.True }
            } else {
                { list: List.append(acc.list, existing), replaced: acc.replaced }
            })
        next_bps = if upd.replaced { upd.list } else { List.append(upd.list, bp) }
        {
            ..m,
            blueprints: next_bps,
            notice: "Saved 6x4 blueprint '${name}' from (${U64.to_str(ox)},${U64.to_str(oy)}).",
            overlay: "",
        }
    }
}

blueprint_triples : Blueprint -> Str
blueprint_triples = |bp| {
    subject = "id.sand-factory/v1:blueprint:${bp.name}"
    rle = encode_rle(Str.to_utf8(bp.cells))
    dims = "${U64.to_str(bp.w)}x${U64.to_str(bp.h)}"
    Str.join_with([
        "${subject}\ttype\t${Workspace.quote_json("blueprint")}",
        "${subject}\tname\t${Workspace.quote_json(bp.name)}",
        "${subject}\tdims\t${Workspace.quote_json(dims)}",
        "${subject}\trle\t${Workspace.quote_json(rle)}",
    ], "\n")
}

export_blueprint : Model, Str -> Model
export_blueprint = |m, raw_name| {
    name = trim_ws(raw_name)
    triples = if Str.count_utf8_bytes(name) == 0 {
        subject = "id.sand-factory/v1:factory:seed-${U64.to_str(m.seed)}-c${U64.to_str(m.contract_id)}"
        grid_rle = encode_rle(m.grid)
        bp_lines = List.map(m.blueprints, blueprint_triples)
        header = [
            "${subject}\ttype\t${Workspace.quote_json("contraption")}",
            "${subject}\tcontract\t${U64.to_str(m.contract_id)}",
            "${subject}\ttick\t${U64.to_str(m.tick)}",
            "${subject}\tscore\t${U64.to_str(if m.mode == "sandbox" { 0 } else { m.score })}",
            "${subject}\trle\t${Workspace.quote_json(grid_rle)}",
        ]
        Str.join_with(List.concat(header, bp_lines), "\n")
    } else {
        match find_blueprint(m.blueprints, name) {
            Ok(bp) => blueprint_triples(bp)
            Err(_) => ""
        }
    }
    if Str.count_utf8_bytes(triples) == 0 {
        { ..m, notice: "Blueprint not found for export: ${name}." }
    } else {
        {
            ..m,
            exported_bp: triples,
            overlay: "ID-GRAPH EXPORT (id.sand-factory/v1):\n${triples}",
            notice: "Exported ID-graph triples (${U64.to_str(List.len(Str.split_on(triples, "\n")))} lines).",
        }
    }
}

# RLE encoding & decoding for canonical SF1 snapshots

encode_rle : List(U8) -> Str
encode_rle = |bytes| {
    if List.len(bytes) == 0 {
        ""
    } else {
        first = List.get(bytes, 0) ?? m_empty
        rest = List.drop_first(bytes, 1)
        state = List.fold(rest, { out: "", cur: first, count: 1 }, |acc, b|
            if b == acc.cur {
                { ..acc, count: acc.count + 1 }
            } else {
                chunk = if acc.count == 1 { mat_char(acc.cur) } else { "${U64.to_str(acc.count)}${mat_char(acc.cur)}" }
                { out: "${acc.out}${chunk}", cur: b, count: 1 }
            })
        tail = if state.count == 1 { mat_char(state.cur) } else { "${U64.to_str(state.count)}${mat_char(state.cur)}" }
        "${state.out}${tail}"
    }
}

is_digit : U8 -> Bool
is_digit = |b| b >= 48 and b <= 57

decode_rle : Str, U64 -> Try(List(U8), [BadRle])
decode_rle = |rle, expected_len| {
    bytes = Str.to_utf8(rle)
    res = List.fold(bytes, { ok: Bool.True, out: [], count: 0, has_count: Bool.False }, |acc, b| {
        if !acc.ok {
            acc
        } else if is_digit(b) {
            digit = U64.from_str(RocText.text_of([b])) ?? 0
            next_count = acc.count * 10 + digit
            if next_count > expected_len {
                { ..acc, ok: Bool.False }
            } else {
                { ..acc, count: next_count, has_count: Bool.True }
            }
        } else if is_valid_mat(b) {
            rep = if acc.has_count { acc.count } else { 1 }
            if rep == 0 or List.len(acc.out) + rep > expected_len {
                { ..acc, ok: Bool.False }
            } else {
                { ok: Bool.True, out: List.concat(acc.out, List.repeat(b, rep)), count: 0, has_count: Bool.False }
            }
        } else {
            { ..acc, ok: Bool.False }
        }
    })
    if res.ok and !res.has_count and List.len(res.out) == expected_len {
        Ok(res.out)
    } else {
        Err(BadRle)
    }
}

encode_blueprints : List(Blueprint) -> Str
encode_blueprints = |bps| {
    encoded = List.map(bps, |bp|
        "${bp.name}@${U64.to_str(bp.w)}x${U64.to_str(bp.h)}@${encode_rle(Str.to_utf8(bp.cells))}")
    Str.join_with(encoded, ";")
}

decode_blueprints : Str -> Try(List(Blueprint), [BadBlueprints])
decode_blueprints = |raw|
    if Str.count_utf8_bytes(raw) == 0 {
        Ok(starter_blueprints)
    } else {
        parts = Str.split_on(raw, ";")
        res = List.fold(parts, Ok([]), |acc, part| match acc {
            Err(e) => Err(e)
            Ok(list) => {
                fields = Str.split_on(part, "@")
                match fields {
                    [name, dims, rle] => {
                        if Str.count_utf8_bytes(name) == 0 or sanitize_bp_name(name) != name {
                            Err(BadBlueprints)
                        } else {
                            match Str.split_on(dims, "x") {
                                [ws, hs] => {
                                    match (U64.from_str(ws), U64.from_str(hs)) {
                                        (Ok(w), Ok(h)) => {
                                            if w == 0 or h == 0 or w > grid_w or h > grid_h {
                                                Err(BadBlueprints)
                                            } else {
                                                match decode_rle(rle, w * h) {
                                                    Ok(cells) => Ok(List.append(list, { name, w, h, cells: RocText.text_of(cells) }))
                                                    Err(_) => Err(BadBlueprints)
                                                }
                                            }
                                        }
                                        _ => Err(BadBlueprints)
                                    }
                                }
                                _ => Err(BadBlueprints)
                            }
                        }
                    }
                    _ => Err(BadBlueprints)
                }
            }
        })
        match res {
            Ok(list) => if List.len(list) == 0 { Err(BadBlueprints) } else { Ok(list) }
            Err(e) => Err(e)
        }
    }

snapshot : Model -> Str
snapshot = |m| {
    mode_ch = if m.mode == "sandbox" { "s" } else { "c" }
    phase_ch = if m.phase == "won" { "w" } else if m.phase == "lost" { "l" } else { "i" }
    col = m.collected
    stats = "${U64.to_str(col.glass)}.${U64.to_str(col.gold)}.${U64.to_str(col.steam)}.${U64.to_str(col.plant)}.${U64.to_str(col.sand)}.${U64.to_str(col.water)}.${U64.to_str(col.refined)}"
    meta = "${U64.to_str(m.cursor_x)}.${U64.to_str(m.cursor_y)}.${U64.to_str(m.brush)}.${mat_char(m.tool)}.${mat_char(m.emit_mat)}.${U64.to_str(m.reactions)}.${U64.to_str(m.breaches)}.${U64.to_str(m.hopper_lost)}.${U64.to_str(m.campaign)}.${U64.to_str(m.hints)}"
    grid_rle = encode_rle(m.grid)
    bp_str = encode_blueprints(m.blueprints)
    "SF1:${U64.to_str(m.seed)}:${mode_ch}:${U64.to_str(m.contract_id)}:${phase_ch}:${U64.to_str(m.tick)}:${U64.to_str(m.budget_left)}:${U64.to_str(m.score)}:${stats}:${meta}:${grid_rle}=${bp_str}"
}

# Reachable-state validation for snapshots: a forged SF1 line must describe
# a state play can actually reach (phase/quota/deadline consistency, budget
# and hint accounting, score bounded by collections, canonical RLE/numbers,
# starter blueprints present at 6x4). Legacy 8/9-field meta still restores.
canonical_num : Str -> Bool
canonical_num = |text| {
    bytes = Str.to_utf8(text)
    List.len(bytes) > 0
        and (List.len(bytes) == 1 or (List.get(bytes, 0) ?? 48) != 48)
        and List.all(bytes, is_digit)
}

all_canonical : List(Str) -> Bool
all_canonical = |fields| List.all(fields, canonical_num)

capped_points : Collected, ContractDef -> U64
capped_points = |col, c|
    (if col.glass > c.req_glass { c.req_glass } else { col.glass }) * 20
        + (if col.gold > c.req_gold { c.req_gold } else { col.gold }) * 25
        + (if col.steam > c.req_steam { c.req_steam } else { col.steam }) * 15
        + (if col.plant > c.req_plant { c.req_plant } else { col.plant }) * 20
        + (if col.refined > c.req_refined { c.req_refined } else { col.refined }) * 35

sandbox_points : Collected -> U64
sandbox_points = |col|
    col.glass * 20 + col.gold * 25 + col.steam * 15 + col.plant * 20
        + col.sand * 5 + col.water * 5 + col.refined * 35

blueprints_reachable : List(Blueprint) -> Bool
blueprints_reachable = |bps| {
    names = List.map(bps, |bp| bp.name)
    unique = List.fold(names, { seen: [], ok: Bool.True }, |acc, name|
        if List.any(acc.seen, |seen_name| seen_name == name) {
            { seen: acc.seen, ok: Bool.False }
        } else {
            { seen: List.append(acc.seen, name), ok: acc.ok }
        }).ok
    List.len(bps) >= 3 and List.len(bps) <= 64 and unique
        and List.get(names, 0) == Ok("smelter")
        and List.get(names, 1) == Ok("separator")
        and List.get(names, 2) == Ok("acid_trap")
        and List.all(bps, |bp| bp.w == 6 and bp.h == 4 and Str.count_utf8_bytes(bp.name) > 0 and sanitize_bp_name(bp.name) == bp.name)
}

reachable_state : Model -> Bool
reachable_state = |m| {
    col = m.collected
    if m.tick > 1000000 or m.hints > 31 or m.campaign > 100000 or m.reactions > 336000000
        or col.glass > 336000000 or col.gold > 336000000 or col.steam > 336000000
        or col.plant > 336000000 or col.sand > 336000000 or col.water > 336000000 or col.refined > 336000000 {
        Bool.False
    } else {
        c = contract_def(m.contract_id)
        quota = contract_met(col, c)
        breach = check_hazard_breach(m.grid, c.hazard_y)
        # Allowance for pre-YO scoring (reaction points, sand/water points,
        # furnace premium) so legacy snapshots keep restoring.
        legacy = m.reactions * 15 + col.glass * 15 + col.sand * 5 + col.water * 5
        par_bonus = if m.tick <= c.par_ticks { (c.par_ticks - m.tick) * 5 } else { 0 }
        common = m.seed < 1000000 and m.budget_left <= c.budget
            and m.budget_left + m.hints * 3 <= c.budget
            and m.emit_mat == c.emit_mat and blueprints_reachable(m.blueprints)
            and m.breaches <= 1 and m.hopper_lost <= 336 and m.reactions <= m.tick * 336
            and col.glass <= m.tick * 336 and col.gold <= m.tick * 336
            and col.steam <= m.tick * 336 and col.plant <= m.tick * 336
            and col.sand <= m.tick * 336 and col.water <= m.tick * 336
            and col.refined <= m.tick * 336 and collected_total(col) <= m.tick * 672
        phase_ok = if m.mode == "sandbox" {
            m.phase == "in_progress" and m.score <= sandbox_points(col) + legacy
        } else if m.phase == "won" {
            m.tick >= 1 and m.tick <= deadline_ticks(c) and quota and !breach
                and m.breaches == 0 and m.hopper_lost == 0
                and m.score >= m.campaign + 250
                and m.score <= m.campaign + capped_points(col, c) + legacy + 250 + par_bonus + m.budget_left * 3
        } else if m.phase == "lost" {
            m.tick >= 1 and m.tick <= deadline_ticks(c)
                and (breach or m.hopper_lost > 0 or m.tick == deadline_ticks(c))
                and (!quota or breach or m.hopper_lost > 0)
                and m.score <= m.campaign + capped_points(col, c) + legacy
        } else {
            m.tick < deadline_ticks(c) and !quota and m.breaches == 0 and m.hopper_lost == 0
                and m.score <= m.campaign + capped_points(col, c) + legacy
        }
        common and phase_ok and (m.mode == "sandbox" or m.score >= m.campaign)
    }
}


restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, "=") {
        [main_part, bp_part] => {
            fields = Str.split_on(main_part, ":")
            match fields {
                ["SF1", seed_s, mode_ch, cid_s, phase_ch, tick_s, budget_s, score_s, stats_s, meta_s, rle_s] => {
                    mode_ok = mode_ch == "c" or mode_ch == "s"
                    phase_ok = phase_ch == "i" or phase_ch == "w" or phase_ch == "l"
                    if !mode_ok or !phase_ok {
                        init(0)
                    } else {
                        parsed = (
                            U64.from_str(seed_s),
                            U64.from_str(cid_s),
                            U64.from_str(tick_s),
                            U64.from_str(budget_s),
                            U64.from_str(score_s),
                        )
                        match parsed {
                            (Ok(seed), Ok(cid), Ok(tick), Ok(budget), Ok(score)) => {
                                if cid < 1 or cid > 4 or seed >= 1000000 {
                                    init(0)
                                } else {
                                    meta_norm = if List.len(Str.split_on(meta_s, ".")) == 8 { "${meta_s}.0.0" } else if List.len(Str.split_on(meta_s, ".")) == 9 { "${meta_s}.0" } else { meta_s }
                                    match (Str.split_on(stats_s, "."), Str.split_on(meta_norm, ".")) {
                                        ([g_s, go_s, st_s, pl_s, sa_s, wa_s, rf_s], [cx_s, cy_s, br_s, tl_s, em_s, rx_s, brc_s, hl_s, cp_s, hi_s]) => {
                                            nums_ok = (
                                                U64.from_str(g_s),
                                                U64.from_str(go_s),
                                                U64.from_str(st_s),
                                                U64.from_str(pl_s),
                                                U64.from_str(sa_s),
                                                U64.from_str(wa_s),
                                                U64.from_str(rf_s),
                                            )
                                            mnums = (
                                                U64.from_str(cx_s),
                                                U64.from_str(cy_s),
                                                U64.from_str(br_s),
                                                U64.from_str(rx_s),
                                                U64.from_str(brc_s),
                                                U64.from_str(hl_s),
                                                U64.from_str(cp_s),
                                                U64.from_str(hi_s),
                                            )
                                            match (nums_ok, mnums, parse_mat(tl_s), parse_mat(em_s), decode_rle(rle_s, grid_size), decode_blueprints(bp_part)) {
                                                ((Ok(gl), Ok(go), Ok(st), Ok(pl), Ok(sa), Ok(wa), Ok(rf)), (Ok(cx), Ok(cy), Ok(br), Ok(rx), Ok(brc), Ok(hl), Ok(cp), Ok(hi)), Ok(tool), Ok(emit_mat), Ok(grid), Ok(bps)) => {
                                                    if cx >= grid_w or cy >= grid_h or br < 1 or br > 3 {
                                                        init(0)
                                                    } else {
                                                        candidate = {
                                                            seed: seed % 1000000,
                                                            grid,
                                                            tick,
                                                            mode: if mode_ch == "s" { "sandbox" } else { "contract" },
                                                            contract_id: cid,
                                                            phase: if phase_ch == "w" { "won" } else if phase_ch == "l" { "lost" } else { "in_progress" },
                                                            budget_left: budget,
                                                            score,
                                                            campaign: cp,
                                                            hints: hi,
                                                            collected: { glass: gl, gold: go, steam: st, plant: pl, sand: sa, water: wa, refined: rf },
                                                            cursor_x: cx,
                                                            cursor_y: cy,
                                                            tool,
                                                            brush: br,
                                                            emit_mat,
                                                            reactions: rx,
                                                            breaches: brc,
                                                            hopper_lost: hl,
                                                            notice: "Restored SF1 snapshot (tick ${U64.to_str(tick)}).",
                                                            blueprints: bps,
                                                            undo_grid: grid,
                                                            undo_budget: budget,
                                                            has_undo: Bool.False,
                                                            exported_bp: "",
                                                            overlay: "",
                                                        }
                                                        if reachable_state(candidate)
                                                            and encode_rle(grid) == rle_s
                                                            and (Str.count_utf8_bytes(bp_part) == 0 or encode_blueprints(bps) == bp_part)
                                                            and all_canonical([seed_s, cid_s, tick_s, budget_s, score_s, g_s, go_s, st_s, pl_s, sa_s, wa_s, rf_s, cx_s, cy_s, br_s, rx_s, brc_s, hl_s, cp_s, hi_s]) {
                                                            candidate
                                                        } else {
                                                            init(0)
                                                        }
                                                    }
                                                }
                                                _ => init(0)
                                            }
                                        }
                                        _ => init(0)
                                    }
                                }
                            }
                            _ => init(0)
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

# Command handling

move_cursor : Model, Str -> Model
move_cursor = |m, dir| {
    if dir == "w" and m.cursor_y > 0 { { ..m, cursor_y: m.cursor_y - 1, overlay: "" } }
    else if dir == "s" and m.cursor_y + 1 < grid_h { { ..m, cursor_y: m.cursor_y + 1, overlay: "" } }
    else if dir == "a" and m.cursor_x > 0 { { ..m, cursor_x: m.cursor_x - 1, overlay: "" } }
    else if dir == "d" and m.cursor_x + 1 < grid_w { { ..m, cursor_x: m.cursor_x + 1, overlay: "" } }
    else { { ..m, notice: "Cursor is at the edge (${U64.to_str(m.cursor_x)},${U64.to_str(m.cursor_y)}) - it cannot move ${dir}." } }
}

help_text : Str
help_text =
    Str.join_with([
        "COMMANDS:",
        "  paint <mat> <x> <y>         Paint material at (x,y) with brush radius",
        "  line <mat> <x1> <y1> <x2> <y2>  Draw straight line of material",
        "  brush <1-3>                 Set brush radius",
        "  tool <mat>                  Select active material for place (x)",
        "  w / a / s / d               Move cursor; x/place puts tool; erase clears",
        "  step [N]                    Advance simulation 1..50 ticks",
        "  mode <contract|sandbox>     Sandbox is unscored; contract restarts this contract, campaign kept",
        "  contract <1-4>              Replay an unlocked contract (later contracts are locked until won)",
        "  blueprints                  List built-in and saved blueprints",
        "  blueprint load <name>       Stamp blueprint at cursor",
        "  blueprint save <name>       Save 6x4 region at cursor",
        "  blueprint export [name]     Emit shareable ID-graph triples",
        "  undo | clear | reset        Undo edit, clear interior, or restart",
        "  next | run                  Next contract (score carries) / retry after loss; run = step 10",
        "  hint                        Contract tip, costs 3 budget (free in sandbox / after finish)",
        "  up/down/left/right, ^v<>    Move cursor (same as w/s/a/d)",
        "  legend | help               Material table / this help",
    ], "\n")

legend_text : Str
legend_text =
    Str.join_with([
        "MATERIALS (symbol  name  cost):",
        "  . empty(0)   # stone(1)   s sand(1)    ~ water(1)   ^ fire(2)",
        "  S steam(2)   a acid(3)    w wood(1)    o oil(2)     g glass(1)",
        "  i iron(2)    L lava(3)    * ice(2)     p plant(2)   G gold(3)",
        "  > right(2)   < left(2)    E emit(4)    C hopper(4)  F furnace(5)",
        "REACTIONS:",
        "  Lava+Water -> Stone+Steam   Lava+Sand -> Glass   Fire+Ice -> Water",
        "  Fire+Oil/Wood -> Chain Fire  Water+Seed -> Plant",
        "  Acid dissolves Wood/Stone/Iron slowly (NEVER Glass!)",
        "  Conveyors (>/<) push solids into Furnace (F) or Hopper (C).",
    ], "\n")

blueprints_list_text : List(Blueprint) -> Str
blueprints_list_text = |bps| {
    lines = List.map(bps, |bp| "  - ${bp.name} (${U64.to_str(bp.w)}x${U64.to_str(bp.h)})")
    Str.join_with(List.concat(["BLUEPRINTS (blueprint load <name>):"], lines), "\n")
}

update : Model, U64, Str -> Model
update = |m, _pid, raw_line| {
    line = trim_ws(Str.join_with(Str.split_on(raw_line, "\t"), " "))
    if Str.count_utf8_bytes(line) == 0 {
        { ..m, notice: "Empty command - type help for commands, or step to advance." }
    } else {
        tokens = List.keep_if(Str.split_on(line, " "), |t| Str.count_utf8_bytes(t) > 0)
        cmd = to_lower_ascii(List.get(tokens, 0) ?? "")
        n_tok = List.len(tokens)
        bad_arity = if cmd == "step" or cmd == "tick" {
            n_tok > 2
        } else if cmd == "brush" or cmd == "tool" or cmd == "mode" or cmd == "contract" {
            n_tok != 2
        } else if cmd == "paint" {
            n_tok != 4
        } else if cmd == "line" {
            n_tok != 6
        } else if cmd == "blueprint" {
            sub0 = to_lower_ascii(List.get(tokens, 1) ?? "")
            if sub0 == "export" { n_tok < 2 or n_tok > 3 }
            else if sub0 == "list" { n_tok != 2 }
            else { n_tok != 3 }
        } else if List.any(["reset", "hint", "clear", "undo", "help", "legend", "blueprints", "next", "run", "w", "a", "s", "d", "up", "down", "left", "right", "^", "v", "<", ">", "x", "place", "erase"], |known| known == cmd) {
            n_tok != 1
        } else {
            Bool.False
        }
        if bad_arity {
            { ..m, notice: "Usage: '${line}' has the wrong number of words - type help for exact commands. Nothing changed." }
        } else if cmd == "reset" {
            base = init_contract(m.seed, m.contract_id, m.blueprints)
            if m.mode == "sandbox" {
                { ..base, mode: "sandbox", grid: empty_framed_grid, score: 0, campaign: m.campaign, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Sandbox reset (unscored; blueprints, tool, brush and cursor kept)." }
            } else {
                { ..base, score: m.campaign, campaign: m.campaign, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Reset. Campaign score ${U64.to_str(m.campaign)} kept; blueprints, tool, brush and cursor kept. ${base.notice}" }
            }
        } else if cmd == "hint" {
            if m.mode == "contract" and m.phase == "in_progress" and m.budget_left < 3 {
                { ..m, notice: "Hint costs 3 budget - you have ${U64.to_str(m.budget_left)}. Nothing changed." }
            } else if m.mode == "contract" and m.phase == "in_progress" {
                { ..m, budget_left: m.budget_left - 3, hints: m.hints + 1, notice: "HINT (-3 budget, ${U64.to_str(m.hints + 1)} used): ${hint_text_for(m)}", overlay: "" }
            } else {
                { ..m, notice: "HINT: ${hint_text_for(m)}", overlay: "" }
            }
        } else if cmd == "clear" and m.mode == "contract" and m.phase != "in_progress" {
            { ..m, notice: "Contract finished (${m.phase}). Use next or reset - the final factory stays on show." }
        } else if cmd == "clear" {
            {
                ..m,
                undo_grid: m.grid,
                undo_budget: m.budget_left,
                has_undo: Bool.True,
                grid: empty_framed_grid,
                notice: "Cleared interior grid (undo available).",
                overlay: "",
            }
        } else if cmd == "undo" {
            if m.has_undo {
                {
                    ..m,
                    grid: m.undo_grid,
                    budget_left: m.undo_budget,
                    has_undo: Bool.False,
                    notice: "Undid last edit.",
                    overlay: "",
                }
            } else {
                { ..m, notice: "Nothing to undo." }
            }
        } else if cmd == "help" {
            { ..m, overlay: help_text, notice: "Showing help." }
        } else if cmd == "legend" {
            { ..m, overlay: legend_text, notice: "Showing material legend." }
        } else if cmd == "blueprints" {
            { ..m, overlay: blueprints_list_text(m.blueprints), notice: "${U64.to_str(List.len(m.blueprints))} blueprints available." }
        } else if cmd == "next" {
            if m.mode == "contract" and m.phase == "won" and m.contract_id < 4 {
                base = init_contract(m.seed, m.contract_id + 1, m.blueprints)
                { ..base, score: m.score, campaign: m.score, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Campaign score ${U64.to_str(m.score)} carried over. ${base.notice}" }
            } else if m.mode == "contract" and m.phase == "won" {
                base = init_contract(m.seed + 1, 1, m.blueprints)
                { ..base, score: m.score, campaign: m.score, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "CAMPAIGN COMPLETE! Final score ${U64.to_str(m.score)}. New Game+ Contract 1 on seed ${U64.to_str(base.seed)} (new layout) - beat it again for more." }
            } else if m.mode == "contract" and m.phase == "lost" {
                base = init_contract(m.seed, m.contract_id, m.blueprints)
                { ..base, score: m.campaign, campaign: m.campaign, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Retry Contract ${U64.to_str(m.contract_id)} - campaign score ${U64.to_str(m.campaign)} restored, failed-attempt points discarded." }
            } else {
                { ..m, notice: "Next opens after a contract is won (next contract) or lost (retry)." }
            }
        } else if cmd == "run" {
            step_n(m, 10)
        } else if cmd == "w" or cmd == "a" or cmd == "s" or cmd == "d" or cmd == "up" or cmd == "down" or cmd == "left" or cmd == "right" or cmd == "^" or cmd == "v" or cmd == "<" or cmd == ">" {
            move_cursor(m, if cmd == "up" or cmd == "^" { "w" } else if cmd == "down" or cmd == "v" { "s" } else if cmd == "left" or cmd == "<" { "a" } else if cmd == "right" or cmd == ">" { "d" } else { cmd })
        } else if cmd == "x" or cmd == "place" {
            paint_at(m, m.tool, m.cursor_x, m.cursor_y)
        } else if cmd == "erase" {
            paint_at(m, m_empty, m.cursor_x, m.cursor_y)
        } else if cmd == "tick" or cmd == "step" {
            match List.get(tokens, 1) {
                Err(_) => step_once(m)
                Ok(n_s) => match U64.from_str(n_s) {
                    Ok(n) => if n >= 1 and n <= 50 {
                        step_n(m, n)
                    } else {
                        { ..m, notice: "Usage: step [1..50] - ${U64.to_str(n)} is out of range, nothing stepped." }
                    }
                    Err(_) => { ..m, notice: "Usage: step [1..50]" }
                }
            }
        } else if cmd == "brush" {
            match List.get(tokens, 1) {
                Ok(r_s) => match U64.from_str(r_s) {
                    Ok(r) => if r >= 1 and r <= 3 {
                        { ..m, brush: r, notice: "Brush radius set to ${U64.to_str(r)}.", overlay: "" }
                    } else {
                        { ..m, notice: "Brush must be 1..3." }
                    }
                    Err(_) => { ..m, notice: "Usage: brush <1-3>" }
                }
                Err(_) => { ..m, notice: "Usage: brush <1-3>" }
            }
        } else if cmd == "tool" {
            match List.get(tokens, 1) {
                Ok(mat_s) => match parse_mat(mat_s) {
                    Ok(mat) => { ..m, tool: mat, notice: "Tool set to ${mat_name(mat)} (${mat_char(mat)}).", overlay: "" }
                    Err(_) => { ..m, notice: "Unknown material: ${mat_s}. Try 'legend'." }
                }
                Err(_) => { ..m, notice: "Usage: tool <mat>" }
            }
        } else if cmd == "mode" {
            match List.get(tokens, 1) {
                Ok(md) => {
                    low = to_lower_ascii(md)
                    if low == "sandbox" and m.mode == "sandbox" {
                        { ..m, notice: "Already in sandbox (unscored) - reset clears the grid. Nothing changed." }
                    } else if low == "sandbox" {
                        { ..m, mode: "sandbox", phase: "in_progress", score: 0, collected: zero_collected, notice: "Sandbox mode: unlimited budget, no hazards, unscored - contract progress discarded, campaign score ${U64.to_str(m.campaign)} kept for mode contract.", overlay: "" }
                    } else if low == "contract" and m.mode == "contract" {
                        { ..m, notice: "Already in contract mode - reset restarts this contract. Nothing changed." }
                    } else if low == "contract" {
                        base = init_contract(m.seed, m.contract_id, m.blueprints)
                        { ..base, score: m.campaign, campaign: m.campaign, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Contract mode: sandbox edits discarded, campaign score ${U64.to_str(m.campaign)} kept. ${base.notice}" }
                    } else {
                        { ..m, notice: "Usage: mode <contract|sandbox>" }
                    }
                }
                Err(_) => { ..m, notice: "Usage: mode <contract|sandbox>" }
            }
        } else if cmd == "contract" {
            match List.get(tokens, 1) {
                Ok(c_s) => match U64.from_str(c_s) {
                    Ok(cid) => if cid > m.contract_id and cid <= 4 {
                        { ..m, notice: "Contract ${U64.to_str(cid)} is locked - win Contract ${U64.to_str(m.contract_id)} and use next to unlock it. Nothing changed." }
                    } else if cid >= 1 and cid <= 4 {
                        base = init_contract(m.seed, cid, m.blueprints)
                        if cid == m.contract_id {
                            { ..base, score: m.campaign, campaign: m.campaign, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Contract ${U64.to_str(cid)} restarted - campaign score ${U64.to_str(m.campaign)} kept. ${base.notice}" }
                        } else {
                            { ..base, tool: m.tool, brush: m.brush, cursor_x: m.cursor_x, cursor_y: m.cursor_y, notice: "Replaying Contract ${U64.to_str(cid)} as a fresh campaign (score 0). ${base.notice}" }
                        }
                    } else {
                        { ..m, notice: "Contract must be 1..4." }
                    }
                    Err(_) => { ..m, notice: "Usage: contract <1-4>" }
                }
                Err(_) => { ..m, notice: "Usage: contract <1-4>" }
            }
        } else if cmd == "paint" {
            match tokens {
                [_, mat_s, x_s, y_s] => match (parse_mat(mat_s), U64.from_str(x_s), U64.from_str(y_s)) {
                    (Ok(mat), Ok(x), Ok(y)) => paint_at(m, mat, x, y)
                    _ => { ..m, notice: "Usage: paint <mat> <x> <y>" }
                }
                _ => { ..m, notice: "Usage: paint <mat> <x> <y>" }
            }
        } else if cmd == "line" {
            match tokens {
                [_, mat_s, x1_s, y1_s, x2_s, y2_s] =>
                    match (parse_mat(mat_s), U64.from_str(x1_s), U64.from_str(y1_s), U64.from_str(x2_s), U64.from_str(y2_s)) {
                        (Ok(mat), Ok(x1), Ok(y1), Ok(x2), Ok(y2)) => paint_line(m, mat, x1, y1, x2, y2)
                        _ => { ..m, notice: "Usage: line <mat> <x1> <y1> <x2> <y2>" }
                    }
                _ => { ..m, notice: "Usage: line <mat> <x1> <y1> <x2> <y2>" }
            }
        } else if cmd == "blueprint" {
            sub = to_lower_ascii(List.get(tokens, 1) ?? "")
            arg = List.get(tokens, 2) ?? ""
            if sub == "load" {
                load_blueprint(m, arg)
            } else if sub == "save" {
                save_blueprint(m, arg)
            } else if sub == "export" {
                export_blueprint(m, arg)
            } else if sub == "list" {
                { ..m, overlay: blueprints_list_text(m.blueprints), notice: "${U64.to_str(List.len(m.blueprints))} blueprints." }
            } else {
                { ..m, notice: "Usage: blueprint <load|save|export|list> [name]" }
            }
        } else {
            { ..m, notice: "Unknown command '${cmd}'. Try 'help'." }
        }
    }
}

# Rendering & host integration

quota_line : Model -> Str
quota_line = |m| {
    if m.mode == "sandbox" {
        col = m.collected
        "GOAL: sandbox experiment (unscored) - collect goods to test rigs, or mode contract for a quota and deadline.  Glass:${U64.to_str(col.glass)}  Gold:${U64.to_str(col.gold)}  Steam:${U64.to_str(col.steam)}  Plant:${U64.to_str(col.plant)}  Refined:${U64.to_str(col.refined)}"
    } else {
        c = contract_def(m.contract_id)
        col = m.collected
        parts = List.concat(
            List.concat(
                if c.req_glass > 0 { ["Glass ${U64.to_str(col.glass)}/${U64.to_str(c.req_glass)}"] } else { [] },
                if c.req_gold > 0 { ["Gold ${U64.to_str(col.gold)}/${U64.to_str(c.req_gold)}"] } else { [] },
            ),
            List.concat(
                if c.req_steam > 0 { ["Steam ${U64.to_str(col.steam)}/${U64.to_str(c.req_steam)}"] } else { [] },
                List.concat(
                    if c.req_plant > 0 { ["Plant ${U64.to_str(col.plant)}/${U64.to_str(c.req_plant)}"] } else { [] },
                    if c.req_refined > 0 { ["Refined ${U64.to_str(col.refined)}/${U64.to_str(c.req_refined)}"] } else { [] },
                ),
            ),
        )
        "GOAL: ${Str.join_with(parts, "  ")}  (${U64.to_str(quota_progress(col, c))}/${U64.to_str(quota_total(c))} by tick ${U64.to_str(deadline_ticks(c))}, par ${U64.to_str(c.par_ticks)}t)"
    }
}

render_row : Model, U64 -> Str
render_row = |m, y| {
    chars = List.map(range_u64(0, grid_w), |x|
        if x == m.cursor_x and y == m.cursor_y { "@" } else { mat_char(get_cell(m.grid, x, y)) })
    Str.join_with(chars, "")
}

view : Model -> Str
view = |m| {
    c = contract_def(m.contract_id)
    title = if m.mode == "sandbox" {
        "SAND FACTORY  [SANDBOX]  Seed ${U64.to_str(m.seed)}  Tick ${U64.to_str(m.tick)}  Experiment score ${U64.to_str(m.score)} (unscored)"
    } else {
        "SAND FACTORY  C${U64.to_str(c.id)}: ${c.name}  Seed ${U64.to_str(m.seed)}  Tick ${U64.to_str(m.tick)}  Score ${U64.to_str(m.score)}"
    }
    hud = "Budget ${if m.mode == "sandbox" { "INF" } else { U64.to_str(m.budget_left) }}  Tool ${mat_char(m.tool)}(${mat_name(m.tool)})  Brush ${U64.to_str(m.brush)}  Cursor (${U64.to_str(m.cursor_x)},${U64.to_str(m.cursor_y)})  Phase ${m.phase}"
    board = Str.join_with(List.map(range_u64(0, grid_h), |y| render_row(m, y)), "\n")
    body = if Str.count_utf8_bytes(m.overlay) > 0 {
        "${board}\n${m.overlay}"
    } else {
        board
    }
    "${title}\n${hud}\n${quota_line(m)}\n${body}\n${m.notice}\n${danger_line(m)}\n${grade_line(m)}\n${hint_line(m)}\n${buttons_line(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

records : Model -> Str
records = |m| {
    c = contract_def(m.contract_id)
    col = m.collected
    score_s = U64.to_str(if m.mode == "sandbox" { 0 } else { m.score })
    summary = "Sand Factory ${m.mode} C${U64.to_str(c.id)} ${m.phase}, tick ${U64.to_str(m.tick)}, ${score_s} pts${if m.mode == "sandbox" { " (unscored)" } else { "" }}"
    triples = if Str.count_utf8_bytes(m.exported_bp) > 0 {
        m.exported_bp
    } else {
        Str.join_with(List.map(m.blueprints, blueprint_triples), "\n")
    }
    result = "{\"app_id\":\"sand-factory\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${score_s},\"outcome\":\"${if m.mode == "sandbox" { "sandbox" } else { m.phase }}\",\"summary\":\"${Workspace.escape_json(summary)}\"}"
    bp_count = U64.to_str(List.len(m.blueprints))
    "{\"humans\":1,\"seat\":1,\"cpu\":false,\"p1\":${score_s},\"score\":${score_s},\"seed\":${U64.to_str(m.seed)},\"hints\":${U64.to_str(m.hints)},\"grade\":\"${grade_letter(m)}\",\"campaign\":${U64.to_str(m.campaign)},\"deadline\":${U64.to_str(deadline_ticks(c))},\"mode\":\"${m.mode}\",\"contract\":${U64.to_str(m.contract_id)},\"tick\":${U64.to_str(m.tick)},\"budget_left\":${U64.to_str(m.budget_left)},\"reactions\":${U64.to_str(m.reactions)},\"breaches\":${U64.to_str(m.breaches)},\"glass\":${U64.to_str(col.glass)},\"gold\":${U64.to_str(col.gold)},\"steam\":${U64.to_str(col.steam)},\"plant\":${U64.to_str(col.plant)},\"refined\":${U64.to_str(col.refined)},\"blueprints\":${bp_count},\"graph_triples\":\"${Workspace.escape_json(triples)}\",\"app_result\":${result}}"
}

# Small pure utility helpers

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, end|
    if start >= end { [] }
    else { range_loop(start, end, []) }

range_loop : U64, U64, List(U64) -> List(U64)
range_loop = |cur, end, acc|
    if cur >= end { acc }
    else { range_loop(cur + 1, end, List.append(acc, cur)) }

rev_range_u64 : U64 -> List(U64)
rev_range_u64 = |count| rev_loop(count, [])

rev_loop : U64, List(U64) -> List(U64)
rev_loop = |rem, acc|
    if rem == 0 { acc }
    else { rev_loop(rem - 1, List.append(acc, rem - 1)) }

trim_ws : Str -> Str
trim_ws = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    start = scan_left(bytes, 0, len)
    end = scan_right(bytes, len, start)
    if end <= start { "" }
    else { RocText.text_of(List.sublist(bytes, { start, len: end - start })) }
}

scan_left : List(U8), U64, U64 -> U64
scan_left = |bytes, pos, len|
    if pos >= len { len }
    else if RocText.is_space(List.get(bytes, pos) ?? 0) { scan_left(bytes, pos + 1, len) }
    else { pos }

scan_right : List(U8), U64, U64 -> U64
scan_right = |bytes, pos, min_pos|
    if pos <= min_pos { min_pos }
    else if RocText.is_space(List.get(bytes, pos - 1) ?? 0) { scan_right(bytes, pos - 1, min_pos) }
    else { pos }

to_lower_ascii : Str -> Str
to_lower_ascii = |text|
    RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

blank_sandbox : Model
blank_sandbox = {
    ..init(0),
    mode: "sandbox",
    grid: empty_framed_grid,
    budget_left: 999,
}

# =====================================================================
# Tests (oracles: deterministic physics, reactions, logistics, contracts,
# hazards, blueprints, ID-graph export, and SF1 RLE snapshot round-trip)
# =====================================================================

# 1. Grid invariants & border enclosure across all 4 contracts and seeds
expect List.all([0, 1, 42, 999999], |seed| List.all([1, 2, 3, 4], |cid| {
    m = init_contract(seed, cid, starter_blueprints)
    List.len(m.grid) == grid_size
        and List.all(range_u64(0, grid_w), |x| get_cell(m.grid, x, 0) == m_stone and get_cell(m.grid, x, grid_h - 1) == m_stone)
        and List.all(range_u64(0, grid_h), |y| get_cell(m.grid, 0, y) == m_stone and get_cell(m.grid, grid_w - 1, y) == m_stone)
}))

# 2. Material parsing by symbol and name
expect parse_mat("s") == Ok(m_sand) and parse_mat("sand") == Ok(m_sand)
expect parse_mat("~") == Ok(m_water) and parse_mat("Water") == Ok(m_water)
expect parse_mat("L") == Ok(m_lava) and parse_mat("lava") == Ok(m_lava)
expect parse_mat("F") == Ok(m_furnace) and parse_mat("smelter") == Ok(m_furnace)
expect parse_mat("bogus") == Err(UnknownMaterial)

# 3. Gravity: Sand falls straight down onto stone floor
expect {
    m0 = paint_at(blank_sandbox, m_sand, 5, 2)
    m1 = step_once(m0)
    get_cell(m1.grid, 5, 2) == m_empty and get_cell(m1.grid, 5, 3) == m_sand
}

# 4. Gravity: Sand slides diagonally off a blocked cell
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_stone, 5, 5), m_sand, 5, 4)
    m1 = step_once(m0)
    get_cell(m1.grid, 5, 4) == m_empty and (get_cell(m1.grid, 4, 5) == m_sand or get_cell(m1.grid, 6, 5) == m_sand)
}

# 5. Liquid dispersion: Water flows laterally when resting on stone floor
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_stone, 5, 5), m_water, 5, 4)
    m1 = step_once(m0)
    get_cell(m1.grid, 5, 4) == m_empty
}

# 6. Liquid dispersion: flat basin conserves water and spreads horizontally
expect {
    m0 = update(update(blank_sandbox, 1, "paint water 10 12"), 1, "paint water 10 11")
    m1 = step_n(m0, 2)
    water_count = List.count_if(m1.grid, |b| b == m_water)
    water_count == 2 and (get_cell(m1.grid, 9, 12) == m_water or get_cell(m1.grid, 11, 12) == m_water)
}

# 7. Density swap: Sand sinks through Water
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_water, 8, 6), m_sand, 8, 5)
    m1 = step_once(m0)
    get_cell(m1.grid, 8, 5) == m_water and get_cell(m1.grid, 8, 6) == m_sand
}

# 8. Density swap: Gold Ore sinks through Oil
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_oil, 9, 6), m_gold, 9, 5)
    m1 = step_once(m0)
    get_cell(m1.grid, 9, 5) == m_oil and get_cell(m1.grid, 9, 6) == m_gold
}

# 9. Density swap: Oil floats on Water (Water above Oil swaps!)
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_oil, 10, 6), m_water, 10, 5)
    m1 = step_once(m0)
    get_cell(m1.grid, 10, 5) == m_oil and get_cell(m1.grid, 10, 6) == m_water
}

# 10. Reaction: Lava + Water -> Stone + Steam
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_water, 10, 6), m_lava, 10, 5)
    m1 = step_once(m0)
    get_cell(m1.grid, 10, 5) == m_stone
        and (get_cell(m1.grid, 10, 6) == m_steam or get_cell(m1.grid, 9, 6) == m_steam or get_cell(m1.grid, 11, 6) == m_steam)
        and m1.reactions >= 1
}

# 11. Reaction: Lava + Sand -> Glass
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_sand, 11, 8), m_lava, 10, 8)
    m1 = step_once(m0)
    get_cell(m1.grid, 11, 8) == m_glass and m1.reactions >= 1 and m1.score == 0
}

# 12. Reaction: Fire + Oil -> chain blaze
expect {
    m0 = paint_at(paint_at(paint_at(blank_sandbox, m_oil, 7, 8), m_oil, 8, 8), m_fire, 6, 8)
    m1 = step_once(m0)
    get_cell(m1.grid, 7, 8) == m_fire and m1.reactions >= 1
}

# 13. Reaction: Fire + Wood ignites Wood and produces Fire/Steam
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_wood, 12, 8), m_fire, 11, 8)
    m1 = step_once(m0)
    get_cell(m1.grid, 12, 8) == m_fire and m1.reactions >= 1
}

# 14. Reaction: Fire + Ice -> Water + Steam
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_ice, 12, 6), m_fire, 11, 6)
    m1 = step_once(m0)
    get_cell(m1.grid, 12, 6) == m_water and get_cell(m1.grid, 11, 6) == m_steam
}

# 15. Reaction: Acid dissolves Iron slowly
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_iron, 10, 8), m_acid, 10, 7)
    m1 = step_n(m0, 3)
    get_cell(m1.grid, 10, 8) == m_empty and m1.reactions >= 1
}

# 16. Reaction: Acid dissolves Stone inside interior
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_stone, 12, 8), m_acid, 12, 7)
    m1 = step_n(m0, 3)
    get_cell(m1.grid, 12, 8) == m_empty and m1.reactions >= 1
}

# 17. Reaction: Acid dissolves Wood
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_wood, 14, 8), m_acid, 14, 7)
    m1 = step_n(m0, 3)
    get_cell(m1.grid, 14, 8) == m_empty and m1.reactions >= 1
}

# 18. Containment: Acid NEVER dissolves Glass!
expect {
    m0 = paint_at(paint_at(paint_at(blank_sandbox, m_glass, 9, 8), m_glass, 10, 8), m_glass, 11, 8)
    m1 = paint_at(paint_at(paint_at(m0, m_glass, 9, 7), m_glass, 11, 7), m_acid, 10, 7)
    m2 = step_n(m1, 8)
    get_cell(m2.grid, 10, 8) == m_glass and get_cell(m2.grid, 9, 7) == m_glass and get_cell(m2.grid, 11, 7) == m_glass
}

# 19. Reaction: Water + Seed/Plant grows a new Plant cell
expect {
    m0 = paint_at(paint_at(paint_at(blank_sandbox, m_stone, 10, 9), m_plant, 10, 8), m_water, 9, 8)
    m1 = step_once(m0)
    plant_count = List.count_if(m1.grid, |b| b == m_plant)
    plant_count >= 2 and m1.reactions >= 1
}

# 20. Rising Steam moves upward
expect {
    m0 = paint_at(blank_sandbox, m_steam, 10, 8)
    m1 = step_once(m0)
    get_cell(m1.grid, 10, 8) == m_empty and get_cell(m1.grid, 10, 7) == m_steam
}

# 21. Emitter spawns material every 2 ticks
expect {
    m0 = { ..paint_at(blank_sandbox, m_emit, 6, 2), emit_mat: m_sand }
    m1 = step_once(m0)
    m2 = step_once(m1)
    get_cell(m1.grid, 6, 3) == m_empty and get_cell(m2.grid, 6, 3) == m_sand
}

# 22. Conveyor Right pushes resting solid laterally
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_conv_r, 5, 8), m_sand, 5, 7)
    m1 = step_once(m0)
    get_cell(m1.grid, 6, 7) == m_sand and get_cell(m1.grid, 5, 7) == m_empty
}

# 23. Conveyor Left pushes resting Gold Ore left
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_conv_l, 8, 8), m_gold, 8, 7)
    m1 = step_once(m0)
    get_cell(m1.grid, 7, 7) == m_gold and get_cell(m1.grid, 8, 7) == m_empty
}

# 24. Hopper collects adjacent Glass and awards score
expect {
    m0 = paint_at(paint_at(blank_sandbox, m_hopper, 10, 10), m_glass, 10, 9)
    m1 = step_once(m0)
    m1.collected.glass == 1 and m1.score == 20 and get_cell(m1.grid, 10, 9) == m_empty
}

# 25. Furnace + Lava heat refines Gold Ore into refined count + steam + score
expect {
    m0 = paint_at(paint_at(paint_at(blank_sandbox, m_furnace, 10, 8), m_lava, 11, 8), m_gold, 9, 8)
    m1 = step_once(m0)
    m1.collected.refined == 1 and m1.collected.gold == 1 and m1.score >= 60
}

# 26. Furnace + Lava heat smelts Sand into Glass
expect {
    m0 = paint_at(paint_at(paint_at(blank_sandbox, m_furnace, 10, 8), m_lava, 11, 8), m_sand, 9, 8)
    m1 = step_once(m0)
    get_cell(m1.grid, 9, 8) == m_glass and m1.reactions >= 1
}

# 27. Unheated Furnace does NOT smelt Gold Ore
expect {
    m0 = paint_at(paint_at(paint_line(blank_sandbox, m_stone, 8, 9, 10, 9), m_furnace, 10, 8), m_gold, 9, 8)
    m1 = step_once(m0)
    m1.collected.refined == 0 and get_cell(m1.grid, 9, 8) == m_gold
}

# 28. Conveyor feeds Gold directly into adjacent heated Furnace
expect {
    m0 = paint_line(blank_sandbox, m_conv_r, 5, 8, 7, 8)
    m1 = paint_at(paint_at(paint_at(m0, m_furnace, 8, 7), m_lava, 9, 7), m_gold, 7, 7)
    m2 = step_once(m1)
    m2.collected.refined == 1 and m2.collected.gold == 1
}

# 29. Contract 1 (Glassworks) completion by PRODUCING glass: three heated
# furnaces next to hoppers each smelt painted sand into collected glass.
expect {
    cmds = [
        "paint furnace 5 5", "paint lava 6 5", "paint stone 6 6", "paint stone 7 5", "paint hopper 5 6", "paint sand 4 5",
        "paint furnace 11 5", "paint lava 12 5", "paint stone 12 6", "paint stone 13 5", "paint hopper 11 6", "paint sand 10 5",
        "paint furnace 17 5", "paint lava 18 5", "paint stone 18 6", "paint stone 19 5", "paint hopper 17 6", "paint sand 16 5",
    ]
    built = List.fold(cmds, init(0), |m, c| update(m, 1, c))
    won = step_n(built, 2)
    won.phase == "won" and won.collected.glass == 3
}

# 29b. Built-in smelter blueprint automates Gold refining & Glass smelting
expect {
    m0 = update(blank_sandbox, 1, "blueprint load smelter")
    m1 = step_n(m0, 5)
    m1.collected.refined >= 1 and m1.collected.gold >= 1 and m1.reactions >= 2
}

# 30. Budget enforcement blocks over-budget painting in contract mode
expect {
    m0 = { ..init(0), budget_left: 2 }
    m1 = paint_at(m0, m_furnace, 10, 5)
    m1.budget_left == 2 and get_cell(m1.grid, 10, 5) == m_empty and Str.contains(m1.notice, "budget")
}

# 31. Sandbox mode ignores budget limits and hazards
expect {
    m0 = { ..blank_sandbox, budget_left: 0 }
    m1 = paint_at(m0, m_lava, 2, 13)
    m2 = step_once(m1)
    get_cell(m1.grid, 2, 13) == m_lava and m2.phase == "in_progress"
}

# 32. Hazard failure: Acid touching containment bottom row triggers lost phase
expect {
    m0 = paint_at(init(0), m_acid, 4, 13)
    m1 = step_once(m0)
    m1.phase == "lost" and m1.breaches == 1
}

# 33. Hazard failure: Lava destroying Hopper triggers lost phase
expect {
    m0 = paint_at(paint_at(init(0), m_hopper, 10, 5), m_lava, 10, 4)
    m1 = step_once(m0)
    m1.phase == "lost" and m1.hopper_lost >= 1
}

# 34. Blueprint load (smelter, separator, acid_trap) stamps onto grid
expect {
    m0 = update(update(update(blank_sandbox, 1, "d"), 1, "s"), 1, "blueprint load smelter")
    m1 = update(blank_sandbox, 1, "blueprint load separator")
    m2 = update(blank_sandbox, 1, "blueprint load acid_trap")
    get_cell(m0.grid, 9, 7) == m_gold
        and get_cell(m1.grid, 8, 9) == m_glass
        and get_cell(m2.grid, 9, 6) == m_acid
}

# 35. Blueprint save & ID-graph export produce id.sand-factory/v1 triples
expect {
    m0 = paint_at(blank_sandbox, m_gold, 8, 6)
    m1 = update(m0, 1, "blueprint save my_rig")
    m2 = update(m1, 1, "blueprint export my_rig")
    List.len(m1.blueprints) == 4
        and Str.contains(m2.exported_bp, "id.sand-factory/v1:blueprint:my_rig")
        and Str.contains(records(m2), "id.sand-factory/v1:blueprint:my_rig")
}

# 36. Cursor movement, brush, tool, place, erase, undo, line
expect {
    m0 = update(update(blank_sandbox, 1, "tool gold"), 1, "brush 2")
    m1 = update(m0, 1, "d")
    m2 = update(m1, 1, "x")
    m3 = update(m2, 1, "undo")
    m4 = update(m2, 1, "line stone 2 2 5 2")
    m2.cursor_x == 9
        and get_cell(m2.grid, 9, 6) == m_gold
        and get_cell(m3.grid, 9, 6) == m_empty
        and get_cell(m4.grid, 2, 2) == m_stone
        and get_cell(m4.grid, 5, 2) == m_stone
}

# 37. RLE encode/decode round-trip on full grid
expect {
    m = init_contract(7, 4, starter_blueprints)
    rle = encode_rle(m.grid)
    decode_rle(rle, grid_size) == Ok(m.grid)
}

# 38. Canonical SF1 snapshot/restore round-trip preserves grid, contract, score, budget & blueprints
expect {
    m0 = init_contract(42, 3, starter_blueprints)
    m1 = update(m0, 1, "blueprint save vault")
    m2 = update(m1, 1, "paint sand 12 4")
    m3 = step_n(m2, 4)
    snap = snapshot(m3)
    restored = restore(snap)
    Str.starts_with(snap, "SF1:")
        and restored.seed == m3.seed
        and restored.mode == m3.mode
        and restored.contract_id == m3.contract_id
        and restored.tick == m3.tick
        and restored.budget_left == m3.budget_left
        and restored.score == m3.score
        and restored.collected == m3.collected
        and restored.grid == m3.grid
        and restored.blueprints == m3.blueprints
        and snapshot(restored) == snap
}

# 39. Malformed snapshots safely fall back to init(0)
expect restore("garbage") == init(0)
expect restore("SF1:0:c:9:i:0:10:0:0.0.0.0.0.0.0:0.0.1.s.s.0.0.0:336.=") == init(0)
expect restore("SF1:0:c:1:i:0:10:0:0.0.0.0.0.0.0:0.0.1.s.s.0.0.0:10.=") == init(0)
expect restore("SF1:0:c:1:i:0:10:0:0.0.0.0.0.0.0:0.0.1.s.s.0.0.0:336?=") == init(0)

# 40. Host interface checks: view, layout, wants, records, help, legend, blueprints
expect {
    m0 = init(0)
    mh = update(m0, 1, "help")
    ml = update(m0, 1, "legend")
    mb = update(m0, 1, "blueprints")
    layout(m0, 80, 24) == view(m0)
        and Str.starts_with(wants(m0), "{")
        and Str.contains(records(m0), "\"app_id\":\"sand-factory\"")
        and Str.contains(records(m0), "graph_triples")
        and Str.contains(view(mh), "COMMANDS:")
        and Str.contains(view(ml), "REACTIONS:")
        and Str.contains(view(mb), "smelter")
}

# 40. Quarter fixes: quota goods cannot be painted in contract mode, blueprint
# stamps are charged (and quota-bearing blueprints rejected), undo cannot
# rewind a collection after stepping, finished contracts are frozen.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "paint glass 19 8")
    get_cell(m1.grid, 19, 8) != m_glass and m1.budget_left == m0.budget_left and
    { m2 = update(m0, 1, "blueprint load smelter")
      m2.budget_left == m0.budget_left and Str.contains(m2.notice, "rejected") }
}
expect {
    m0 = update(init(0), 1, "paint sand 5 5")
    m1 = step_once(m0)
    m2 = update(m1, 1, "undo")
    m1.has_undo == Bool.False and Str.contains(m2.notice, "Nothing to undo")
}

# Lane SW: next contract, arrow aliases, run, buttons/danger in view.
expect update({ ..init(0), phase: "won" }, 1, "next").contract_id == 2
expect update({ ..init(0), phase: "lost", contract_id: 3 }, 1, "next").contract_id == 3
expect update(init(0), 1, "up").cursor_y == update(init(0), 1, "w").cursor_y
expect update(init(0), 1, "run").tick == 10
expect Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [erase] [step]") and Str.contains(view({ ..init(0), budget_left: 3 }), "DANGER: budget nearly spent")

# Lane VI (tranche EE): deadline loss, campaign carry, hint/buttons, legacy SF1.
# Win played to completion through update commands, then next carries score.
expect {
    cmds = [
        "paint furnace 5 5", "paint lava 6 5", "paint stone 6 6", "paint stone 7 5", "paint hopper 5 6", "paint sand 4 5",
        "paint furnace 11 5", "paint lava 12 5", "paint stone 12 6", "paint stone 13 5", "paint hopper 11 6", "paint sand 10 5",
        "paint furnace 17 5", "paint lava 18 5", "paint stone 18 6", "paint stone 19 5", "paint hopper 17 6", "paint sand 16 5",
    ]
    built = List.fold(cmds, init(0), |m, c| update(m, 1, c))
    won = update(update(built, 1, "step"), 1, "step")
    nxt = update(won, 1, "next")
    won.phase == "won" and won.collected.glass == 3 and won.score > 0
        and nxt.contract_id == 2 and nxt.phase == "in_progress"
        and nxt.score == won.score and nxt.campaign == won.score and nxt.tick == 0
}
# Lose played to completion by deadline: tick 79 -> step -> lost at 80, retry
# restores campaign score and discards failed-attempt points.
expect {
    m0 = { ..init(0), tick: 79, score: 999, campaign: 123 }
    lost = update(m0, 1, "step")
    retry = update(lost, 1, "next")
    lost.phase == "lost" and lost.tick == 80 and Str.contains(lost.notice, "Deadline missed")
        and retry.contract_id == 1 and retry.phase == "in_progress" and retry.score == 123 and retry.tick == 0
}
# Lose by hazard through commands, then retry; clear cannot erase a finished run.
expect {
    lost = update(update(init(0), 1, "paint acid 4 13"), 1, "step")
    cleared = update(lost, 1, "clear")
    lost.phase == "lost" and get_cell(cleared.grid, 4, 13) == get_cell(lost.grid, 4, 13)
        and update(lost, 1, "next").phase == "in_progress"
}
# Campaign completion: winning contract 4 then next starts New Game+ carrying score.
expect {
    m0 = { ..init_contract(0, 4, starter_blueprints), phase: "won", score: 4321, campaign: 4000 }
    nxt = update(m0, 1, "next")
    nxt.contract_id == 1 and nxt.score == 4321 and Str.contains(nxt.notice, "CAMPAIGN COMPLETE")
}
expect Str.contains(view(init(0)), "GOAL: Glass 0/3")
    and Str.contains(view(init(0)), "by tick 80")
    and Str.contains(view(init(0)), "HINT:")
    and Str.contains(view(init(0)), "[hint]") and Str.contains(view(init(0)), "costs 3 budget")
    and Str.contains(view({ ..init(0), tick: 75 }), "DANGER: deadline")
    and Str.contains(update(init(0), 1, "hint").notice, "furnace")
    and Str.contains(view(update(init(0), 1, "mode sandbox")), "GOAL: sandbox")
# Legacy SF1 (8-field meta, no campaign) still restores; new snapshots keep it.
expect {
    legacy = restore("SF1:0:c:1:i:0:60:0:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0:336#=")
    m0 = { ..init(0), score: 77, campaign: 77 }
    legacy.campaign == 0 and legacy.phase == "in_progress" and List.len(legacy.grid) == grid_size
        and restore(snapshot(m0)).campaign == 77
        and snapshot(restore(snapshot(m0))) == snapshot(m0)
}

# Lane YO (tranche HK): verbatim state-aware Buttons, loud invalid input with
# zero state change, paid hints, unscored sandbox, locked contracts,
# quota-capped scoring, forgeable-snapshot rejection, grade/danger, seed.
expect {
    live = view(init(0))
    won = view({ ..init(0), phase: "won" })
    sand = view(update(init(0), 1, "mode sandbox"))
    Str.contains(live, "Buttons:") and Str.contains(live, "[step]") and !Str.contains(live, "[next]")
        and Str.contains(won, "Buttons: [next] [reset]") and !Str.contains(won, "[step]")
        and Str.contains(sand, "[mode contract]") and !Str.contains(live, "[Place")
        and !Str.contains(live, "[Next") and !Str.contains(live, "[Hint")
}
expect {
    m0 = init(0)
    empty = update(m0, 1, "   ")
    extra = update(m0, 1, "step 1 extra")
    extra2 = update(m0, 1, "reset now")
    range = update(m0, 1, "step 51")
    zero = update(m0, 1, "step 0")
    edge = update({ ..m0, cursor_y: 0 }, 1, "w")
    empty.tick == 0 and Str.contains(empty.notice, "Empty command")
        and extra.tick == 0 and extra.grid == m0.grid and Str.contains(extra.notice, "wrong number of words")
        and extra2.tick == 0 and extra2.grid == m0.grid and extra2.budget_left == m0.budget_left
        and range.tick == 0 and Str.contains(range.notice, "out of range")
        and zero.tick == 0 and edge.cursor_y == 0 and Str.contains(edge.notice, "edge")
        and update(m0, 1, "paint\tsand\t5\t5").budget_left == m0.budget_left - 1
}
expect {
    m0 = init(0)
    h1 = update(m0, 1, "hint")
    h2 = update(h1, 1, "hint")
    free = update(blank_sandbox, 1, "hint")
    done = update({ ..m0, phase: "lost" }, 1, "hint")
    broke = update({ ..m0, budget_left: 2 }, 1, "hint")
    h1.budget_left == m0.budget_left - 3 and h1.hints == 1 and Str.contains(h1.notice, "furnace")
        and h2.budget_left == m0.budget_left - 6 and h2.hints == 2 and Str.contains(h2.notice, hint_text_for(m0))
        and free.hints == 0 and free.budget_left == blank_sandbox.budget_left and Str.contains(free.notice, "lava+sand")
        and done.hints == 0 and done.budget_left == m0.budget_left and Str.contains(done.notice, "retry")
        and Str.contains(view(restore(snapshot(h1))), hint_text_for(m0))
        and broke.budget_left == 2 and broke.hints == 0 and Str.contains(broke.notice, "Hint costs 3")
        and !Str.contains(view(m0), "heat a furnace")
        and restore(snapshot(h1)).hints == 1 and snapshot(restore(snapshot(h1))) == snapshot(h1)
}
expect {
    m0 = { ..init(0), score: 500, campaign: 400 }
    sand = update(m0, 1, "mode sandbox")
    back = update(sand, 1, "mode contract")
    rig = step_once(paint_at(paint_at(blank_sandbox, m_hopper, 10, 10), m_glass, 10, 9))
    cleared = update(rig, 1, "reset")
    sand.score == 0 and sand.campaign == 400 and collected_total(sand.collected) == 0
        and back.score == 400 and back.campaign == 400 and back.tick == 0 and back.mode == "contract"
        and rig.score == 20 and cleared.score == 0 and cleared.tick == 0
        and Str.contains(records(rig), "\"score\":0") and Str.contains(records(rig), "\"outcome\":\"sandbox\"")
        and Str.contains(update(sand, 1, "mode sandbox").notice, "Already in sandbox")
        and update(init(0), 1, "mode contract").tick == 0
}
expect {
    locked = update(init(0), 1, "contract 4")
    replay = update({ ..init(0), score: 999, campaign: 123, tick: 9 }, 1, "contract 1")
    locked.contract_id == 1 and locked.tick == 0 and Str.contains(locked.notice, "locked")
        and replay.score == 123 and replay.campaign == 123 and replay.tick == 0
}
# Feedstock sand and non-quota glass score 0. Contract 2 requires 0 glass,
# so both glass collected this tick -- the furnace-smelted one plus the
# pre-existing containment glass at (5,7), harvested by the hopper painted
# at (5,6) -- are over quota: 5 preset + 2 collected = 7, score stays 0.
expect {
    feed = step_once(paint_at(paint_at(init(0), m_hopper, 10, 5), m_sand, 10, 4))
    over = { ..init_contract(0, 2, starter_blueprints), collected: { ..zero_collected, glass: 5 } }
    cmds = ["paint furnace 5 5", "paint lava 6 5", "paint stone 6 6", "paint stone 7 5", "paint hopper 5 6", "paint sand 4 5"]
    smelted = update(List.fold(cmds, over, |m, c| update(m, 1, c)), 1, "step")
    feed.collected.sand == 1 and feed.score == 0
        and smelted.collected.glass == 7 and smelted.score == 0
}
expect restore("SF1:0:c:1:w:1:60:999:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.0:336#=") == init(0)
    and restore("SF1:0:c:1:i:0:61:0:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.0:336#=") == init(0)
    and restore("SF1:0:c:1:i:0:60:99:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.0:336#=") == init(0)
    and restore("SF1:0:c:1:i:0:60:0:0.0.0.0.0.0.0:8.6.1.s.E.0.0.0.0.0:336#=") == init(0)
    and restore("SF1:0:c:1:i:0:60:0:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.1:336#=") == init(0)
    and restore("SF1:0:c:1:i:80:60:0:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.0:336#=") == init(0)
    and restore("SF1:00:c:1:i:0:60:0:0.0.0.0.0.0.0:8.6.1.s.s.0.0.0.0.0:336#=") == init(0)
expect {
    won = { ..init(0), phase: "won", tick: 2, budget_left: 15 }
    Str.contains(view(init(0)), "DANGER: none yet") and Str.contains(view(init(0)), "GRADE:")
        and Str.contains(view(won), "GRADE: S") and Str.contains(view({ ..init(0), phase: "lost" }), "GRADE: F")
        and Str.contains(view(update(init(0), 1, "mode sandbox")), "GRADE: ungraded")
        and init(0).grid != init(1).grid and init(1).grid != init(8).grid
        and Str.contains(view(init(1)), "Seed 1")
        and update({ ..won, has_undo: Bool.True }, 1, "step").has_undo
        and update({ ..won, has_undo: Bool.True }, 1, "step").tick == 2
}
