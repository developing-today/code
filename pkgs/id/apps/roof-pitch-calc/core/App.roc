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

Model : { words : List(Str), message : Str, ok : Bool }

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| Str.join_with(model.words, " ")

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

title = "Roof Pitch & Rafter Length Calculator"
app_id = "roof-pitch-calc"
help = "Enter pitch 6 12 for a rise over run, rafter 6 12 2 to add a horizontal overhang, or area 15.65 10 10 for slope length, building length and waste percent."

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use pitch, rafter or area. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["pitch", "6", "12"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "pitch" {
        apply_pitch(model, words)
    } else if Commands.arg(words, 0) == "rafter" {
        apply_rafter(model, words)
    } else if Commands.arg(words, 0) == "area" {
        apply_area(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try pitch 6 12, rafter 6 12 2 or area 15.65 10 10." }
    }
}

whole : Str -> U64
whole = |text| Portions.amount(text, 0)

apply_pitch : Model, List(Str) -> Model
apply_pitch = |model, words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter pitch, then a rise and a run as whole numbers." }
    } else if rise == Portions.invalid or rise > 10000 {
        { ..model, ok: Bool.False, message: "Enter a rise from 0 to 10000, whole numbers only." }
    } else if run == Portions.invalid or run < 1 or run > 10000 {
        { ..model, ok: Bool.False, message: "Enter a run from 1 to 10000, whole numbers only." }
    } else {
        { words, ok: Bool.True, message: "Pitch computed." }
    }
}

apply_rafter : Model, List(Str) -> Model
apply_rafter = |model, words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    overhang = whole(Commands.arg(words, 3))
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter rafter, then rise, run and horizontal overhang as whole numbers." }
    } else if rise == Portions.invalid or rise > 1000 {
        { ..model, ok: Bool.False, message: "Enter a rise from 0 to 1000, whole numbers only." }
    } else if run == Portions.invalid or run < 1 or run > 1000 {
        { ..model, ok: Bool.False, message: "Enter a run from 1 to 1000, whole numbers only." }
    } else if overhang == Portions.invalid or overhang > 1000 {
        { ..model, ok: Bool.False, message: "Enter an overhang from 0 to 1000, whole numbers only." }
    } else {
        { words, ok: Bool.True, message: "Rafter length computed." }
    }
}

apply_area : Model, List(Str) -> Model
apply_area = |model, words| {
    slope = Portions.amount(Commands.arg(words, 1), 2)
    len = Portions.amount(Commands.arg(words, 2), 1)
    waste = whole(Commands.arg(words, 3))
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter area, then slope length, building length and a whole waste percent." }
    } else if slope == Portions.invalid or slope < 1 {
        { ..model, ok: Bool.False, message: "Enter a slope length above 0 with up to two decimal places." }
    } else if len == Portions.invalid or len < 1 {
        { ..model, ok: Bool.False, message: "Enter a building length above 0 with up to one decimal place." }
    } else if waste == Portions.invalid or waste > 100 {
        { ..model, ok: Bool.False, message: "Enter a waste percent from 0 to 100, whole numbers only." }
    } else {
        { words, ok: Bool.True, message: "Roof area computed." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "pitch" {
        pitch_lines(model.words)
    } else if Commands.arg(model.words, 0) == "rafter" {
        rafter_lines(model.words)
    } else {
        area_lines(model.words)
    }
}

pitch_lines : List(Str) -> List(Str)
pitch_lines = |words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    micro = angle_micro(rise, run)
    angle_hundredths = (micro + 5000) / 10000
    grade_tenths = (rise * 1000 + run / 2) / run
    [
        "Pitch: ${rise.to_str()}:${run.to_str()}",
        "Angle: ${decimal2(angle_hundredths)} degrees",
        "Grade: ${decimal1(grade_tenths)}%",
    ]
}

## Angle of rise over run in microdegrees, by integer CORDIC vectoring:
## rotate (run, rise) onto the x axis, accumulating atan(2^-i) table
## angles in microdegrees. Inputs are scaled by a million so the
## truncating divisions keep far more precision than the display needs.
angle_micro : U64, U64 -> U64
angle_micro = |rise, run| {
    if rise == 0 {
        0
    } else {
        result = cordic(run.to_i64_wrap() * 1000000, rise.to_i64_wrap() * 1000000, 0, cordic_table)
        if result < 0 { 0 } else { result.to_u64_wrap() }
    }
}

