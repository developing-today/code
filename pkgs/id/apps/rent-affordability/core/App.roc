import kit.Commands
import kit.Panel
import shared.Portions

App := {}.{{
    State : Model

    program : {{
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }}
    program = {{ init, update, view, layout, records, wants, snapshot, restore }}

    stdio_program : {{
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }}
    stdio_program = {{
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }}
}}

wants : Model -> Str
wants = |_model| "{{}}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| {{ app_id, title, lines: lines(model), message: model.message, ok: model.ok }}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {{
    TooLong => {{ ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }}
    Multiline => {{ ..model, ok: Bool.False, message: Commands.multiline_message }}
    Help => {{ ..model, ok: Bool.True, message: help }}
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}}

pair : U64 -> Str
pair = |n| if n < 10 {{ "0${{n.to_str()}}" }} else {{ n.to_str() }}

hundredths : U64 -> Str
hundredths = |n| {{
    units = n / 100
    "${{units.to_str()}}.${{pair(n % 100)}}"
}}

Model : { income : U64, pct : U64, deposit_months : U64, fees : U64, saving : U64, message : Str, ok : Bool }

title = "Rent Affordability"
app_id = "rent-affordability"
help = "Enter yearly income in dollars, the rent rule percent, deposit months, fees in dollars and monthly saving in dollars. Try rent 60000 30 1 200 400"

init : U64 -> Model
init = |_seed| { income: 0, pct: 0, deposit_months: 0, fees: 0, saving: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["rent", "60000", "30", "1", "200", "400"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    income = Portions.amount(arg(words, 1), 2)
    pct = Portions.amount(arg(words, 2), 0)
    deposit_months = Portions.amount(arg(words, 3), 0)
    fees = Portions.amount(arg(words, 4), 2)
    saving = Portions.amount(arg(words, 5), 2)
    if arg(words, 0) != "rent" or List.len(words) != 6 {
        { ..model, ok: Bool.False, message: help }
    } else if income == 0 or income > 99999999 {
        { ..model, ok: Bool.False, message: "Enter a yearly income from $0.01 to $999999.99." }
    } else if pct == 0 or pct > 100 {
        { ..model, ok: Bool.False, message: "Choose a whole rent rule percentage from 1 to 100." }
    } else if deposit_months > 12 {
        { ..model, ok: Bool.False, message: "Enter a deposit from 0 to 12 months of rent." }
    } else if fees > 99999999 {
        { ..model, ok: Bool.False, message: "Enter fees from $0 to $999999.99." }
    } else if saving == 0 or saving > 99999999 {
        { ..model, ok: Bool.False, message: "Enter a monthly saving from $0.01 to $999999.99." }
    } else {
        { income, pct, deposit_months, fees, saving, ok: Bool.True, message: "Ceiling rounds down to the cent. Move-in total is before any last-month prepayment beyond the deposit months entered." }
    }
}

ceiling : Model -> U64
ceiling = |m| m.income * m.pct / 1200

lines : Model -> List(Str)
lines = |m| {
    if m.income == 0 or !m.ok {
        []
    } else {
        rent = ceiling(m)
        deposit = rent * m.deposit_months
        move_in = rent + deposit + m.fees
        months = (move_in + m.saving - 1) / m.saving
        [
            "Rent ceiling: $${hundredths(rent)} per month",
            "Move-in total: $${hundredths(move_in)}",
            "Deposit: $${hundredths(deposit)}",
            "Months to save: ${months.to_str()}",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.income == 0 { "" } else {
    "rent ${hundredths(m.income)} ${m.pct.to_str()} ${m.deposit_months.to_str()} ${hundredths(m.fees)} ${hundredths(m.saving)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "rent ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example ($60,000 at the 30% rule -> $1,500 ceiling;
## $1,500 rent + 1-month deposit + $200 fees -> $3,200 move-in), exact division,
## and one cent past a boundary.
expect lines(example(init(0))) == ["Rent ceiling: $1500.00 per month", "Move-in total: $3200.00", "Deposit: $1500.00", "Months to save: 8"]
expect lines(restore("rent 12000 25 0 0 250")) == ["Rent ceiling: $250.00 per month", "Move-in total: $250.00", "Deposit: $0.00", "Months to save: 1"]
expect lines(restore("rent 100 100 12 0 1")) == ["Rent ceiling: $8.33 per month", "Move-in total: $108.29", "Deposit: $99.96", "Months to save: 109"]
expect !restore("rent 0 30 1 200 400").ok
expect !restore("rent 60000 0 1 200 400").ok
expect !restore("rent 60000 101 1 200 400").ok
expect !restore("rent 60000 30 13 200 400").ok
expect !restore("rent 60000 30 1 200 0").ok
expect !restore("rent 60000 30 1 200 400.005").ok
expect !restore("rent 60000 30").ok
expect snapshot(restore("rent 1 2 3 4 5")) == "rent 1.00 2 3 4.00 5.00"
expect snapshot(update(example(init(0)), 1, "rent bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "rent bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Rent Affordability")
expect Str.contains(records(example(init(0))), "$3200.00")
expect Str.contains(stdio_view(example(init(0))), "Rent ceiling: $1500.00 per month")
