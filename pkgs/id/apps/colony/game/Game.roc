import lib.Line
import lib.RocJson
import lib.Screen
import graph.Graph
import graph.RunGraph
import sim.SimSnapshot

# Colony: Outpost Prologue (4x2) + Seeded 16x10 Frontier Colony Sim with Succession Saves.
#
# Stage 1 / Outpost Prologue (init(0) / init(1)) preserves the exact 4x2 hauling
# simulation (worker [1,1], stockpile [0,1], ore veins [2,1] & [3,1], pack_capacity 1,
# delivery_goal 2, idempotent folded ledger) and Game.State fields verbatim for
# ColonyFixture.roc and games.suite.mjs.
#
# Expand / StartFrontier / init(seed >= 2) launches the seeded 16x10 Frontier Colony Sim
# with multi-colonist roles/energy/hunger, wood/stone/ore/food/tools, 5 buildings,
# 4-season day cycle + seeded events, and named SuccessionSave checkpoints emitting
# Graph.plan lineage + persistence_hint "pinned_permanent".

Pos : { x : U64, y : U64 }

Colonist : {
    id : U64,
    name : Str,
    role : Str,
    x : U64,
    y : U64,
    energy : U64,
    hunger : U64,
    task : Str,
}

Building : {
    kind : Str,
    x : U64,
    y : U64,
}

SuccessionEntry : {
    generation : U64,
    day : U64,
    year : U64,
    ruler : Str,
    score : U64,
    state_hash : Str,
}

Model : {
    # Legacy top-level fields preserved verbatim for ColonyFixture.roc
    worker : Pos,
    ore_cells : List(Pos),
    pack_ore : U64,
    stored_ore : U64,
    phase : Str,
    outcome : Str,
    folded : List(Str),
    # Frontier & id.run/v1 state
    mode : Str,
    seed : U64,
    width : U64,
    height : U64,
    day : U64,
    year : U64,
    season_idx : U64,
    last_event : Str,
    wood : U64,
    stone : U64,
    food : U64,
    tools : U64,
    storage_cap : U64,
    wood_cells : List(Pos),
    stone_cells : List(Pos),
    fertile_cells : List(Pos),
    water_cells : List(Pos),
    colonists : List(Colonist),
    selected_colonist : U64,
    buildings : List(Building),
    succession_gen : U64,
    lineage : List(SuccessionEntry),
    frontier_score : U64,
    action_count : U64,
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

prologue_width : U64
prologue_width = 4

prologue_height : U64
prologue_height = 2

frontier_width : U64
frontier_width = 16

frontier_height : U64
frontier_height = 10

stockpile_pos : Pos
stockpile_pos = { x: 0, y: 1 }

pack_capacity : U64
pack_capacity = 1

delivery_goal : U64
delivery_goal = 2

folded_limit : U64
folded_limit = 32

lineage_limit : U64
lineage_limit = 16

prologue_initial : U64 -> Model
prologue_initial = |seed| {
    worker: { x: 1, y: 1 },
    ore_cells: [{ x: 2, y: 1 }, { x: 3, y: 1 }],
    pack_ore: 0,
    stored_ore: 0,
    phase: "working",
    outcome: "",
    folded: [],
    mode: "prologue",
    seed: seed,
    width: prologue_width,
    height: prologue_height,
    day: 1,
    year: 1,
    season_idx: 0,
    last_event: "",
    wood: 0,
    stone: 0,
    food: 0,
    tools: 0,
    storage_cap: 20,
    wood_cells: [],
    stone_cells: [],
    fertile_cells: [],
    water_cells: [],
    colonists: [],
    selected_colonist: 1,
    buildings: [],
    succession_gen: 0,
    lineage: [],
    frontier_score: 0,
    action_count: 0,
}

initial : Model
initial = prologue_initial(0)

init : U64 -> Model
init = |seed|
    if seed <= 1 {
        prologue_initial(seed)
    } else {
        build_frontier(seed)
    }

build_frontier : U64 -> Model
build_frontier = |seed| {
    rng0 = SimSnapshot.mix_seed(seed, 701)
    rx = draw_range(rng0, 11, 13)
    water = List.map(range_u64(0, frontier_height), |y| { x: rx.value, y: y })
    base_taken = List.concat([{ x: 1, y: 1 }, { x: 2, y: 1 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 0, y: 1 }], water)

    f_res = scatter_cells(rx.rng, 10, base_taken, 1, frontier_width - 2, 1, frontier_height - 2, [])
    taken1 = List.concat(base_taken, f_res.cells)
    s_res = scatter_cells(f_res.rng, 7, taken1, 2, frontier_width - 2, 1, frontier_height - 2, [])
    taken2 = List.concat(taken1, s_res.cells)
    o_res = scatter_cells(s_res.rng, 7, taken2, 2, frontier_width - 2, 1, frontier_height - 2, [])
    taken3 = List.concat(taken2, o_res.cells)
    g_res = scatter_cells(o_res.rng, 8, taken3, 1, frontier_width - 2, 1, frontier_height - 2, [])

    crew = [
        { id: 1, name: "Ada", role: "miner", x: 1, y: 1, energy: 100, hunger: 10, task: "harvest" },
        { id: 2, name: "Bram", role: "farmer", x: 2, y: 1, energy: 100, hunger: 10, task: "farm" },
        { id: 3, name: "Cora", role: "builder", x: 1, y: 2, energy: 100, hunger: 10, task: "build" },
        { id: 4, name: "Dax", role: "scout", x: 2, y: 2, energy: 100, hunger: 10, task: "patrol" },
    ]

    {
        worker: { x: 1, y: 1 },
        ore_cells: o_res.cells,
        pack_ore: 0,
        stored_ore: 4,
        phase: "frontier",
        outcome: "frontier-founded",
        folded: [],
        mode: "frontier",
        seed: seed,
        width: frontier_width,
        height: frontier_height,
        day: 1,
        year: 1,
        season_idx: 0,
        last_event: "CalmSky",
        wood: 8,
        stone: 6,
        food: 16,
        tools: 1,
        storage_cap: 25,
        wood_cells: f_res.cells,
        stone_cells: s_res.cells,
        fertile_cells: g_res.cells,
        water_cells: water,
        colonists: crew,
        selected_colonist: 1,
        buildings: [{ kind: "stockpile", x: 0, y: 1 }],
        succession_gen: 0,
        lineage: [],
        frontier_score: 40,
        action_count: 0,
    }
}

draw_range : U64, U64, U64 -> { rng : U64, value : U64 }
draw_range = |rng, lo, hi| {
    span = if hi > lo { hi - lo + 1 } else { 1 }
    next_r = SimSnapshot.mix_seed(rng, span + 29)
    { rng: next_r, value: lo + (next_r % span) }
}

scatter_cells : U64, U64, List(Pos), U64, U64, U64, U64, List(Pos) -> { rng : U64, cells : List(Pos) }
scatter_cells = |rng, rem, taken, x0, x1, y0, y1, acc|
    if rem == 0 {
        { rng: rng, cells: acc }
    } else {
        rx = draw_range(rng, x0, x1)
        ry = draw_range(rx.rng, y0, y1)
        p = { x: rx.value, y: ry.value }
        conflict = has_pos(taken, p) or has_pos(acc, p)
        next_acc = if conflict { acc } else { List.append(acc, p) }
        scatter_cells(ry.rng, rem - 1, taken, x0, x1, y0, y1, next_acc)
    }

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        apply_command(model, ev)
    }

apply_command : Model, Str -> Model
apply_command = |model, text|
    match RocJson.decode(text) {
        Ok(cmd) => apply_json(model, cmd)
        Err(_) => apply_text(model, text)
    }

