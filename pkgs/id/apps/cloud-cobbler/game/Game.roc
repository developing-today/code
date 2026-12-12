import lib.RocJson
import lib.Screen

# Cloud Cobbler: stitch a temporary bridge over one disappearing gap.
# Every accepted action advances one deterministic tick. A stitch stores its
# absolute expiry tick so saving near expiry cannot extend its lifetime.

Model : {
    player_x : U64,
    tick : U64,
    stitch_active : Bool,
    stitch_expires_at : U64,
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

finish_x : U64
finish_x = 5

gap_x : U64
gap_x = 3

stitch_lifetime : U64
stitch_lifetime = 4

initial : Model
initial = {
    player_x: 2,
    tick: 0,
    stitch_active: Bool.False,
    stitch_expires_at: 0,
    phase: "crossing",
    outcome: "ready",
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
    if text == "reset" {
        initial
    } else if model.phase != "crossing" {
        model
    } else if text == "stitch" {
        stitch(model)
    } else if text == "east" {
        move_east(model)
    } else if text == "wait" {
        advance(model)
    } else {
        match RocJson.decode(text) {
            Err(_) => { ..model, outcome: "refused" }
            Ok(cmd) => {
                kind = string_field(cmd, "kind")
                if kind == "Reset" {
                    initial
                } else if kind == "Stitch" {
                    stitch(model)
                } else if kind == "MoveEast" {
                    move_east(model)
                } else if kind == "Wait" {
                    advance(model)
                } else {
                    { ..model, outcome: "refused" }
                }
            }
        }
    }

stitch : Model -> Model
stitch = |model|
    if model.stitch_active {
        advance_with(model, "stitch-already-laid", model.stitch_expires_at)
    } else {
        next_tick = model.tick + 1
        {
            ..model,
            tick: next_tick,
            stitch_active: Bool.True,
            stitch_expires_at: next_tick + stitch_lifetime,
            outcome: "stitched",
        }
    }

move_east : Model -> Model
move_east = |model| {
    next = advance(model)
    target_x = model.player_x + 1
    if next.tick != model.tick + 1 {
        next
    } else if target_x == gap_x and !next.stitch_active {
        { ..next, phase: "fallen", outcome: "fell-through-gap" }
    } else {
        player_x = target_x
        if player_x >= finish_x {
            { ..next, player_x: finish_x, phase: "complete", outcome: "reached-perch" }
        } else {
            { ..next, player_x: player_x, outcome: "moved-east" }
        }
    }
}

advance : Model -> Model
advance = |model| advance_with(model, "waited", model.stitch_expires_at)

advance_with : Model, Str, U64 -> Model
advance_with = |model, outcome, expiry| {
    next_tick = model.tick + 1
    still_active = model.stitch_active and next_tick < expiry
    {
        ..model,
        tick: next_tick,
        stitch_active: still_active,
        outcome: if model.stitch_active and !still_active { "stitch-expired" } else { outcome },
    }
}

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    frame = Screen.boxed(Screen.new(42, 10), 0, 0, 42, 10, "cloud-cobbler")
    line = Str.join_with(List.map([0, 1, 2, 3, 4, 5], |x| tile(model, x)), " ")
    board = Screen.put_text(frame, 2, 2, line, plain)
    # Keep each line inside the frame, including double-digit ticks.
    stitch_text = if model.phase == "complete" {
        "Reached the perch!"
    } else if model.phase == "fallen" {
        "Fell through the gap. Reset to retry."
    } else if model.stitch_active {
        "Bridge expires at tick ${model.stitch_expires_at.to_str()}"
    } else {
        "Stitch a bridge across the gap (~)."
    }
    status = "Tick ${model.tick.to_str()} - ${model.phase}"
    with_status = Screen.put_text(board, 2, 4, status, plain)
    with_hint = Screen.put_text(with_status, 2, 5, stitch_text, plain)
    Screen.render_json(Screen.put_text(with_hint, 2, 7, "stitch   east   wait   reset", plain))
}

tile : Model, U64 -> Str
tile = |model, x|
    if model.player_x == x {
        "@"
    } else if x == gap_x {
        if model.stitch_active { "=" } else { "~" }
    } else if x == finish_x {
        "P"
    } else {
        "-"
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "complete" {
        "Cloud Cobbler crossed the gap at tick ${model.tick.to_str()}"
    } else if model.phase == "fallen" {
        "Cloud Cobbler fell at tick ${model.tick.to_str()}"
    } else {
        "Cloud Cobbler is at tile ${model.player_x.to_str()} on tick ${model.tick.to_str()}"
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "stitch_active", value: RocJson.Number(if model.stitch_active { "1" } else { "0" }) },
        { key: "stitch_expires_at", value: RocJson.Number(model.stitch_expires_at.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("cloud-cobbler") },
                {
                    key: "result_kind",
                    value: RocJson.String(if model.phase == "complete" or model.phase == "fallen" { "completion" } else { "progress" }),
                },
                { key: "players", value: RocJson.Array([RocJson.String("cobbler")]) },
                { key: "score", value: RocJson.Number(model.tick.to_str()) },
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
        { key: "version", value: RocJson.Number("1") },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "stitch_active", value: RocJson.Number(if model.stitch_active { "1" } else { "0" }) },
        { key: "stitch_expires_at", value: RocJson.Number(model.stitch_expires_at.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
    ]),
)

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 256 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) => {
                version = number_field(doc, "version")
                tick = number_field(doc, "tick")
                player_x = number_field(doc, "player_x")
                expiry = number_field(doc, "stitch_expires_at")
                active = number_field(doc, "stitch_active") == 1
                raw_phase = string_field(doc, "phase")
                phase = if raw_phase == "complete" or raw_phase == "fallen" { raw_phase } else { "crossing" }
                if version != 1 or tick > 1000000000 or player_x > finish_x or expiry > 1000000000 {
                    initial
                } else {
                    {
                        player_x: player_x,
                        tick: tick,
                        stitch_active: active and tick < expiry,
                        stitch_expires_at: expiry,
                        phase: phase,
                        outcome: string_field(doc, "outcome"),
                    }
                }
            }
        }
    }

field : RocJson, Str -> RocJson
field = |doc, key|
    match RocJson.get(doc, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |doc, key|
    match RocJson.as_string(field(doc, key)) {
        Ok(value) => value
        Err(_) => ""
    }

number_field : RocJson, Str -> U64
number_field = |doc, key|
    match RocJson.as_number(field(doc, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(value) => value
                Err(_) => 0
            }
        Err(_) => 0
    }

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "cloud-cobbler attempted to encode invalid JSON"
    }

# The oracle is the absolute tick persisted in the save: restoring a stitch
# one tick before expiry must not restart its four-tick lifetime.
stitch_placed = stitch(initial)
near_expiry = advance(advance(advance(stitch_placed)))
restored_near_expiry = restore(snapshot(near_expiry))
expired_on_saved_tick = advance(restored_near_expiry)

expect stitch_placed.stitch_expires_at == 5
expect near_expiry.tick == 4 and near_expiry.stitch_active
expect restored_near_expiry.stitch_expires_at == 5
expect expired_on_saved_tick.tick == 5 and !expired_on_saved_tick.stitch_active
expect expired_on_saved_tick.outcome == "stitch-expired"
expect move_east(expired_on_saved_tick).phase == "fallen"
expect restore(Str.repeat("x", 257)) == initial
expect restore("{\"version\":9}") == initial

expect move_east(initial).phase == "fallen"
expect move_east(move_east(move_east(stitch_placed))).phase == "complete"
