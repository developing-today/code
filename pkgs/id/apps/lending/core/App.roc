import lib.Line
import lib.RocJson
import lib.Ui

title = "Lending Desk"
app_id = "lending"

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
    preview : Bool,
    csv_preview : Bool,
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
        update: stdio_update,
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
    preview: Bool.False,
    csv_preview: Bool.False,
}

active_for : Model, Str -> List(Loan)
active_for = |model, equipment_code| List.keep_if(model.loans, |loan| loan.equipment_code == equipment_code)

active_loan_count : Model, Str -> U64
active_loan_count = |model, equipment_code| List.len(active_for(model, equipment_code))

equipment_exists : Model, Str -> Bool
equipment_exists = |model, code| List.len(List.keep_if(model.equipment, |item| item.code == code)) > 0

borrower_exists : Model, Str -> Bool
borrower_exists = |model, code| List.len(List.keep_if(model.borrowers, |borrower| borrower.code == code)) > 0

equipment_name : Model, Str -> Str
equipment_name = |model, code| {
    matches = List.keep_if(model.equipment, |item| item.code == code)
    match List.get(matches, 0) {
        Ok(item) => item.name
        Err(_) => "Unknown equipment"
    }
}

borrower_name : Model, Str -> Str
borrower_name = |model, code| {
    matches = List.keep_if(model.borrowers, |borrower| borrower.code == code)
    match List.get(matches, 0) {
        Ok(borrower) => borrower.name
        Err(_) => "Unknown borrower"
    }
}

available : Model, Str -> Bool
available = |model, equipment_code| equipment_exists(model, equipment_code) and active_loan_count(model, equipment_code) == 0

checkout_item : Model, Str, Str -> Model
checkout_item = |model, equipment_code, borrower_code| {
    if !equipment_exists(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown equipment code" }
    } else if !borrower_exists(model, borrower_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown borrower code" }
    } else if !available(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR ${equipment_code} is already on loan" }
    } else {
        loan = { equipment_code, borrower_code }
        { ..model, loans: List.append(model.loans, loan), equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.True, message: "CHECKED OUT ${equipment_code} (${equipment_name(model, equipment_code)}) to ${borrower_code} (${borrower_name(model, borrower_code)})" }
    }
}