apply_json : Model, RocJson -> Model
apply_json = |model, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if kind == "Reset" {
        if model.mode == "frontier" {
            build_frontier(if model.seed >= 2 { model.seed } else { 2 })
        } else {
            prologue_initial(model.seed)
        }
    } else if kind == "Expand" {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        build_frontier(use_seed)
    } else if kind == "StartFrontier" {
        raw_s = number_field(cmd, "seed")
        use_seed = if raw_s >= 2 { raw_s } else if model.seed >= 2 { model.seed } else { 2 }
        build_frontier(use_seed)
    } else if model.mode == "frontier" {
        apply_frontier_json(model, cmd, kind)
    } else {
        apply_prologue_json(model, cmd, kind)
    }
}

apply_prologue_json : Model, RocJson, Str -> Model
apply_prologue_json = |model, cmd, kind| {
    event_id = RocJson.get_string_or(cmd, "event", "")
    direction = RocJson.get_string_or(cmd, "direction", "")
    valid_cmd =
        (kind == "Deposit")
        or ((kind == "Mine" or kind == "Walk") and is_direction(direction))
    if !valid_cmd {
        { ..model, outcome: "refused" }
    } else if event_id != "" and List.any(model.folded, |seen| seen == event_id) {
        # CRITICAL: Do not mutate action_count or folded on already-folded idempotent duplicate!
        { ..model, outcome: "already-folded" }
    } else {
        next_folded = record_event(model.folded, event_id)
        stepped =
            if model.phase == "supplied" {
                { ..model, outcome: "already-supplied" }
            } else if kind == "Mine" {
                mine_prologue(model, direction)
            } else if kind == "Walk" {
                walk_prologue(model, direction)
            } else {
                deposit_prologue(model)
            }
        { ..stepped, folded: next_folded }
    }
}

apply_frontier_json : Model, RocJson, Str -> Model
apply_frontier_json = |model, cmd, kind| {
    event_id = RocJson.get_string_or(cmd, "event", "")
    if event_id != "" and List.any(model.folded, |seen| seen == event_id) {
        { ..model, outcome: "already-folded" }
    } else if model.phase == "collapsed" {
        { ..model, outcome: "colony-collapsed" }
    } else {
        next_folded = record_event(model.folded, event_id)
        stepped =
            if kind == "Walk" {
                frontier_walk(model, RocJson.get_string_or(cmd, "direction", ""))
            } else if kind == "Mine" or kind == "Harvest" {
                frontier_harvest(model, RocJson.get_string_or(cmd, "direction", ""))
            } else if kind == "SelectColonist" {
                select_colonist(model, number_field(cmd, "id"))
            } else if kind == "AssignTask" {
                assign_task(model, number_field(cmd, "id"), RocJson.get_string_or(cmd, "role", ""), RocJson.get_string_or(cmd, "task", ""))
            } else if kind == "Build" {
                build_structure(model, RocJson.get_string_or(cmd, "building", ""), number_field(cmd, "x"), number_field(cmd, "y"))
            } else if kind == "EndDay" {
                end_day(model)
            } else if kind == "SuccessionSave" {
                succession_save(model, RocJson.get_string_or(cmd, "ruler", ""))
            } else if kind == "Deposit" {
                { ..model, outcome: "stored", action_count: model.action_count + 1 }
            } else {
                { ..model, outcome: "refused" }
            }
        { ..stepped, folded: next_folded }
    }
}

apply_text : Model, Str -> Model
apply_text = |model, raw| {
    # Button labels sent verbatim by some hosts map to their commands.
    text =
        if raw == "[^]" { "w" }
        else if raw == "[<]" { "a" }
        else if raw == "[v]" { "s" }
        else if raw == "[>]" { "d" }
        else if raw == "[mine]" { "mine" }
        else if raw == "[drop]" { "drop" }
        else if raw == "[hint]" { "hint" }
        else if raw == "[next]" { "next" }
        else if raw == "[day]" { "day" }
        else if raw == "[build farm]" { "build farm" }
        else { raw }
    if text == "expand" or text == "frontier" {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        build_frontier(use_seed)
    } else if text == "reset" {
        if model.mode == "frontier" {
            build_frontier(if model.seed >= 2 { model.seed } else { 2 })
        } else {
            prologue_initial(model.seed)
        }
    } else if text == "hint" {
        { ..model, outcome: hint_text(model) }
    } else if text == "help" {
        if model.mode == "frontier" {
            { ..model, outcome: "help: wasd/up/down/left/right walk, mine <dir>, build <kind>, day/next, hint, succession, select <id>" }
        } else {
            { ..model, outcome: "help: wasd/up/down/left/right walk, mine [dir], deposit/drop, hint, next when supplied" }
        }
    } else if text == "next" {
        if model.mode != "frontier" {
            if model.phase == "supplied" {
                build_frontier(if model.seed >= 2 { model.seed } else { 2 })
            } else {
                { ..model, outcome: "next: supply goal first" }
            }
        } else if model.phase == "thriving" or model.phase == "collapsed" {
            build_frontier(if model.seed + 1 >= 2 { model.seed + 1 } else { 2 })
        } else {
            end_day(model)
        }
    } else if model.mode != "frontier" {
        apply_prologue_text(model, text)
    } else if text == "day" or text == "end-day" {
        end_day(model)
    } else if text == "w" or text == "up" or text == "north" or text == "^" {
        frontier_walk(model, "N")
    } else if text == "s" or text == "down" or text == "south" or text == "v" {
        frontier_walk(model, "S")
    } else if text == "d" or text == "right" or text == "east" or text == ">" {
        frontier_walk(model, "E")
    } else if text == "a" or text == "left" or text == "west" or text == "<" {
        frontier_walk(model, "W")
    } else if text == "mine" or text == "harvest" or text == "x" {
        frontier_harvest(model, frontier_resource_dir(model))
    } else if text == "deposit" or text == "drop" or text == "enter" or text == "space" {
        { ..model, outcome: "stored", action_count: model.action_count + 1 }
    } else if Str.starts_with(text, "walk ") {
        frontier_walk(model, dir_word(Str.drop_prefix(text, "walk ")))
    } else if Str.starts_with(text, "harvest ") {
        frontier_harvest(model, dir_word(Str.drop_prefix(text, "harvest ")))
    } else if Str.starts_with(text, "mine ") {
        frontier_harvest(model, dir_word(Str.drop_prefix(text, "mine ")))
    } else if Str.starts_with(text, "select ") {
        cid = U64.from_str(Str.drop_prefix(text, "select ")) ?? 0
        select_colonist(model, cid)
    } else if Str.starts_with(text, "succession ") {
        succession_save(model, Str.drop_prefix(text, "succession "))
    } else if text == "succession" {
        succession_save(model, "Steward-${(model.succession_gen + 1).to_str()}")
    } else if Str.starts_with(text, "build ") {
        build_structure(model, Str.drop_prefix(text, "build "), model.worker.x, model.worker.y)
    } else {
        { ..model, outcome: "refused" }
    }
}

# Direction words / keys -> canonical "N"/"S"/"E"/"W" ("" if unrecognised).
dir_word : Str -> Str
dir_word = |word|
    if word == "N" or word == "n" or word == "north" or word == "up" or word == "w" or word == "^" {
        "N"
    } else if word == "S" or word == "s" or word == "south" or word == "down" or word == "v" {
        "S"
    } else if word == "E" or word == "e" or word == "east" or word == "right" or word == "d" or word == ">" {
        "E"
    } else if word == "W" or word == "west" or word == "left" or word == "a" or word == "<" {
        "W"
    } else {
        ""
    }

word_of_dir : Str -> Str
word_of_dir = |direction|
    if direction == "N" { "north" }
    else if direction == "S" { "south" }
    else if direction == "E" { "east" }
    else { "west" }

# First direction (E, W, N, S order) whose target cell is in `cells`, else "E".
adjacent_dir : Pos, List(Pos), U64, U64 -> Str
adjacent_dir = |from, cells, w, h|
    List.fold(["E", "W", "N", "S"], "", |found, direction|
        if found != "" {
            found
        } else {
            match target_of(from, direction, w, h) {
                Inside(target) => if has_pos(cells, target) { direction } else { "" }
                Outside => ""
            }
        })

