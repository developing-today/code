import lib.RocJson
import graph.RunGraph
import sim.SimSnapshot
import lib.RocText

# Basalt Borough: 12-District (+ Endless Seeded) Expedition Puzzle.
#
# Stage 1 tutorial and seed == 0 Stages 2..12 geometry remain 100% identical for
# backward compatibility. Upgraded with multi-line ASCII expedition map, human-
# friendly text commands (left/right/up/down/mine/light/stair/step/descend/retry/
# undo/endless), seeded district variations (seed >= 1), endless mode past Stage 12,
# canonical app_result ("completion"), id.run/v1 + RunGraph + auto_saved persistence,
# and lossless v2 anti-tamper snapshots (accepting legacy v1 snapshots).
# Arcade pass: goal + live score + status/warning line + on-screen button row in
# the view, word/arrow aliases normalized to canonical commands, and a one-press
# "build" that queues and builds the next stair (stair01/stair12 + step still work).
# Second pass: GOAL/DANGER lines, a move limit (2x par, tightening in endless)
# that makes losing reachable, final-district stars banked on the win with a
# grade, endless locked until district 12 is cleared (no mid-stage seed flip),
# state-aware `Buttons: [...]` with no dead buttons, and case/bracket/alias
# canonicalisation so buttons, typed words, and JSON kinds drive one tape.
# Snapshot format is unchanged (v2, legacy v1 accepted); restore additionally
# rejects forged complete/lost outcomes.

Pos : { depth : U64, slot : U64 }

WorkOrder : {
    id : U64,
    stair : Str,
    priority : U64,
    ready : Bool,
    completed : Bool,
}

Model : {
    stage : U64,
    stars : U64,
    moves : U64,
    mined : U64,
    lights : U64,
    worker : Pos,
    stair_01 : Bool,
    stair_12 : Bool,
    basalt_initial : U64,
    basalt_available : U64,
    basalt_spent : U64,
    work_orders : List(WorkOrder),
    next_order_id : U64,
    clock : U64,
    outcome : Str,
    seed : U64,
    endless : Bool,
    adjusted : Bool,
    undo_stack : List(Str),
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

initial : Model
initial = {
    stage: 1,
    stars: 0,
    moves: 0,
    mined: 0,
    lights: 0,
    worker: { depth: 0, slot: 0 },
    stair_01: Bool.False,
    stair_12: Bool.False,
    basalt_initial: 2,
    basalt_available: 2,
    basalt_spent: 0,
    work_orders: [],
    next_order_id: 0,
    clock: 0,
    outcome: "ready",
    seed: 0,
    endless: Bool.False,
    adjusted: Bool.False,
    undo_stack: [],
}

init : U64 -> Model
init = |seed| { ..initial, seed: seed }

update : Model, U64, Str -> Model
update = |model, pid, event|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(event) {
            Ok(doc) => apply_json(model, doc)
            Err(_) => apply_text(model, event)
        }
    }

apply_json : Model, RocJson -> Model
apply_json = |model, doc| {
    kind = lower_str(RocJson.get_string_or(doc, "kind", ""))
    if kind == "retry" {
        retry_model(model)
    } else if kind == "descend" or kind == "next" {
        descend(model)
    } else if kind == "undo" {
        do_undo(model)
    } else if kind == "endless" {
        enable_endless(model)
    } else if model.outcome == "lost" or model.outcome == "complete" {
        model
    } else {
        apply_tracked_action(model, action(model, kind, doc))
    }
}

# Retry preserves the setup (stage, banked stars, seed, endless, adjusted).
# After a win it is a rematch: same seed, fresh campaign, so the banked
# final-district stars cannot be farmed by replaying district 12.
retry_model : Model -> Model
retry_model = |model|
    if model.outcome == "complete" {
        start_with(1, 0, model.seed, Bool.False, model.adjusted)
    } else {
        start_with(model.stage, model.stars, model.seed, model.endless, model.adjusted)
    }

lower_str : Str -> Str
lower_str = |text|
    List.fold(
        [("A", "a"), ("B", "b"), ("C", "c"), ("D", "d"), ("E", "e"), ("F", "f"), ("G", "g"), ("H", "h"), ("I", "i"), ("J", "j"), ("K", "k"), ("L", "l"), ("M", "m"), ("N", "n"), ("O", "o"), ("P", "p"), ("Q", "q"), ("R", "r"), ("S", "s"), ("T", "t"), ("U", "u"), ("V", "v"), ("W", "w"), ("X", "x"), ("Y", "y"), ("Z", "z")],
        text,
        |acc, pair| Str.replace_each(acc, pair.0, pair.1),
    )

# Word/arrow aliases normalize to one canonical command, so button taps, typed
# words, snapshot/restore, and replay all drive identical state transitions.
# Case is folded, and a bracketed button label ("[Build build]", "[^ up]")
# resolves to its command token; an unbracketed multi-word junk command is
# refused with a notice instead of decomposing into keys.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    trimmed = RocText.trim(raw)
    bracketed = Str.starts_with(trimmed, "[")
    cleaned = RocText.trim(lower_str(Str.replace_each(Str.replace_each(trimmed, "[", ""), "]", "")))
    direct = alias_cmd(cleaned)
    if direct != cleaned or is_canonical(cleaned) {
        direct
    } else if bracketed {
        match List.last(Str.split_on(cleaned, " ")) {
            Ok(last) => alias_cmd(last)
            Err(_) => cleaned
        }
    } else {
        cleaned
    }
}

is_canonical : Str -> Bool
is_canonical = |cmd|
    List.any(["up", "down", "left", "right", "mine", "light", "stair01", "stair12", "build", "step", "next", "retry", "undo", "endless", "help"], |item| item == cmd)

alias_cmd : Str -> Str
alias_cmd = |raw|
    if raw == "^" or raw == "north" or raw == "n" or raw == "w" or raw == "climb" {
        "up"
    } else if raw == "v" or raw == "south" or raw == "s" {
        "down"
    } else if raw == "<" or raw == "west" or raw == "a" {
        "left"
    } else if raw == ">" or raw == "east" or raw == "d" {
        "right"
    } else if raw == "dig" or raw == "harvest" or raw == "m" {
        "mine"
    } else if raw == "beacon" or raw == "ignite" or raw == "l" {
        "light"
    } else if raw == "stair 01" or raw == "stair_01" or raw == "stair-01" {
        "stair01"
    } else if raw == "stair 12" or raw == "stair_12" or raw == "stair-12" {
        "stair12"
    } else if raw == "b" {
        "build"
    } else if raw == "wait" or raw == "tick" or raw == "work" {
        "step"
    } else if raw == "descend" or raw == "exit" or raw == "finish" {
        "next"
    } else if raw == "reset" or raw == "restart" or raw == "rematch" or raw == "again" {
        "retry"
    } else if raw == "back" or raw == "u" {
        "undo"
    } else if raw == "infinite" {
        "endless"
    } else if raw == "?" {
        "help"
    } else {
        raw
    }

stair_doc : Str, Str -> RocJson
stair_doc = |stair, priority|
    RocJson.Object([
        { key: "stair", value: RocJson.String(stair) },
        { key: "priority", value: RocJson.Number(priority) },
        { key: "ready", value: RocJson.Bool(Bool.True) },
    ])

# One-press build: queue (or ready) the next unbuilt stair and build it now,
# for 1 basalt and 1 move. The two-step stair01/stair12 + step path is unchanged.
build_next : Model -> Model
build_next = |model|
    if model.stair_01 and model.stair_12 {
        { ..model, outcome: "already-built" }
    } else {
        stair = if !model.stair_01 { "stair_01" } else { "stair_12" }
        queued = List.any(model.work_orders, |order| order.stair == stair and !order.completed)
        ready_model =
            if queued {
                {
                    ..model,
                    work_orders: List.map(model.work_orders, |order|
                        if order.stair == stair and !order.completed { { ..order, ready: Bool.True } } else { order }
                    ),
                }
            } else if stair == "stair_01" {
                order_stair(model, stair_doc(stair, "1"))
            } else {
                order_stair(model, stair_doc(stair, "2"))
            }
        manual_step(ready_model)
    }

