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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { area : U64, coats : U64, coverage : U64, extra : U64, message : Str, ok : Bool }

title = "Paint Plan"
app_id = "paint-plan"
help = "Enter surface area, coats, coverage per can and extra percent. Try paint 420 2 350 10"

init : U64 -> Model
init = |_seed| { area: 0, coats: 0, coverage: 0, extra: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["paint", "420", "2", "350", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    area = Portions.amount(arg(words, 1), 2)
    coats = Portions.amount(arg(words, 2), 0)
    coverage = Portions.amount(arg(words, 3), 2)
    extra = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "paint" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use an area and coverage from 0.01 to 999999.99." }
    } else if coats < 1 or coats > 10 {
        { ..model, ok: Bool.False, message: "Choose 1 to 10 whole coats." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, message: "Choose a whole extra percentage from 0 to 100." }
    } else {
        { area, coats, coverage, extra, ok: Bool.True, message: "Measure area and coverage in the same square units." }
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${pair(n % 100)}" }
}

## Area and coverage enter as hundredths. Retain ten-thousandths through
## the percentage adjustment. The largest requirement is less than 2e11.
lines : Model -> List(Str)
lines = |m| {
    if m.coverage == 0 or !m.ok {
        []
    } else {
        needed = m.area * m.coats * (100 + m.extra)
        per_can = m.coverage * 100
        cans = (needed + per_can - 1) / per_can
        left = cans * per_can - needed
        buy = if cans == 1 { "Buy 1 can" } else { "Buy ${cans.to_str()} cans" }
        [
            buy,
            "Area with extra: ${area_text(needed)}",
            "Coverage left: ${area_text(left)}",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.coverage == 0 { "" } else {
    "paint ${hundredths(m.area)} ${m.coats.to_str()} ${hundredths(m.coverage)} ${m.extra.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "paint ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact multiples, the smallest positive excess and maximum inputs.
expect lines(example(init(0))) == ["Buy 3 cans", "Area with extra: 924.00", "Coverage left: 126.00"]
expect lines(restore("paint 350 1 350 0")) == ["Buy 1 can", "Area with extra: 350.00", "Coverage left: 0.00"]
expect lines(restore("paint 0.01 1 0.01 1")) == ["Buy 2 cans", "Area with extra: 0.0101", "Coverage left: 0.0099"]
expect lines(restore("paint 999999.99 10 0.01 100")) == ["Buy 1999999980 cans", "Area with extra: 19999999.80", "Coverage left: 0.00"]
expect !restore("paint 0 1 350 0").ok
expect !restore("paint 1 1 0 0").ok
expect !restore("paint 1 0 1 0").ok
expect !restore("paint 1 11 1 0").ok
expect !restore("paint 1 1 350 101").ok
expect !restore("paint 10.001 1 90 0").ok
expect !restore("paint 10 1.5 90 0").ok
expect !restore("paint 10 1 90 1.5").ok
expect !restore("paint 1000000 1 90 0").ok
expect snapshot(restore("paint 1.5 1 3 20")) == "paint 1.50 1 3.00 20"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Paint Plan")
