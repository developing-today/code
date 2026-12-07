import lib.RocJson
import lib.Screen

# Burrow: Dig-Dug class underground excavation puzzle on a 4x3 board.
#
# Dig clears adjacent soil cells; rock at (3,1) is impassable ("blocked-rock");
# exit at (3,2) unlocks once 3 soil cells have been cleared ("escaped").
# Out-of-bounds moves and malformed inputs return "refused" without mutating state.

Pos : { x : U64, y : U64 }

Model : {
    digger : Pos,
    soil : List(Pos),
    cleared : U64,
    phase : Str,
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

board_width : U64
board_width = 4

board_height : U64
board_height = 3

rock_pos : Pos
rock_pos = { x: 3, y: 1 }

exit_pos : Pos
exit_pos = { x: 3, y: 2 }

required_clears : U64
required_clears = 3

initial : Model
initial = {
    digger: { x: 0, y: 1 },
    soil: [{ x: 1, y: 1 }, { x: 2, y: 1 }, { x: 2, y: 2 }],
    cleared: 0,
    phase: "digging",
    outcome: "",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        command(model, ev)
    }

command : Model, Str -> Model
command = |model, text|
    match RocJson.decode(text) {
        Err(_) => { ..model, outcome: "refused" }
        Ok(cmd) => {
            kind = string_field(cmd, "kind")
            direction = string_field(cmd, "direction")
            if kind == "Dig" {
                dig(model, direction)
            } else if kind == "Walk" {
                walk(model, direction)
            } else if kind == "Reset" {
                initial
            } else {
                { ..model, outcome: "refused" }
            }
        }
    }

dig : Model, Str -> Model
dig = |model, direction|
    if model.phase == "escaped" {
        { ..model, outcome: "refused" }
    } else if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        match target_of(model.digger, direction) {
            Outside => { ..model, outcome: "refused" }
            Inside(target) =>
                if target == rock_pos {
                    { ..model, outcome: "blocked-rock" }
                } else if target == exit_pos {
                    enter_exit(model, target)
                } else if has_soil(model.soil, target) {
                    {
                        ..model,
                        digger: target,
                        soil: List.keep_if(model.soil, |cell| cell != target),
                        cleared: model.cleared + 1,
                        outcome: "cleared",
                    }
                } else {
                    { ..model, outcome: "refused" }
                }
        }
    }

walk : Model, Str -> Model
walk = |model, direction|
    if model.phase == "escaped" {
        { ..model, outcome: "refused" }
    } else if !is_direction(direction) {
        { ..model, outcome: "refused" }
    } else {
        match target_of(model.digger, direction) {
            Outside => { ..model, outcome: "refused" }
            Inside(target) =>
                if target == rock_pos {
                    { ..model, outcome: "blocked-rock" }
                } else if target == exit_pos {
                    enter_exit(model, target)
                } else if has_soil(model.soil, target) {
                    { ..model, outcome: "blocked-soil" }
                } else {
                    { ..model, digger: target, outcome: "moved" }
                }
        }
    }

enter_exit : Model, Pos -> Model
enter_exit = |model, target|
    if model.cleared >= required_clears {
        { ..model, digger: target, phase: "escaped", outcome: "escaped" }
    } else {
        { ..model, outcome: "blocked-exit" }
    }

is_direction : Str -> Bool
is_direction = |direction| direction == "N" or direction == "S" or direction == "E" or direction == "W"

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

has_soil : List(Pos), Pos -> Bool
has_soil = |soil, pos| List.any(soil, |cell| cell == pos)

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    frame = Screen.boxed(Screen.new(36, 9), 0, 0, 36, 9, "burrow")
    grid = List.fold([0, 1, 2], frame, |screen, y|
        Screen.put_text(screen, 2, y + 2, row_text(model, y), plain))
    status = "soil left=${List.len(model.soil).to_str()} cleared=${model.cleared.to_str()}/${required_clears.to_str()}"
    detail = "phase=${model.phase} last=${model.outcome}"
    Screen.render_json(
        Screen.put_text(Screen.put_text(grid, 2, 6, status, plain), 2, 7, detail, plain),
    )
}

row_text : Model, U64 -> Str
row_text = |model, y| Str.join_with(List.map([0, 1, 2, 3], |x| glyph(model, { x: x, y: y })), " ")

glyph : Model, Pos -> Str
glyph = |model, pos|
    if pos == model.digger {
        "A"
    } else if pos == rock_pos {
        "#"
    } else if pos == exit_pos {
        "X"
    } else if has_soil(model.soil, pos) {
        "s"
    } else {
        "."
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "escaped" {
        "Burrow escaped with ${model.cleared.to_str()} soil cells cleared"
    } else {
        "Burrow digging (${model.cleared.to_str()}/${required_clears.to_str()} cleared)"
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "digger", value: pos_json(model.digger) },
        { key: "soil", value: RocJson.Array(List.map(model.soil, pos_json)) },
        { key: "cleared_count", value: RocJson.Number(model.cleared.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("burrow") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("digger")]) },
                { key: "score", value: RocJson.Number(model.cleared.to_str()) },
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
        { key: "digger", value: pos_json(model.digger) },
        { key: "soil", value: RocJson.Array(List.map(model.soil, pos_json)) },
        { key: "cleared_count", value: RocJson.Number(model.cleared.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => initial
        Ok(doc) =>
            match RocJson.as_array(field(doc, "digger")) {
                Err(_) => initial
                Ok(_) => {
                    digger = pos_of(doc, "digger")
                    raw_phase = string_field(doc, "phase")
                    phase = if raw_phase == "escaped" { "escaped" } else { "digging" }
                    {
                        digger: { x: clamp(digger.x, 0, board_width - 1), y: clamp(digger.y, 0, board_height - 1) },
                        soil: List.keep_if(List.map(array_field(doc, "soil"), pos_item), |p| p.x < board_width and p.y < board_height),
                        cleared: clamp(number_field(doc, "cleared_count"), 0, 12),
                        phase: phase,
                        outcome: string_field(doc, "outcome"),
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
        Err(_) => { x: 0, y: 1 }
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
        Err(_) => crash "burrow attempted to encode an invalid JSON value"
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

bur1 = update(init(1), 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d1\"}")
bur2 = update(bur1, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d2\"}")
bur_rock = update(bur2, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d3-rock\"}")
bur3 = update(bur2, 1, "{\"kind\":\"Dig\",\"direction\":\"S\",\"event\":\"d3\"}")
bur4 = update(bur3, 1, "{\"kind\":\"Dig\",\"direction\":\"E\",\"event\":\"d4\"}")

expect bur1.outcome == "cleared" and bur1.cleared == 1
expect bur_rock.outcome == "blocked-rock" and bur_rock.digger == bur2.digger and bur_rock.cleared == bur2.cleared
expect bur4.phase == "escaped" and bur4.outcome == "escaped" and bur4.cleared == 3
expect update(init(1), 1, "{\"kind\":\"Walk\",\"direction\":\"W\"}").outcome == "refused"
expect update(init(1), 1, "not-valid-json").outcome == "refused"
expect restore(snapshot(bur3)) == bur3
expect restore("<<<malformed>>>") == initial
expect Str.contains(records(bur4), "\"result_kind\":\"completion\"")
