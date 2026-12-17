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
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Mix materials by volume parts. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Compost Ratio Calculator"
app_id = "compost-ratio"
help = "Enter mix grass 2 leaves 1 to estimate the pile's carbon-to-nitrogen ratio."
materials = "grass, leaves, straw, coffee, scraps, manure, wood or cardboard"

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["mix", "grass", "2", "leaves", "1"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    pairs = List.drop_first(words, 1)
    if arg(words, 0) != "mix" {
        { ..model, ok: Bool.False, message: "Try mix grass 2 leaves 1." }
    } else if List.len(pairs) < 2 or List.len(pairs) % 2 != 0 {
        { ..model, ok: Bool.False, message: "Enter mix followed by material and parts pairs, like mix grass 2 leaves 1." }
    } else if valid_pairs(pairs) {
        { words, ok: Bool.True, message: "Mix estimated." }
    } else {
        { ..model, ok: Bool.False, message: "Use materials ${materials}, with whole parts from 1 to 100." }
    }
}

valid_pairs : List(Str) -> Bool
valid_pairs = |pairs| match pairs {
    [] => Bool.True
    [name, parts, .. as rest] => ratio(name) != invalid_ratio and parts_ok(parts) and valid_pairs(rest)
    _ => Bool.False
}

invalid_ratio : U64
invalid_ratio = 0

## Typical carbon-to-nitrogen ratios by volume for common materials
## (published composting references): grass clippings 19:1, dry leaves
## 60:1, straw 80:1, coffee grounds 20:1, kitchen scraps 15:1, manure
## 15:1, wood chips 400:1, cardboard 350:1.
ratio : Str -> U64
ratio = |name| match name {
    "grass" => 19
    "leaves" => 60
    "straw" => 80
    "coffee" => 20
    "scraps" => 15
    "manure" => 15
    "wood" => 400
    "cardboard" => 350
    _ => invalid_ratio
}

parts_ok : Str -> Bool
parts_ok = |text| {
    value = Portions.amount(text, 0)
    value != Portions.invalid and value >= 1 and value <= 100
}

## The combined ratio is the volume-weighted mean of the material
## ratios, in tenths, rounded once at the end.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        totals = List.fold(pairs_of(model.words), { weighted: 0, parts: 0 }, |acc, pair| { weighted: acc.weighted + pair.ratio * pair.parts, parts: acc.parts + pair.parts })
        tenths = (totals.weighted * 10 + totals.parts / 2) / totals.parts
        guidance = if tenths < 250 {
            "Too green: add browns such as leaves, straw or cardboard."
        } else if tenths <= 350 {
            "In the ideal 25:1 to 35:1 band for hot composting."
        } else {
            "Too brown: add greens such as grass, scraps or manure."
        }
        [
            "Combined C:N ratio: ${decimal1(tenths)}:1",
            guidance,
            "Total volume: ${totals.parts.to_str()} parts",
            "Moisture: keep the pile damp throughout, like a wrung-out sponge.",
        ]
    }
}

pairs_of : List(Str) -> List({ ratio : U64, parts : U64 })
pairs_of = |words| collect_pairs(List.drop_first(words, 1))

collect_pairs : List(Str) -> List({ ratio : U64, parts : U64 })
collect_pairs = |pairs| match pairs {
    [] => []
    [name, parts, .. as rest] => List.prepend(collect_pairs(rest), { ratio: ratio(name), parts: Portions.amount(parts, 0) })
    _ => []
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "mix ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixture by hand — two parts grass (19:1) and one
## part dry leaves (60:1) give (2 * 19 + 60) / 3 = 32.7:1, inside the
## ideal band near the 30:1 target — plus a greens-only and a
## browns-only mix, and round-trip equality.
expect lines(example(init(0))) == ["Combined C:N ratio: 32.7:1", "In the ideal 25:1 to 35:1 band for hot composting.", "Total volume: 3 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
expect lines(update(init(0), 1, "mix grass 1")) == ["Combined C:N ratio: 19.0:1", "Too green: add browns such as leaves, straw or cardboard.", "Total volume: 1 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
expect lines(update(init(0), 1, "mix wood 1")) == ["Combined C:N ratio: 400.0:1", "Too brown: add greens such as grass, scraps or manure.", "Total volume: 1 parts", "Moisture: keep the pile damp throughout, like a wrung-out sponge."]
expect !update(init(0), 1, "mix plastic 1").ok
expect !update(init(0), 1, "mix grass 0").ok
expect !update(init(0), 1, "mix grass").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "32.7:1")
expect Str.contains(view(example(init(0))), "Compost Ratio Calculator")
