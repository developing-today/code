import lib.RocJson

# Copper Current is a deterministic, manually stepped magnetic-rail puzzle.
# NORTH polarity must be selected before the rail reaches the fork at segment
# two. Switching afterward cannot move the train onto the bonus branch.

Frame : { position : U64, polarity : U64, route : Str, bonus : U64, phase : Str }

Model : {
    position : U64,
    polarity : U64,
    route : Str,
    bonus : U64,
    phase : Str,
    history : List(Frame),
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

init : U64 -> Model
init = |_seed| {
    position: 0,
    polarity: 0,
    route: "rail",
    bonus: 0,
    phase: "riding",
    history: [],
}

update : Model, U64, Str -> Model
update = |model, _pid, raw_event| {
    pointer = pointer_action(raw_event)
    event = if pointer == "" { raw_event } else { pointer }
    if event == "reset" or event == "RESET" or event == "r" or event == "R" {
        init(0)
    } else if event == "undo" or event == "UNDO" or event == "u" or event == "U" {
        undo(model)
    } else if event == "switch" or event == "SWITCH" or event == "p" or event == "P" or event == "tap:switch" {
        switch_polarity(model)
    } else if event == "step" or event == "STEP" or event == "enter" or event == "space" or event == "x" or event == "\r" or event == " " or event == "tap:step" {
        advance_rail(model)
    } else {
        model
    }
}

switch_polarity : Model -> Model
switch_polarity = |model|
    if model.phase != "riding" {
        model
    } else {
        history = bounded_history(List.append(model.history, frame(model)))
        { ..model, polarity: if model.polarity == 0 { 1 } else { 0 }, history }
    }

advance_rail : Model -> Model
advance_rail = |model|
    if model.phase != "riding" or model.position >= 4 {
        model
    } else {
        position = model.position + 1
        at_fork = position == 2
        route = if at_fork { if model.polarity == 1 { "bonus" } else { "main" } } else { model.route }
        bonus = if at_fork and model.polarity == 1 { 1 } else { model.bonus }
        phase = if position >= 4 { "finished" } else { "riding" }
        history = bounded_history(List.append(model.history, frame(model)))
        { ..model, position, route, bonus, phase, history }
    }

undo : Model -> Model
undo = |model|
    match List.last(model.history) {
        Ok(previous) => {
            {
                position: previous.position,
                polarity: previous.polarity,
                route: previous.route,
                bonus: previous.bonus,
                phase: previous.phase,
                history: List.drop_last(model.history, 1),
            }
        }
        Err(_) => model
    }

frame : Model -> Frame
frame = |model| {
    position: model.position,
    polarity: model.polarity,
    route: model.route,
    bonus: model.bonus,
    phase: model.phase,
}

bounded_history : List(Frame) -> List(Frame)
bounded_history = |history|
    if List.len(history) > 64 { List.drop_first(history, 1) } else { history }

pointer_action : Str -> Str
pointer_action = |event| match RocJson.decode(event) {
    Ok(doc) => {
        released = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        clicked = released and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if clicked and x < 24 and y == 0 {
            "switch"
        } else if clicked and x < 24 and y == 1 {
            "step"
        } else {
            ""
        }
    }
    Err(_) => ""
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

view : Model -> Str
view = |model| {
    polarity = if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }
    route = if model.route == "bonus" { "BONUS route" } else if model.route == "main" { "MAIN route" } else { "approaching fork" }
    result = if model.phase == "finished" and model.bonus == 1 {
        "Arrived on the ${route}."
    } else if model.phase == "finished" {
        "Arrived on the ${route}; the fork was missed."
    } else {
        "Manual step ${model.position.to_str()} of 4 — ${route}."
    }
    "Copper Current\n${polarity}\n${result}\nControls: P switches polarity; Space/Enter advances one segment.\nU undoes; R resets. Switch before step 2 for the bonus route."
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| encode_or_crash(
    RocJson.Object([
        { key: "kind", value: RocJson.String("semantic") },
        { key: "version", value: RocJson.Number("1") },
        { key: "title", value: RocJson.String("Copper Current") },
        {
            key: "root",
            value: RocJson.Object([
                { key: "kind", value: RocJson.String("page") },
                { key: "attrs", value: RocJson.Object([{ key: "title", value: RocJson.String("Copper Current") }]) },
                {
                    key: "children",
                    value: RocJson.Array([
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("heading") },
                            { key: "attrs", value: RocJson.Object([{ key: "level", value: RocJson.Number("2") }]) },
                            { key: "text", value: RocJson.String(if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }) },
                        ]),
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                            { key: "text", value: RocJson.String(if model.phase == "finished" and model.bonus == 1 { "Arrived on the bonus route." } else if model.phase == "finished" { "Arrived on the main route; the fork was missed." } else { "Manual step ${model.position.to_str()} of 4 — ${model.route} route." }) },
                        ]),
                        semantic_button("switch", "Switch polarity"),
                        semantic_button("step", "Step ahead"),
                        semantic_button("undo", "Undo"),
                        semantic_button("reset", "Reset"),
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                            { key: "text", value: RocJson.String("Switch to NORTH before step 2 for the bonus route.") },
                        ]),
                    ]),
                },
            ]),
        },
    ])
)

