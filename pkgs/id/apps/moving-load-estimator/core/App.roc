import kit.Commands
import kit.Panel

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
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply_add(apply_room(model, "kitchen", "2", "1", "0"), "sofa", "1")
    Submit(words) => submit(model, words)
}

Model : { entries : List(Str), message : Str, ok : Bool }

title = "Moving Box & Van Load Estimator"
app_id = "moving-load-estimator"
help = "Enter room with a name and small, medium and large box counts, or add with a furniture name and quantity. Try room kitchen 2 1 0"

init : U64 -> Model
init = |_seed| { entries: [], message: help, ok: Bool.True }

submit : Model, List(Str) -> Model
submit = |model, words| {
    verb = arg(words, 0)
    if verb == "room" and List.len(words) == 5 {
        apply_room(model, arg(words, 1), arg(words, 2), arg(words, 3), arg(words, 4))
    } else if verb == "add" and List.len(words) == 3 {
        apply_add(model, arg(words, 1), arg(words, 2))
    } else {
        { ..model, ok: Bool.False, message: "Try room kitchen 2 1 0 or add sofa 1. Furniture: sofa, armchair, table, bed, wardrobe, desk, bookshelf, tv, fridge, washer, bike, piano." }
    }
}

## Furniture volumes in litres. Zero means the name is not in the catalogue.
catalog : Str -> U64
catalog = |name| match name {
    "sofa" => 1500
    "armchair" => 500
    "table" => 800
    "bed" => 1800
    "wardrobe" => 1200
    "desk" => 700
    "bookshelf" => 600
    "tv" => 200
    "fridge" => 900
    "washer" => 600
    "bike" => 400
    "piano" => 2000
    _ => 0
}

## A whole number from 0 to 999, or the 99999 sentinel when malformed.
parse_count : Str -> U64
parse_count = |text| {
    bytes = Str.to_utf8(text)
    valid = !List.is_empty(bytes) and List.len(bytes) <= 3 and List.all(bytes, |b| b >= 48 and b <= 57)
    if valid {
        match U64.from_str(text) {
            Ok(value) => value
            Err(_) => 99999
        }
    } else {
        99999
    }
}

## Invalid input is a typed error in the panel: it never crashes and it
## leaves the previous inventory untouched.
apply_room : Model, Str, Str, Str, Str -> Model
apply_room = |model, name, small_text, medium_text, large_text| {
    small = parse_count(small_text)
    medium = parse_count(medium_text)
    large = parse_count(large_text)
    if name == "" or small > 999 or medium > 999 or large > 999 {
        { ..model, ok: Bool.False, message: "Enter room with a one-word name and box counts from 0 to 999. Try room kitchen 2 1 0" }
    } else {
        entry = "room ${name} ${small.to_str()} ${medium.to_str()} ${large.to_str()}"
        kept = List.keep_if(model.entries, |e| !Str.starts_with(e, "room ${name} "))
        { ..model, entries: List.append(kept, entry), ok: Bool.True, message: "Room ${name}: ${small.to_str()} small, ${medium.to_str()} medium, ${large.to_str()} large boxes." }
    }
}

apply_add : Model, Str, Str -> Model
apply_add = |model, name, qty_text| {
    qty = parse_count(qty_text)
    if catalog(name) == 0 {
        { ..model, ok: Bool.False, message: "Unknown furniture. Choose sofa, armchair, table, bed, wardrobe, desk, bookshelf, tv, fridge, washer, bike or piano." }
    } else if qty < 1 or qty > 99 {
        { ..model, ok: Bool.False, message: "Enter a quantity from 1 to 99. Try add sofa 1" }
    } else {
        existing = List.fold(model.entries, 0, |acc, e| {
            words = Str.split_on(e, " ")
            if arg(words, 0) == "item" and arg(words, 1) == name { parse_count(arg(words, 2)) } else { acc }
        })
        total_qty = existing + qty
        entry = "item ${name} ${total_qty.to_str()}"
        kept = List.keep_if(model.entries, |e| !Str.starts_with(e, "item ${name} "))
        { ..model, entries: List.append(kept, entry), ok: Bool.True, message: "Added ${qty.to_str()} x ${name} (${total_qty.to_str()} in total)." }
    }
}

Totals : { boxes : U64, small : U64, medium : U64, large : U64, furniture : U64, litres : U64 }

