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
        Ui.action("example", "example", "Try an example"),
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

Model : { length_ft : U64, width_ft : U64, coverage : U64, price : U64, extra : U64, message : Str, ok : Bool }

title = "Floor Pack"
app_id = "floor-pack"
help = "Enter length and width in feet, sq ft per box, price per box and extra percent. Try floor 15 12 20 36.50 10"

init : U64 -> Model
init = |_seed| { length_ft: 0, width_ft: 0, coverage: 0, price: 0, extra: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["floor", "15", "12", "20", "36.50", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    length_ft = Portions.amount(arg(words, 1), 2)
    width_ft = Portions.amount(arg(words, 2), 2)
    coverage = Portions.amount(arg(words, 3), 2)
    price = Portions.amount(arg(words, 4), 2)
    extra = Portions.amount(arg(words, 5), 0)
    if arg(words, 0) != "floor" or List.len(words) != 6 {
        { ..model, ok: Bool.False, message: help }
    } else if length_ft == 0 or length_ft > 99999 or width_ft == 0 or width_ft > 99999 {
        { ..model, ok: Bool.False, message: "Enter each dimension from 0.01 to 999.99 feet." }
    } else if coverage == 0 or coverage > 999999 {
        { ..model, ok: Bool.False, message: "Enter 0.01 to 9999.99 square feet per box." }
    } else if price > 999999 {
        { ..model, ok: Bool.False, message: "Enter a price between $0 and $9999.99 per box." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, message: "Choose a whole percentage from 0 to 100 for cuts." }
    } else {
        { length_ft, width_ft, coverage, price, extra, ok: Bool.True, message: "Extra area includes cuts. Total is before tax." }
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

## Retain area in ten-thousandths of a square foot until after the cut allowance.
## Even the maximum price times the most boxes stays below 2e14 cents.
lines : Model -> List(Str)
lines = |m| {
    if m.coverage == 0 or !m.ok {
        []
    } else {
        area = m.length_ft * m.width_ft
        per_box = m.coverage * 100
        denominator = per_box * 100
        boxes = (area * (100 + m.extra) + denominator - 1) / denominator
        spare = boxes * per_box - area
        buy = if boxes == 1 { "Buy 1 box" } else { "Buy ${boxes.to_str()} boxes" }
        [
            buy,
            "Total: $${hundredths(boxes * m.price)}",
            "Floor area: ${area_text(area)} sq ft",
            "Extra area: ${area_text(spare)} sq ft",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.coverage == 0 { "" } else {
    "floor ${hundredths(m.length_ft)} ${hundredths(m.width_ft)} ${hundredths(m.coverage)} ${hundredths(m.price)} ${m.extra.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "floor ") { update(init(0), 1, text) } else { init(0) }

## Oracles: whole packages, exact coverage and one fraction past the boundary.
expect lines(example(init(0))) == ["Buy 10 boxes", "Total: $365.00", "Floor area: 180.00 sq ft", "Extra area: 20.00 sq ft"]
expect lines(restore("floor 0.01 0.01 0.01 2 0")) == ["Buy 1 box", "Total: $2.00", "Floor area: 0.0001 sq ft", "Extra area: 0.0099 sq ft"]
expect lines(restore("floor 1 1 1 0 0")) == ["Buy 1 box", "Total: $0.00", "Floor area: 1.00 sq ft", "Extra area: 0.00 sq ft"]
expect lines(restore("floor 1 1 1 2 1")) == ["Buy 2 boxes", "Total: $4.00", "Floor area: 1.00 sq ft", "Extra area: 1.00 sq ft"]
expect lines(restore("floor 1.25 0.80 1.25 2 25")) == ["Buy 1 box", "Total: $2.00", "Floor area: 1.00 sq ft", "Extra area: 0.25 sq ft"]
expect !restore("floor 1 1 0 4 0").ok
expect !restore("floor 1 1 10000 4 0").ok
expect !restore("floor 1 1 1 0.005 0").ok
expect !restore("floor 1 1 1 10000 0").ok
expect !restore("floor 1000 1 1 2 0").ok
expect !restore("floor 1 0 1 2 0").ok
expect !restore("floor 1 1 1 2 101").ok
expect !restore("floor 1 1 1 2 0.5").ok
expect !restore("floor 1 1").ok
expect snapshot(restore("floor 1 2 3 4 5")) == "floor 1.00 2.00 3.00 4.00 5"
expect snapshot(update(example(init(0)), 1, "floor bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "floor bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Floor Pack")
expect Str.contains(records(example(init(0))), "$365.00")
expect Str.contains(stdio_view(example(init(0))), "Buy 10 boxes")
