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

Model : { cents : U64, discount : U64, tax : U64, message : Str, ok : Bool }

title = "Sale Price"
app_id = "sale-price"
help = "Enter price, discount % and sales tax %. Try sale 80 25 5.5"

init : U64 -> Model
init = |_seed| { cents: Portions.invalid, discount: 0, tax: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["sale", "80", "25", "5.5"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cents = Portions.amount(arg(words, 1), 2)
    discount = Portions.amount(arg(words, 2), 2)
    tax = Portions.amount(arg(words, 3), 2)
    if arg(words, 0) != "sale" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter an original price from 0 to 999999.99." }
    } else if discount > 10000 {
        { ..model, ok: Bool.False, message: "Enter a discount from 0 to 100% with up to two decimals." }
    } else if tax > 10000 {
        { ..model, ok: Bool.False, message: "Enter sales tax from 0 to 100% with up to two decimals." }
    } else {
        { cents, discount, tax, ok: Bool.True, message: "The discount applies before sales tax." }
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

## Both rates are basis points. Round each line once to the nearest
## cent, halves up. Products fit within 100 million cents x 10000.
portion : U64, U64 -> U64
portion = |cents, rate| (cents * rate + 5000) / 10000

lines : Model -> List(Str)
lines = |model| {
    if model.cents == Portions.invalid or !model.ok {
        []
    } else {
        saved = portion(model.cents, model.discount)
        subtotal = model.cents - saved
        tax = portion(subtotal, model.tax)
        [
            "Total: $${fixed(subtotal + tax, 100)}",
            "You save $${fixed(saved, 100)}",
            "Sale price: $${fixed(subtotal, 100)}",
            "Sales tax: $${fixed(tax, 100)}",
        ]
    }
}

## Store the last valid inputs so a bad edit never overwrites the calculation.
snapshot : Model -> Str
snapshot = |m| if m.cents == Portions.invalid { "" } else {
    "sale ${fixed(m.cents, 100)} ${fixed(m.discount, 100)} ${fixed(m.tax, 100)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "sale ") { update(init(0), 1, text) } else { init(0) }

## Oracles: a receipt, exact half-cent boundaries, zero and full discounts.
expect lines(example(init(0))) == ["Total: $63.30", "You save $20.00", "Sale price: $60.00", "Sales tax: $3.30"]
expect lines(update(init(0), 1, "sale 0.03 50 50")) == ["Total: $0.02", "You save $0.02", "Sale price: $0.01", "Sales tax: $0.01"]
expect lines(update(init(0), 1, "sale 999999.99 100 100")) == ["Total: $0.00", "You save $999999.99", "Sale price: $0.00", "Sales tax: $0.00"]
expect lines(update(init(0), 1, "sale 999999.99 0 100")) == ["Total: $1999999.98", "You save $0.00", "Sale price: $999999.99", "Sales tax: $999999.99"]
expect !update(init(0), 1, "sale 1 100.01 0").ok
expect !update(init(0), 1, "sale 1 0 100.01").ok
expect !update(init(0), 1, "sale 1.009 10 0").ok
expect !update(init(0), 1, "sale 1 0 -1").ok
expect !update(init(0), 1, "sale 1 0 1.005").ok
expect snapshot(update(example(init(0)), 1, "sale 0")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "sale 0")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("trip 300 30 3.5 2") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sale Price")
expect Str.contains(records(example(init(0))), "$63.30")
