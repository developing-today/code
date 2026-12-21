import kit.Commands
import kit.Panel
import shared.Portions
import foundation.Ratio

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
layout = |model, _w, _h| Panel.with_help(panel(model), "Compare a 24-inch 1080p display")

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
    Help => { ..model, ok: Bool.True, message: "The diagonal is the visible panel, not the bezel. Scaling changes the pixel grid, not the panel size. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { px : U64, py : U64, diagonal : U64, scale : U64, message : Str, ok : Bool }

title = "Screen DPI and Aspect Ratio"
app_id = "screen-dpi-aspect"
help = "Enter screen WIDTH HEIGHT DIAGONAL [SCALE]. Try screen 1920 1080 24 50."

init : U64 -> Model
init = |_seed| { px: 0, py: 0, diagonal: 0, scale: 100, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["screen", "1920", "1080", "24", "50"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    count = List.len(words)
    px = Portions.amount(arg(words, 1), 0)
    py = Portions.amount(arg(words, 2), 0)
    diagonal = Portions.amount(arg(words, 3), 2)
    scale = if count == 4 { 100 } else { Portions.amount(arg(words, 4), 0) }
    if arg(words, 0) != "screen" or (count != 4 and count != 5) {
        { ..model, ok: Bool.False, message: help }
    } else if px < 1 or px > 16384 or py < 1 or py > 16384 {
        { ..model, ok: Bool.False, message: "Width and height must be 1 to 16384 whole pixels." }
    } else if diagonal < 1 or diagonal > 100000 {
        { ..model, ok: Bool.False, message: "Use a diagonal of 0.01 to 1000.00 inches, at up to two decimals." }
    } else if scale < 1 or scale > 400 {
        { ..model, ok: Bool.False, message: "Use a whole-number scale from 1 to 400 percent." }
    } else {
        { px, py, diagonal, scale, ok: Bool.True, message: "Estimated from the displayed pixel grid and panel diagonal." }
    }
}

fixed : U64, U64 -> Str
fixed = |value, factor| {
    tail = value % factor
    suffix = if factor == 100 and tail < 10 { "0${tail.to_str()}" } else { tail.to_str() }
    "${(value / factor).to_str()}.${suffix}"
}

# Integer root, with an exclusive upper bound and no squared midpoint overflow.
search_root : U64, U64, U64 -> U64
search_root = |n, lo, hi| {
    if hi - lo <= 1 { lo } else {
        mid = lo + (hi - lo) / 2
        if mid > n / mid { search_root(n, lo, mid) } else { search_root(n, mid, hi) }
    }
}

root : U64 -> U64
root = |n| search_root(n, 0, n + 1)

# Compare to the exact half-step by squaring both nonnegative sides.
# Even 400% × 16384 per side keeps squared_density * 4 below 2^64.
density : U64, U64 -> U64
density = |sum_squares, diagonal| {
    squared_density = sum_squares * 1000000
    floor = root(squared_density) / diagonal
    edge = (2 * floor + 1) * diagonal
    if 4 * squared_density >= edge * edge { floor + 1 } else { floor }
}

# Largest component is 16384 * 100000, whose square times four fits U64.
dimension : U64, U64, U64 -> U64
dimension = |pixels, diagonal, sum_squares| {
    numerator = pixels * diagonal
    squared = numerator * numerator
    floor = root(squared / sum_squares)
    edge = 2 * floor + 1
    if 4 * squared >= edge * edge * sum_squares { floor + 1 } else { floor }
}

bounded_scale : U64, U64 -> U64
bounded_scale = |pixels, scale| {
    result = (pixels * scale + 50) / 100
    if result < 1 { 1 } else { result }
}

lines : Model -> List(Str)
lines = |m| {
    if m.px == 0 { [] } else {
        squared = m.px * m.px + m.py * m.py
        aspect = match Ratio.reduce(m.px, m.py) {
            Ok(ratio) => "${ratio.numerator.to_str()}:${ratio.denominator.to_str()}"
            Err(_) => "unavailable"
        }
        w = dimension(m.px, m.diagonal, squared)
        h = dimension(m.py, m.diagonal, squared)
        ppi = density(squared, m.diagonal)
        sx = bounded_scale(m.px, m.scale)
        sy = bounded_scale(m.py, m.scale)
        scaled_ppi = density(sx * sx + sy * sy, m.diagonal)
        [
            "Density: ${fixed(ppi, 10)} PPI",
            "Aspect ratio: ${aspect}",
            "Physical size: ${fixed(w, 100)} by ${fixed(h, 100)} in",
            "At ${m.scale.to_str()}%: ${sx.to_str()} by ${sy.to_str()} px (${fixed(scaled_ppi, 10)} PPI on this panel)",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.px == 0 { "" } else {
    "screen ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.diagonal, 100)} ${m.scale.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "screen ") { update(init(0), 1, text) } else { init(0) }

## Oracle: sqrt(1920² + 1080²) / 24 = 91.7878... PPI at 16:9.
expect lines(example(init(0))) == [
    "Density: 91.8 PPI", "Aspect ratio: 16:9", "Physical size: 20.92 by 11.77 in",
    "At 50%: 960 by 540 px (45.9 PPI on this panel)",
]
## A 3-4-5 triangle is exact, including its portrait aspect.
expect lines(restore("screen 3 4 5")) == [
    "Density: 1.0 PPI", "Aspect ratio: 3:4", "Physical size: 3.00 by 4.00 in",
    "At 100%: 3 by 4 px (1.0 PPI on this panel)",
]
expect lines(init(0)) == [] and snapshot(init(0)) == ""
expect snapshot(restore("screen 16384 16384 1000.00 400")) == "screen 16384 16384 1000.00 400"
expect arg(lines(restore("screen 16384 16384 1000 400")), 3) == "At 400%: 65536 by 65536 px (92.7 PPI on this panel)"
expect List.all(["screen 0 1 1", "screen 1 16385 1", "screen 1.5 12 2", "screen 1 1 0", "screen 1 1 1000.01", "screen 1 1 2.123", "screen 1 1 2 0", "screen 1 1 2 401", "screen 1 nope 2", "screen 1 1"], |text| !restore(text).ok)
expect {
    m = example(init(3))
    rejected = update(m, 1, "screen not pixels")
    !rejected.ok and snapshot(rejected) == snapshot(m) and lines(rejected) == lines(m)
        and restore(snapshot(m)) == m and snapshot(update(m, 1, "reset")) == ""
        and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
        and Str.contains(view(m), title) and wants(m) == "{}"
}
