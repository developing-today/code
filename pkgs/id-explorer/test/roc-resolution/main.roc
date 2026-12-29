app [program] {
    pf: platform "../../../id/examples/roc-web-wasm/platform.roc",
    game: "../../../id/apps/trio-drop/game/main.roc",
    lib: "../../../id/examples/roc-world/package.roc",
}

import game.Game
import lib.RocJson
import lib.RocText

# Private Web ABI adapter for the unchanged Trio Drop game. The authorized
# opening determines the first piece's column, never its points or result.
# The production app manifest and public release have no graph permission.
Model : { game : Game.State, opening : Str }

program = { init, update, view, layout, wants, records, snapshot, restore }

opening_name = "u-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/rules/block"

init : U64 -> Model
init = |seed| { game: (Game.program.init)(seed), opening: "pending" }

wants : Model -> Str
wants = |model| if model.opening == "pending" {
    "{\"v\":1,\"requests\":[{\"cap\":\"graph.get\",\"id\":\"opening\",\"args\":{\"name\":\"${opening_name}\"}}]}"
} else if model.opening == "unavailable" {
    "{}"
} else {
    (Game.program.wants)(model.game)
}

read_opening : Str -> Str
read_opening = |event| match RocJson.decode(event) {
    Ok(doc) => {
        value = RocJson.get_or_null(doc, "value")
        data = RocJson.get_string_or(value, "data", "")
        if RocJson.get_string_or(doc, "cap", "") == "result" and
            RocJson.get_string_or(doc, "id", "") == "opening" and
            RocJson.get_bool_or(doc, "ok", Bool.False) and
            RocJson.get_string_or(value, "name", "") == opening_name and
            RocJson.get_string_or(value, "encoding", "") == "utf8" and
            (data == "center" or data == "left") {
            data
        } else {
            "unavailable"
        }
    }
    Err(_) => "unavailable"
}

update : Model, U64, Str -> Model
update = |model, pid, event| if model.opening == "pending" {
    if pid == 0 {
        opening = read_opening(event)
        current = model.game
        game_state = if opening == "left" { { ..current, px: 1 } } else { current }
        { game: game_state, opening }
    } else {
        model
    }
} else if model.opening == "unavailable" {
    model
} else {
    { ..model, game: (Game.program.update)(model.game, pid, event) }
}

view : Model -> Str
view = |model| if model.opening == "pending" or model.opening == "unavailable" {
    "Opening ${model.opening}"
} else {
    (Game.program.view)(model.game)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| (Game.program.records)(model.game)

snapshot : Model -> Str
snapshot = |model| {
    game_state = (Game.program.snapshot)(model.game)
    "${model.opening} ${game_state}"
}

restore : Str -> Model
restore = |text| {
    fields = RocText.split_first_word(text)
    opening = when_valid(fields.first)
    { game: (Game.program.restore)(fields.rest), opening }
}

when_valid : Str -> Str
when_valid = |value| if value == "center" or value == "left" or value == "pending" { value } else { "unavailable" }