apply_text : Model, Str -> Model
apply_text = |model, raw| {
    cmd = normalize_cmd(raw)
    if (model.outcome == "lost" or model.outcome == "complete") and cmd != "retry" and cmd != "undo" and !(model.outcome == "complete" and cmd == "endless") {
        model
    } else if cmd == "left" {
        if model.worker.slot > 0 {
            apply_tracked_action(model, move_to(model, { depth: model.worker.depth, slot: model.worker.slot - 1 }))
        } else {
            { ..model, outcome: "blocked" }
        }
    } else if cmd == "right" {
        apply_tracked_action(model, move_to(model, { depth: model.worker.depth, slot: model.worker.slot + 1 }))
    } else if cmd == "up" {
        if model.worker.depth > 0 {
            apply_tracked_action(model, move_to(model, { depth: model.worker.depth - 1, slot: model.worker.slot }))
        } else {
            { ..model, outcome: "blocked" }
        }
    } else if cmd == "down" {
        apply_tracked_action(model, move_to(model, { depth: model.worker.depth + 1, slot: model.worker.slot }))
    } else if cmd == "mine" {
        apply_tracked_action(model, harvest(model))
    } else if cmd == "light" {
        apply_tracked_action(model, light(model))
    } else if cmd == "stair01" {
        apply_tracked_action(model, order_stair(model, stair_doc("stair_01", "1")))
    } else if cmd == "stair12" {
        apply_tracked_action(model, order_stair(model, stair_doc("stair_12", "2")))
    } else if cmd == "build" {
        apply_tracked_action(model, build_next(model))
    } else if cmd == "step" {
        apply_tracked_action(model, manual_step(model))
    } else if cmd == "next" {
        descend(model)
    } else if cmd == "retry" {
        retry_model(model)
    } else if cmd == "undo" {
        do_undo(model)
    } else if cmd == "endless" {
        enable_endless(model)
    } else if cmd == "help" {
        { ..model, outcome: "help" }
    } else {
        { ..model, outcome: "refused" }
    }
}

apply_tracked_action : Model, Model -> Model
apply_tracked_action = |model, next|
    if next.moves < 1000000000 and (next.worker != model.worker or next.clock != model.clock or next.work_orders != model.work_orders or next.basalt_spent != model.basalt_spent or next.mined != model.mined) {
        prev = snapshot({ ..model, undo_stack: [] })
        stack = push_undo(model.undo_stack, prev)
        moved = { ..next, moves: next.moves + 1, undo_stack: stack }
        if moved.moves >= move_limit(moved) and !cleared(moved) {
            { ..moved, outcome: "lost" }
        } else {
            moved
        }
    } else {
        next
    }

# Losing is reachable: a district is lost at twice par (par already grows with
# width/beacons); endless districts past 12 tighten the slack further.
move_limit : Model -> U64
move_limit = |model| move_limit_for(model.seed, model.stage)

move_limit_for : U64, U64 -> U64
move_limit_for = |seed, stage| {
    limit = par_for(seed, stage) * 2
    if stage <= 12 {
        limit
    } else {
        cut = stage - 12
        slack = par_for(seed, stage) / 2
        if cut < slack { limit - cut } else { limit - slack }
    }
}

grade : Model -> Str
grade = |model|
    if model.outcome == "lost" {
        "F"
    } else if model.outcome == "complete" {
        if model.stars >= 24 { "S" } else if model.stars >= 20 { "A" } else if model.stars >= 16 { "B" } else { "C" }
    } else {
        "-"
    }

push_undo : List(Str), Str -> List(Str)
push_undo = |stack, entry| {
    appended = List.append(stack, entry)
    if List.len(appended) > 16 { List.drop_first(appended, List.len(appended) - 16) } else { appended }
}

do_undo : Model -> Model
do_undo = |model|
    match List.last(model.undo_stack) {
        Err(_) => { ..model, outcome: "nothing-to-undo" }
        Ok(prev_snap) => {
            restored = restore(prev_snap)
            { ..restored, adjusted: Bool.True, undo_stack: List.drop_last(model.undo_stack, 1), outcome: "undone" }
        }
    }

# Endless is locked until district 12 is cleared; pressing it early used to
# flip seed 0 to 1 and move every seam/beacon mid-stage.
enable_endless : Model -> Model
enable_endless = |model|
    if model.outcome == "lost" {
        model
    } else if model.outcome == "complete" {
        next = start_with(model.stage + 1, model.stars, model.seed, Bool.True, model.adjusted)
        { ..next, outcome: "descended" }
    } else if cleared(model) and model.stage >= 12 {
        next = start_with(model.stage + 1, model.stars + earned(model), model.seed, Bool.True, model.adjusted)
        { ..next, outcome: "descended" }
    } else {
        { ..model, outcome: "endless-locked" }
    }

action : Model, Str, RocJson -> Model
action = |model, kind, doc|
    if kind == "harvest" or kind == "mine" {
        harvest(model)
    } else if kind == "light" {
        light(model)
    } else if kind == "move" {
        move_to(model, { depth: u64_field(doc, "depth"), slot: u64_field(doc, "slot") })
    } else if kind == "orderstair" {
        order_stair(model, doc)
    } else if kind == "readyorder" {
        ready_order(model, u64_field(doc, "order_id"))
    } else if kind == "step" {
        manual_step(model)
    } else {
        { ..model, outcome: "refused" }
    }

start : U64, U64 -> Model
start = |stage, stars| start_with(stage, stars, 0, Bool.False, Bool.False)

start_with : U64, U64, U64, Bool, Bool -> Model
start_with = |stage, stars, seed, endless, adjusted| {
    blocks = if stage == 1 { 2 } else { 1 }
    {
        ..initial,
        stage: stage,
        stars: stars,
        seed: seed,
        endless: endless,
        adjusted: adjusted,
        basalt_initial: blocks,
        basalt_available: blocks,
        outcome: "retry",
    }
}

width : U64 -> U64
width = |stage|
    if stage == 1 { 2 } else if stage < 7 { stage + 2 } else { 8 }

beacons : U64 -> U64
beacons = |stage|
    if stage == 1 { 0 } else if stage <= 3 { 1 } else if stage <= 6 { 2 } else { 3 }

exit_slot : U64 -> U64
exit_slot = |stage|
    if stage <= 2 or stage % 2 == 0 { width(stage) - 1 } else { 0 }

# Preserves exact seed == 0 geometry for Stages 2..12; mixes seed for seed >= 1 or endless stages.
seam : U64, U64 -> U64
seam = |stage, depth| seam_for(0, stage, depth)

seam_for : U64, U64, U64 -> U64
seam_for = |seed, stage, depth|
    if stage < 2 {
        0
    } else if seed == 0 {
        1 + ((stage - 2) * 5 + depth * (stage + 1)) % (width(stage) - 2)
    } else {
        salt = SimSnapshot.mix_seed(seed, stage * 19 + depth * 7)
        1 + (salt % (width(stage) - 2))
    }

beacon : U64, U64 -> U64
beacon = |stage, depth| beacon_for(0, stage, depth)

beacon_for : U64, U64, U64 -> U64
beacon_for = |seed, stage, depth|
    if stage < 2 {
        0
    } else if depth == 2 {
        if exit_slot(stage) == 0 { width(stage) - 1 } else { 0 }
    } else if seed == 0 {
        (seam_for(0, stage, depth) + 2 + (stage - 2) % (width(stage) - 2)) % width(stage)
    } else {
        s = seam_for(seed, stage, depth)
        offset = 1 + (SimSnapshot.mix_seed(seed, stage * 31 + depth * 13) % (width(stage) - 1))
        (s + offset) % width(stage)
    }

