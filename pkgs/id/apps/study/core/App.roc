import lib.Line
import lib.RocJson
import lib.Ui

## Local-first flashcards with portable deck content and private progress.
## Expect tests below name the behavioral oracle for the schedule and imports.

Card : { id : Str, front : Str, back : Str }

Review : { card_id : Str, box : U64, due_day : U64, interval : U64 }

Model : {
    cards : List(Card),
    reviews : List(Review),
    day : U64,
    selected : U64,
    revealed : Bool,
    next_id : U64,
    steps : U64,
    last_msg : Str,
}

App := {}.{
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init, update: |m, line| update(m, 1, line), view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    cards: [],
    reviews: [],
    day: 0,
    selected: 0,
    revealed: Bool.False,
    next_id: 1,
    steps: 0,
    last_msg: "READY study day=0 cards=0",
}

update : Model, U64, Str -> Model
update = |model, _pid, _raw| model

view : Model -> Str
view = |_model| ""

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| view(model)

stdio_view : Model -> Str
stdio_view = |_model| ""

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |_model| "{}"

restore : Str -> Model
restore = |_raw| init(0)

# The first failing-first oracle exercises card creation and preserves Unicode.
expect {
    made = update(init(0), 1, "add こんにちは | hello")
    List.len(made.cards) == 1
        and made.cards == [{ id: "card-1", front: "こんにちは", back: "hello" }]
}
