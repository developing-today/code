import lib.RocJson

# Loom Loop is a pure puzzle over three crossings between four strands.
# Each crossing names a different pair (A/B, A/C, B/C), so no pair of
# strands crosses twice. The authored level asks for over, under, over.
# Its event log is deterministic and every edit can be undone.

Model : { loom : Str, cursor : U64, history : List(Str) }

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

target : Str
target = "OUO"

pair_names : List(Str)
pair_names = ["A/B", "A/C", "B/C"]

init : U64 -> Model
init = |_seed| { loom: "???", cursor: 0, history: [] }

update : Model, U64, Str -> Model
update = |model, _pid, event| {
    pointer = click_row(event)
    if pointer < 3 {
        rotate(model, pointer)
    } else if event == "reset" or event == "RESET" or event == "r" or event == "R" {
        init(0)
    } else if event == "undo" or event == "UNDO" or event == "u" or event == "U" {
        undo(model)
    } else if event == "left" or event == "a" {
        { ..model, cursor: if model.cursor == 0 { 2 } else { model.cursor - 1 } }
    } else if event == "right" or event == "d" {
        { ..model, cursor: (model.cursor + 1) % 3 }
    } else if event == "flip" or event == "enter" or event == "space" {
        rotate(model, model.cursor)
    } else if event == "tap:0" {
        rotate(model, 0)
    } else if event == "tap:1" {
        rotate(model, 1)
    } else if event == "tap:2" {
        rotate(model, 2)
    } else {
        model
    }
}

rotate : Model, U64 -> Model
rotate = |model, index| {
    if index >= 3 {
        model
    } else {
        bytes = Str.to_utf8(model.loom)
        current = byte_at(bytes, index)
        next = if current == unknown_byte { over_byte } else if current == over_byte { under_byte } else { unknown_byte }
        match List.set(bytes, index, next) {
            Ok(changed) =>
                match Str.from_utf8(changed) {
                    Ok(loom) => {
                        history = List.append(model.history, model.loom)
                        bounded_history = if List.len(history) > 64 { List.drop_first(history, 1) } else { history }
                        { loom, cursor: index, history: bounded_history }
                    }
                    Err(_) => model
                }
            Err(_) => model
        }
    }
}

undo : Model -> Model
undo = |model|
    match List.last(model.history) {
        Ok(previous) => {
            { ..model, loom: previous, history: List.drop_last(model.history, 1) }
        }
        Err(_) => model
    }

view : Model -> Str
view = |model| {
    first = mark_name(byte_at(Str.to_utf8(model.loom), 0))
    second = mark_name(byte_at(Str.to_utf8(model.loom), 1))
    third = mark_name(byte_at(Str.to_utf8(model.loom), 2))
    status = if model.loom == target { "Solved: A/B over, A/C under, B/C over." } else { "Goal: A/B over, A/C under, B/C over." }
    "[0] A/B: ${first}\n[1] A/C: ${second}\n[2] B/C: ${third}\nLoom Loop — selected crossing ${model.cursor.to_str()}\n${status}\nControls: A/Left, D/Right, Enter/Space to weave, U to undo, R to reset."
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| "LL1:${model.loom}"

restore : Str -> Model
restore = |saved| {
    bytes = Str.to_utf8(saved)
    if List.len(bytes) == 7 and byte_at(bytes, 0) == 76 and byte_at(bytes, 1) == 76 and byte_at(bytes, 2) == 49 and byte_at(bytes, 3) == 58 and valid_loom(bytes) {
        match Str.from_utf8(List.drop_first(bytes, 4)) {
            Ok(loom) => { loom, cursor: 0, history: [] }
            Err(_) => init(0)
        }
    } else {
        init(0)
    }
}

valid_loom : List(U8) -> Bool
valid_loom = |bytes|
    (byte_at(bytes, 4) == unknown_byte or byte_at(bytes, 4) == over_byte or byte_at(bytes, 4) == under_byte)
    and (byte_at(bytes, 5) == unknown_byte or byte_at(bytes, 5) == over_byte or byte_at(bytes, 5) == under_byte)
    and (byte_at(bytes, 6) == unknown_byte or byte_at(bytes, 6) == over_byte or byte_at(bytes, 6) == under_byte)

click_row : Str -> U64
click_row = |event| match RocJson.decode(event) {
    Ok(doc) => {
        is_click = string_field(doc, "type") == "pointer"
            and string_field(doc, "event") == "release"
            and string_field(doc, "button") == "primary"
            and bool_field(doc, "is_click")
        row = u64_field(doc, "y")
        column = u64_field(doc, "x")
        if is_click and row < 3 and column < 28 { row } else { 255 }
    }
    Err(_) => 255
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field : RocJson, Str -> Str
string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

bool_field : RocJson, Str -> Bool
bool_field = |value, key| match RocJson.as_bool(field(value, key)) {
    Ok(flag) => flag
    Err(_) => Bool.False
}

u64_field : RocJson, Str -> U64
u64_field = |value, key| match RocJson.as_number(field(value, key)) {
    Ok(text) =>
        match U64.from_str(text) {
            Ok(number) => number
            Err(_) => 255
        }
    Err(_) => 255
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("loom-loop") },
        { key: "save_version", value: RocJson.Number("1") },
        { key: "loom", value: RocJson.String(model.loom) },
        { key: "solved", value: RocJson.Bool(model.loom == target) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("loom-loop") },
                { key: "result_kind", value: RocJson.String("puzzle") },
                { key: "players", value: RocJson.Array([]) },
                { key: "outcome", value: RocJson.String(if model.loom == target { "solved" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String(if model.loom == target { "Solved the authored weave." } else { "Puzzle in progress." }) },
            ]),
        },
    ])
)

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "loom-loop attempted to encode an invalid result"
}

mark_name : U8 -> Str
mark_name = |value| if value == over_byte { "OVER" } else if value == under_byte { "UNDER" } else { "OPEN" }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(value) => value
    Err(_) => 0
}

unknown_byte : U8
unknown_byte = 63

over_byte : U8
over_byte = 79

under_byte : U8
under_byte = 85

# Oracle: the authored target is a legal assignment because all three
# crossing pair labels are distinct. The transition sequence below is the
# golden solution; the state equality decides whether the game is solved.
expect List.len(pair_names) == 3 and pair_names == ["A/B", "A/C", "B/C"]
expect init(0).loom == "???"
expect update(init(0), 1, "tap:0").loom == "O??"
expect update(update(init(0), 1, "tap:0"), 1, "undo").loom == "???"
expect update(init(0), 1, click_release("0", "1")).loom == "?O?"
expect update(init(0), 1, click_release("0", "3")).loom == "???"

solution : Model
solution = List.fold(["tap:0", "tap:1", "flip", "tap:2"], init(0), |model, event| update(model, 1, event))

expect solution.loom == target
expect restore(snapshot(solution)) == { loom: target, cursor: 0, history: [] }
expect restore("LL1:bad") == init(0)
expect update(solution, 1, "reset") == init(0)
expect Str.contains(records(solution), "\"solved\":true")
expect Str.contains(view(solution), "Solved:")

click_release = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