bit : U64 -> U64
bit = |depth| if depth == 0 { 1 } else if depth == 1 { 2 } else { 4 }

marked : U64, U64 -> Bool
marked = |mask, depth| mask % (bit(depth) * 2) >= bit(depth)

count_marks : U64 -> U64
count_marks = |mask|
    List.fold([0, 1, 2], 0, |n, d| if marked(mask, d) { n + 1 } else { n })

harvest : Model -> Model
harvest = |model| {
    d = model.worker.depth
    if model.stage == 1 or marked(model.mined, d) or model.worker.slot != seam_for(model.seed, model.stage, d) {
        { ..model, outcome: "no-mine" }
    } else {
        {
            ..model,
            mined: model.mined + bit(d),
            basalt_initial: model.basalt_initial + 2,
            basalt_available: model.basalt_available + 2,
            outcome: "harvested",
        }
    }
}

light : Model -> Model
light = |model| {
    d = model.worker.depth
    if d >= beacons(model.stage) or marked(model.lights, d) or model.worker.slot != beacon_for(model.seed, model.stage, d) {
        { ..model, outcome: "no-beacon" }
    } else if model.basalt_available == 0 {
        { ..model, outcome: "unaffordable" }
    } else {
        {
            ..model,
            lights: model.lights + bit(d),
            basalt_spent: model.basalt_spent + 1,
            basalt_available: model.basalt_available - 1,
            outcome: "lit",
        }
    }
}

cleared : Model -> Bool
cleared = |model|
    model.worker.depth == 2 and model.worker.slot == exit_slot(model.stage) and count_marks(model.lights) == beacons(model.stage)

distance : U64, U64 -> U64
distance = |a, b| if a > b { a - b } else { b - a }

par : U64 -> U64
par = |stage| par_for(0, stage)

par_for : U64, U64 -> U64
par_for = |seed, stage|
    if stage == 1 {
        7
    } else {
        top = beacon_for(seed, stage, 0)
        s0 = seam_for(seed, stage, 0)
        cost = 8 + s0 + distance(s0, top)
        if beacons(stage) == 1 {
            cost + distance(top, exit_slot(stage))
        } else {
            middle = beacon_for(seed, stage, 1)
            s1 = seam_for(seed, stage, 1)
            subtotal = cost + 2 + distance(top, s1) + distance(s1, middle)
            if beacons(stage) == 2 {
                subtotal + distance(middle, exit_slot(stage))
            } else {
                subtotal + 1 + distance(middle, beacon_for(seed, stage, 2)) + distance(beacon_for(seed, stage, 2), exit_slot(stage))
            }
        }
    }

earned : Model -> U64
earned = |model| if model.moves <= par_for(model.seed, model.stage) { 2 } else { 1 }

descend : Model -> Model
descend = |model|
    if model.outcome == "complete" or model.outcome == "lost" {
        model
    } else if !cleared(model) {
        { ..model, outcome: "locked" }
    } else if model.stage == 12 and !model.endless {
        { ..model, stars: model.stars + earned(model), outcome: "complete" }
    } else {
        next = start_with(model.stage + 1, model.stars + earned(model), model.seed, model.endless, model.adjusted)
        { ..next, outcome: "descended" }
    }

move_to : Model, Pos -> Model
move_to = |model, target|
    if target.depth > 2 or target.slot >= width(model.stage) {
        { ..model, outcome: "unknown-room" }
    } else if target == model.worker {
        { ..model, outcome: "stayed" }
    } else if target.depth == model.worker.depth {
        if adjacent_slot(target.slot, model.worker.slot) {
            { ..model, worker: target, outcome: "moved" }
        } else {
            { ..model, outcome: "blocked" }
        }
    } else {
        cross_01 =
            (model.worker.depth == 0 and target.depth == 1)
            or (model.worker.depth == 1 and target.depth == 0)
        cross_12 =
            (model.worker.depth == 1 and target.depth == 2)
            or (model.worker.depth == 2 and target.depth == 1)
        stair_open =
            if cross_01 {
                model.stair_01
            } else if cross_12 {
                model.stair_12
            } else {
                Bool.False
            }
        if !cross_01 and !cross_12 {
            { ..model, outcome: "isolated-room" }
        } else if target.slot != model.worker.slot {
            { ..model, outcome: "blocked" }
        } else if !stair_open {
            { ..model, outcome: "isolated-room" }
        } else {
            { ..model, worker: target, outcome: "moved" }
        }
    }

order_stair : Model, RocJson -> Model
order_stair = |model, doc| {
    stair = lower_str(RocJson.get_string_or(doc, "stair", ""))
    known = stair == "stair_01" or stair == "stair_12"
    already_ordered = List.any(model.work_orders, |order| order.stair == stair)
    already_built = stair_is_built(model, stair)
    if !known {
        { ..model, outcome: "refused" }
    } else if already_built {
        { ..model, outcome: "already-built" }
    } else if already_ordered {
        { ..model, outcome: "already-queued" }
    } else {
        order = {
            id: model.next_order_id,
            stair: stair,
            priority: u64_field(doc, "priority"),
            ready: RocJson.get_bool_or(doc, "ready", Bool.False),
            completed: Bool.False,
        }
        {
            ..model,
            work_orders: List.append(model.work_orders, order),
            next_order_id: model.next_order_id + 1,
            outcome: "order-queued",
        }
    }
}

ready_order : Model, U64 -> Model
ready_order = |model, order_id| {
    exists = List.any(model.work_orders, |order| order.id == order_id and !order.completed)
    if !exists {
        { ..model, outcome: "no-order" }
    } else {
        {
            ..model,
            work_orders: List.map(model.work_orders, |order|
                if order.id == order_id { { ..order, ready: Bool.True } } else { order }
            ),
            outcome: "order-ready",
        }
    }
}

manual_step : Model -> Model
manual_step = |model| {
    selected = select_ready_order(model.work_orders)
    advanced = { ..model, clock: if model.clock < 1000000000 { model.clock + 1 } else { model.clock } }
    if !selected.ready {
        { ..advanced, outcome: "stepped-idle" }
    } else if advanced.basalt_available < 1 {
        { ..advanced, outcome: "unaffordable" }
    } else if stair_is_built(advanced, selected.stair) {
        { ..advanced, work_orders: complete_order(advanced.work_orders, selected.id), outcome: "stair-already-built" }
    } else {
        {
            ..advanced,
            stair_01: if selected.stair == "stair_01" { Bool.True } else { advanced.stair_01 },
            stair_12: if selected.stair == "stair_12" { Bool.True } else { advanced.stair_12 },
            basalt_available: advanced.basalt_available - 1,
            basalt_spent: advanced.basalt_spent + 1,
            work_orders: complete_order(advanced.work_orders, selected.id),
            outcome: "built-stair",
        }
    }
}

select_ready_order : List(WorkOrder) -> WorkOrder
select_ready_order = |orders|
    List.fold(orders, { id: 0, stair: "", priority: 0, ready: Bool.False, completed: Bool.False }, |best, order|
        if order.ready and !order.completed and (
            !best.ready
            or order.priority < best.priority
            or (order.priority == best.priority and order.id < best.id)
        ) {
            order
        } else {
            best
        }
    )

complete_order : List(WorkOrder), U64 -> List(WorkOrder)
complete_order = |orders, order_id|
    List.map(orders, |order|
        if order.id == order_id { { ..order, ready: Bool.False, completed: Bool.True } } else { order }
    )

stair_is_built : Model, Str -> Bool
stair_is_built = |model, stair|
    if stair == "stair_01" { model.stair_01 } else if stair == "stair_12" { model.stair_12 } else { Bool.False }

adjacent_slot : U64, U64 -> Bool
adjacent_slot = |a, b| (a + 1 == b) or (b + 1 == a)

# --- Multi-Line ASCII Expedition Map View ----------------------------------

