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

Model : { miles : U64, mpg : U64, mills : U64, people : U64, message : Str, ok : Bool }

title = "Trip Cost"
app_id = "trip-cost"
help = "Enter total miles, miles per gallon, fuel price and travelers. Try trip 300 30 3.5 2"

init : U64 -> Model
init = |_seed| { miles: 0, mpg: 0, mills: 0, people: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["trip", "300", "30", "3.5", "2"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    miles = Portions.amount(arg(words, 1), 2)
    mpg = Portions.amount(arg(words, 2), 2)
    mills = Portions.amount(arg(words, 3), 3)
    people = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "trip" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter the total trip distance from 0.01 to 99999.99 miles." }
    } else if mpg == 0 or mpg > 999999 {
        { ..model, ok: Bool.False, message: "Enter fuel economy from 0.01 to 9999.99 miles per gallon." }
    } else if mills > 999999 {
        { ..model, ok: Bool.False, message: "Enter a gallon price from 0 to 999.999 with up to three decimals." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole number of travelers from 1 to 100." }
    } else {
        { miles, mpg, mills, people, ok: Bool.True, message: "Estimate for fuel only. Include return miles for a round trip." }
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

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${fixed(cents, 100)}" } else { "${count.to_str()} people pay $${fixed(cents, 100)}" }
}

fuel : U64 -> Str
fuel = |thousandths| {
    if thousandths == 0 {
        "under 0.001 gallons"
    } else if thousandths == 1000 {
        "1.000 gallon"
    } else {
        "${fixed(thousandths, 1000)} gallons"
    }
}

## Distance and efficiency are both in hundredths. Cancel those scales,
## then convert mills to cents using the unrounded ratio. The largest
## numerator is below 10^13. Round once and distribute every extra cent.
lines : Model -> List(Str)
lines = |model| {
    if model.people == 0 or !model.ok {
        []
    } else {
        gallons = (model.miles * 1000 + model.mpg / 2) / model.mpg
        total = (model.miles * model.mills + model.mpg * 5) / (model.mpg * 10)
        base = total / model.people
        extra = total % model.people
        header = ["Fuel cost: $${fixed(total, 100)}", "Fuel needed: ${fuel(gallons)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

## Recompute the estimate from canonical inputs, never from displayed gallons.
snapshot : Model -> Str
snapshot = |m| if m.people == 0 { "" } else {
    "trip ${fixed(m.miles, 100)} ${fixed(m.mpg, 100)} ${fixed(m.mills, 1000)} ${m.people.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "trip ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact fuel quantities, half cents, unrounded ratios and remainder conservation.
expect lines(example(init(0))) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
expect lines(update(init(0), 1, "trip 1 3 3.015 3")) == ["Fuel cost: $1.01", "Fuel needed: 0.333 gallons", "2 people pay $0.34", "1 person pays $0.33"]
expect lines(update(init(0), 1, "trip 1 2 0.01 2")) == ["Fuel cost: $0.01", "Fuel needed: 0.500 gallons", "1 person pays $0.01", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 9999.99 0 1")) == ["Fuel cost: $0.00", "Fuel needed: under 0.001 gallons", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 0.01 0 100")) == ["Fuel cost: $0.00", "Fuel needed: 1.000 gallon", "100 people pay $0.00"]
expect !update(init(0), 1, "trip 0 30 2 2").ok
expect !update(init(0), 1, "trip 300 0 2 2").ok
expect !update(init(0), 1, "trip 300 30 2.1111 2").ok
expect !update(init(0), 1, "trip 300 30 2 0").ok
expect !update(init(0), 1, "trip 100000 30 2 2").ok
expect !update(init(0), 1, "trip 1 10000 2 2").ok
expect !update(init(0), 1, "trip 1 30 1000 2").ok
expect !update(init(0), 1, "trip 1 30 2 101").ok
expect !update(init(0), 1, "trip 1 30 2 1.5").ok
expect snapshot(update(example(init(0)), 1, "trip 0")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "trip 0")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Trip Cost")
expect Str.contains(records(example(init(0))), "$17.50")