frontier_resource_dir : Model -> Str
frontier_resource_dir = |model| {
    cells = List.concat(List.concat(model.ore_cells, model.wood_cells), List.concat(model.stone_cells, model.fertile_cells))
    found = adjacent_dir(active_colonist_pos(model), cells, model.width, model.height)
    if found == "" { "E" } else { found }
}

apply_prologue_text : Model, Str -> Model
apply_prologue_text = |model, text| {
    walk_dir =
        if text == "w" or text == "up" or text == "north" or text == "^" { "N" }
        else if text == "s" or text == "down" or text == "south" or text == "v" { "S" }
        else if text == "d" or text == "right" or text == "east" or text == ">" { "E" }
        else if text == "a" or text == "left" or text == "west" or text == "<" { "W" }
        else if Str.starts_with(text, "walk ") { dir_word(Str.drop_prefix(text, "walk ")) }
        else { "" }
    mine_dir =
        if text == "mine" or text == "harvest" or text == "x" {
            found = adjacent_dir(model.worker, model.ore_cells, prologue_width, prologue_height)
            if found == "" { "E" } else { found }
        } else if Str.starts_with(text, "mine ") {
            dir_word(Str.drop_prefix(text, "mine "))
        } else if Str.starts_with(text, "harvest ") {
            dir_word(Str.drop_prefix(text, "harvest "))
        } else {
            ""
        }
    is_deposit = text == "deposit" or text == "drop" or text == "enter" or text == "space"
    if walk_dir == "" and mine_dir == "" and !is_deposit {
        { ..model, outcome: "refused" }
    } else if model.phase == "supplied" {
        { ..model, outcome: "already-supplied" }
    } else if walk_dir != "" {
        walk_prologue(model, walk_dir)
    } else if mine_dir != "" {
        mine_prologue(model, mine_dir)
    } else {
        deposit_prologue(model)
    }
}

play_score : Model -> U64
play_score = |model|
    if model.mode == "frontier" { model.frontier_score } else { model.stored_ore * 100 + model.pack_ore * 25 }

goal_score : Model -> U64
goal_score = |model| if model.mode == "frontier" { 500 } else { delivery_goal * 100 }

# Short danger code for records; "" when nothing urgent.
danger_code : Model -> Str
danger_code = |model|
    if model.mode != "frontier" {
        ""
    } else if model.phase == "collapsed" {
        "collapsed"
    } else if model.phase == "thriving" {
        "thriving"
    } else if model.food < List.len(model.colonists) {
        "food-low"
    } else if model.season_idx >= 2 and count_building(model.buildings, "hearth") == 0 {
        "winter-no-hearth"
    } else {
        ""
    }

danger_line : Model -> Str
danger_line = |model| {
    code = danger_code(model)
    if code == "collapsed" {
        "LOSE collapsed - type next for a new seed"
    } else if code == "thriving" {
        "WIN thriving - type next for a new seed"
    } else if code == "food-low" {
        "DANGER food low - build farm / harvest food"
    } else if code == "winter-no-hearth" {
        "DANGER winter coming, no hearth - build hearth"
    } else {
        "goal: score 500 or survive to year 2"
    }
}

hint_text : Model -> Str
hint_text = |model|
    if model.mode != "frontier" {
        if model.phase == "supplied" {
            "hint: next to start the frontier"
        } else if model.pack_ore >= pack_capacity {
            if model.worker == stockpile_pos {
                "hint: deposit at stockpile"
            } else if model.worker.x > stockpile_pos.x {
                "hint: walk west to stockpile"
            } else if model.worker.y < stockpile_pos.y {
                "hint: walk south to stockpile"
            } else {
                "hint: walk north to stockpile"
            }
        } else {
            found = adjacent_dir(model.worker, model.ore_cells, prologue_width, prologue_height)
            if found != "" {
                "hint: mine ${word_of_dir(found)}"
            } else {
                match List.first(model.ore_cells) {
                    Err(_) => "hint: deposit at stockpile"
                    Ok(ore) =>
                        if model.worker.x < ore.x {
                            "hint: walk east toward ore"
                        } else if model.worker.x > ore.x {
                            "hint: walk west toward ore"
                        } else if model.worker.y < ore.y {
                            "hint: walk south toward ore"
                        } else {
                            "hint: walk north toward ore"
                        }
                }
            }
        }
    } else {
        code = danger_code(model)
        if code == "thriving" or code == "collapsed" {
            "hint: next for a new seed"
        } else if code == "food-low" {
            "hint: build farm and harvest food, crew will starve"
        } else if code == "winter-no-hearth" {
            "hint: build hearth before winter"
        } else if count_building(model.buildings, "farm") == 0 {
            "hint: build farm, then next day"
        } else {
            "hint: harvest resources, build, then next day"
        }
    }

# --- Prologue Mechanics (100% Legacy Exact) --------------------------------

record_event : List(Str), Str -> List(Str)
record_event = |folded, event_id|
    if event_id == "" {
        folded
    } else {
        trimmed = if List.len(folded) >= folded_limit { List.drop_first(folded, 1) } else { folded }
        List.append(trimmed, event_id)
    }

mine_prologue : Model, Str -> Model
mine_prologue = |model, direction|
    match target_of(model.worker, direction, prologue_width, prologue_height) {
        Outside => { ..model, outcome: "empty" }
        Inside(target) =>
            if !has_pos(model.ore_cells, target) {
                { ..model, outcome: "empty" }
            } else if model.pack_ore >= pack_capacity {
                { ..model, outcome: "pack-full" }
            } else {
                {
                    ..model,
                    ore_cells: List.keep_if(model.ore_cells, |cell| cell != target),
                    pack_ore: model.pack_ore + 1,
                    outcome: "extracted",
                }
            }
    }

walk_prologue : Model, Str -> Model
walk_prologue = |model, direction|
    match target_of(model.worker, direction, prologue_width, prologue_height) {
        Outside => { ..model, outcome: "blocked" }
        Inside(target) =>
            if has_pos(model.ore_cells, target) {
                { ..model, outcome: "blocked" }
            } else {
                { ..model, worker: target, outcome: "moved" }
            }
    }

deposit_prologue : Model -> Model
deposit_prologue = |model|
    if model.worker != stockpile_pos {
        { ..model, outcome: "not-at-stockpile" }
    } else if model.pack_ore == 0 {
        { ..model, outcome: "empty" }
    } else {
        stored = model.stored_ore + 1
        if stored >= delivery_goal {
            { ..model, pack_ore: model.pack_ore - 1, stored_ore: stored, phase: "supplied", outcome: "supply-goal-met" }
        } else {
            { ..model, pack_ore: model.pack_ore - 1, stored_ore: stored, outcome: "stored" }
        }
    }

# --- Frontier Mechanics ----------------------------------------------------

active_colonist_pos : Model -> Pos
active_colonist_pos = |model|
    List.fold(model.colonists, model.worker, |acc, c|
        if c.id == model.selected_colonist { { x: c.x, y: c.y } } else { acc })

select_colonist : Model, U64 -> Model
select_colonist = |model, cid|
    if List.any(model.colonists, |c| c.id == cid) {
        pos = List.fold(model.colonists, model.worker, |acc, c| if c.id == cid { { x: c.x, y: c.y } } else { acc })
        { ..model, selected_colonist: cid, worker: pos, outcome: "selected-${cid.to_str()}", action_count: model.action_count + 1 }
    } else {
        { ..model, outcome: "refused" }
    }

assign_task : Model, U64, Str, Str -> Model
assign_task = |model, cid, role_filter, task| {
    valid_task = task == "idle" or task == "harvest" or task == "farm" or task == "build" or task == "patrol"
    if !valid_task {
        { ..model, outcome: "refused" }
    } else {
        next_crew = List.map(model.colonists, |c|
            if (cid > 0 and c.id == cid) or (cid == 0 and role_filter != "" and c.role == role_filter) {
                { ..c, task: task }
            } else {
                c
            })
        { ..model, colonists: next_crew, outcome: "assigned-${task}", action_count: model.action_count + 1 }
    }
}