view : Model -> Str
view = |model| {
    stage_lbl = if model.endless { "Stage ${model.stage.to_str()} (Endless)" } else { "Stage ${model.stage.to_str()}/12" }
    head = "Basalt Borough — depth ${model.worker.depth.to_str()} room ${model.worker.slot.to_str()} (${model.outcome})"
    hud = "${stage_lbl} | Score ${campaign_score(model).to_str()} | Grade ${grade(model)} | Stars ${model.stars.to_str()} | Moves ${model.moves.to_str()}/${par_for(model.seed, model.stage).to_str()} par"
    hud2 = "Basalt ${model.basalt_available.to_str()} avail, ${model.basalt_spent.to_str()} spent | Beacons ${count_marks(model.lights).to_str()}/${beacons(model.stage).to_str()} | Stairs(01/12) ${stair_status(model, "stair_01")}/${stair_status(model, "stair_12")}"
    goal = "GOAL: light all * beacons, build both stairs, stand on E (D2), press next before the move limit."
    danger = danger_line(model)
    d0 = depth_row(model, 0)
    c01 = stair_connector(model, "stair_01")
    d1 = depth_row(model, 1)
    c12 = stair_connector(model, "stair_12")
    d2 = depth_row(model, 2)
    legend = "@ worker | M seam | * beacon | O lit | E exit | || built :: queued .. waiting"
    status = status_line(model)
    buttons = buttons_line(model)
    Str.join_with([head, hud, hud2, goal, danger, d0, c01, d1, c12, d2, legend, status, buttons], "\n")
}

danger_line : Model -> Str
danger_line = |model| {
    limit = move_limit(model)
    remaining = if limit > model.moves { limit - model.moves } else { 0 }
    if model.outcome == "lost" {
        "DANGER: move limit ${limit.to_str()} reached - expedition lost. Press retry, or undo (marks the run adjusted)."
    } else if model.basalt_available == 0 and (!model.stair_01 or !model.stair_12 or count_marks(model.lights) < beacons(model.stage)) {
        "DANGER: WARNING: basalt empty - mine an M seam, undo, or retry; lost at ${limit.to_str()} moves (${remaining.to_str()} left)."
    } else {
        "DANGER: lost at ${limit.to_str()} moves (${remaining.to_str()} left); over par ${par_for(model.seed, model.stage).to_str()} earns 1 star instead of 2."
    }
}

add_if : List(Str), Bool, Str -> List(Str)
add_if = |list, cond, label| if cond { List.append(list, label) } else { list }

# Declared, state-aware buttons: every label is a verbatim command that does
# something right now (no dead next/mine/undo/endless), so the default-controls
# deck, the text box, and the terminal all drive identical commands.
buttons_line : Model -> Str
buttons_line = |model| {
    labels =
        if model.outcome == "complete" {
            ["endless", "retry"]
        } else if model.outcome == "lost" {
            add_if(["retry"], !List.is_empty(model.undo_stack), "undo")
        } else {
            d = model.worker.depth
            mine_ok = model.stage >= 2 and !marked(model.mined, d) and model.worker.slot == seam_for(model.seed, model.stage, d)
            light_ok = d < beacons(model.stage) and !marked(model.lights, d) and model.worker.slot == beacon_for(model.seed, model.stage, d) and model.basalt_available > 0
            up_ok = (d == 1 and model.stair_01) or (d == 2 and model.stair_12)
            down_ok = (d == 0 and model.stair_01) or (d == 1 and model.stair_12)
            ordered_01 = List.any(model.work_orders, |order| order.stair == "stair_01")
            ordered_12 = List.any(model.work_orders, |order| order.stair == "stair_12")
            step_ok = model.basalt_available > 0 and List.any(model.work_orders, |order| order.ready and !order.completed)
            []
            |> add_if(model.worker.slot > 0, "left")
            |> add_if(model.worker.slot + 1 < width(model.stage), "right")
            |> add_if(up_ok, "up")
            |> add_if(down_ok, "down")
            |> add_if(mine_ok, "mine")
            |> add_if(light_ok, "light")
            |> add_if((!model.stair_01 or !model.stair_12) and model.basalt_available > 0, "build")
            |> add_if(!model.stair_01 and !ordered_01, "stair01")
            |> add_if(!model.stair_12 and !ordered_12, "stair12")
            |> add_if(step_ok, "step")
            |> add_if(cleared(model), "next")
            |> add_if(cleared(model) and model.stage == 12, "endless")
            |> List.append("retry")
            |> add_if(!List.is_empty(model.undo_stack), "undo")
            |> List.append("help")
        }
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"
}

status_line : Model -> Str
status_line = |model|
    if model.outcome == "lost" {
        "LOSE: expedition lost at the move limit - Score ${campaign_score(model).to_str()}, Grade F. Press retry to replay this district (setup kept), or undo."
    } else if model.outcome == "complete" {
        "WIN! Borough complete - Score ${campaign_score(model).to_str()}, Grade ${grade(model)}. Press endless for 13+, retry for a rematch (same seed)."
    } else if model.outcome == "endless-locked" {
        "Endless is locked: clear district 12 first, then press endless."
    } else if model.outcome == "already-built" {
        "Already built: that stair is standing; move down in any column."
    } else if model.outcome == "already-queued" {
        "Already queued: press step to build it (1 basalt), or build for the next stair."
    } else if model.outcome == "nothing-to-undo" {
        "Nothing to undo yet: make a move first."
    } else if model.outcome == "no-order" {
        "No such work order: queue stair01 or stair12 first."
    } else if model.outcome == "stayed" {
        "Stayed put: pick a neighbouring room or a button below."
    } else if cleared(model) and model.stage == 12 and !model.endless {
        "FINAL EXIT! Press next to finish the borough and bank the win."
    } else if cleared(model) {
        "STAGE CLEAR! Press next for stage ${(model.stage + 1).to_str()} (+${earned(model).to_str()} stars)."
    } else if model.basalt_available == 0 and (!model.stair_01 or !model.stair_12 or count_marks(model.lights) < beacons(model.stage)) {
        "WARNING: basalt empty - mine an M seam, undo, or retry this stage."
    } else if model.outcome == "locked" {
        "Locked: light every beacon and stand on E (D2), then press next."
    } else if model.outcome == "no-mine" {
        "No seam here: stand on an unmined M, then press mine (+2 basalt)."
    } else if model.outcome == "no-beacon" {
        "No beacon here: stand on an unlit *, then press light (1 basalt)."
    } else if model.outcome == "unaffordable" {
        "Not enough basalt: mine an M seam first (+2 basalt)."
    } else if model.outcome == "isolated-room" {
        "No stair there: press build, then move down in the same column."
    } else if model.outcome == "blocked" or model.outcome == "unknown-room" {
        "Blocked: that way is a wall or the edge of the district."
    } else if model.outcome == "stepped-idle" {
        "Nothing queued: press build (or stair01/stair12, then step)."
    } else if model.outcome == "refused" {
        "Unknown command: use the buttons below or type help."
    } else if model.outcome == "help" {
        "Help: build stairs, mine M, light *, reach E on D2, press next."
    } else if model.moves > par_for(model.seed, model.stage) {
        "Over par: clearing now earns 1 star instead of 2. Keep going!"
    } else if model.stage == 1 {
        "Next: press build twice, go down to E on D2, then press next."
    } else {
        "Next: mine M (+2), light * (1), build stairs, reach E, press next."
    }

depth_row : Model, U64 -> Str
depth_row = |model, d| {
    w = width(model.stage)
    rooms = List.map(range_u64(0, w), |s| "[${room_glyph(model, d, s)}]")
    "D${d.to_str()}: ${Str.join_with(rooms, "-")}"
}

room_glyph : Model, U64, U64 -> Str
room_glyph = |model, d, s|
    if model.worker.depth == d and model.worker.slot == s {
        "@"
    } else if d == 2 and s == exit_slot(model.stage) {
        "E"
    } else if d < beacons(model.stage) and s == beacon_for(model.seed, model.stage, d) {
        if marked(model.lights, d) { "O" } else { "*" }
    } else if model.stage >= 2 and !marked(model.mined, d) and s == seam_for(model.seed, model.stage, d) {
        "M"
    } else {
        "."
    }

