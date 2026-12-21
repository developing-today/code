import lib.RocJson
import lib.Screen

# Colony hauling simulation on a 4x2 board.
#
# Worker starts at [1,1], stockpile at [0,1], ore veins at [2,1] and [3,1].
# Pack capacity is 1; delivery goal is 2. Duplicate event IDs return
# "already-folded" idempotently and survive snapshot/restore checkpoints.

Pos : { x : U64, y : U64 }

Model : {
    worker : Pos,
    ore_cells : List(Pos),
    pack_ore : U64,
    stored_ore : U64,
    phase : Str,
    outcome : Str,
    folded : List(Str),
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

board_width : U64
board_width = 4

board_height : U64
board_height = 2

stockpile_pos : Pos
stockpile_pos = { x: 0, y: 1 }

pack_capacity : U64
pack_capacity = 1

delivery_goal : U64
delivery_goal = 2

folded_limit : U64
folded_limit = 32

initial : Model
initial = {
    worker: { x: 1, y: 1 },
    ore_cells: [{ x: 2, y: 1 }, { x: 3, y: 1 }],
    pack_ore: 0,
    stored_ore: 0,
    phase: "working",
    outcome: "",
    folded: [],
}

init : U64 -> Model
init = |_seed| initial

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
        Err(_) => { ..model, outcome: "refused" }
        Ok(cmd) => {
            kind = string_field(cmd, "kind")
            if kind == "Reset" {
                initial
            } else {
                event_id = string_field(cmd, "event")
                direction = string_field(cmd, "direction")
                valid_cmd =
                    (kind == "Deposit")
                    or ((kind == "Mine" or kind == "Walk") and is_direction(direction))
                if !valid_cmd {
                    { ..model, outcome: "refused" }
                } else if event_id != "" and List.any(model.folded, |seen| seen == event_id) {
                    { ..model, outcome: "already-folded" }
                } else {
                    next_folded = record_event(model.folded, event_id)
                    stepped =
                        if model.phase == "supplied" {
                            { ..model, outcome: "already-supplied" }
                        } else if kind == "Mine" {
                            mine(model, direction)
                        } else if kind == "Walk" {
                            walk(model, direction)
                        } else {
                            deposit(model)
                        }
                    { ..stepped, folded: next_folded }
                }
            }
        }
    }

record_event : List(Str), Str -> List(Str)
record_event = |folded, event_id|
    if event_id == "" {
        folded
    } else {
        trimmed = if List.len(folded) >= folded_limit { List.drop_first(folded, 1) } else { folded }
        List.append(trimmed, event_id)
    }