totals : Model -> Totals
totals = |model| List.fold(model.entries, { boxes: 0, small: 0, medium: 0, large: 0, furniture: 0, litres: 0 }, |acc, entry| {
    words = Str.split_on(entry, " ")
    if arg(words, 0) == "room" {
        small = parse_count(arg(words, 2))
        medium = parse_count(arg(words, 3))
        large = parse_count(arg(words, 4))
        { boxes: acc.boxes + small + medium + large, small: acc.small + small, medium: acc.medium + medium, large: acc.large + large, furniture: acc.furniture, litres: acc.litres + small * 30 + medium * 60 + large * 100 }
    } else if arg(words, 0) == "item" {
        qty = parse_count(arg(words, 2))
        { boxes: acc.boxes, small: acc.small, medium: acc.medium, large: acc.large, furniture: acc.furniture + qty, litres: acc.litres + catalog(arg(words, 1)) * qty }
    } else {
        acc
    }
})

pad3 : U64 -> Str
pad3 = |value| if value < 10 { "00${value.to_str()}" } else if value < 100 { "0${value.to_str()}" } else { value.to_str() }

cubic_metres : U64 -> Str
cubic_metres = |litres| "${(litres / 1000).to_str()}.${pad3(litres % 1000)}"

cubic_feet : U64 -> Str
cubic_feet = |litres| {
    tenths = (litres * 353147 + 500000) / 1000000
    "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"
}

van_class : U64 -> Str
van_class = |litres|
    if litres <= 1500 {
        "Car or hatchback"
    } else if litres <= 4000 {
        "Small van"
    } else if litres <= 9000 {
        "Medium van (Luton)"
    } else if litres <= 15000 {
        "Large van"
    } else if litres <= 30000 {
        "7.5-tonne truck"
    } else {
        "7.5-tonne truck, multiple loads"
    }

## One panel: the totals and recommendation, then the saved entries.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.entries) {
        []
    } else {
        t = totals(model)
        tape = (t.boxes + 9) / 10
        summary = [
            "Boxes: ${t.boxes.to_str()} (${t.small.to_str()} small, ${t.medium.to_str()} medium, ${t.large.to_str()} large)",
            "Furniture: ${t.furniture.to_str()} items",
            "Volume: ${cubic_metres(t.litres)} m3 (${cubic_feet(t.litres)} ft3)",
            "Van: ${van_class(t.litres)}",
            "Checklist: ${tape.to_str()} tape rolls, ${t.furniture.to_str()} blankets",
        ]
        List.concat(summary, List.map(model.entries, |entry| "Saved: ${entry}"))
    }
}

## Snapshot the canonical entries, never the derived totals.
snapshot : Model -> Str
snapshot = |model| Str.join_with(model.entries, "\n")

restore : Str -> Model
restore = |text| {
    step = |model, line| {
        words = Str.split_on(line, " ")
        if arg(words, 0) == "room" and List.len(words) == 5 {
            apply_room(model, arg(words, 1), arg(words, 2), arg(words, 3), arg(words, 4))
        } else if arg(words, 0) == "item" and List.len(words) == 3 {
            apply_add(model, arg(words, 1), arg(words, 2))
        } else {
            model
        }
    }
    done = List.fold(Str.split_on(text, "\n"), init(0), step)
    { ..done, message: help, ok: Bool.True }
}

## Oracles: the filed worked example (hand-computed: 2 small + 1 medium
## boxes = 120 litres, one sofa = 1500 litres, total 1.620 m3), van
## boundaries, malformed input, and the snapshot/restore round-trip.
example_model : Model
example_model = apply_add(apply_room(init(0), "kitchen", "2", "1", "0"), "sofa", "1")

expect totals(example_model).litres == 1620 and totals(example_model).boxes == 3 and totals(example_model).furniture == 1
expect cubic_metres(1620) == "1.620" and cubic_feet(1620) == "57.2"
expect van_class(1620) == "Small van" and van_class(1500) == "Car or hatchback" and van_class(1501) == "Small van" and van_class(30001) == "7.5-tonne truck, multiple loads"
expect List.contains(lines(example_model), "Volume: 1.620 m3 (57.2 ft3)")
expect List.contains(lines(example_model), "Checklist: 1 tape rolls, 1 blankets")
expect {
    twice = apply_add(example_model, "sofa", "2")
    totals(twice).furniture == 3 and totals(twice).litres == 4620
}
expect {
    replaced = apply_room(example_model, "kitchen", "0", "0", "1")
    totals(replaced).boxes == 1 and totals(replaced).litres == 1600
}
expect !update(init(0), 1, "add dragon 1").ok
expect !update(init(0), 1, "room kitchen 2 x 0").ok
expect update(init(0), 1, "add dragon 1").entries == []
expect restore(snapshot(example_model)).entries == example_model.entries
expect Str.contains(records(example_model), "1.620")
expect Str.contains(view(example_model), "Moving Box & Van Load Estimator")