frontier_walk : Model, Str -> Model
frontier_walk = |model, direction|
    if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        cur = active_colonist_pos(model)
        match target_of(cur, direction, model.width, model.height) {
            Outside => { ..model, outcome: "blocked" }
            Inside(target) =>
                if has_pos(model.water_cells, target) {
                    { ..model, outcome: "blocked-water" }
                } else {
                    next_crew = List.map(model.colonists, |c|
                        if c.id == model.selected_colonist {
                            { ..c, x: target.x, y: target.y, energy: sub_sat(c.energy, 2) }
                        } else {
                            c
                        })
                    { ..model, worker: target, colonists: next_crew, outcome: "moved", action_count: model.action_count + 1 }
                }
        }
    }

frontier_harvest : Model, Str -> Model
frontier_harvest = |model, direction|
    if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        cur = active_colonist_pos(model)
        match target_of(cur, direction, model.width, model.height) {
            Outside => { ..model, outcome: "empty" }
            Inside(target) => {
                yield = if model.tools > 0 { 2 } else { 1 }
                next_crew = List.map(model.colonists, |c|
                    if c.id == model.selected_colonist { { ..c, energy: sub_sat(c.energy, 8) } } else { c })
                if has_pos(model.ore_cells, target) {
                    {
                        ..model,
                        ore_cells: List.keep_if(model.ore_cells, |p| p != target),
                        stored_ore: clamp(model.stored_ore + yield, 0, model.storage_cap),
                        colonists: next_crew,
                        frontier_score: model.frontier_score + 15 * yield,
                        outcome: "harvested-ore",
                        action_count: model.action_count + 1,
                    }
                } else if has_pos(model.wood_cells, target) {
                    {
                        ..model,
                        wood_cells: List.keep_if(model.wood_cells, |p| p != target),
                        wood: clamp(model.wood + yield + 1, 0, model.storage_cap),
                        colonists: next_crew,
                        frontier_score: model.frontier_score + 10 * yield,
                        outcome: "harvested-wood",
                        action_count: model.action_count + 1,
                    }
                } else if has_pos(model.stone_cells, target) {
                    {
                        ..model,
                        stone_cells: List.keep_if(model.stone_cells, |p| p != target),
                        stone: clamp(model.stone + yield + 1, 0, model.storage_cap),
                        colonists: next_crew,
                        frontier_score: model.frontier_score + 12 * yield,
                        outcome: "harvested-stone",
                        action_count: model.action_count + 1,
                    }
                } else if has_pos(model.fertile_cells, target) {
                    {
                        ..model,
                        food: clamp(model.food + yield + 2, 0, model.storage_cap),
                        colonists: next_crew,
                        frontier_score: model.frontier_score + 8 * yield,
                        outcome: "harvested-food",
                        action_count: model.action_count + 1,
                    }
                } else {
                    { ..model, outcome: "empty" }
                }
            }
        }
    }

building_spec : Str -> { ok : Bool, wood : U64, stone : U64, pts : U64, extra_cap : U64 }
building_spec = |bkind|
    if bkind == "farm" {
        { ok: Bool.True, wood: 3, stone: 0, pts: 40, extra_cap: 0 }
    } else if bkind == "workshop" {
        { ok: Bool.True, wood: 3, stone: 2, pts: 55, extra_cap: 0 }
    } else if bkind == "hearth" {
        { ok: Bool.True, wood: 2, stone: 3, pts: 50, extra_cap: 0 }
    } else if bkind == "stockpile" {
        { ok: Bool.True, wood: 4, stone: 2, pts: 45, extra_cap: 15 }
    } else if bkind == "watchtower" {
        { ok: Bool.True, wood: 3, stone: 3, pts: 60, extra_cap: 0 }
    } else {
        { ok: Bool.False, wood: 0, stone: 0, pts: 0, extra_cap: 0 }
    }

build_structure : Model, Str, U64, U64 -> Model
build_structure = |model, bkind, x, y| {
    pos = { x: x, y: y }
    spec = building_spec(bkind)
    in_bounds = x < model.width and y < model.height
    occupied = has_pos(model.water_cells, pos) or List.any(model.buildings, |b| b.x == x and b.y == y)
    if !spec.ok {
        { ..model, outcome: "refused" }
    } else if !in_bounds or occupied {
        { ..model, outcome: "blocked-build" }
    } else if model.wood < spec.wood or model.stone < spec.stone {
        { ..model, outcome: "insufficient-resources" }
    } else {
        {
            ..model,
            wood: model.wood - spec.wood,
            stone: model.stone - spec.stone,
            storage_cap: model.storage_cap + spec.extra_cap,
            buildings: List.append(model.buildings, { kind: bkind, x: x, y: y }),
            frontier_score: model.frontier_score + spec.pts,
            outcome: "built-${bkind}",
            action_count: model.action_count + 1,
        }
    }
}

season_name : U64 -> Str
season_name = |idx|
    if idx == 0 {
        "Spring"
    } else if idx == 1 {
        "Summer"
    } else if idx == 2 {
        "Autumn"
    } else {
        "Winter"
    }

count_building : List(Building), Str -> U64
count_building = |buildings, kind| List.len(List.keep_if(buildings, |b| b.kind == kind))

