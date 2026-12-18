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
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use decode with one or more care symbol names. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Laundry & Fabric Care Symbol Decoder"
app_id = "laundry-symbols"
help = "Enter decode wash40 nobleach tumblelow to decode a label. Symbols: wash30, wash40, wash60, handwash, nowash, bleach, nobleach, tumblelow, tumble, notumble, ironlow, iron, ironhigh, noiron, dryclean, nodryclean."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["decode", "wash40", "nobleach", "tumblelow"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    symbols = List.drop_first(words, 1)
    if arg(words, 0) != "decode" {
        { ..model, ok: Bool.False, message: "Try decode wash40 nobleach tumblelow." }
    } else if List.is_empty(symbols) {
        { ..model, ok: Bool.False, message: "Enter decode followed by at least one care symbol name." }
    } else if List.all(symbols, |symbol| Str.is_empty(decode(symbol)) == Bool.False) {
        { words, ok: Bool.True, message: "Care label decoded. The decoded label is the saved entry." }
    } else {
        { ..model, ok: Bool.False, message: "Unknown care symbol. Try wash40, nobleach, tumblelow, iron or dryclean." }
    }
}

## The ISO care-symbol table, keyed by the short names used on the
## command line. An empty string means the name is not a known symbol,
## which the caller turns into a typed error.
decode : Str -> Str
decode = |symbol| match symbol {
    "wash30" => "Machine wash cold, at most 30 degrees C."
    "wash40" => "Machine wash warm, at most 40 degrees C."
    "wash60" => "Machine wash hot, at most 60 degrees C."
    "handwash" => "Hand wash only, at most 40 degrees C."
    "nowash" => "Do not wash."
    "bleach" => "Bleaching allowed."
    "nobleach" => "Do not bleach."
    "tumblelow" => "Tumble dry on low heat."
    "tumble" => "Tumble dry on normal heat."
    "notumble" => "Do not tumble dry."
    "ironlow" => "Iron on low heat, at most 110 degrees C."
    "iron" => "Iron on medium heat, at most 150 degrees C."
    "ironhigh" => "Iron on high heat, at most 200 degrees C."
    "noiron" => "Do not iron."
    "dryclean" => "Dry clean, any solvent."
    "nodryclean" => "Do not dry clean."
    _ => ""
}

lines : Model -> List(Str)
lines = |model| List.map(List.drop_first(model.words, 1), decode)

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "decode ") { update(init(0), 1, text) } else { init(0) }

## Oracle: the filed fixture label (wash 40, do not bleach, tumble low)
## decodes to exactly its three plain-language instructions, in order.
expect lines(example(init(0))) == ["Machine wash warm, at most 40 degrees C.", "Do not bleach.", "Tumble dry on low heat."]
expect lines(update(init(0), 1, "decode wash30 ironhigh dryclean")) == ["Machine wash cold, at most 30 degrees C.", "Iron on high heat, at most 200 degrees C.", "Dry clean, any solvent."]
expect lines(update(init(0), 1, "decode nowash")) == ["Do not wash."]
expect decode("handwash") == "Hand wash only, at most 40 degrees C."
expect decode("nodryclean") == "Do not dry clean."
expect !update(init(0), 1, "decode steamfresh").ok
expect !update(init(0), 1, "decode").ok
expect !update(init(0), 1, "wash40").ok
expect !update(init(0), 1, "decode wash40 bogus").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(update(init(0), 1, "decode wash40 nobleach tumblelow")), "Do not bleach.")
expect Str.contains(view(example(init(0))), "Laundry & Fabric Care Symbol Decoder")

# Portions is imported for parity with the sibling utility apps; the
# decoder itself is a pure table lookup with no arithmetic.
expect Portions.amount("40", 0) == 40
