import lib.Ui
import lib.Line
import lib.RocJson
import shared.Portions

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
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    body = List.concat([Ui.heading(1, title)], List.map(lines(model), |line| Ui.text(line)))
    root = Ui.document([Ui.page(title, List.append(body, Ui.text(model.message)))])
    Ui.render_json(Ui.doc(title, root, [
        Ui.action("example", "example", "Try an example"),
        Ui.action("reset", "reset", "Start over"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(List.concat([title], List.append(lines(model), model.message)))

records : Model -> Str
records = |model| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "message", value: RocJson.String(model.message) },
    { key: "ok", value: RocJson.Bool(model.ok) },
    { key: "lines", value: RocJson.Array(List.map(lines(model), |line| RocJson.String(line))) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

arg : List(Str), U64 -> Str
arg = |args, index| List.get(args, index) ?? ""

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if List.len(Str.to_utf8(raw)) > 160 {
        { ..model, ok: Bool.False, message: "That line is too long." }
    } else {
        text = Str.trim(Line.sanitize(raw))
        if text == "reset" {
            init(0)
        } else if text == "example" {
            example(model)
        } else {
            words = List.keep_if(Str.split_on(text, " "), |word| word != "")
            apply(model, words)
        }
    }
}

Model : { price_a : U64, price_b : U64, size_a : U64, size_b : U64, message : Str, ok : Bool }

title = "Unit Price"
app_id = "unit-price"
help = "Enter both prices and sizes in the same unit. Try compare 3.75 12 6.50 24"

init : U64 -> Model
init = |_seed| { price_a: 0, price_b: 0, size_a: 0, size_b: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["compare", "3.75", "12", "6.50", "24"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    price_a = Portions.amount(arg(words, 1), 2)
    size_a = Portions.amount(arg(words, 2), 3)
    price_b = Portions.amount(arg(words, 3), 2)
    size_b = Portions.amount(arg(words, 4), 3)
    if arg(words, 0) != "compare" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if price_a == Portions.invalid or price_b == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter prices from 0 to 999999.99." }
    } else if size_a == 0 or size_b == 0 or size_a == Portions.invalid or size_b == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter sizes from 0.001 to 999999.999." }
    } else {
        { price_a, price_b, size_a, size_b, ok: Bool.True, message: "Both packages must use the same unit." }
    }
}

## Quantities are thousandths, prices are cents. Cross products are below
## 10^17. Compare the exact fractions before rounding the displayed rates.
lines : Model -> List(Str)
lines = |model| {
    if model.size_a == 0 {
        []
    } else {
        left = model.price_a * model.size_b
        right = model.price_b * model.size_a
        best = if left == right {
            "Same price per unit"
        } else if left < right {
            "A costs less per unit"
        } else {
            "B costs less per unit"
        }
        [
            best,
            "A costs ${rate(model.price_a, model.size_a)} per unit",
            "B costs ${rate(model.price_b, model.size_b)} per unit",
        ]
    }
}

## Pad the fraction to exactly the width of the divisor minus one digit.
fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

rate : U64, U64 -> Str
rate = |price, size| {
    scaled = (price * 100000 + size / 2) / size
    if price > 0 and scaled == 0 { "under $0.0001" } else { "$${fixed(scaled, 10000)}" }
}

snapshot : Model -> Str
snapshot = |m| if m.size_a == 0 { "" } else {
    "compare ${fixed(m.price_a, 100)} ${fixed(m.size_a, 1000)} ${fixed(m.price_b, 100)} ${fixed(m.size_b, 1000)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "compare ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-calculated fractions, symmetry, canonical round trips.
expect lines(example(init(0))) == ["B costs less per unit", "A costs $0.3125 per unit", "B costs $0.2708 per unit"]
expect lines(update(init(0), 1, "compare 1 3 2 6")) == ["Same price per unit", "A costs $0.3333 per unit", "B costs $0.3333 per unit"]
expect lines(update(init(0), 1, "compare 1 999999 1 999998")) == ["A costs less per unit", "A costs under $0.0001 per unit", "B costs under $0.0001 per unit"]
expect !update(init(0), 1, "compare 1 0 2 3").ok
expect !update(init(0), 1, "compare 1 4 2 0.0001").ok
expect !update(init(0), 1, "compare 1 4 2.333 6").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Unit Price")