mine : Model, Str -> Model
mine = |model, direction|
    match target_of(model.worker, direction) {
        Outside => { ..model, outcome: "empty" }
        Inside(target) =>
            if !has_ore(model.ore_cells, target) {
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

walk : Model, Str -> Model
walk = |model, direction|
    match target_of(model.worker, direction) {
        Outside => { ..model, outcome: "blocked" }
        Inside(target) =>
            if has_ore(model.ore_cells, target) {
                { ..model, outcome: "blocked" }
            } else {
                { ..model, worker: target, outcome: "moved" }
            }
    }

deposit : Model -> Model
deposit = |model|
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

is_direction : Str -> Bool
is_direction = |d| d == "N" or d == "S" or d == "E" or d == "W"

target_of : Pos, Str -> [Inside(Pos), Outside]
target_of = |from, direction|
    if direction == "E" and from.x + 1 < board_width {
        Inside({ x: from.x + 1, y: from.y })
    } else if direction == "W" and from.x > 0 {
        Inside({ x: from.x - 1, y: from.y })
    } else if direction == "S" and from.y + 1 < board_height {
        Inside({ x: from.x, y: from.y + 1 })
    } else if direction == "N" and from.y > 0 {
        Inside({ x: from.x, y: from.y - 1 })
    } else {
        Outside
    }

has_ore : List(Pos), Pos -> Bool
has_ore = |cells, pos| List.any(cells, |c| c == pos)

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    s0 = Screen.put_text(Screen.new(32, 7), 0, 0, "Colony", plain)
    s1 = List.fold([0, 1], s0, |screen, y|
        Screen.put_text(screen, 0, y + 1, row_text(model, y), plain))
    status = "pack=${model.pack_ore.to_str()}/${pack_capacity.to_str()} stored=${model.stored_ore.to_str()}/${delivery_goal.to_str()}"
    s2 = Screen.put_text(s1, 0, 3, status, plain)
    s3 = Screen.put_text(s2, 0, 4, "@ worker * ore S stockpile", plain)
    last = if model.outcome == "" { "-" } else { model.outcome }
    Screen.render_json(Screen.put_text(s3, 0, 5, "${model.phase} ${last}", plain))
}

row_text : Model, U64 -> Str
row_text = |model, y| Str.join_with(List.map([0, 1, 2, 3], |x| glyph(model, { x: x, y: y })), " ")

glyph : Model, Pos -> Str
glyph = |model, pos|
    if pos == model.worker {
        "@"
    } else if has_ore(model.ore_cells, pos) {
        "*"
    } else if pos == stockpile_pos {
        "S"
    } else {
        "."
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "supplied" {
        "Colony supply goal met (${model.stored_ore.to_str()}/${delivery_goal.to_str()} ore stored)"
    } else {
        "Colony working (${model.stored_ore.to_str()}/${delivery_goal.to_str()} ore stored)"
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "worker", value: pos_json(model.worker) },
        { key: "ore_cells", value: RocJson.Array(List.map(model.ore_cells, pos_json)) },
        { key: "pack_ore", value: RocJson.Number(model.pack_ore.to_str()) },
        { key: "stored_ore", value: RocJson.Number(model.stored_ore.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("colony") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("worker")]) },
                { key: "score", value: RocJson.Number(model.stored_ore.to_str()) },
                { key: "outcome", value: RocJson.String(model.phase) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "worker", value: pos_json(model.worker) },
        { key: "ore_cells", value: RocJson.Array(List.map(model.ore_cells, pos_json)) },
        { key: "pack_ore", value: RocJson.Number(model.pack_ore.to_str()) },
        { key: "stored_ore", value: RocJson.Number(model.stored_ore.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "folded", value: RocJson.Array(List.map(model.folded, |id| RocJson.String(id))) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => initial
        Ok(doc) =>
            if number_field(doc, "v") != 1 {
                initial
            } else {
                match RocJson.as_array(field(doc, "worker")) {
                    Err(_) => initial
                    Ok(_) => {
                        w = pos_of(doc, "worker")
                        worker = { x: clamp(w.x, 0, board_width - 1), y: clamp(w.y, 0, board_height - 1) }
                        ores = List.keep_if(
                            List.map(array_field(doc, "ore_cells"), pos_item),
                            |p| p.x < board_width and p.y < board_height and p != worker,
                        )
                        pack = clamp(number_field(doc, "pack_ore"), 0, pack_capacity)
                        stored = clamp(number_field(doc, "stored_ore"), 0, delivery_goal)
                        raw_phase = string_field(doc, "phase")
                        phase = if raw_phase == "supplied" or stored >= delivery_goal { "supplied" } else { "working" }
                        folded = List.take_first(
                            List.keep_if(
                                List.map(array_field(doc, "folded"), |item|
                                    match RocJson.as_string(item) {
                                        Ok(s) => s
                                        Err(_) => ""
                                    }),
                                |s| s != "",
                            ),
                            folded_limit,
                        )
                        {
                            worker: worker,
                            ore_cells: ores,
                            pack_ore: pack,
                            stored_ore: stored,
                            phase: phase,
                            outcome: string_field(doc, "outcome"),
                            folded: folded,
                        }
                    }
                }
            }
    }

# --- helpers ---------------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

pos_json : Pos -> RocJson
pos_json = |p| RocJson.Array([RocJson.Number(p.x.to_str()), RocJson.Number(p.y.to_str())])

pos_of : RocJson, Str -> Pos
pos_of = |doc, key|
    match RocJson.as_array(field(doc, key)) {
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

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "colony attempted to encode an invalid JSON value"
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

number_field = |value, key| number(field(value, key))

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

# A restored checkpoint must remember the *first* deposit even when the
# worker returns carrying ore that could otherwise make the duplicate legal.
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