return_item : Model, Str, Str -> Model
return_item = |model, equipment_code, borrower_code| {
    if !equipment_exists(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown equipment code" }
    } else if !borrower_exists(model, borrower_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown borrower code" }
    } else {
        loans = active_for(model, equipment_code)
        match List.get(loans, 0) {
            Err(_) => { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR ${equipment_code} is already available" }
            Ok(loan) => if loan.borrower_code != borrower_code {
                { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR borrower code does not match the active sample loan" }
            } else {
                remaining = List.keep_if(model.loans, |existing| existing.equipment_code != equipment_code)
                { ..model, loans: remaining, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.True, message: "RETURNED ${equipment_code} (${equipment_name(model, equipment_code)})" }
            }
        }
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if List.len(Str.to_utf8(raw)) > 160 {
        { ..model, ok: Bool.False, message: "ERR command too long" }
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => apply_form_event(model, doc)
            Err(_) => update_line(model, raw)
        }
    }
}

apply_form_event : Model, RocJson -> Model
apply_form_event = |model, doc| {
    action = json_str_or(doc, "action", json_str_or(doc, "action_id", ""))
    kind = json_str_or(doc, "kind", "")
    values = json_value_or(doc, "values")
    equipment_code = json_str_or(values, "equipment", "")
    borrower_code = json_str_or(values, "borrower", "")
    if action == "glance" {
        { ..model, preview: Bool.True }
    } else if action == "desk" {
        { ..model, preview: Bool.False }
    } else if model.preview {
        model
    } else if action == "checkout" or kind == "checkout" {
        checkout_item(model, equipment_code, borrower_code)
    } else if action == "return" or kind == "return" {
        return_item(model, equipment_code, borrower_code)
    } else if action == "reset" or kind == "reset" {
        init(0)
    } else if action == "list" or kind == "list" {
        { ..model, ok: Bool.True, message: "Availability refreshed." }
    } else {
        model
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| {
    text = Str.trim(Line.sanitize(raw))
    words = List.keep_if(Str.split_on(text, " "), |word| word != "")
    command = word_at(words, 0)
    equipment_code = word_at(words, 1)
    borrower_code = word_at(words, 2)
    if command == "glance" and List.len(words) == 1 {
        { ..model, preview: Bool.True }
    } else if command == "desk" and List.len(words) == 1 {
        { ..model, preview: Bool.False }
    } else if model.preview {
        model
    } else if command == "checkout" and List.len(words) == 3 {
        checkout_item(model, equipment_code, borrower_code)
    } else if command == "return" and List.len(words) == 3 {
        return_item(model, equipment_code, borrower_code)
    } else if command == "list" and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: "Availability list refreshed." }
    } else if command == "example" and List.len(words) == 1 {
        checkout_item(model, "DRILL-01", "BORROWER-ALICE")
    } else if command == "reset" and List.len(words) == 1 {
        init(0)
    } else if command == "" {
        model
    } else {
        { ..model, ok: Bool.False, message: "ERR usage: checkout <equipment-code> <borrower-code> | return <equipment-code> <borrower-code> | list | glance | reset" }
    }
}

word_at : List(Str), U64 -> Str
word_at = |words, index| List.get(words, index) ?? ""

json_str_or : RocJson, Str, Str -> Str
json_str_or = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(value) => match RocJson.as_string(value) {
        Ok(text) => text
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_value_or : RocJson, Str -> RocJson
json_value_or = |doc, key| match RocJson.get(doc, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| if model.preview {
    heading = "Equipment availability"
    body = List.concat([Ui.heading(1.U8, heading)], List.map(model.equipment, |item| Ui.text(glance_line(model, item))))
    Ui.render_json(Ui.doc(heading, Ui.document([Ui.page(heading, body)]), [
        Ui.action("desk", "desk", "Back to Lending Desk"),
    ]))
} else {
    equipment_rows = List.map(model.equipment, |item| Ui.text(availability_line(model, item)))
    lending_form = Ui.form("lending", [
        Ui.field("text", "Equipment code", "equipment", model.equipment_input),
        Ui.field("text", "Borrower code", "borrower", model.borrower_input),
        Ui.button("checkout", "Check out"),
        Ui.button("return", "Return"),
    ])
    body = List.concat([
        Ui.heading(1.U8, title),
        Ui.text("Sample borrower codes: BORROWER-ALICE and BORROWER-BOB."),
        Ui.text("Codes identify synthetic examples; they do not grant authority."),
    ], List.concat(equipment_rows, [lending_form, Ui.text(model.message)]))
    Ui.render_json(Ui.doc(title, Ui.document([Ui.page(title, body)]), [
        Ui.action("list", "list", "Refresh availability"),
        Ui.action("glance", "glance", "Preview availability"),
        Ui.action("reset", "reset", "Reset sample loans"),
    ]))
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw| {
    command = Str.trim(Line.sanitize(raw))
    if command == "csv" {
        { ..model, csv_preview: Bool.True }
    } else if model.csv_preview {
        if command == "desk" {
            { ..model, csv_preview: Bool.False, preview: Bool.False }
        } else {
            model
        }
    } else {
        update_line(model, raw)
    }
}

csv_cell : Str -> Str
csv_cell = |text| {
    # Equipment labels are the fixed safe synthetic catalog. Quote fields
    # as CSV so a comma or literal quotation mark stays in one column.
    escaped = Str.join_with(Str.split_on(text, "\""), "\"\"")
    "\"${escaped}\""
}

availability_csv : Model -> Str
availability_csv = |model| {
    rows = List.map(model.equipment, |item| {
        status = if available(model, item.code) { "true" } else { "false" }
        code = csv_cell(item.code)
        name = csv_cell(item.name)
        "${code},${name},${status}"
    })
    Str.join_with(List.concat(["equipment_code,name,available"], rows), "\n")
}

stdio_view : Model -> Str
stdio_view = |model| if model.csv_preview {
    availability_csv(model)
} else if model.preview {
    rows = List.map(model.equipment, |item| glance_line(model, item))
    Line.format_lines(List.concat(["Equipment availability"], List.append(rows, "Type desk to return.")))
} else {
    rows = List.map(model.equipment, |item| availability_line(model, item))
    Line.format_lines(List.concat([title], List.append(rows, model.message)))
}

glance_line : Model, Equipment -> Str
glance_line = |model, item| {
    status = if available(model, item.code) { "available" } else { "unavailable" }
    "${item.code} · ${item.name} · ${status}"
}

availability_line : Model, Equipment -> Str
availability_line = |model, item| {
    loans = active_for(model, item.code)
    match List.get(loans, 0) {
        Ok(loan) => "${item.code} · ${item.name} · on loan to ${loan.borrower_code}"
        Err(_) => "${item.code} · ${item.name} · available"
    }
}

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| if model.preview {
    match RocJson.encode(RocJson.Object([
        { key: "equipment", value: RocJson.Array(List.map(model.equipment, |item| RocJson.Object([
            { key: "code", value: RocJson.String(item.code) },
            { key: "name", value: RocJson.String(item.name) },
            { key: "available", value: RocJson.Bool(available(model, item.code)) },
        ]))) },
    ])) {
        Ok(text) => text
        Err(_) => "{}"
    }
} else {
    desk_records(model)
}

desk_records : Model -> Str
desk_records = |model| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "message", value: RocJson.String(model.message) },
    { key: "ok", value: RocJson.Bool(model.ok) },
    { key: "active_loan_count", value: RocJson.Number(U64.to_str(List.len(model.loans))) },
    { key: "equipment", value: RocJson.Array(List.map(model.equipment, |item| {
        loan = active_for(model, item.code)
        borrower = match List.get(loan, 0) {
            Ok(active) => RocJson.String(active.borrower_code)
            Err(_) => RocJson.Null
        }
        RocJson.Object([
            { key: "code", value: RocJson.String(item.code) },
            { key: "name", value: RocJson.String(item.name) },
            { key: "available", value: RocJson.Bool(List.is_empty(loan)) },
            { key: "borrower_code", value: borrower },
        ])
    })) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

snapshot : Model -> Str
snapshot = |model| match RocJson.encode(RocJson.Object([
    { key: "format", value: RocJson.String("id.lending-desk.loans.v1") },
    { key: "loans", value: RocJson.Array(List.map(model.loans, |loan| RocJson.Object([
        { key: "equipment", value: RocJson.String(loan.equipment_code) },
        { key: "borrower", value: RocJson.String(loan.borrower_code) },
    ]))) },
    # The status line is published in records, so a checkpoint keeps it.
    { key: "message", value: RocJson.String(model.message) },
    { key: "ok", value: RocJson.Bool(model.ok) },
])) {
    Ok(text) => text
    Err(_) => ""
}

restore_rows : Model, List(RocJson) -> Try(List(Loan), [BadSnapshot])
restore_rows = |initial, rows| {
    if List.len(rows) > List.len(initial.equipment) {
        Err(BadSnapshot)
    } else {
        List.fold(rows, Ok([]), |state, row| match state {
            Err(_) => Err(BadSnapshot)
            Ok(loans) => {
                equipment_code = json_str_or(row, "equipment", "")
                borrower_code = json_str_or(row, "borrower", "")
                duplicate = List.any(loans, |loan| loan.equipment_code == equipment_code)
                if duplicate or !equipment_exists(initial, equipment_code) or !borrower_exists(initial, borrower_code) {
                    Err(BadSnapshot)
                } else {
                    Ok(List.append(loans, { equipment_code, borrower_code }))
                }
            }
        })
    }
}

restore_document : Model, Str -> Try(List(Loan), [BadSnapshot])
restore_document = |initial, text| match RocJson.decode(text) {
    Err(_) => Err(BadSnapshot)
    Ok(doc) => {
        if json_str_or(doc, "format", "") == "id.lending-desk.loans.v1" {
            match RocJson.as_array(json_value_or(doc, "loans")) {
                Ok(rows) => restore_rows(initial, rows)
                Err(_) => Err(BadSnapshot)
            }
        } else {
            Err(BadSnapshot)
        }
    }
}

## The trusted host owns saving the guest bytes. This is not an exported
## public availability report, and does not claim durable host storage.
restore : Str -> Model
restore = |text| {
    initial = init(0)
    rejected = { ..initial, ok: Bool.False, message: "ERR invalid lending snapshot; no loans restored" }
    if text == "" {
        initial
    } else if List.len(Str.to_utf8(text)) > 2048 {
        rejected
    } else {
        match restore_document(initial, text) {
            Ok(loans) => match RocJson.decode(text) {
                Ok(doc) => { ..initial, loans, message: RocJson.get_string_or(doc, "message", "Local sample loans restored."), ok: RocJson.get_bool_or(doc, "ok", Bool.True) }
                Err(_) => { ..initial, loans, message: "Local sample loans restored." }
            }
            Err(_) => rejected
        }
    }
}

form_event : Str, Str, Str -> Str
form_event = |action, equipment_code, borrower_code| match RocJson.encode(RocJson.Object([
    { key: "cap", value: RocJson.String("form.result") },
    { key: "form_id", value: RocJson.String("lending") },
    { key: "action", value: RocJson.String(action) },
    { key: "values", value: RocJson.Object([
        { key: "equipment", value: RocJson.String(equipment_code) },
        { key: "borrower", value: RocJson.String(borrower_code) },
    ]) },
])) {
    Ok(json) => json
    Err(_) => "{}"
}

## Oracle: one equipment code has at most one active loan; returning that
## exact loan from the second presenter makes the same equipment available.
expect {
    initial = init(0)
    checked_out = update_line(initial, "checkout DRILL-01 BORROWER-ALICE")
    retried = update(checked_out, 1, form_event("checkout", "DRILL-01", "BORROWER-ALICE"))
    returned = update(retried, 1, form_event("return", "DRILL-01", "BORROWER-ALICE"))
    active_loan_count(checked_out, "DRILL-01") == 1
    and active_loan_count(retried, "DRILL-01") == 1
    and active_loan_count(returned, "DRILL-01") == 0
    and available(initial, "DRILL-01")
    and !available(checked_out, "DRILL-01")
    and available(returned, "DRILL-01")
    and Str.contains(records(checked_out), "\"available\":false")
    and Str.contains(view(checked_out), "on loan to BORROWER-ALICE")
    and Str.contains(stdio_view(returned), "DRILL-01 · Cordless drill · available")
}

## Oracle: unknown typed codes and mismatched returns cannot change availability.
expect {
    initial = init(0)
    unknown_item = checkout_item(initial, "DRILL-99", "BORROWER-ALICE")
    unknown_borrower = checkout_item(initial, "DRILL-01", "BORROWER-UNKNOWN")
    checked_out = checkout_item(initial, "DRILL-01", "BORROWER-ALICE")
    wrong_return = return_item(checked_out, "DRILL-01", "BORROWER-BOB")
    !unknown_item.ok
    and available(unknown_item, "DRILL-01")
    and !unknown_borrower.ok
    and available(unknown_borrower, "DRILL-01")
    and !wrong_return.ok
    and !available(wrong_return, "DRILL-01")
}

## Two distinct borrowers with identical availability produce identical preview
## output. Neither presenter can mutate loans without leaving the preview.
expect {
    initial = init(0)
    alice = update_line(initial, "checkout DRILL-01 BORROWER-ALICE")
    bob = update_line(initial, "checkout DRILL-01 BORROWER-BOB")
    a = update(alice, 1, form_event("glance", "", ""))
    b = update_line(bob, "glance")
    blocked = update(a, 1, form_event("return", "DRILL-01", "BORROWER-ALICE"))
    blocked_again = update_line(blocked, "reset")
    desk = update_line(blocked_again, "desk")
    released = update_line(desk, "return DRILL-01 BORROWER-ALICE")
    a.preview
    and b.preview
    and view(a) == view(b)
    and stdio_view(a) == stdio_view(b)
    and records(a) == records(b)
    and Str.contains(view(a), "DRILL-01 · Cordless drill · unavailable")
    and Str.contains(stdio_view(a), "DRILL-01 · Cordless drill · unavailable")
    and !Str.contains(view(a), "Borrower code")
    and !Str.contains(records(a), "borrower_code")
    and !Str.contains(records(a), "message")
    and !available(blocked_again, "DRILL-01")
    and !desk.preview
    and available(released, "DRILL-01")
}

## The exported CSV has only equipment fields, and entering it cannot
## modify a loan or leave a borrower name in the emitted rows.
expect {
    base = init(0)
    alice = stdio_update(base, "checkout DRILL-01 BORROWER-ALICE")
    bob = stdio_update(base, "checkout DRILL-01 BORROWER-BOB")
    report = stdio_update(alice, "csv")
    other = stdio_update(bob, "csv")
    blocked = stdio_update(report, "return DRILL-01 BORROWER-ALICE")
    desk = stdio_update(blocked, "desk")
    output = stdio_view(report)
    output == stdio_view(other)
    and output == stdio_view(blocked)
    and Str.contains(output, "equipment_code,name,available")
    and Str.contains(output, "\"DRILL-01\",\"Cordless drill\",false")
    and !Str.contains(output, "BORROWER")
    and !desk.csv_preview
    and !available(desk, "DRILL-01")
    and csv_cell("kit, \"large\"") == "\"kit, \"\"large\"\"\""
}

expect {
    live = update_line(init(0), "checkout DRILL-01 BORROWER-ALICE")
    framed = snapshot(live)
    restored = restore(framed)
    retried = update_line(restored, "checkout DRILL-01 BORROWER-ALICE")
    returned = update_line(retried, "return DRILL-01 BORROWER-ALICE")
    snapshot(restored) == framed
    and restored.ok
    and active_loan_count(restored, "DRILL-01") == 1
    and active_loan_count(retried, "DRILL-01") == 1
    and !retried.ok
    and available(returned, "DRILL-01")
    and available(restore(snapshot(returned)), "DRILL-01")
    and !restored.preview
    and !restored.csv_preview
}

expect {
    duplicate = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-ALICE\"},{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-BOB\"}]}")
    unknown = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"LADDER-02\",\"borrower\":\"UNKNOWN\"}]}")
    wrong_version = restore("{\"format\":\"id.lending-desk.loans.v2\",\"loans\":[]}")
    !duplicate.ok
    and !unknown.ok
    and !wrong_version.ok
    and available(duplicate, "DRILL-01")
    and available(unknown, "LADDER-02")
    and restore("").ok
}