end_day : Model -> Model
end_day = |model| {
    next_day = model.day + 1
    next_season = ((next_day - 1) // 4) % 4
    next_year = 1 + ((next_day - 1) // 16)
    is_winter = next_season == 3

    farms = count_building(model.buildings, "farm")
    workshops = count_building(model.buildings, "workshop")
    hearths = count_building(model.buildings, "hearth")
    towers = count_building(model.buildings, "watchtower")

    # Task yields from colonists
    farmers = List.len(List.keep_if(model.colonists, |c| c.task == "farm"))
    harvesters = List.len(List.keep_if(model.colonists, |c| c.task == "harvest"))
    tool_mult = if model.tools > 0 { 2 } else { 1 }

    farm_food = if is_winter { farms * 2 } else { farms * 4 + farmers * 2 }
    wood_gain = harvesters * tool_mult
    stone_gain = if harvesters > 0 { 1 } else { 0 }

    # Workshop crafts tools if ore & wood available
    can_craft = workshops > 0 and model.stored_ore >= 1 and (model.wood + wood_gain) >= 1
    crafted_tools = if can_craft { 1 } else { 0 }

    raw_wood = clamp(model.wood + wood_gain - crafted_tools, 0, model.storage_cap)
    raw_ore = clamp(model.stored_ore - crafted_tools, 0, model.storage_cap)
    raw_stone = clamp(model.stone + stone_gain, 0, model.storage_cap)
    raw_tools = clamp(model.tools + crafted_tools, 0, model.storage_cap)

    # Feed crew
    crew_n = List.len(model.colonists)
    food_avail = clamp(model.food + farm_food, 0, model.storage_cap)
    food_eaten = if food_avail >= crew_n { crew_n } else { food_avail }
    food_after = food_avail - food_eaten
    starving = food_avail < crew_n

    # Deterministic seeded frontier event
    ev_roll = SimSnapshot.mix_seed(model.seed, next_day * 37 + next_year * 101) % 6
    ev_name =
        if ev_roll == 0 and is_winter {
            "ColdSnap"
        } else if ev_roll == 1 {
            "WanderingTrader"
        } else if ev_roll == 2 {
            "RichVein"
        } else if ev_roll == 3 {
            "Blight"
        } else if ev_roll == 4 {
            "RaiderProbe"
        } else {
            "CalmSky"
        }

    ev_food =
        if ev_name == "Blight" {
            sub_sat(food_after, 3)
        } else if ev_name == "WanderingTrader" {
            clamp(food_after + 3, 0, model.storage_cap)
        } else {
            food_after
        }
    ev_ore =
        if ev_name == "RichVein" {
            clamp(raw_ore + 3, 0, model.storage_cap)
        } else if ev_name == "RaiderProbe" and towers == 0 {
            sub_sat(raw_ore, 2)
        } else {
            raw_ore
        }
    ev_wood =
        if ev_name == "RaiderProbe" and towers == 0 {
            sub_sat(raw_wood, 2)
        } else {
            raw_wood
        }

    cold_penalty = if (is_winter or ev_name == "ColdSnap") and hearths == 0 { 15 } else { 0 }
    next_crew = List.map(model.colonists, |c| {
        next_hunger = if starving { clamp(c.hunger + 25, 0, 100) } else { sub_sat(c.hunger, 10) }
        next_energy = clamp(sub_sat(c.energy + 25, cold_penalty + (if starving { 15 } else { 0 })), 0, 100)
        { ..c, hunger: next_hunger, energy: next_energy }
    })

    # Recruit a 5th/6th colonist on WanderingTrader if under 6 and food >= 8
    crew_final =
        if ev_name == "WanderingTrader" and List.len(next_crew) < 6 and ev_food >= 8 {
            nid = List.len(next_crew) + 1
            List.append(next_crew, {
                id: nid,
                name: if nid == 5 { "Elin" } else { "Finn" },
                role: if nid == 5 { "miner" } else { "builder" },
                x: 1,
                y: 1,
                energy: 90,
                hunger: 10,
                task: "harvest",
            })
        } else {
            next_crew
        }

    all_collapsed = List.len(crew_final) > 0 and List.all(crew_final, |c| c.hunger >= 100 and c.energy == 0)
    next_score = model.frontier_score + 20 + List.len(model.buildings) * 10 + (if ev_name == "RaiderProbe" and towers > 0 { 35 } else { 0 })
    next_phase =
        if all_collapsed {
            "collapsed"
        } else if next_year >= 2 or next_score >= 500 {
            "thriving"
        } else {
            "frontier"
        }

    {
        ..model,
        day: next_day,
        year: next_year,
        season_idx: next_season,
        last_event: ev_name,
        wood: ev_wood,
        stone: raw_stone,
        stored_ore: ev_ore,
        food: ev_food,
        tools: raw_tools,
        colonists: crew_final,
        frontier_score: next_score,
        phase: next_phase,
        outcome: "day-${next_day.to_str()}-${ev_name}",
        action_count: model.action_count + 1,
    }
}

succession_save : Model, Str -> Model
succession_save = |model, raw_ruler| {
    ruler = if raw_ruler == "" { "Steward-${(model.succession_gen + 1).to_str()}" } else { raw_ruler }
    next_gen = model.succession_gen + 1
    entry = {
        generation: next_gen,
        day: model.day,
        year: model.year,
        ruler: ruler,
        score: model.frontier_score,
        state_hash: state_hash_hex(model),
    }
    appended = List.append(model.lineage, entry)
    bounded = if List.len(appended) > lineage_limit { List.drop_first(appended, List.len(appended) - lineage_limit) } else { appended }
    {
        ..model,
        succession_gen: next_gen,
        lineage: bounded,
        frontier_score: model.frontier_score + 25,
        outcome: "succession-gen-${next_gen.to_str()}",
        action_count: model.action_count + 1,
    }
}

# --- Geometry & Helpers ----------------------------------------------------

is_direction : Str -> Bool
is_direction = |d| d == "N" or d == "S" or d == "E" or d == "W"

target_of : Pos, Str, U64, U64 -> [Inside(Pos), Outside]
target_of = |from, direction, w, h|
    if direction == "E" and from.x + 1 < w {
        Inside({ x: from.x + 1, y: from.y })
    } else if direction == "W" and from.x > 0 {
        Inside({ x: from.x - 1, y: from.y })
    } else if direction == "S" and from.y + 1 < h {
        Inside({ x: from.x, y: from.y + 1 })
    } else if direction == "N" and from.y > 0 {
        Inside({ x: from.x, y: from.y - 1 })
    } else {
        Outside
    }

has_pos : List(Pos), Pos -> Bool
has_pos = |cells, pos| List.any(cells, |c| c == pos)

sub_sat : U64, U64 -> U64
sub_sat = |a, b| if a > b { a - b } else { 0 }

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, stop| range_go(start, stop, [])

range_go : U64, U64, List(U64) -> List(U64)
range_go = |cur, stop, acc|
    if cur >= stop { acc } else { range_go(cur + 1, stop, List.append(acc, cur)) }

# --- View ------------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }
view : Model -> Str
view = |model|
    if model.mode != "frontier" {
        s0 = Screen.put_text(Screen.new(32, 7), 0, 0, "Colony", plain)
        s1 = List.fold([0, 1], s0, |screen, y|
            Screen.put_text(screen, 0, y + 1, prologue_row_text(model, y), plain))
        status = "pack=${model.pack_ore.to_str()}/${pack_capacity.to_str()} stored=${model.stored_ore.to_str()}/${delivery_goal.to_str()} score=${play_score(model).to_str()}"
        s2 = Screen.put_text(s1, 0, 3, status, plain)
        s3 = Screen.put_text(s2, 0, 4, "@=you *=ore S=stockpile goal=${delivery_goal.to_str()}", plain)
        last = if model.outcome == "" { "-" } else { model.outcome }
        s4 = Screen.put_text(s3, 0, 5, "${model.phase} ${last}", plain)
        buttons = if model.phase == "supplied" { "[next] start frontier" } else { "[^][<][v][>][mine][drop][hint]" }
        Screen.render_json(Screen.put_text(s4, 0, 6, buttons, plain))
    } else {
        s0 = Screen.boxed(Screen.new(40, 17), 0, 0, 40, 17, "Colony Y${model.year.to_str()} D${model.day.to_str()} ${season_name(model.season_idx)}")
        s1 = List.fold(range_u64(0, model.height), s0, |screen, y|
            Screen.put_text(screen, 2, y + 1, frontier_row_text(model, y), plain))
        res_line = "W:${model.wood.to_str()} St:${model.stone.to_str()} O:${model.stored_ore.to_str()} F:${model.food.to_str()} T:${model.tools.to_str()} /${model.storage_cap.to_str()}"
        crew_line = "crew=${List.len(model.colonists).to_str()} bld=${List.len(model.buildings).to_str()} gen=${model.succession_gen.to_str()} sc=${model.frontier_score.to_str()} goal=${goal_score(model).to_str()}"
        ev_line = "${model.phase} ev=${model.last_event} ${model.outcome}"
        s2 = Screen.put_text(s1, 2, 11, danger_line(model), plain)
        s3 = Screen.put_text(s2, 2, 12, res_line, plain)
        s4 = Screen.put_text(s3, 2, 13, crew_line, plain)
        s5 = Screen.put_text(s4, 2, 14, ev_line, plain)
        Screen.render_json(Screen.put_text(s5, 2, 15, "[next][hint][day][build farm]", plain))
    }

prologue_row_text : Model, U64 -> Str
prologue_row_text = |model, y| Str.join_with(List.map([0, 1, 2, 3], |x| prologue_glyph(model, { x: x, y: y })), " ")

prologue_glyph : Model, Pos -> Str
prologue_glyph = |model, pos|
    if pos == model.worker {
        "@"
    } else if has_pos(model.ore_cells, pos) {
        "*"
    } else if pos == stockpile_pos {
        "S"
    } else {
        "."
    }

frontier_row_text : Model, U64 -> Str
frontier_row_text = |model, y| Str.join_with(List.map(range_u64(0, model.width), |x| frontier_glyph(model, { x: x, y: y })), " ")

building_glyph_at : List(Building), Pos -> Str
building_glyph_at = |buildings, pos|
    List.fold(buildings, "", |found, b|
        if found != "" {
            found
        } else if b.x == pos.x and b.y == pos.y {
            if b.kind == "farm" { "F" }
            else if b.kind == "workshop" { "W" }
            else if b.kind == "hearth" { "H" }
            else if b.kind == "watchtower" { "V" }
            else { "S" }
        } else {
            ""
        })

frontier_glyph : Model, Pos -> Str
frontier_glyph = |model, pos|
    if pos == model.worker {
        "@"
    } else if List.any(model.colonists, |c| c.x == pos.x and c.y == pos.y) {
        "c"
    } else {
        bg = building_glyph_at(model.buildings, pos)
        if bg != "" {
            bg
        } else if has_pos(model.water_cells, pos) {
            "~"
        } else if has_pos(model.ore_cells, pos) {
            "*"
        } else if has_pos(model.wood_cells, pos) {
            "T"
        } else if has_pos(model.stone_cells, pos) {
            "^"
        } else if has_pos(model.fertile_cells, pos) {
            ","
        } else {
            "."
        }
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, RunGraph & Succession Lineage Graph --------------------------

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    vals = [
        model.seed,
        model.worker.x,
        model.worker.y,
        model.pack_ore,
        model.stored_ore,
        List.len(model.ore_cells),
        model.day,
        model.year,
        model.wood,
        model.stone,
        model.food,
        model.tools,
        List.len(model.buildings),
        model.succession_gen,
        model.frontier_score,
    ]
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(vals))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "colony-s${model.seed.to_str()}-g${model.succession_gen.to_str()}"
    if model.mode == "frontier" and model.succession_gen > 0 {
        last_entry = List.last(model.lineage)
        ruler_name = match last_entry {
            Ok(e) => e.ruler
            Err(_) => "Steward"
        }
        ops = [
            Document(
                "id.colony-succession/v1:${run_id}",
                "{\"schema\":\"id.colony-succession/v1\",\"seed\":${model.seed.to_str()},\"generation\":${model.succession_gen.to_str()},\"day\":${model.day.to_str()},\"year\":${model.year.to_str()},\"ruler\":${Line.json_quote(ruler_name)},\"score\":${model.frontier_score.to_str()}}",
            ),
            TextProperty("$0", "schema", "id.colony-succession/v1"),
            TextProperty("$0", "app_id", "colony"),
            TextProperty("$0", "ruler", ruler_name),
            IntProperty("$0", "generation", U64.to_i64_wrap(model.succession_gen)),
            IntProperty("$0", "score", U64.to_i64_wrap(model.frontier_score)),
        ]
        match Graph.plan(ops) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "colony",
            build_sha256: "colony-v2",
            seed: model.seed,
            cohort: if model.mode == "frontier" { "frontier" } else { "prologue" },
            offline: Bool.True,
            started_at: model.day,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

result_summary : Model -> Str
result_summary = |model|
    if model.mode == "frontier" {
        "Colony Frontier Y${model.year.to_str()} D${model.day.to_str()} (${season_name(model.season_idx)}, gen ${model.succession_gen.to_str()}, score ${model.frontier_score.to_str()})"
    } else if model.phase == "supplied" {
        "Colony supply goal met (${model.stored_ore.to_str()}/${delivery_goal.to_str()} ore stored)"
    } else {
        "Colony working (${model.stored_ore.to_str()}/${delivery_goal.to_str()} ore stored)"
    }

pos_str : Pos -> Str
pos_str = |p| "[${p.x.to_str()},${p.y.to_str()}]"

pos_list_str : List(Pos) -> Str
pos_list_str = |items| "[${Str.join_with(List.map(items, pos_str), ",")}]"

encode_str : Str -> Str
encode_str = Line.json_quote

colonist_str : Colonist -> Str
colonist_str = |c| "{\"id\":${c.id.to_str()},\"name\":${encode_str(c.name)},\"role\":\"${c.role}\",\"x\":${c.x.to_str()},\"y\":${c.y.to_str()},\"energy\":${c.energy.to_str()},\"hunger\":${c.hunger.to_str()},\"task\":\"${c.task}\"}"

building_str : Building -> Str
building_str = |b| "{\"kind\":\"${b.kind}\",\"x\":${b.x.to_str()},\"y\":${b.y.to_str()}}"

lineage_str : SuccessionEntry -> Str
lineage_str = |e| "{\"generation\":${e.generation.to_str()},\"day\":${e.day.to_str()},\"year\":${e.year.to_str()},\"ruler\":${encode_str(e.ruler)},\"score\":${e.score.to_str()},\"state_hash\":${encode_str(e.state_hash)}}"

records : Model -> Str
records = |model| {
    hint = if model.mode == "frontier" { "pinned_permanent" } else { "auto_saved" }
    score_val = if model.mode == "frontier" { model.frontier_score } else { model.stored_ore }
    milestone = if model.phase == "supplied" or model.phase == "thriving" or model.phase == "collapsed" or Str.starts_with(model.outcome, "succession-") { "true" } else { "false" }
    lin_s = "[${Str.join_with(List.map(model.lineage, lineage_str), ",")}]"
    Str.join_with([
        "{\"worker\":${pos_str(model.worker)}",
        "\"ore_cells\":${pos_list_str(model.ore_cells)}",
        "\"pack_ore\":${model.pack_ore.to_str()}",
        "\"stored_ore\":${model.stored_ore.to_str()}",
        "\"phase\":${encode_str(model.phase)}",
        "\"outcome\":${encode_str(model.outcome)}",
        "\"run_schema\":\"id.run/v1\"",
        "\"mode\":\"${model.mode}\"",
        "\"seed\":${model.seed.to_str()}",
        "\"day\":${model.day.to_str()}",
        "\"year\":${model.year.to_str()}",
        "\"season\":\"${season_name(model.season_idx)}\"",
        "\"last_event\":${encode_str(model.last_event)}",
        "\"wood\":${model.wood.to_str()}",
        "\"stone\":${model.stone.to_str()}",
        "\"food\":${model.food.to_str()}",
        "\"tools\":${model.tools.to_str()}",
        "\"storage_cap\":${model.storage_cap.to_str()}",
        "\"colonists_count\":${List.len(model.colonists).to_str()}",
        "\"buildings_count\":${List.len(model.buildings).to_str()}",
        "\"succession_gen\":${model.succession_gen.to_str()}",
        "\"lineage\":${lin_s}",
        "\"persistence_hint\":\"${hint}\"",
        "\"autosave_milestone\":${milestone}",
        "\"state_hash\":\"${state_hash_hex(model)}\"",
        "\"graph_proposal\":${encode_str(graph_proposal_json(model))}",
        "\"play_score\":${play_score(model).to_str()}",
        "\"goal_score\":${goal_score(model).to_str()}",
        "\"danger\":${encode_str(danger_code(model))}",
        "\"app_result\":{\"app_id\":\"colony\",\"result_kind\":\"completion\",\"players\":[\"worker\"],\"score\":${score_val.to_str()},\"outcome\":${encode_str(model.phase)},\"leaderboard_eligible\":true,\"summary\":${encode_str(result_summary(model))}}}",
    ], ",")
}

wants : Model -> Str
wants = |_model| "{}"

# --- Snapshot / Restore (v2 lossless + legacy v1 accepted) -----------------

snapshot : Model -> Str
snapshot = |model| {
    f_s = "[${Str.join_with(List.map(model.folded, encode_str), ",")}]"
    c_s = "[${Str.join_with(List.map(model.colonists, colonist_str), ",")}]"
    b_s = "[${Str.join_with(List.map(model.buildings, building_str), ",")}]"
    l_s = "[${Str.join_with(List.map(model.lineage, lineage_str), ",")}]"
    Str.join_with([
        "{\"v\":2",
        "\"mode\":\"${model.mode}\"",
        "\"seed\":${model.seed.to_str()}",
        "\"width\":${model.width.to_str()}",
        "\"height\":${model.height.to_str()}",
        "\"worker\":${pos_str(model.worker)}",
        "\"ore_cells\":${pos_list_str(model.ore_cells)}",
        "\"pack_ore\":${model.pack_ore.to_str()}",
        "\"stored_ore\":${model.stored_ore.to_str()}",
        "\"phase\":${encode_str(model.phase)}",
        "\"outcome\":${encode_str(model.outcome)}",
        "\"folded\":${f_s}",
        "\"day\":${model.day.to_str()}",
        "\"year\":${model.year.to_str()}",
        "\"season_idx\":${model.season_idx.to_str()}",
        "\"last_event\":${encode_str(model.last_event)}",
        "\"wood\":${model.wood.to_str()}",
        "\"stone\":${model.stone.to_str()}",
        "\"food\":${model.food.to_str()}",
        "\"tools\":${model.tools.to_str()}",
        "\"storage_cap\":${model.storage_cap.to_str()}",
        "\"wood_cells\":${pos_list_str(model.wood_cells)}",
        "\"stone_cells\":${pos_list_str(model.stone_cells)}",
        "\"fertile_cells\":${pos_list_str(model.fertile_cells)}",
        "\"water_cells\":${pos_list_str(model.water_cells)}",
        "\"colonists\":${c_s}",
        "\"selected_colonist\":${model.selected_colonist.to_str()}",
        "\"buildings\":${b_s}",
        "\"succession_gen\":${model.succession_gen.to_str()}",
        "\"lineage\":${l_s}",
        "\"frontier_score\":${model.frontier_score.to_str()}",
        "\"action_count\":${model.action_count.to_str()}}",
    ], ",")
}

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) => {
                ver = number_field(doc, "v")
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
restore_v1 = |doc|
    match RocJson.as_array(RocJson.get_or_null(doc, "worker")) {
        Err(_) => initial
        Ok(_) => {
            w = pos_of(doc, "worker")
            worker = { x: clamp(w.x, 0, prologue_width - 1), y: clamp(w.y, 0, prologue_height - 1) }
            ores = List.keep_if(
                List.map(RocJson.get_array_or(doc, "ore_cells", []), pos_item),
                |p| p.x < prologue_width and p.y < prologue_height and p != worker,
            )
            pack = clamp(number_field(doc, "pack_ore"), 0, pack_capacity)
            stored = clamp(number_field(doc, "stored_ore"), 0, delivery_goal)
            raw_phase = RocJson.get_string_or(doc, "phase", "")
            phase = if raw_phase == "supplied" or stored >= delivery_goal { "supplied" } else { "working" }
            folded = parse_folded(doc)
            {
                ..initial,
                worker: worker,
                ore_cells: ores,
                pack_ore: pack,
                stored_ore: stored,
                phase: phase,
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                folded: folded,
            }
        }
    }

parse_pos_list : RocJson, Str, U64, U64 -> List(Pos)
parse_pos_list = |doc, key, bw, bh|
    List.keep_if(List.map(RocJson.get_array_or(doc, key, []), pos_item), |p| p.x < bw and p.y < bh)

restore_v2 : RocJson -> Model
restore_v2 = |doc|
    match RocJson.as_array(RocJson.get_or_null(doc, "worker")) {
        Err(_) => initial
        Ok(_) => {
            raw_mode = RocJson.get_string_or(doc, "mode", "")
            mode = if raw_mode == "frontier" { "frontier" } else { "prologue" }
            bw = if mode == "frontier" { frontier_width } else { prologue_width }
            bh = if mode == "frontier" { frontier_height } else { prologue_height }
            w = pos_of(doc, "worker")
            worker = { x: clamp(w.x, 0, bw - 1), y: clamp(w.y, 0, bh - 1) }
            ores = parse_pos_list(doc, "ore_cells", bw, bh)
            storage_limit = clamp(number_field(doc, "storage_cap"), 20, 500)
            pack = clamp(number_field(doc, "pack_ore"), 0, pack_capacity)
            stored = clamp(number_field(doc, "stored_ore"), 0, if mode == "frontier" { storage_limit } else { delivery_goal })
            raw_phase = RocJson.get_string_or(doc, "phase", "")
            phase =
                if mode == "frontier" {
                    if raw_phase == "thriving" or raw_phase == "collapsed" { raw_phase } else { "frontier" }
                } else {
                    if raw_phase == "supplied" or stored >= delivery_goal { "supplied" } else { "working" }
                }
            {
                worker: worker,
                ore_cells: ores,
                pack_ore: pack,
                stored_ore: stored,
                phase: phase,
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                folded: parse_folded(doc),
                mode: mode,
                seed: number_field(doc, "seed"),
                width: bw,
                height: bh,
                day: clamp(number_field(doc, "day"), 1, 99999),
                year: clamp(number_field(doc, "year"), 1, 9999),
                season_idx: number_field(doc, "season_idx") % 4,
                last_event: RocJson.get_string_or(doc, "last_event", ""),
                wood: clamp(number_field(doc, "wood"), 0, storage_limit),
                stone: clamp(number_field(doc, "stone"), 0, storage_limit),
                food: clamp(number_field(doc, "food"), 0, storage_limit),
                tools: clamp(number_field(doc, "tools"), 0, storage_limit),
                storage_cap: storage_limit,
                wood_cells: parse_pos_list(doc, "wood_cells", bw, bh),
                stone_cells: parse_pos_list(doc, "stone_cells", bw, bh),
                fertile_cells: parse_pos_list(doc, "fertile_cells", bw, bh),
                water_cells: parse_pos_list(doc, "water_cells", bw, bh),
                colonists: List.take_first(List.map(RocJson.get_array_or(doc, "colonists", []), colonist_item), 8),
                selected_colonist: clamp(number_field(doc, "selected_colonist"), 1, 8),
                buildings: List.take_first(List.map(RocJson.get_array_or(doc, "buildings", []), building_item), 64),
                succession_gen: number_field(doc, "succession_gen"),
                lineage: List.take_first(List.map(RocJson.get_array_or(doc, "lineage", []), lineage_item), lineage_limit),
                frontier_score: number_field(doc, "frontier_score"),
                action_count: number_field(doc, "action_count"),
            }
        }
    }

parse_folded : RocJson -> List(Str)
parse_folded = |doc|
    List.take_first(
        List.keep_if(
            List.map(RocJson.get_array_or(doc, "folded", []), |item|
                match RocJson.as_string(item) {
                    Ok(s) => s
                    Err(_) => ""
                }),
            |s| s != "",
        ),
        folded_limit,
    )

# --- JSON Helpers ----------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

colonist_item : RocJson -> Colonist
colonist_item = |item| {
    r = RocJson.get_string_or(item, "role", "")
    t = RocJson.get_string_or(item, "task", "")
    {
        id: clamp(number_field(item, "id"), 1, 8),
        name: RocJson.get_string_or(item, "name", ""),
        role: if r == "farmer" or r == "builder" or r == "scout" { r } else { "miner" },
        x: clamp(number_field(item, "x"), 0, frontier_width - 1),
        y: clamp(number_field(item, "y"), 0, frontier_height - 1),
        energy: clamp(number_field(item, "energy"), 0, 100),
        hunger: clamp(number_field(item, "hunger"), 0, 100),
        task: if t == "harvest" or t == "farm" or t == "build" or t == "patrol" { t } else { "idle" },
    }
}

building_item : RocJson -> Building
building_item = |item| {
    k = RocJson.get_string_or(item, "kind", "")
    {
        kind: if k == "farm" or k == "workshop" or k == "hearth" or k == "watchtower" { k } else { "stockpile" },
        x: clamp(number_field(item, "x"), 0, frontier_width - 1),
        y: clamp(number_field(item, "y"), 0, frontier_height - 1),
    }
}

lineage_item : RocJson -> SuccessionEntry
lineage_item = |item| {
    generation: number_field(item, "generation"),
    day: number_field(item, "day"),
    year: number_field(item, "year"),
    ruler: RocJson.get_string_or(item, "ruler", ""),
    score: number_field(item, "score"),
    state_hash: RocJson.get_string_or(item, "state_hash", ""),
}

pos_of : RocJson, Str -> Pos
pos_of = |doc, key|
    match RocJson.as_array(RocJson.get_or_null(doc, key)) {
        Ok(items) => { x: item_number(items, 0), y: item_number(items, 1) }
        Err(_) => { x: 1, y: 1 }
    }

pos_item : RocJson -> Pos
pos_item = |item|
    match RocJson.as_array(item) {
        Ok(items) => { x: item_number(items, 0), y: item_number(items, 1) }
        Err(_) => { x: 0, y: 0 }
    }

item_number : List(RocJson), U64 -> U64
item_number = |items, index|
    match List.get(items, index) {
        Ok(found) => number(found)
        Err(_) => 0
    }

number_field = |value, key| number(RocJson.get_or_null(value, key))

number = |value|
    match RocJson.as_number(value) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(found) => found
                Err(_) => 0
            }
        Err(_) => 0
    }

# --- tests -----------------------------------------------------------------

c1 = update(init(1), 1, "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"m1\"}")
c1_dup = update(c1, 1, "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"m1\"}")
c2 = update(c1, 1, "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"w1\"}")
c3 = update(c2, 1, "{\"kind\":\"Deposit\",\"event\":\"dep1\"}")
c_full = update(update(c1, 1, "{\"kind\":\"Walk\",\"direction\":\"E\",\"event\":\"w1\"}"), 1, "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"m2-full\"}")

expect c1.outcome == "extracted" and c1.pack_ore == 1
expect c1_dup.outcome == "already-folded" and c1_dup.pack_ore == 1
expect c3.outcome == "stored" and c3.stored_ore == 1
expect c_full.outcome == "pack-full" and c_full.pack_ore == 1 and List.len(c_full.ore_cells) == 1
expect restore(snapshot(c3)) == c3
expect restore("<<<bad>>>") == initial

carry_second_to_stockpile : Model -> Model
carry_second_to_stockpile = |first_deposit| {
    east_one = update(first_deposit, 1, "{\"kind\":\"Walk\",\"direction\":\"E\",\"event\":\"re1\"}")
    east_two = update(east_one, 1, "{\"kind\":\"Walk\",\"direction\":\"E\",\"event\":\"re2\"}")
    mined = update(east_two, 1, "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"re3\"}")
    west_one = update(mined, 1, "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"re4\"}")
    update(west_one, 1, "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"re5\"}")
}

expect {
    resumed = carry_second_to_stockpile(restore(snapshot(c3)))
    repeated = update(resumed, 1, "{\"kind\":\"Deposit\",\"event\":\"dep1\"}")
    next_deposit = "{\"kind\":\"Deposit\",\"event\":\"dep2\"}"
    finished = update(repeated, 1, next_deposit)
    uninterrupted = update(carry_second_to_stockpile(c3), 1, next_deposit)

    resumed.worker == stockpile_pos and resumed.ore_cells == [] and
    resumed.pack_ore == 1 and resumed.stored_ore == 1 and
    repeated.outcome == "already-folded" and repeated.pack_ore == 1 and
    repeated.stored_ore == 1 and repeated.ore_cells == [] and
    finished.outcome == "supply-goal-met" and finished.phase == "supplied" and
    finished.pack_ore == 0 and finished.stored_ore == 2 and
    snapshot(finished) == snapshot(uninterrupted) and records(finished) == records(uninterrupted)
}

# Legacy v1 snapshot compatibility
v1_colony = "{\"v\":1,\"worker\":[0,1],\"ore_cells\":[[3,1]],\"pack_ore\":0,\"stored_ore\":1,\"phase\":\"working\",\"outcome\":\"stored\",\"folded\":[\"m1\",\"dep1\"]}"
expect restore(v1_colony).stored_ore == 1 and restore(v1_colony).mode == "prologue"

# Frontier Colony Sim: buildings, seasons, succession saves, Graph.plan lineage & pinned_permanent
fr0 = init(77)
expect fr0.mode == "frontier" and fr0.width == 16 and fr0.height == 10 and List.len(fr0.colonists) == 4
expect Str.contains(records(fr0), "\"persistence_hint\":\"pinned_permanent\"")
expect Str.contains(records(fr0), "\"result_kind\":\"completion\"")

fr_farm = update(fr0, 1, "{\"kind\":\"Build\",\"building\":\"farm\",\"x\":1,\"y\":1}")
expect fr_farm.outcome == "built-farm" and fr_farm.wood == 5
fr_day = update(fr_farm, 1, "{\"kind\":\"EndDay\"}")
expect fr_day.day == 2 and Str.starts_with(fr_day.outcome, "day-2-")
fr_succ = update(fr_day, 1, "{\"kind\":\"SuccessionSave\",\"ruler\":\"Alden\"}")
expect fr_succ.succession_gen == 1 and List.len(fr_succ.lineage) == 1
expect Str.contains(records(fr_succ), "id.colony-succession/v1")
expect Str.contains(records(fr_succ), "\"autosave_milestone\":true")
expect restore(snapshot(fr_succ)) == fr_succ

# Hostile v2 snapshot enum sanitization (guards snapshot/records against JSON injection)
expect {
    hostile_frontier = "{\"v\":2,\"mode\":\"frontier\",\"worker\":[1,1],\"phase\":\"bad\\\",\\\"p\\\":4\",\"colonists\":[{\"id\":1,\"name\":\"Eve\",\"role\":\"evil\\\",\\\"x\\\":1\",\"x\":1,\"y\":1,\"energy\":80,\"hunger\":10,\"task\":\"hack\\\",\\\"y\\\":2\"}],\"buildings\":[{\"kind\":\"pwn\\\",\\\"z\\\":3\",\"x\":2,\"y\":2}]}"
    restored = restore(hostile_frontier)
    col_ok = match List.first(restored.colonists) {
        Ok(c) => c.role == "miner" and c.task == "idle"
        Err(_) => Bool.False
    }
    bld_ok = match List.first(restored.buildings) {
        Ok(b) => b.kind == "stockpile"
        Err(_) => Bool.False
    }
    snap_ok = match RocJson.decode(snapshot(restored)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    rec_ok = match RocJson.decode(records(restored)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    hostile_mode = "{\"v\":2,\"mode\":\"bogus\\\",\\\"m\\\":5\",\"worker\":[1,1],\"phase\":\"evil\\\",\\\"q\\\":6\"}"
    restored_mode = restore(hostile_mode)
    mode_snap_ok = match RocJson.decode(snapshot(restored_mode)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    mode_rec_ok = match RocJson.decode(records(restored_mode)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    restored.mode == "frontier" and restored.phase == "frontier" and
    col_ok and bld_ok and snap_ok and rec_ok and
    restored_mode.mode == "prologue" and restored_mode.phase == "working" and
    mode_snap_ok and mode_rec_ok
}

# Text controls: prologue is fully playable by keyboard/buttons, hint/next/help,
# frontier aliases, goal/danger/button rows in view, score fields in records.
text_play = List.fold(
    ["mine east", "a", "deposit", "right", "d", "mine east", "left", "left", "drop"],
    init(0),
    |model, cmd| update(model, 1, cmd),
)
expect text_play.phase == "supplied" and text_play.stored_ore == 2 and text_play.pack_ore == 0
expect update(text_play, 1, "next").mode == "frontier"
expect update(text_play, 1, "d").outcome == "already-supplied"
expect update(init(0), 1, "next").outcome == "next: supply goal first"
expect update(init(0), 1, "hint").outcome == "hint: mine east"
expect update(update(init(0), 1, "x"), 1, "hint").outcome == "hint: walk west to stockpile"
expect update(init(0), 1, "mine").pack_ore == 1 and update(init(0), 1, "help").outcome != "refused"
expect Str.contains(view(init(0)), "goal=2") and Str.contains(view(init(0)), "[mine]") and Str.contains(view(init(0)), "score=0")
expect Str.contains(records(text_play), "\"play_score\":200") and Str.contains(records(text_play), "\"goal_score\":200")

fr_text = init(2)
expect fr_text.mode == "frontier" and update(fr_text, 1, "next").day == 2
expect update(fr_text, 1, "up").outcome == "moved"
expect Str.starts_with(update(fr_text, 1, "hint").outcome, "hint:")
expect Str.starts_with(update(fr_text, 1, "help").outcome, "help:")
expect Str.contains(view(fr_text), "goal=500") and Str.contains(view(fr_text), "[next]")
expect Str.contains(records(fr_text), "\"goal_score\":500") and Str.contains(records(fr_text), "\"danger\":")
