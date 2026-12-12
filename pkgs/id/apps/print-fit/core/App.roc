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
        Ui.action("example", "example", "Try a 10 by 8 print"),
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

Model : { px : U64, py : U64, width : U64, height : U64, message : Str, ok : Bool }

title = "Print Fit"
app_id = "print-fit"
help = "Enter width and height in pixels, then paper width and height in inches. Try print 3600 2400 10 8"

init : U64 -> Model
init = |_seed| { px: 0, py: 0, width: 0, height: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["print", "3600", "2400", "10", "8"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    px = Portions.amount(arg(words, 1), 0)
    py = Portions.amount(arg(words, 2), 0)
    width = Portions.amount(arg(words, 3), 2)
    height = Portions.amount(arg(words, 4), 2)
    if arg(words, 0) != "print" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if px < 1 or px > 999999 or py < 1 or py > 999999 {
        { ..model, ok: Bool.False, message: "Image dimensions must be 1 to 999999 whole pixels." }
    } else if width < 1 or width > 999999 or height < 1 or height > 999999 {
        { ..model, ok: Bool.False, message: "Use inches from 0.01 to 9999.99 with up to two decimal places." }
    } else {
        { px, py, width, height, ok: Bool.True, message: "Use the printable area after margins. Both layouts preserve the image shape." }
    }
}

fixed : U64 -> Str
fixed = |value| {
    cents = value % 100
    suffix = if cents < 10 { "0${cents.to_str()}" } else { cents.to_str() }
    "${(value / 100).to_str()}.${suffix}"
}

size_text : U64 -> Str
size_text = |n| if n == 0 { "under 0.01" } else { fixed(n) }

ppi : U64, U64 -> Str
ppi = |pixels, inches| {
    rate = pixels * 100 / inches
    if rate == 0 { "under 1 ppi" } else { "${rate.to_str()} ppi" }
}

## Compare aspect ratios before rounding. The limiting dimension for fit
## becomes the cropped dimension for fill. All products stay below 10^16.
lines : Model -> List(Str)
lines = |m| {
    if m.px == 0 or !m.ok { [] }
    else {
        x = m.px * m.height
        y = m.py * m.width
        wide = x > y
        w = if wide { m.width } else { (x + m.py / 2) / m.py }
        h = if wide { (y + m.px / 2) / m.px } else { m.height }
        fit = if wide { ppi(m.px, m.width) } else { ppi(m.py, m.height) }
        fill = if wide { ppi(m.py, m.height) } else { ppi(m.px, m.width) }
        # Report the total loss across both sides relative to the full image.
        larger = if wide { x } else { y }
        smaller = if wide { y } else { x }
        loss = ((larger - smaller) * 10000 + larger / 2) / larger
        amount = if loss == 0 { "under 0.01%" } else if loss == 10000 { "over 99.99%" } else { "${fixed(loss)}%" }
        side = if wide { "width" } else { "height" }
        crop = if x == y { "No cropping needed" } else { "Filling trims ${amount} of the image ${side}" }
        [
            "Fit the full photo at ${size_text(w)} by ${size_text(h)} in",
            "Fit resolution is ${fit}",
            "Fill the paper at ${fixed(m.width)} by ${fixed(m.height)} in",
            "Fill resolution is ${fill}",
            crop,
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.px == 0 { "" } else {
    "print ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.width)} ${fixed(m.height)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "print ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 3600 by 2400 fits 10 inches at 360 ppi. Filling 8 inches
## takes 300 ppi and trims 600 of 3600 pixels horizontally.
expect lines(example(init(0))) == [
    "Fit the full photo at 10.00 by 6.67 in", "Fit resolution is 360 ppi",
    "Fill the paper at 10.00 by 8.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image width",
]
expect lines(restore("print 2400 3600 8 10")) == [
    "Fit the full photo at 6.67 by 10.00 in", "Fit resolution is 360 ppi",
    "Fill the paper at 8.00 by 10.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image height",
]
expect arg(lines(restore("print 1200 1800 4 6")), 4) == "No cropping needed"
expect arg(lines(restore("print 999999 1 0.01 9999.99")), 4) == "Filling trims over 99.99% of the image width"
expect arg(lines(restore("print 999999 999998 1 1")), 4) == "Filling trims under 0.01% of the image width"
expect ppi(1, 200) == "under 1 ppi" and ppi(100, 300) == "33 ppi" and size_text(0) == "under 0.01"
expect snapshot(restore("print 1680 1050 8.5 11")) == "print 1680 1050 8.50 11.00"
expect List.all(["print 0 1200 8 10", "print 1200 0 8 10", "print 20.5 20 8 10", "print 1000000 1 1 1", "print 60 50 0.001 2", "print 60 50 0 2", "print 60 50 2 10000", "print 1 1 1"], |text| !restore(text).ok)
## Pixel input is a whole-number token. Exercise decimal normalization
## only in the two fields that take fractional inches.
expect List.all(["1", "13", "157", "999999"], |side| {
    m = restore("print ${side} ${side} 3.5 3.50")
    m.ok and snapshot(m) == "print ${side} ${side} 3.50 3.50" and
        arg(lines(m), 4) == "No cropping needed" and restore(snapshot(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot(rejected) == snapshot(m)
    and restore(snapshot(m)) == m and snapshot(update(m, 1, "reset")) == ""
    and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
    and Str.contains(view(m), title) and wants(m) == "{}"
}