stair_connector : Model, Str -> Str
stair_connector = |model, stair| {
    st = stair_status(model, stair)
    sym = if st == "built" { "||" } else if st == "queued" { "::" } else if st == "waiting" { ".." } else { "  " }
    w = width(model.stage)
    cols = List.map(range_u64(0, w), |_| " ${sym} ")
    "    ${Str.join_with(cols, "")}(${stair}:${st})"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Canonical app_result & RunGraph ------------------------------

sites : Model, Bool -> Str
sites = |model, show_mines|
    Str.join_with(List.map([0, 1, 2], |d|
        if show_mines {
            if model.stage == 1 or marked(model.mined, d) { "-1" } else { seam_for(model.seed, model.stage, d).to_str() }
        } else if d >= beacons(model.stage) or marked(model.lights, d) {
            "-1"
        } else {
            beacon_for(model.seed, model.stage, d).to_str()
        }
    ), ",")

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    vals = [
        model.seed,
        model.stage,
        model.stars,
        model.moves,
        model.mined,
        model.lights,
        model.worker.depth,
        model.worker.slot,
        model.basalt_available,
        model.basalt_spent,
        model.clock,
    ]
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(vals))
}

# Live score: stars/stage banked so far, plus in-stage progress (25 per lit
# beacon, 10 per built stair). Descending always nets positive (see tests).
campaign_score : Model -> U64
campaign_score = |model|
    model.stars * 100 + (model.stage - 1) * 50 + count_marks(model.lights) * 25
        + (if model.stair_01 { 10 } else { 0 }) + (if model.stair_12 { 10 } else { 0 })

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "basalt-s${model.seed.to_str()}-st${model.stage.to_str()}"
    if model.outcome == "complete" and !model.adjusted {
        match RunGraph.plan_leaderboard_entry({
            app_id: "basalt-borough",
            run_id: run_id,
            player_id: "expedition",
            cohort: if model.endless { "endless" } else { "campaign" },
            score: campaign_score(model),
            metric: "expedition_score",
            provenance: "self_reported",
            next_tick_assisted: Bool.False,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "basalt-borough",
            build_sha256: "basalt-borough-v2",
            seed: model.seed,
            cohort: if model.endless { "endless" } else { "campaign" },
            offline: Bool.True,
            started_at: model.clock,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |model| {
    stage = model.stage
    clear = if cleared(model) { "true" } else { "false" }
    mines = sites(model, Bool.True)
    locations = sites(model, Bool.False)
    link_01 = stair_status(model, "stair_01")
    link_12 = stair_status(model, "stair_12")
    sc = campaign_score(model)
    res_outcome = if model.outcome == "complete" { "complete" } else if model.outcome == "lost" { "lost" } else { "in_progress" }
    eligible = if !model.adjusted { "true" } else { "false" }
    endless_s = if model.endless { "true" } else { "false" }
    adj_s = if model.adjusted { "true" } else { "false" }
    milestone = if cleared(model) or model.outcome == "descended" or model.outcome == "complete" { "true" } else { "false" }
    gp = encode_str(graph_proposal_json(model))
    summary = encode_str("Basalt Borough stage ${stage.to_str()} (${model.stars.to_str()} stars, score ${sc.to_str()})")
    "{\"stage\":${stage.to_str()},\"width\":${width(stage).to_str()},\"exit\":${exit_slot(stage).to_str()},\"beacons\":${beacons(stage).to_str()},\"lit\":${count_marks(model.lights).to_str()},\"moves\":${model.moves.to_str()},\"par\":${par_for(model.seed, stage).to_str()},\"move_limit\":${move_limit(model).to_str()},\"grade\":\"${grade(model)}\",\"stars\":${model.stars.to_str()},\"clear\":${clear},\"mines\":[${mines}],\"targets\":[${locations}],\"worker\":{\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()}},\"outcome\":\"${model.outcome}\",\"clock\":${model.clock.to_str()},\"basalt_available\":${model.basalt_available.to_str()},\"basalt_spent\":${model.basalt_spent.to_str()},\"stair_01\":\"${link_01}\",\"stair_12\":\"${link_12}\",\"run_schema\":\"id.run/v1\",\"seed\":${model.seed.to_str()},\"endless\":${endless_s},\"adjusted\":${adj_s},\"persistence_hint\":\"auto_saved\",\"autosave_milestone\":${milestone},\"state_hash\":\"${state_hash_hex(model)}\",\"graph_proposal\":${gp},\"app_result\":{\"app_id\":\"basalt-borough\",\"result_kind\":\"completion\",\"players\":[\"expedition\"],\"score\":${sc.to_str()},\"outcome\":\"${res_outcome}\",\"leaderboard_eligible\":${eligible},\"summary\":${summary}}}"
}

encode_str : Str -> Str
encode_str = |s|
    match RocJson.encode(RocJson.String(s)) {
        Ok(text) => text
        Err(_) => "\"\""
    }

stair_status : Model, Str -> Str
stair_status = |model, stair|
    if stair_is_built(model, stair) {
        "built"
    } else if List.any(model.work_orders, |order| order.stair == stair and order.ready and !order.completed) {
        "queued"
    } else if List.any(model.work_orders, |order| order.stair == stair and !order.completed) {
        "waiting"
    } else {
        "closed"
    }

wants : Model -> Str
wants = |_model| "{}"

# --- Snapshot / Restore (v2 anti-tamper + legacy v1 accepted) --------------

snapshot_v1_body : Model -> Str
snapshot_v1_body = |model| {
    orders = Str.join_with(List.map(model.work_orders, |order| {
        status = if order.completed { "built" } else if order.ready { "queued" } else { "waiting" }
        "{\"stair\":\"${order.stair}\",\"priority\":${order.priority.to_str()},\"status\":\"${status}\"}"
    }), ",")
    "{\"version\":1,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()},\"moves\":${model.moves.to_str()},\"mined\":${model.mined.to_str()},\"lights\":${model.lights.to_str()},\"clock\":${model.clock.to_str()},\"outcome\":\"${model.outcome}\",\"orders\":[${orders}]}"
}

snapshot : Model -> Str
snapshot = |model| {
    orders = Str.join_with(List.map(model.work_orders, |order| {
        status = if order.completed { "built" } else if order.ready { "queued" } else { "waiting" }
        "{\"stair\":\"${order.stair}\",\"priority\":${order.priority.to_str()},\"status\":\"${status}\"}"
    }), ",")
    endless_s = if model.endless { "true" } else { "false" }
    adj_s = if model.adjusted { "true" } else { "false" }
    "{\"version\":2,\"seed\":${model.seed.to_str()},\"endless\":${endless_s},\"adjusted\":${adj_s},\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()},\"moves\":${model.moves.to_str()},\"mined\":${model.mined.to_str()},\"lights\":${model.lights.to_str()},\"clock\":${model.clock.to_str()},\"outcome\":\"${model.outcome}\",\"orders\":[${orders}]}"
}

restore_order : Model, RocJson -> Model
restore_order = |model, doc| {
    status = RocJson.get_string_or(doc, "status", "")
    built = status == "built"
    stair = RocJson.get_string_or(doc, "stair", "")
    order = {
        id: model.next_order_id,
        stair: stair,
        priority: u64_field(doc, "priority"),
        ready: status == "queued",
        completed: built,
    }
    if (stair != "stair_01" and stair != "stair_12") or List.any(model.work_orders, |item| item.stair == stair) {
        model
    } else {
        {
            ..model,
            work_orders: List.append(model.work_orders, order),
            next_order_id: model.next_order_id + 1,
            stair_01: model.stair_01 or (built and stair == "stair_01"),
            stair_12: model.stair_12 or (built and stair == "stair_12"),
            basalt_spent: if built { model.basalt_spent + 1 } else { model.basalt_spent },
        }
    }
}

known_outcome : Str -> Bool
known_outcome = |text|
    List.any([
        "ready", "retry", "refused", "stayed", "moved", "blocked", "unknown-room", "isolated-room",
        "order-queued", "order-ready", "stepped-idle", "unaffordable", "stair-already-built",
        "built-stair", "harvested", "lit", "no-mine", "no-beacon", "locked", "descended", "complete",
        "undone", "endless-enabled", "help", "lost", "endless-locked",
        "already-built", "already-queued", "nothing-to-undo", "no-order",
    ], |item| item == text)

restore : Str -> Model
restore = |text| {
    byte_len = Str.count_utf8_bytes(text)
    if byte_len > 2048 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) => {
                ver = u64_field(doc, "version")
                if ver == 1 and byte_len <= 512 {
                    stage = u64_field(doc, "stage")
                    stars = u64_field(doc, "stars")
                    done = RocJson.get_string_or(doc, "outcome", "") == "complete"
                    min_stars = if done or stage == 0 { stage } else { stage - 1 }
                    max_stars = if done or stage == 0 { 2 * stage } else { 2 * (stage - 1) }
                    if stage < 1 or stage > 12 or stars < min_stars or stars > max_stars {
                        initial
                    } else {
                        candidate = rebuild(start(stage, stars), doc)
                        if snapshot_v1_body(candidate) == text { candidate } else { initial }
                    }
                } else if ver == 2 {
                    seed = u64_field_or(doc, "seed", 0)
                    endless = RocJson.get_bool_or(doc, "endless", Bool.False)
                    adjusted = RocJson.get_bool_or(doc, "adjusted", Bool.False)
                    stage = u64_field(doc, "stage")
                    stars = u64_field(doc, "stars")
                    max_stage = if endless { 999 } else { 12 }
                    done = RocJson.get_string_or(doc, "outcome", "") == "complete"
                    min_stars = if done or stage == 0 { stage } else { stage - 1 }
                    max_stars = if done or stage == 0 { 2 * stage } else { 2 * (stage - 1) }
                    if stage < 1 or stage > max_stage or stars < min_stars or stars > max_stars {
                        initial
                    } else {
                        candidate = rebuild(start_with(stage, stars, seed, endless, adjusted), doc)
                        if snapshot(candidate) == text { candidate } else { initial }
                    }
                } else {
                    initial
                }
            }
        }
    }
}

