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
        view: |m| Panel.text(panel(m)),
    }
}

Model : { tank_cL : U64, current_ppm : U64, target_ppm : U64, message : Str, ok : Bool }

title = "Aquarium Water-Change Calculator"
app_id = "aquarium-stocking"
help = "Calculation only, not veterinary advice. Try change 75 40 20 (tank L, current ppm, target ppm)."

wants : Model -> Str
wants = |_model| "{}"

init : U64 -> Model
init = |_seed| { tank_cL: Portions.invalid, current_ppm: 0, target_ppm: 0, message: help, ok: Bool.True }

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply(model, ["change", "75", "40", "20"])
    Submit(words) => apply(model, words)
}

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

apply : Model, List(Str) -> Model
apply = |model, words| {
    tank_cL = Portions.amount(arg(words, 1), 2)
    current = Portions.amount(arg(words, 2), 0)
    target = Portions.amount(arg(words, 3), 0)
    if arg(words, 0) != "change" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or target == Portions.invalid or current == 0 or current > 1000000 or target > current {
        { ..model, ok: Bool.False, message: "Enter current nitrate above 0 ppm and a target from 0 to current ppm." }
    } else {
        { tank_cL, current_ppm: current, target_ppm: target, ok: Bool.True, message: "Dilution assumes replacement water has 0 ppm nitrate. Calculation only, not veterinary advice." }
    }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

lines : Model -> List(Str)
lines = |model| {
    if model.tank_cL == Portions.invalid or !model.ok { [] } else {
        changed = model.current_ppm - model.target_ppm
        percent = (changed * 100 + model.current_ppm / 2) / model.current_ppm
        volume_cL = (model.tank_cL * changed + model.current_ppm / 2) / model.current_ppm
        ["Nitrate reduction: ${percent.to_str()}%", "Water change: ${fixed(volume_cL, 100)} L"]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.tank_cL == Portions.invalid { "" } else {
    "change ${fixed(m.tank_cL, 100)} ${m.current_ppm.to_str()} ${m.target_ppm.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "change ") { update(init(0), 1, text) } else { init(0) }

## Golden hand calculation: (40-20)/40 = 50%; half of 75 L is 37.50 L.
expect lines(update(init(0), 1, "change 75 40 20")) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
