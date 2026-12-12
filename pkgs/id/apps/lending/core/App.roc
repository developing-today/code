import lib.Line
import lib.RocJson
import lib.Ui

Equipment : { code : Str, name : Str }
Borrower : { code : Str, name : Str }
Loan : { equipment_code : Str, borrower_code : Str }

Model : {
    equipment : List(Equipment),
    borrowers : List(Borrower),
    loans : List(Loan),
    equipment_input : Str,
    borrower_input : Str,
    message : Str,
    ok : Bool,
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
    stdio_program = {
        init: init,
        update: |model, line| update_line(model, line),
        view: stdio_view,
    }
}

init : U64 -> Model
init = |_seed| {
    equipment: [
        { code: "DRILL-01", name: "Cordless drill" },
        { code: "LADDER-02", name: "Step ladder" },
        { code: "SAW-03", name: "Hand saw" },
    ],
    borrowers: [
        { code: "BORROWER-ALICE", name: "Alice (sample)" },
        { code: "BORROWER-BOB", name: "Bob (sample)" },
    ],
    loans: [],
    equipment_input: "",
    borrower_input: "",
    message: "Try checkout DRILL-01 BORROWER-ALICE, then return DRILL-01 BORROWER-ALICE.",
    ok: Bool.True,
}

active_for : Model, Str -> List(Loan)
active_for = |model, equipment_code| List.keep_if(model.loans, |loan| loan.equipment_code == equipment_code)

active_loan_count : Model, Str -> U64
active_loan_count = |model, equipment_code| List.len(active_for(model, equipment_code))

equipment_exists : Model, Str -> Bool
equipment_exists = |model, code| List.len(List.keep_if(model.equipment, |item| item.code == code)) > 0

available : Model, Str -> Bool
available = |model, equipment_code| equipment_exists(model, equipment_code) and active_loan_count(model, equipment_code) == 0

checkout_item : Model, Str, Str -> Model
checkout_item = |model, _equipment_code, _borrower_code| model

return_item : Model, Str, Str -> Model
return_item = |model, _equipment_code, _borrower_code| model

update : Model, U64, Str -> Model
update = |model, _pid, _raw| model

update_line : Model, Str -> Model
update_line = |model, _raw| model

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |_model, _width, _height| "{}"

stdio_view : Model -> Str
stdio_view = |_model| ""

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |_model| match RocJson.encode(RocJson.Object([])) {
    Ok(text) => text
    Err(_) => "{}"
}

snapshot : Model -> Str
snapshot = |_model| ""

restore : Str -> Model
restore = |_text| init(0)

## Oracle: one equipment code has at most one active loan; returning that
## exact loan from the second presenter makes the same equipment available.
expect {
    initial = init(0)
    checked_out = checkout_item(initial, "DRILL-01", "BORROWER-ALICE")
    retried = checkout_item(checked_out, "DRILL-01", "BORROWER-ALICE")
    returned = return_item(retried, "DRILL-01", "BORROWER-ALICE")
    active_loan_count(checked_out, "DRILL-01") == 1
    and active_loan_count(retried, "DRILL-01") == 1
    and active_loan_count(returned, "DRILL-01") == 0
    and available(initial, "DRILL-01")
    and !available(checked_out, "DRILL-01")
    and available(returned, "DRILL-01")
}