rebuild : Model, RocJson -> Model
rebuild = |base, doc| {
    model = match RocJson.get_or_null(doc, "orders") {
        RocJson.Array(entries) => List.fold(entries, base, restore_order)
        _ => base
    }
    mined = u64_field(doc, "mined")
    lights = u64_field(doc, "lights")
    moves = u64_field(doc, "moves")
    clock = u64_field(doc, "clock")
    depth = u64_field(doc, "depth")
    slot = u64_field(doc, "slot")
    outcome = RocJson.get_string_or(doc, "outcome", "")
    supply = model.basalt_initial + 2 * count_marks(mined)
    spent = model.basalt_spent + count_marks(lights)
    inaccessible = List.any([0, 1, 2], |d| {
        visited = depth == d or marked(mined, d) or marked(lights, d)
        visited and ((d > 0 and !model.stair_01) or (d > 1 and !model.stair_12))
    })
    if mined > 7 or lights > 7 or (model.stage == 1 and mined != 0)
        or List.any([0, 1, 2], |d| marked(lights, d) and d >= beacons(model.stage))
        or depth > 2 or slot >= width(model.stage) or inaccessible or spent > supply
        or moves > 1000000000 or clock > moves or clock < model.basalt_spent or !known_outcome(outcome)
        or (outcome == "complete" and !(model.stage == 12 and depth == 2 and slot == exit_slot(model.stage) and count_marks(lights) == beacons(model.stage) and model.stair_01 and model.stair_12 and !model.endless))
        or (outcome == "lost" and (moves < move_limit_for(model.seed, model.stage) or (depth == 2 and slot == exit_slot(model.stage) and count_marks(lights) == beacons(model.stage)))) {
        initial
    } else {
        {
            ..model,
            worker: { depth: depth, slot: slot },
            mined: mined,
            lights: lights,
            moves: moves,
            clock: clock,
            outcome: outcome,
            basalt_initial: supply,
            basalt_available: supply - spent,
            basalt_spent: spent,
        }
    }
}

# --- Helpers ---------------------------------------------------------------

range_u64 : U64, U64 -> List(U64)
range_u64 = |start_i, stop_i| range_go(start_i, stop_i, [])

range_go : U64, U64, List(U64) -> List(U64)
range_go = |cur, stop_i, acc|
    if cur >= stop_i { acc } else { range_go(cur + 1, stop_i, List.append(acc, cur)) }

u64_field : RocJson, Str -> U64
u64_field = |value, key| u64_field_or(value, key, 255)

u64_field_or : RocJson, Str, U64 -> U64
u64_field_or = |value, key, fallback|
    match RocJson.as_number(RocJson.get_or_null(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(number) => number
                Err(_) => fallback
            }
        Err(_) => fallback
    }

# --- tests -----------------------------------------------------------------

isolated_move = update(initial, 1, "{\"kind\":\"Move\",\"depth\":1,\"slot\":0}")
expect isolated_move.outcome == "isolated-room" and isolated_move.worker == initial.worker

corridor_move = update(initial, 1, "{\"kind\":\"Move\",\"depth\":0,\"slot\":1}")
expect corridor_move.outcome == "moved" and corridor_move.worker.slot == 1

open_stair = { ..initial, stair_01: Bool.True }
connected_move = update(open_stair, 1, "{\"kind\":\"Move\",\"depth\":1,\"slot\":0}")
expect connected_move.outcome == "moved" and connected_move.worker.depth == 1

order_tie_12 = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_12\",\"priority\":4,\"ready\":true}")
order_tie_01 = update(order_tie_12, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":4,\"ready\":true}")
tie_step_1 = update(order_tie_01, 1, "{\"kind\":\"Step\"}")
tie_step_2 = update(tie_step_1, 1, "{\"kind\":\"Step\"}")
expect order_tie_12.outcome == "order-queued" and order_tie_01.outcome == "order-queued"
expect tie_step_1.stair_12 == Bool.True and tie_step_1.stair_01 == Bool.False and tie_step_1.clock == 1
expect tie_step_1.basalt_available == 1 and tie_step_1.basalt_spent == 1 and tie_step_1.basalt_available + tie_step_1.basalt_spent == tie_step_1.basalt_initial
expect tie_step_2.stair_12 == Bool.True and tie_step_2.stair_01 == Bool.True and tie_step_2.clock == 2
expect tie_step_2.basalt_available == 0 and tie_step_2.basalt_spent == 2 and tie_step_2.basalt_available + tie_step_2.basalt_spent == tie_step_2.basalt_initial

priority_12 = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_12\",\"priority\":9,\"ready\":true}")
priority_01 = update(priority_12, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":2,\"ready\":true}")
priority_step = update(priority_01, 1, "{\"kind\":\"Step\"}")
expect priority_step.stair_01 == Bool.True and priority_step.stair_12 == Bool.False

unready_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":false}")
unready_step = update(unready_order, 1, "{\"kind\":\"Step\"}")
readied_order = update(unready_step, 1, "{\"kind\":\"ReadyOrder\",\"order_id\":0}")
ready_step = update(readied_order, 1, "{\"kind\":\"Step\"}")
expect unready_step.stair_01 == Bool.False and unready_step.basalt_available == 2 and unready_step.basalt_spent == 0 and unready_step.clock == 1
expect ready_step.stair_01 == Bool.True and ready_step.basalt_available + ready_step.basalt_spent == ready_step.basalt_initial