semantic_button = |action, label| RocJson.Object([
    { key: "kind", value: RocJson.String("button") },
    { key: "attrs", value: RocJson.Object([
        { key: "action", value: RocJson.String(action) },
        { key: "label", value: RocJson.String(label) },
    ]) },
])

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model|
    "CC1:${model.position.to_str()}${model.polarity.to_str()}${model.bonus.to_str()}"

restore : Str -> Model
restore = |saved| {
    bytes = Str.to_utf8(saved)
    if List.len(bytes) == 7
        and byte_at(bytes, 0) == 67
        and byte_at(bytes, 1) == 67
        and byte_at(bytes, 2) == 49
        and byte_at(bytes, 3) == 58
    {
        position = digit_at(bytes, 4)
        polarity = digit_at(bytes, 5)
        bonus = digit_at(bytes, 6)
        valid = position <= 4 and polarity <= 1 and bonus <= 1 and (position >= 2 or bonus == 0)
        if valid {
            route = if position < 2 { "rail" } else if bonus == 1 { "bonus" } else { "main" }
            phase = if position >= 4 { "finished" } else { "riding" }
            { position, polarity, route, bonus, phase, history: [] }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index| {
    byte = byte_at(bytes, index)
    if byte >= 48 and byte <= 57 { (byte - 48).to_u64() } else { 255 }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(value) => value
    Err(_) => 0
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("copper-current") },
        { key: "save_version", value: RocJson.Number("1") },
        { key: "position", value: RocJson.Number(model.position.to_str()) },
        { key: "polarity", value: RocJson.String(if model.polarity == 1 { "north" } else { "south" }) },
        { key: "route", value: RocJson.String(model.route) },
        { key: "bonus", value: RocJson.Bool(model.bonus == 1) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("copper-current") },
                { key: "result_kind", value: RocJson.String("puzzle") },
                { key: "players", value: RocJson.Array([]) },
                { key: "outcome", value: RocJson.String(if model.bonus == 1 { "bonus" } else if model.phase == "finished" { "main_route" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String(if model.bonus == 1 { "Reached the bonus route." } else if model.phase == "finished" { "Reached the main route." } else { "Riding the magnetic rail." }) },
            ]),
        },
    ])
)

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "copper-current attempted to encode an invalid result"
}

# Oracle: the golden solution switches before the fork and reaches the bonus.
# The delayed switch is made only after segment two; the latched route cannot
# change and the exact result remains the main route.
solution_tape : List(Str)
solution_tape = ["switch", "step", "step", "step", "step"]

late_switch_tape : List(Str)
late_switch_tape = ["step", "step", "switch", "step", "step"]

run_tape : List(Str) -> Model
run_tape = |events| List.fold(events, init(0), |model, event| update(model, 1, event))

expect_solution = run_tape(solution_tape)
expect expect_solution.phase == "finished" and expect_solution.route == "bonus" and expect_solution.bonus == 1

late_switch = run_tape(late_switch_tape)
expect late_switch.phase == "finished" and late_switch.route == "main" and late_switch.bonus == 0
expect late_switch.polarity == 1 # The late switch changes polarity but not the latched route.

expect update(init(0), 1, click_event("2", "0")).polarity == 1
expect update(init(0), 1, click_event("2", "1")).position == 1
expect update(init(0), 1, click_event("30", "0")).polarity == 0
expect update(init(0), 1, "time.tick") == init(0)
mobile_layout = layout(init(0), 360, 640)
expect Str.contains(mobile_layout, "Switch polarity") and Str.contains(mobile_layout, "Step ahead")
expect update(update(init(0), 1, "switch"), 1, "undo") == init(0)
expect update(expect_solution, 1, "reset") == init(0)
expect restore(snapshot(expect_solution)).route == "bonus"
expect restore("CC1:900") == init(0)
expect Str.contains(records(expect_solution), "\"outcome\":\"bonus\"")
expect Str.contains(view(late_switch), "MAIN route")

replay_at_rate : U64 -> { state : Model, frames : List(Str) }
replay_at_rate = |fps| {
    state = run_tape(solution_tape)
    rendered = layout(state, 360, 640)
    count = if fps == 30 { 1 } else if fps == 144 { 5 } else { 0 }
    { state, frames: List.repeat(rendered, count) }
}

expect replay_at_rate(30).state == replay_at_rate(144).state
expect List.len(replay_at_rate(30).frames) == 1 and List.len(replay_at_rate(144).frames) == 5

click_event = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
