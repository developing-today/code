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

Model : { watts : U64, hours : U64, days : U64, rate : U64, message : Str, ok : Bool }

title = "Power Cost"
app_id = "power-cost"
help = "Enter watts, hours per day, days and cents per kWh. Try power 1500 4 30 16.5"

init : U64 -> Model
init = |_seed| { watts: 0, hours: 0, days: 0, rate: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["power", "1500", "4", "30", "16.5"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    watts = Portions.amount(arg(words, 1), 1)
    hours = Portions.amount(arg(words, 2), 2)
    days = Portions.amount(arg(words, 3), 0)
    rate = Portions.amount(arg(words, 4), 3)
    if arg(words, 0) != "power" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if watts == 0 or watts > 999999 {
        { ..model, ok: Bool.False, message: "Enter power from 0.1 to 99999.9 watts." }
    } else if hours > 2400 {
        { ..model, ok: Bool.False, message: "Enter 0 to 24 hours per day with up to two decimal places." }
    } else if days == 0 or days > 366 {
        { ..model, ok: Bool.False, message: "Choose 1 to 366 whole days." }
    } else if rate > 999999 {
        { ..model, ok: Bool.False, message: "Use a rate from 0 to 999.999 cents per kWh." }
    } else {
        { watts, hours, days, rate, ok: Bool.True, message: "Uses a flat energy rate. Fixed charges and taxes are separate." }
    }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

energy : U64 -> Str
energy = |units| if units > 0 and units < 500 {
    "under 0.001 kWh"
} else {
    "${fixed((units + 500) / 1000, 1000)} kWh"
}

## Tenths of watts times hundredths of hours yield millionths of a
## kWh. Rate is thousandths of a cent. Keep both scales until the
## final cent calculation. The largest product stays below 9e17.
lines : Model -> List(Str)
lines = |m| {
    if m.days == 0 or !m.ok {
        []
    } else {
        daily = m.watts * m.hours
        total = daily * m.days
        cost = (total * m.rate + 500000000) / 1000000000
        [
            "Cost: $${fixed(cost, 100)}",
            "Energy: ${energy(total)}",
            "Daily use: ${energy(daily)}",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.days == 0 { "" } else {
    "power ${fixed(m.watts, 10)} ${fixed(m.hours, 100)} ${m.days.to_str()} ${fixed(m.rate, 1000)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "power ") { update(init(0), 1, text) } else { init(0) }

## Oracles: round the whole period once, including half-cent and tiny loads.
expect lines(example(init(0))) == ["Cost: $29.70", "Energy: 180.000 kWh", "Daily use: 6.000 kWh"]
expect lines(restore("power 500 1 1 1")) == ["Cost: $0.01", "Energy: 0.500 kWh", "Daily use: 0.500 kWh"]
expect lines(restore("power 500 1 2 1")) == ["Cost: $0.01", "Energy: 1.000 kWh", "Daily use: 0.500 kWh"]
expect lines(restore("power 0.1 0.01 1 0")) == ["Cost: $0.00", "Energy: under 0.001 kWh", "Daily use: under 0.001 kWh"]
expect lines(restore("power 100 0 366 12")) == ["Cost: $0.00", "Energy: 0.000 kWh", "Daily use: 0.000 kWh"]
expect !restore("power 0 1 1 1").ok
expect !restore("power 100000 1 1 1").ok
expect !restore("power 0.01 1 1 1").ok
expect !restore("power 1 24.01 1 1").ok
expect !restore("power 1 1 0 1").ok
expect !restore("power 1 1 367 1").ok
expect !restore("power 1 1 1.1 1").ok
expect !restore("power 1 1 1 1000").ok
expect !restore("power 1 1 1 1.0001").ok
expect !restore("power 1 1 1").ok
expect snapshot(restore("power 1 2 3 4")) == "power 1.0 2.00 3 4.000"
expect snapshot(update(example(init(0)), 1, "power bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "power bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Power Cost")
expect Str.contains(records(example(init(0))), "$29.70")
expect Str.contains(stdio_view(example(init(0))), "6.000 kWh")