rejected_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_02\",\"priority\":1,\"ready\":true}")
no_basalt = { ..initial, basalt_available: 0, basalt_spent: 2 }
unaffordable_order = update(no_basalt, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":true}")
unaffordable_step = update(unaffordable_order, 1, "{\"kind\":\"Step\"}")
expect rejected_order.outcome == "refused" and List.len(rejected_order.work_orders) == 0
expect rejected_order.stair_01 == Bool.False and rejected_order.stair_12 == Bool.False
expect rejected_order.basalt_available == 2 and rejected_order.basalt_spent == 0
expect unaffordable_step.outcome == "unaffordable" and unaffordable_step.stair_01 == Bool.False
expect unaffordable_step.basalt_available == 0 and unaffordable_step.basalt_spent == 2 and unaffordable_step.basalt_available + unaffordable_step.basalt_spent == unaffordable_step.basalt_initial

expect List.all([0, 1, 2, 9, 255], |priority| {
    List.all([Bool.False, Bool.True], |is_ready| {
        first = {
            ..initial,
            work_orders: [
                { id: 0, stair: "stair_12", priority: priority, ready: is_ready, completed: Bool.False },
                { id: 1, stair: "stair_01", priority: 2, ready: Bool.True, completed: Bool.False },
            ],
            next_order_id: 2,
        }
        final = List.fold([0, 1, 2, 3], { state: first, valid: Bool.True }, |acc, _index| {
            next = manual_step(acc.state)
            {
                state: next,
                valid: acc.valid
                    and next.basalt_available + next.basalt_spent == initial.basalt_initial
                    and next.basalt_spent >= acc.state.basalt_spent
                    and next.basalt_spent <= acc.state.basalt_spent + 1,
            }
        })
        final.valid
    })
})

tutorial_exit = move_to(move_to(move_to(tie_step_2, { depth: 1, slot: 0 }), { depth: 2, slot: 0 }), { depth: 2, slot: 1 })
district = descend(tutorial_exit)
first_mine = move_to(district, { depth: 0, slot: 1 })
first_haul = harvest(first_mine)
first_beacon = move_to(move_to(first_haul, { depth: 0, slot: 2 }), { depth: 0, slot: 3 })
first_light = light(first_beacon)
expect cleared(tutorial_exit) and district.stage == 2 and district.stars == 2 and district.basalt_available == 1
expect first_haul.basalt_available == 3 and harvest(first_haul).basalt_available == 3
expect first_light.basalt_available == 2 and light(first_light).basalt_available == 2 and descend(first_light).stage == 2

# Snapshot oracle (v2 canonical + v1 legacy accepted + anti-tamper intact)
expect snapshot(restore(snapshot(order_tie_01))) == snapshot(order_tie_01)
expect snapshot(update(restore(snapshot(order_tie_01)), 1, "{\"kind\":\"Step\"}")) == snapshot(tie_step_1)
expect snapshot(restore(snapshot(unready_order))) == snapshot(unready_order)
expect snapshot(restore(snapshot(first_light))) == snapshot(first_light)
expect restore(snapshot({ ..district, worker: { depth: 2, slot: 0 } })) == initial
expect restore(snapshot({ ..district, mined: 8 })) == initial
expect restore(snapshot({ ..district, lights: 2 })) == initial
expect restore(snapshot({ ..district, stars: 99 })) == initial
expect restore(Str.repeat("x", 513)) == initial
expect restore(snapshot_v1_body(first_light)).stage == 2 and restore(snapshot_v1_body(first_light)).lights == 1

# Generated-site oracle for seed == 0 AND seeded variants (seed 7, 42)
expect List.all([0, 7, 42], |s|
    List.all([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], |stage|
        List.all([0, 1, 2], |d|
            seam_for(s, stage, d) < width(stage) and beacon_for(s, stage, d) < width(stage)
                and seam_for(s, stage, d) != beacon_for(s, stage, d)
                and (d != 2 or (exit_slot(stage) != seam_for(s, stage, d) and exit_slot(stage) != beacon_for(s, stage, d)))
        )
    )
)

# Multi-line ASCII map, text commands, undo (marks adjusted), endless & canonical app_result
txt_step = update(update(update(init(0), 1, "stair 01"), 1, "step"), 1, "down")
expect txt_step.worker.depth == 1 and Str.contains(view(txt_step), "D0:") and Str.contains(view(txt_step), "D2:")
undone = update(txt_step, 1, "undo")
expect undone.worker.depth == 0 and undone.adjusted == Bool.True and Str.contains(records(undone), "\"leaderboard_eligible\":false")
expect Str.contains(records(txt_step), "\"result_kind\":\"completion\"")
expect Str.contains(records(txt_step), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(txt_step), "\"run_schema\":\"id.run/v1\"")

# Consistent end-of-district accounting (both orders built, seams 0/1 mined:
# supply 1 + 4 = 5, spent 2 stairs + 3 beacons = 5, clock 2, moves under
# par), so the win snapshot below is a genuine complete state that restore
# accepts -- the earlier fixture had stairs/beacons with no orders or basalt
# spent, i.e. exactly the forged complete restore is meant to reject.
stage12_done = {
    ..start_with(12, 22, 5, Bool.False, Bool.False),
    moves: 20,
    mined: 3,
    lights: 7,
    worker: { depth: 2, slot: exit_slot(12) },
    stair_01: Bool.True,
    stair_12: Bool.True,
    basalt_initial: 5,
    basalt_available: 0,
    basalt_spent: 5,
    work_orders: [
        { id: 0, stair: "stair_01", priority: 1, ready: Bool.False, completed: Bool.True },
        { id: 1, stair: "stair_12", priority: 2, ready: Bool.False, completed: Bool.True },
    ],
    next_order_id: 2,
    clock: 2,
}
stage13 = update(stage12_done, 1, "endless")
expect stage13.stage == 13 and stage13.endless == Bool.True and stage13.outcome == "descended"

# Arcade pass: aliases == canonical, button row + goal + live score in view,
# one-press build, warning/clear/win feedback, button-only stage-1 playthrough.
expect update(initial, 1, ">") == update(initial, 1, "right") and update(initial, 1, "east") == update(initial, 1, "right")
open_both = { ..initial, stair_01: Bool.True, stair_12: Bool.True }
expect update(open_both, 1, "v") == update(open_both, 1, "down") and update(open_both, 1, "south") == update(open_both, 1, "down")
expect update(update(initial, 1, "right"), 1, "<") == update(update(initial, 1, "right"), 1, "left")
expect update(first_mine, 1, "dig") == update(first_mine, 1, "mine") and update(first_beacon, 1, "beacon") == update(first_beacon, 1, "light")
expect update(initial, 1, "stair01") == update(initial, 1, "stair 01") and update(tutorial_exit, 1, "exit") == update(tutorial_exit, 1, "next")
expect update(txt_step, 1, "back") == update(txt_step, 1, "undo") and update(txt_step, 1, "restart") == update(txt_step, 1, "retry")
build_1 = update(initial, 1, "build")
build_2 = update(build_1, 1, "Build")
expect build_1.stair_01 == Bool.True and build_1.basalt_available == 1 and build_1.moves == 1 and build_1.outcome == "built-stair"
expect build_2.stair_12 == Bool.True and build_2.basalt_available == 0 and build_2.moves == 2
expect snapshot(restore(snapshot(build_2))) == snapshot(build_2)
# Second pass: declared state-aware Buttons row (labels are verbatim commands,
# no dead next/mine/light/undo/endless at the start), GOAL + DANGER lines.
expect Str.contains(view(initial), "Buttons: [right] [build] [stair01] [stair12] [retry] [help]")
expect !Str.contains(view(initial), "[next]") and !Str.contains(view(initial), "[mine]") and !Str.contains(view(initial), "[undo]") and !Str.contains(view(initial), "[endless]")
expect Str.contains(view(initial), "GOAL:") and Str.contains(view(initial), "DANGER: lost at 14 moves") and Str.contains(view(initial), "Score 0") and Str.contains(view(initial), "Beacons 0/0")
expect campaign_score(build_1) == 10 and campaign_score(first_light) > campaign_score(district)
expect Str.contains(view({ ..district, basalt_available: 0 }), "WARNING: basalt empty")
expect Str.contains(view({ ..initial, moves: 99 }), "Over par")
expect Str.contains(view(tutorial_exit), "STAGE CLEAR!") and Str.contains(view(tutorial_exit), "Press next")
button_run = update(update(update(update(update(update(init(0), 1, "build"), 1, "build"), 1, "down"), 1, "down"), 1, "right"), 1, "next")
expect button_run.stage == 2 and button_run.stars == 2 and button_run.outcome == "descended"
win_run = update(stage12_done, 1, "next")
# Final-district stars now bank on the win (22 + 2 = 24, Grade S); the old
# Score 2845 expectation was stale because district 12 never paid its stars.
expect win_run.outcome == "complete" and win_run.stars == 24 and grade(win_run) == "S" and Str.contains(view(win_run), "WIN!") and Str.contains(view(win_run), "Score 3045")
expect restore(snapshot(update(initial, 1, "help"))).outcome == "help" and Str.contains(view(update(initial, 1, "?")), "Help:")

