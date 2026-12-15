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

Model : { length_m : U64, width_m : U64, tile_cm : U64, waste : U64, joint_mm : U64, depth_mm : U64, per_box : U64, message : Str, ok : Bool }

title = "Tile & Grout Calculator"
app_id = "tile-grout-calc"
help = "Enter floor length and width in metres, tile size in centimetres, waste percent, joint width and depth in millimetres and tiles per box. Try tile 3 4 30 10 3 10 12"

init : U64 -> Model
init = |_seed| { length_m: 0, width_m: 0, tile_cm: 0, waste: 0, joint_mm: 0, depth_mm: 0, per_box: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["tile", "3", "4", "30", "10", "3", "10", "12"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    length_m = Portions.amount(arg(words, 1), 2)
    width_m = Portions.amount(arg(words, 2), 2)
    tile_cm = Portions.amount(arg(words, 3), 0)
    waste = Portions.amount(arg(words, 4), 0)
    joint_mm = Portions.amount(arg(words, 5), 0)
    depth_mm = Portions.amount(arg(words, 6), 0)
    per_box = Portions.amount(arg(words, 7), 0)
    if arg(words, 0) != "tile" or List.len(words) != 8 {
        { ..model, ok: Bool.False, message: help }
    } else if length_m == 0 or length_m > 9999 or width_m == 0 or width_m > 9999 {
        { ..model, ok: Bool.False, message: "Enter each floor side from 0.01 to 99.99 metres." }
    } else if tile_cm == 0 or tile_cm > 200 {
        { ..model, ok: Bool.False, message: "Enter a square tile size from 1 to 200 centimetres." }
    } else if waste > 100 {
        { ..model, ok: Bool.False, message: "Choose a whole waste percentage from 0 to 100." }
    } else if joint_mm == 0 or joint_mm > 50 {
        { ..model, ok: Bool.False, message: "Enter a joint width from 1 to 50 millimetres." }
    } else if depth_mm == 0 or depth_mm > 100 {
        { ..model, ok: Bool.False, message: "Enter a joint depth from 1 to 100 millimetres." }
    } else if per_box == 0 or per_box > 999 {
        { ..model, ok: Bool.False, message: "Enter from 1 to 999 tiles per box." }
    } else {
        { length_m, width_m, tile_cm, waste, joint_mm, depth_mm, per_box, ok: Bool.True, message: "Waste applies before rounding up to whole tiles. Grout uses the two-direction joint model in the README." }
    }
}

tiles : Model -> U64
tiles = |m| {
    area = m.length_m * m.width_m
    tile_area = m.tile_cm * m.tile_cm
    (area * (100 + m.waste) + tile_area * 100 - 1) / (tile_area * 100)
}

grout_hundredths : Model -> U64
grout_hundredths = |m| {
    area = m.length_m * m.width_m
    numerator = area * 2 * m.joint_mm * m.depth_mm
    denominator = 1000 * m.tile_cm
    (numerator + denominator / 2) / denominator
}

lines : Model -> List(Str)
lines = |m| {
    if m.length_m == 0 or !m.ok {
        []
    } else {
        count = tiles(m)
        boxes = (count + m.per_box - 1) / m.per_box
        [
            "Tiles: ${count.to_str()}",
            "Boxes: ${boxes.to_str()}",
            "Grout: ${hundredths(grout_hundredths(m))} L",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.length_m == 0 { "" } else {
    "tile ${hundredths(m.length_m)} ${hundredths(m.width_m)} ${m.tile_cm.to_str()} ${m.waste.to_str()} ${m.joint_mm.to_str()} ${m.depth_mm.to_str()} ${m.per_box.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "tile ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (3 x 4 m floor, 30 x 30 cm tiles, 10%
## waste -> 147 tiles: 12 / 0.09 = 133.33, x 1.1 = 146.67, rounded up),
## exact coverage, and the grout model (2.40 L for 3 mm joints 10 mm deep).
expect lines(example(init(0))) == ["Tiles: 147", "Boxes: 13", "Grout: 2.40 L"]
expect lines(restore("tile 1 1 100 0 1 1 1")) == ["Tiles: 1", "Boxes: 1", "Grout: 0.00 L"]
expect lines(restore("tile 2 2 50 0 5 10 4")) == ["Tiles: 16", "Boxes: 4", "Grout: 0.80 L"]
expect !restore("tile 0 4 30 10 3 10 12").ok
expect !restore("tile 3 4 0 10 3 10 12").ok
expect !restore("tile 3 4 30 101 3 10 12").ok
expect !restore("tile 3 4 30 10 0 10 12").ok
expect !restore("tile 3 4 30 10 3 10 0").ok
expect !restore("tile 3 4 30.5 10 3 10 12").ok
expect !restore("tile 3 4 30").ok
expect snapshot(restore("tile 1 2 3 4 5 6 7")) == "tile 1.00 2.00 3 4 5 6 7"
expect snapshot(update(example(init(0)), 1, "tile bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "tile bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Tile & Grout Calculator")
expect Str.contains(records(example(init(0))), "147")
expect Str.contains(stdio_view(example(init(0))), "Grout: 2.40 L")
