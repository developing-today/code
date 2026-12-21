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

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 200 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use yield, size or flush. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Rainwater Harvesting Calculator"
app_id = "rain-harvest-calc"
help = "Enter yield 50 20 90 for a catchment yield, size 100 14 for storage, or flush 50 for a first-flush volume."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["yield", "50", "20", "90"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "yield" {
        apply_yield(model, words)
    } else if arg(words, 0) == "size" {
        apply_size(model, words)
    } else if arg(words, 0) == "flush" {
        apply_flush(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try yield 50 20 90, size 100 14 or flush 50." }
    }
}

## Areas and rainfall are fixed point tenths (Portions, one decimal
## place). One millimetre of rain on one square metre is one litre, so
## the yield in tenths of a litre is area * rain * efficiency / 1000.
apply_yield : Model, List(Str) -> Model
apply_yield = |model, words| {
    area = Portions.amount(arg(words, 1), 1)
    rain = Portions.amount(arg(words, 2), 1)
    efficiency = Portions.amount(arg(words, 3), 0)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter yield, then roof area in m2, rainfall in mm and efficiency percent." }
    } else if area == Portions.invalid or area < 1 {
        { ..model, ok: Bool.False, message: "Enter a roof area above 0 m2 with up to one decimal place." }
    } else if rain == Portions.invalid or rain < 1 {
        { ..model, ok: Bool.False, message: "Enter rainfall above 0 mm with up to one decimal place." }
    } else if efficiency == Portions.invalid or efficiency < 1 or efficiency > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole efficiency percentage from 1 to 100." }
    } else {
        { words, ok: Bool.True, message: "Catchment yield computed." }
    }
}

apply_size : Model, List(Str) -> Model
apply_size = |model, words| {
    daily = Portions.amount(arg(words, 1), 0)
    days = Portions.amount(arg(words, 2), 0)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter size, then daily use in litres and dry days to cover." }
    } else if daily == Portions.invalid or daily < 1 or daily > 100000 {
        { ..model, ok: Bool.False, message: "Enter daily use from 1 to 100000 litres." }
    } else if days == Portions.invalid or days < 1 or days > 365 {
        { ..model, ok: Bool.False, message: "Enter a dry spell from 1 to 365 days." }
    } else {
        { words, ok: Bool.True, message: "Storage sized." }
    }
}

apply_flush : Model, List(Str) -> Model
apply_flush = |model, words| {
    area = Portions.amount(arg(words, 1), 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter flush, then roof area in m2." }
    } else if area == Portions.invalid or area < 1 {
        { ..model, ok: Bool.False, message: "Enter a roof area above 0 m2 with up to one decimal place." }
    } else {
        { words, ok: Bool.True, message: "First-flush volume computed." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "yield" {
        area = Portions.amount(arg(model.words, 1), 1)
        rain = Portions.amount(arg(model.words, 2), 1)
        efficiency = Portions.amount(arg(model.words, 3), 0)
        litres = (area * rain * efficiency + 500) / 1000
        ["Catchment yield: ${decimal1(litres)} litres"]
    } else if arg(model.words, 0) == "size" {
        daily = Portions.amount(arg(model.words, 1), 0)
        days = Portions.amount(arg(model.words, 2), 0)
        needed = daily * days
        barrels = (needed + 199) / 200
        ["Storage needed: ${needed.to_str()} litres", "200-litre barrels: ${barrels.to_str()}"]
    } else {
        area = Portions.amount(arg(model.words, 1), 1)
        ["First-flush diversion: ${decimal1(area / 2)} litres"]
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "yield ") or Str.starts_with(text, "size ") or Str.starts_with(text, "flush ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-computed catchment arithmetic (50 m2 * 20 mm * 90% =
## 900 litres; the first 0.5 mm over 50 m2 is 25 litres) and a 14-day
## garden target (100 litres a day needs 1400 litres, seven 200-litre
## barrels), plus round-trip equality.
expect lines(example(init(0))) == ["Catchment yield: 900.0 litres"]
expect lines(update(init(0), 1, "yield 100 10 100")) == ["Catchment yield: 1000.0 litres"]
expect lines(update(init(0), 1, "size 100 14")) == ["Storage needed: 1400 litres", "200-litre barrels: 7"]
expect lines(update(init(0), 1, "size 50 3")) == ["Storage needed: 150 litres", "200-litre barrels: 1"]
expect lines(update(init(0), 1, "flush 50")) == ["First-flush diversion: 25.0 litres"]
expect !update(init(0), 1, "yield 0 20 90").ok
expect !update(init(0), 1, "yield 50 20 0").ok
expect !update(init(0), 1, "size 100 366").ok
expect !update(init(0), 1, "flush 0").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "size 100 14"))) == update(init(0), 1, "size 100 14")
expect Str.contains(records(update(init(0), 1, "size 100 14")), "1400 litres")
expect Str.contains(view(example(init(0))), "Rainwater Harvesting Calculator")