# Second pass: case/bracket/alias canonicalisation drives the identical tape;
# junk and empty input are refused with a notice, never decomposed into keys.
expect update(initial, 1, "BUILD") == build_1 and update(initial, 1, "[Build build]") == build_1 and update(initial, 1, "[build]") == build_1
expect update(initial, 1, "  RiGhT ") == update(initial, 1, "right") and update(initial, 1, "NORTH") == update(initial, 1, "up")
expect update(open_both, 1, "[v down]") == update(open_both, 1, "down") and update(initial, 1, "STAIR 01") == update(initial, 1, "stair01")
expect update(initial, 1, "right right").outcome == "refused" and update(initial, 1, "right right").worker == initial.worker
expect update(initial, 1, "").outcome == "refused" and Str.contains(view(update(initial, 1, "frobnicate")), "Unknown command")
expect update(initial, 1, "{\"kind\":\"STEP\"}").outcome == update(initial, 1, "{\"kind\":\"Step\"}").outcome
expect update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"STAIR_01\",\"priority\":1,\"ready\":true}").outcome == "order-queued"

# Every rejection carries a feedback notice in the view.
expect Str.contains(view(update(initial, 1, "mine")), "No seam here") and Str.contains(view(update(initial, 1, "light")), "No beacon here")
expect Str.contains(view(update(initial, 1, "next")), "Locked:") and Str.contains(view(update(initial, 1, "undo")), "Nothing to undo")
expect update(build_2, 1, "build").outcome == "already-built" and Str.contains(view(update(build_2, 1, "build")), "Already built")
expect update(update(initial, 1, "stair01"), 1, "stair01").outcome == "already-queued"
expect update(initial, 1, "endless").outcome == "endless-locked" and update(initial, 1, "endless").seed == 0 and update(initial, 1, "endless").stage == 1
expect Str.contains(view(update(initial, 1, "endless")), "Endless is locked")

# Lose to completion: 14 tracked moves (2x par 7) without clearing district 1.
lose_cmds = ["right", "left", "right", "left", "right", "left", "right", "left", "right", "left", "right", "left", "right", "left"]
lose_run = List.fold(lose_cmds, init(7), |state, cmd| update(state, 1, cmd))
expect lose_run.outcome == "lost" and lose_run.moves == 14 and grade(lose_run) == "F"
expect Str.contains(view(lose_run), "LOSE:") and Str.contains(view(lose_run), "Buttons: [retry] [undo]")
expect update(lose_run, 1, "right") == lose_run and update(lose_run, 1, "help") == lose_run and update(lose_run, 1, "endless") == lose_run and Str.contains(records(lose_run), "\"outcome\":\"lost\"")
lose_retry = update(lose_run, 1, "retry")
expect lose_retry.stage == 1 and lose_retry.seed == 7 and lose_retry.moves == 0 and lose_retry.outcome == "retry"
expect update(lose_run, 1, "undo").moves == 13 and update(lose_run, 1, "undo").adjusted == Bool.True
expect snapshot(restore(snapshot(lose_run))) == snapshot(lose_run)
expect restore(snapshot({ ..initial, outcome: "complete" })) == initial
expect restore(snapshot({ ..initial, outcome: "lost" })) == initial

# Win farming guards: next after the win banks nothing twice, endless from the
# win does not re-bank, and retry after the win is a same-seed rematch.
expect update(win_run, 1, "next") == win_run and update(win_run, 1, "right") == win_run
win_endless = update(win_run, 1, "endless")
expect win_endless.stage == 13 and win_endless.stars == 24 and win_endless.endless == Bool.True
win_rematch = update(win_run, 1, "retry")
expect win_rematch.stage == 1 and win_rematch.stars == 0 and win_rematch.seed == 5
expect Str.contains(view(win_run), "Buttons: [endless] [retry]")
expect snapshot(restore(snapshot(win_run))) == snapshot(win_run)
expect update(update(init(42), 1, "build"), 1, "retry").seed == 42

# Win to completion: a full seed-0 campaign through all 12 districts,
# every district at or under par (2 stars each), ending in the banked win.
# (District 10's tape mines the slot-5 seam and lights the slot-0 beacons;
# an earlier tape overshot both, ran out of basalt with no stair built, and
# never left district 10, so districts 11/12's commands played out there.)
campaign_cmds = [
    "right", "build", "down", "build", "down", "next", "right", "mine", "right", "right", "light", "build",
    "down", "build", "down", "next", "right", "build", "down", "mine", "up", "light", "left", "down",
    "build", "down", "next", "right", "light", "right", "right", "mine", "left", "build", "down", "light",
    "right", "right", "mine", "right", "build", "down", "next", "right", "mine", "right", "right", "right",
    "right", "right", "light", "left", "left", "left", "left", "build", "down", "mine", "left", "left",
    "light", "build", "down", "next", "right", "light", "right", "right", "mine", "left", "build", "down",
    "light", "right", "right", "mine", "right", "right", "right", "build", "down", "next", "right", "light",
    "right", "mine", "right", "build", "down", "light", "right", "mine", "right", "right", "right", "build",
    "down", "light", "left", "left", "left", "left", "left", "left", "left", "next", "right", "mine",
    "left", "build", "down", "build", "down", "light", "right", "mine", "right", "right", "up", "up",
    "light", "right", "right", "right", "down", "light", "right", "down", "next", "right", "light", "right",
    "right", "right", "right", "right", "mine", "left", "left", "build", "down", "mine", "right", "right",
    "right", "light", "build", "down", "light", "left", "left", "left", "left", "left", "left", "left",
    "next", "right", "light", "right", "right", "right", "right", "mine", "left", "build", "down", "mine",
    "left", "left", "left", "left", "light", "build", "down", "light", "right", "right", "right", "right",
    "right", "right", "right", "next", "right", "light", "right", "right", "right", "mine", "build", "down",
    "mine", "right", "right", "right", "build", "down", "light", "left", "left", "left", "left", "left",
    "left", "up", "light", "left", "down", "next", "right", "light", "right", "right", "mine", "right",
    "build", "down", "mine", "left", "left", "light", "left", "left", "build", "down", "light", "right",
    "right", "right", "right", "right", "right", "right", "next",
]
campaign_win = List.fold(campaign_cmds, init(0), |state, cmd| update(state, 1, cmd))
expect campaign_win.outcome == "complete" and campaign_win.stage == 12 and campaign_win.stars == 24
expect grade(campaign_win) == "S" and campaign_score(campaign_win) == 3045 and Str.contains(view(campaign_win), "WIN!")
# A genuinely played win also survives snapshot/restore (forged ones do not).
expect snapshot(restore(snapshot(campaign_win))) == snapshot(campaign_win)
