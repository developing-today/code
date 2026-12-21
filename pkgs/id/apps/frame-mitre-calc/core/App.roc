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
    Help => { ..model, ok: Bool.True, message: "All sizes are centimetres. The mat borders the artwork on every side and the frame borders the mat. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { art_w : U64, art_h : U64, frame_w : U64, mat : U64, message : Str, ok : Bool }

title = "Frame & Mitre Calculator"
app_id = "frame-mitre-calc"
help = "Enter artwork width and height, frame width and mat border in cm. Try frame 30 40 3 5"

init : U64 -> Model
init = |_seed| { art_w: Portions.invalid, art_h: 0, frame_w: 0, mat: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["frame", "30", "40", "3", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    art_w = Portions.amount(arg(words, 1), 2)
    art_h = Portions.amount(arg(words, 2), 2)
    frame_w = Portions.amount(arg(words, 3), 2)
    mat = Portions.amount(arg(words, 4), 2)
    if arg(words, 0) != "frame" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if art_w == Portions.invalid or art_w == 0 {
        { ..model, ok: Bool.False, message: "Enter an artwork width above 0 and at most 9999.99 cm." }
    } else if art_h == Portions.invalid or art_h == 0 {
        { ..model, ok: Bool.False, message: "Enter an artwork height above 0 and at most 9999.99 cm." }
    } else if frame_w == Portions.invalid or frame_w == 0 {
        { ..model, ok: Bool.False, message: "Enter a frame width above 0 and at most 9999.99 cm." }
    } else if mat == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a mat border from 0 to 9999.99 cm." }
    } else {
        { art_w, art_h, frame_w, mat, ok: Bool.True, message: "Rails are cut at 45 degrees; lengths are the long (outer) edge of each rail." }
    }
}

## Pad the fraction to exactly two digits (inputs are hundredths).
fixed : U64 -> Str
fixed = |value| {
    whole = value / 100
    tail = 100 + value % 100
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

## Outer edge lengths in hundredths of a centimetre. The long rails
## span the full outer height, the short rails the full outer width.
outer_w : Model -> U64
outer_w = |m| m.art_w + 2 * m.mat + 2 * m.frame_w

outer_h : Model -> U64
outer_h = |m| m.art_h + 2 * m.mat + 2 * m.frame_w

lines : Model -> List(Str)
lines = |model| {
    if model.art_w == Portions.invalid or !model.ok {
        []
    } else {
        [
            "Long rails: 2 x ${fixed(outer_h(model))} cm",
            "Short rails: 2 x ${fixed(outer_w(model))} cm",
            "Mitre angle: 45 degrees",
            "Total stock: ${fixed(2 * (outer_w(model) + outer_h(model)))} cm",
        ]
    }
}

## Store the last valid inputs so a bad edit never overwrites the calculation.
snapshot : Model -> Str
snapshot = |m| if m.art_w == Portions.invalid { "" } else {
    "frame ${fixed(m.art_w)} ${fixed(m.art_h)} ${fixed(m.frame_w)} ${fixed(m.mat)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "frame ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the worked example (30x40 artwork, 3 cm frame, 5 cm mat:
## opening 40x50, outer 46x56, stock 204), a no-mat frame, and errors.
expect lines(example(init(0))) == ["Long rails: 2 x 56.00 cm", "Short rails: 2 x 46.00 cm", "Mitre angle: 45 degrees", "Total stock: 204.00 cm"]
expect lines(update(init(0), 1, "frame 10 10 2 0")) == ["Long rails: 2 x 14.00 cm", "Short rails: 2 x 14.00 cm", "Mitre angle: 45 degrees", "Total stock: 56.00 cm"]
expect lines(update(init(0), 1, "frame 20.5 10.25 1.5 2.5")) == ["Long rails: 2 x 18.25 cm", "Short rails: 2 x 28.50 cm", "Mitre angle: 45 degrees", "Total stock: 93.50 cm"]
expect !update(init(0), 1, "frame 0 40 3 5").ok
expect !update(init(0), 1, "frame 30 40 0 5").ok
expect !update(init(0), 1, "frame 30 40 3 -1").ok
expect !update(init(0), 1, "frame 30 40 3").ok
expect !update(init(0), 1, "frame 30.005 40 3 5").ok
expect snapshot(update(example(init(0)), 1, "frame 0")) == snapshot(example(init(0)))
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Frame & Mitre Calculator")
expect Str.contains(records(example(init(0))), "204.00")
