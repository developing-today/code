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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use paper, photo or ring to look up a size. ${help}", { reset: init, example, apply })

Model : { words : List(Str), message : Str, ok : Bool }

title = "Paper, Photo & Ring Size Reference"
app_id = "paper-size-ref"
help = "Enter paper A4 for paper sizes, photo 4x6 for print sizes, or ring 7 for a ring size."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["paper", "A4"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "paper" {
        apply_lookup(model, words, paper_w(Commands.arg(words, 1)))
    } else if Commands.arg(words, 0) == "photo" {
        apply_lookup(model, words, photo_w(Commands.arg(words, 1)))
    } else if Commands.arg(words, 0) == "ring" {
        apply_ring(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try paper A4, photo 4x6 or ring 7." }
    }
}

apply_lookup : Model, List(Str), U64 -> Model
apply_lookup = |model, words, width| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter the command and one size name, like paper A4." }
    } else if width == 0 {
        { ..model, ok: Bool.False, message: "Unknown size. Paper: A0, A1, A2, A3, A4, A5, A6, letter, legal, tabloid. Photo: 4x6, 5x7, 8x10." }
    } else {
        { words, ok: Bool.True, message: "Size found." }
    }
}

apply_ring : Model, List(Str) -> Model
apply_ring = |model, words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter ring, then the US ring size, like ring 7." }
    } else if us == Portions.invalid or us % 5 != 0 or us < 30 or us > 130 {
        { ..model, ok: Bool.False, message: "Enter a US ring size from 3 to 13 in half-size steps." }
    } else {
        { words, ok: Bool.True, message: "Ring size converted." }
    }
}

## Paper dimensions in tenths of a millimetre (the ISO 216 A series and
## the North American sheet sizes at their exact inch definitions).
paper_w : Str -> U64
paper_w = |name| match name {
    "A0" => 8410
    "A1" => 5940
    "A2" => 4200
    "A3" => 2970
    "A4" => 2100
    "A5" => 1480
    "A6" => 1050
    "letter" => 2159
    "legal" => 2159
    "tabloid" => 2794
    _ => 0
}

paper_h : Str -> U64
paper_h = |name| match name {
    "A0" => 11890
    "A1" => 8410
    "A2" => 5940
    "A3" => 4200
    "A4" => 2970
    "A5" => 2100
    "A6" => 1480
    "letter" => 2794
    "legal" => 3556
    "tabloid" => 4318
    _ => 0
}

## Photo print widths in tenths of an inch.
photo_w : Str -> U64
photo_w = |name| match name {
    "4x6" => 40
    "5x7" => 50
    "8x10" => 80
    _ => 0
}

photo_h : Str -> U64
photo_h = |name| match name {
    "4x6" => 60
    "5x7" => 70
    "8x10" => 100
    _ => 0
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "paper" {
        paper_lines(model.words)
    } else if Commands.arg(model.words, 0) == "photo" {
        photo_lines(model.words)
    } else {
        ring_lines(model.words)
    }
}

paper_lines : List(Str) -> List(Str)
paper_lines = |words| {
    name = Commands.arg(words, 1)
    w = paper_w(name)
    h = paper_h(name)
    [
        "${name}: ${dim(w)} x ${dim(h)} mm",
        "${inch(w)} x ${inch(h)} in",
    ]
}

photo_lines : List(Str) -> List(Str)
photo_lines = |words| {
    name = Commands.arg(words, 1)
    w_in = photo_w(name)
    h_in = photo_h(name)
    [
        "Photo ${name}: ${decimal1(w_in)} x ${decimal1(h_in)} in",
        "${dim(w_in * 254 / 10)} x ${dim(h_in * 254 / 10)} mm",
    ]
}

ring_lines : List(Str) -> List(Str)
ring_lines = |words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    circ = (us * 255 + 36550) / 100
    diameter = (circ * 10000 + 15708) / 31416
    eu = (circ + 5) / 10
    [
        "US ring size ${decimal1(us)}",
        "Circumference: ${decimal1(circ)} mm",
        "Inside diameter: ${decimal1(diameter)} mm",
        "EU size: ${eu.to_str()}",
    ]
}

## Tenths of a millimetre, shown whole when exact.
dim : U64 -> Str
dim = |tenths| if tenths % 10 == 0 { (tenths / 10).to_str() } else { decimal1(tenths) }

## Hundredths of an inch from tenths of a millimetre:
## inches = mm / 25.4, computed exactly and rounded once.
inch : U64 -> Str
inch = |mm_tenths| decimal2((mm_tenths * 100 + 127) / 254)

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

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

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "paper ") or Str.starts_with(text, "photo ") or Str.starts_with(text, "ring ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixtures — A4 is 210 x 297 mm (8.27 x 11.69 in)
## and US ring size 7 is 54.4 mm in circumference (EU 54, 17.3 mm
## inside diameter). Letter is exactly 8.50 x 11.00 in by definition.
expect lines(example(init(0))) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
expect lines(update(init(0), 1, "paper letter")) == ["letter: 215.9 x 279.4 mm", "8.50 x 11.00 in"]
expect lines(update(init(0), 1, "paper A3")) == ["A3: 297 x 420 mm", "11.69 x 16.54 in"]
expect lines(update(init(0), 1, "photo 4x6")) == ["Photo 4x6: 4.0 x 6.0 in", "101.6 x 152.4 mm"]
expect lines(update(init(0), 1, "photo 8x10")) == ["Photo 8x10: 8.0 x 10.0 in", "203.2 x 254 mm"]
expect lines(update(init(0), 1, "ring 7")) == ["US ring size 7.0", "Circumference: 54.4 mm", "Inside diameter: 17.3 mm", "EU size: 54"]
expect lines(update(init(0), 1, "ring 5")) == ["US ring size 5.0", "Circumference: 49.3 mm", "Inside diameter: 15.7 mm", "EU size: 49"]
expect !update(init(0), 1, "paper A7").ok
expect !update(init(0), 1, "photo 6x8").ok
expect !update(init(0), 1, "ring 7.3").ok
expect !update(init(0), 1, "ring 20").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "ring 7"))) == update(init(0), 1, "ring 7")
expect Str.contains(records(update(init(0), 1, "paper A4")), "8.27 x 11.69 in")
expect Str.contains(view(example(init(0))), "Paper, Photo & Ring Size Reference")