cordic_table : List({ pow : I64, ang : I64 })
cordic_table = [
    { pow: 1, ang: 45000000 },
    { pow: 2, ang: 26565051 },
    { pow: 4, ang: 14036243 },
    { pow: 8, ang: 7125016 },
    { pow: 16, ang: 3576334 },
    { pow: 32, ang: 1789911 },
    { pow: 64, ang: 895174 },
    { pow: 128, ang: 447614 },
    { pow: 256, ang: 223811 },
    { pow: 512, ang: 111906 },
    { pow: 1024, ang: 55953 },
    { pow: 2048, ang: 27976 },
    { pow: 4096, ang: 13988 },
    { pow: 8192, ang: 6994 },
    { pow: 16384, ang: 3497 },
    { pow: 32768, ang: 1749 },
    { pow: 65536, ang: 873 },
    { pow: 131072, ang: 437 },
    { pow: 262144, ang: 218 },
    { pow: 524288, ang: 109 },
    { pow: 1048576, ang: 55 },
]

cordic : I64, I64, I64, List({ pow : I64, ang : I64 }) -> I64
cordic = |x, y, z, table| match table {
    [] => z
    [{ pow, ang }, .. as rest] => {
        if y > 0 {
            cordic(x + y / pow, y - x / pow, z + ang, rest)
        } else if y < 0 {
            cordic(x - y / pow, y + x / pow, z - ang, rest)
        } else {
            z
        }
    }
}

## Integer square root by Newton iteration: returns floor(sqrt(x)).
isqrt : U64 -> U64
isqrt = |x| {
    if x == 0 {
        0
    } else {
        newton(x, x / 2 + 1)
    }
}

newton : U64, U64 -> U64
newton = |x, guess| {
    next = (guess + x / guess) / 2
    if next >= guess {
        guess
    } else {
        newton(x, next)
    }
}

rafter_lines : List(Str) -> List(Str)
rafter_lines = |words| {
    rise = whole(Commands.arg(words, 1))
    run = whole(Commands.arg(words, 2))
    overhang = whole(Commands.arg(words, 3))
    slope_scaled = isqrt((rise * rise + run * run) * 10000000000)
    rafter_scaled = (run + overhang) * slope_scaled / run
    hundredths = (rafter_scaled + 500) / 1000
    [
        "Rafter length: ${decimal2(hundredths)}",
        "Horizontal span covered: ${(run + overhang).to_str()} (run ${run.to_str()} + overhang ${overhang.to_str()})",
    ]
}

area_lines : List(Str) -> List(Str)
area_lines = |words| {
    slope = Portions.amount(Commands.arg(words, 1), 2)
    len = Portions.amount(Commands.arg(words, 2), 1)
    waste = whole(Commands.arg(words, 3))
    area_thousandths = slope * len
    area_hundredths = (area_thousandths + 5) / 10
    total_hundredths = (area_thousandths * (100 + waste) + 500) / 1000
    [
        "Roof area: ${decimal2(area_hundredths)}",
        "With ${waste.to_str()}% waste: ${decimal2(total_hundredths)}",
    ]
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "pitch ") or Str.starts_with(text, "rafter ") or Str.starts_with(text, "area ") { update(init(0), 1, text) } else { init(0) }

## Oracles: published pitch tables — a 6:12 pitch is 26.57 degrees and a
## 50.0% grade; 12:12 is exactly 45 degrees. Rafter: sqrt(6^2 + 12^2) =
## 13.4164 per 12 of run, so (12 + 2) * 13.4164 / 12 = 15.65 with the
## overhang included. Area: 15.65 x 10 = 156.50, plus 10% waste = 172.15.
expect lines(example(init(0))) == ["Pitch: 6:12", "Angle: 26.57 degrees", "Grade: 50.0%"]
expect lines(update(init(0), 1, "pitch 12 12")) == ["Pitch: 12:12", "Angle: 45.00 degrees", "Grade: 100.0%"]
expect lines(update(init(0), 1, "pitch 0 12")) == ["Pitch: 0:12", "Angle: 0.00 degrees", "Grade: 0.0%"]
expect lines(update(init(0), 1, "rafter 6 12 2")) == ["Rafter length: 15.65", "Horizontal span covered: 14 (run 12 + overhang 2)"]
expect lines(update(init(0), 1, "rafter 6 12 0")) == ["Rafter length: 13.42", "Horizontal span covered: 12 (run 12 + overhang 0)"]
expect lines(update(init(0), 1, "area 15.65 10 10")) == ["Roof area: 156.50", "With 10% waste: 172.15"]
expect !update(init(0), 1, "pitch 6 0").ok
expect !update(init(0), 1, "rafter 6 12").ok
expect !update(init(0), 1, "area 15.65 10 101").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "rafter 6 12 2"))) == update(init(0), 1, "rafter 6 12 2")
expect Str.contains(records(update(init(0), 1, "rafter 6 12 2")), "Rafter length: 15.65")
expect Str.contains(view(example(init(0))), "Roof Pitch & Rafter Length Calculator")
