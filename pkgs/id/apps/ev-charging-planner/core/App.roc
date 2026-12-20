import kit.Commands
import kit.Panel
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

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

Model : { words : List(Str), message : Str, ok : Bool }

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

title = "EV Charging Time & Cost Planner"
app_id = "ev-charging-planner"
help = "Enter charge 60 20 80 7.4 30 5 for battery kWh, from and to percent, charger kW, tariff cents per kWh and efficiency in km per kWh."

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use charge for a charging session. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["charge", "60", "20", "80", "7.4", "30", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "charge" {
        apply_charge(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try charge 60 20 80 7.4 30 5." }
    }
}

apply_charge : Model, List(Str) -> Model
apply_charge = |model, words| {
    battery = Portions.amount(arg(words, 1), 1)
    from_pct = Portions.amount(arg(words, 2), 0)
    to_pct = Portions.amount(arg(words, 3), 0)
    kw = Portions.amount(arg(words, 4), 1)
    tariff = Portions.amount(arg(words, 5), 0)
    efficiency = Portions.amount(arg(words, 6), 1)
    if List.len(words) != 7 {
        { ..model, ok: Bool.False, message: "Enter charge, then battery kWh, from and to percent, charger kW, tariff cents per kWh and km per kWh." }
    } else if battery == Portions.invalid or battery < 1 or battery > 10000 {
        { ..model, ok: Bool.False, message: "Enter a battery size above 0 and at most 1000 kWh, up to one decimal place." }
    } else if from_pct == Portions.invalid or from_pct > 100 or to_pct == Portions.invalid or to_pct > 100 or from_pct >= to_pct {
        { ..model, ok: Bool.False, message: "Enter a from percent below the to percent, both from 0 to 100, whole numbers only." }
    } else if kw == Portions.invalid or kw < 1 {
        { ..model, ok: Bool.False, message: "Enter a charger power above 0 kW, up to one decimal place." }
    } else if tariff == Portions.invalid or tariff > 10000 {
        { ..model, ok: Bool.False, message: "Enter a tariff from 0 to 10000 cents per kWh, whole numbers only." }
    } else if efficiency == Portions.invalid or efficiency < 1 {
        { ..model, ok: Bool.False, message: "Enter an efficiency above 0 km per kWh, up to one decimal place." }
    } else {
        { words, ok: Bool.True, message: "Charge plan computed." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        charge_lines(model.words)
    }
}

## Money is whole cents, displayed as dollars with two decimals.
money : U64 -> Str
money = |cents| "$${decimal2(cents)}"

charge_lines : List(Str) -> List(Str)
charge_lines = |words| {
    battery = Portions.amount(arg(words, 1), 1)
    from_pct = Portions.amount(arg(words, 2), 0)
    to_pct = Portions.amount(arg(words, 3), 0)
    kw = Portions.amount(arg(words, 4), 1)
    tariff = Portions.amount(arg(words, 5), 0)
    efficiency = Portions.amount(arg(words, 6), 1)
    energy_tenths = battery * (to_pct - from_pct) / 100
    minutes = (energy_tenths * 600 + kw * 5) / (kw * 10)
    time_tenths = (minutes * 10 + 30) / 60
    cost_cents = (energy_tenths * tariff + 5) / 10
    per100_tenths = 10000 / efficiency
    per100_cents = (per100_tenths * tariff + 5) / 10
    base = [
        "Energy needed: ${decimal1(energy_tenths)} kWh",
        "Charge time: ${decimal1(time_tenths)} h (${(minutes / 60).to_str()} h ${(minutes % 60).to_str()} min at full power)",
        "Charge cost: ${money(cost_cents)}",
        "Energy per 100 km: ${decimal1(per100_tenths)} kWh",
        "Cost per 100 km: ${money(per100_cents)}",
    ]
    if to_pct >= 80 {
        List.append(base, "Taper note: at and above 80% most chargers slow down, so real time may be longer.")
    } else {
        base
    }
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "charge ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand arithmetic. 20% to 80% of 60 kWh is 36.0 kWh; at
## 7.4 kW that is 36 / 7.4 = 4.86 hours, displayed 4.9 h (292 minutes,
## 4 h 52 min). At 30 cents per kWh the charge costs 36 x 30 = 1080
## cents. At 5 km per kWh, 100 km takes 20.0 kWh and costs 600 cents.
expect lines(example(init(0))) == ["Energy needed: 36.0 kWh", "Charge time: 4.9 h (4 h 52 min at full power)", "Charge cost: $10.80", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect lines(update(init(0), 1, "charge 60 20 50 7.4 30 5")) == ["Energy needed: 18.0 kWh", "Charge time: 2.4 h (2 h 26 min at full power)", "Charge cost: $5.40", "Energy per 100 km: 20.0 kWh", "Cost per 100 km: $6.00"]
expect lines(update(init(0), 1, "charge 40 0 100 11 25 4")) == ["Energy needed: 40.0 kWh", "Charge time: 3.6 h (3 h 38 min at full power)", "Charge cost: $10.00", "Energy per 100 km: 25.0 kWh", "Cost per 100 km: $6.25", "Taper note: at and above 80% most chargers slow down, so real time may be longer."]
expect !update(init(0), 1, "charge 60 80 20 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 101 7.4 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 0 30 5").ok
expect !update(init(0), 1, "charge 60 20 80 7.4 30").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Charge cost: $10.80")
expect Str.contains(view(example(init(0))), "EV Charging Time & Cost Planner")
