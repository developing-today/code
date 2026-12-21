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

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Plan a panel tilt. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Solar Tilt Planner"
app_id = "solar-tilt-planner"
help = "Enter plan 40 5 for latitude 40 degrees, 5 degrees east of the time-zone meridian."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["plan", "40", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "plan" or List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Try plan 40 5: latitude in degrees, then degrees east of the time-zone meridian." }
    } else if num_ok(arg(words, 1), 1, 70) and offset_ok(arg(words, 2)) {
        { words, ok: Bool.True, message: "Tilt planned." }
    } else {
        { ..model, ok: Bool.False, message: "Use a latitude of 1 to 70 degrees and an east offset of 0 to 60 degrees." }
    }
}

offset_ok : Str -> Bool
offset_ok = |text| num_ok(text, 0, 60)

clock : U64 -> Str
clock = |minutes| {
    h = minutes / 60
    m = minutes % 60
    m_text = if m < 10 { "0${m.to_str()}" } else { m.to_str() }
    "${h.to_str()}:${m_text}"
}

## Seasonal tilt rules of thumb: winter tilt is latitude plus 15
## degrees, summer tilt is latitude minus 15 (never below zero), and
## the fixed year-round tilt is the latitude itself. Solar noon in
## clock time shifts four minutes earlier per degree east of the
## time-zone meridian: noon = 12:00 minus 4 * offset minutes.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        lat = num(arg(model.words, 1))
        offset = num(arg(model.words, 2))
        summer = if lat > 15 { lat - 15 } else { 0 }
        noon = 720 - 4 * offset
        [
            "Winter tilt: ${(lat + 15).to_str()} degrees",
            "Summer tilt: ${summer.to_str()} degrees",
            "Year-round tilt: ${lat.to_str()} degrees",
            "Solar noon: ${clock(noon)} (before any daylight-saving shift)",
            "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield.",
        ]
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "plan ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixture by hand — at latitude 40 the winter tilt
## is 40 + 15 = 55 degrees and the summer tilt is 40 - 15 = 25 degrees;
## five degrees east of the meridian moves solar noon 20 minutes
## earlier, to 11:40.
expect lines(example(init(0))) == ["Winter tilt: 55 degrees", "Summer tilt: 25 degrees", "Year-round tilt: 40 degrees", "Solar noon: 11:40 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect lines(update(init(0), 1, "plan 10 0")) == ["Winter tilt: 25 degrees", "Summer tilt: 0 degrees", "Year-round tilt: 10 degrees", "Solar noon: 12:00 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect !update(init(0), 1, "plan 0 5").ok
expect !update(init(0), 1, "plan 40 61").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "55 degrees")
expect Str.contains(view(example(init(0))), "Solar Tilt Planner")
