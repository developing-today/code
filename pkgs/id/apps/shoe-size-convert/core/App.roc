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
    Help => { ..model, ok: Bool.True, message: "Use shoe for shoe sizes or clothing for letter sizes. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Shoe & Clothing Size Converter"
app_id = "shoe-size-convert"
help = "Enter shoe men 9 or shoe women 8 for shoe sizes, or clothing M for a letter size."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["shoe", "men", "9"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "shoe" {
        apply_shoe(model, words)
    } else if arg(words, 0) == "clothing" {
        apply_clothing(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try shoe men 9, shoe women 8 or clothing M." }
    }
}

## Shoe sizes are tenths of a US size (Portions, one decimal place) in
## half-size steps. The conversion offsets are the standard published
## table anchors, exact in tenths: men's UK = US - 0.5, EU = US + 33.5,
## JP = US + 18.0 cm; women's UK = US - 2.0, EU = US + 31.0,
## JP = US + 16.5 cm.
apply_shoe : Model, List(Str) -> Model
apply_shoe = |model, words| {
    us = Portions.amount(arg(words, 2), 1)
    kind = arg(words, 1)
    if List.len(words) != 3 or (kind != "men" and kind != "women") {
        { ..model, ok: Bool.False, message: "Enter shoe, then men or women, then the US size, like shoe men 9." }
    } else if us == Portions.invalid or us % 5 != 0 {
        { ..model, ok: Bool.False, message: "Enter the US size in half-size steps, like 9 or 9.5." }
    } else if kind == "men" and (us < 50 or us > 160) {
        { ..model, ok: Bool.False, message: "Enter a men's US size from 5 to 16." }
    } else if kind == "women" and (us < 40 or us > 130) {
        { ..model, ok: Bool.False, message: "Enter a women's US size from 4 to 13." }
    } else {
        { words, ok: Bool.True, message: "Shoe sizes converted." }
    }
}

apply_clothing : Model, List(Str) -> Model
apply_clothing = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter clothing, then a letter size, like clothing M." }
    } else if Str.is_empty(clothing_eu(arg(words, 1))) {
        { ..model, ok: Bool.False, message: "Use a clothing letter size: S, M, L, XL or XXL." }
    } else {
        { words, ok: Bool.True, message: "Clothing sizes converted." }
    }
}

## Men's suit / general letter table: EU numeric sizes by letter.
clothing_eu : Str -> Str
clothing_eu = |letter| match letter {
    "S" => "46"
    "M" => "48"
    "L" => "50"
    "XL" => "52"
    "XXL" => "54"
    _ => ""
}

clothing_jp : Str -> Str
clothing_jp = |letter| match letter {
    "S" => "M"
    "M" => "L"
    "L" => "XL"
    "XL" => "XXL"
    "XXL" => "3XL"
    _ => ""
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "shoe" {
        shoe_lines(model.words)
    } else {
        clothing_lines(model.words)
    }
}

shoe_lines : List(Str) -> List(Str)
shoe_lines = |words| {
    us = Portions.amount(arg(words, 2), 1)
    if arg(words, 1) == "men" {
        [
            "US men's ${decimal1(us)}",
            "UK ${decimal1(us - 5)}",
            "EU ${decimal1(us + 335)}",
            "JP ${decimal1(us + 180)} cm",
        ]
    } else {
        [
            "US women's ${decimal1(us)}",
            "UK ${decimal1(us - 20)}",
            "EU ${decimal1(us + 310)}",
            "JP ${decimal1(us + 165)} cm",
        ]
    }
}

clothing_lines : List(Str) -> List(Str)
clothing_lines = |words| {
    letter = arg(words, 1)
    [
        "US ${letter}",
        "UK ${letter}",
        "EU ${clothing_eu(letter)}",
        "JP ${clothing_jp(letter)}",
    ]
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "shoe ") or Str.starts_with(text, "clothing ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixtures — US men's 9 is UK 8.5 and EU 42.5, and
## US women's 8 is EU 39 — plus the JP centimetre anchors (men's 9 is
## 27.0 cm, women's 8 is 24.5 cm) from the standard conversion tables.
expect lines(example(init(0))) == ["US men's 9.0", "UK 8.5", "EU 42.5", "JP 27.0 cm"]
expect lines(update(init(0), 1, "shoe women 8")) == ["US women's 8.0", "UK 6.0", "EU 39.0", "JP 24.5 cm"]
expect lines(update(init(0), 1, "shoe men 10.5")) == ["US men's 10.5", "UK 10.0", "EU 44.0", "JP 28.5 cm"]
expect lines(update(init(0), 1, "clothing M")) == ["US M", "UK M", "EU 48", "JP L"]
expect lines(update(init(0), 1, "clothing XXL")) == ["US XXL", "UK XXL", "EU 54", "JP 3XL"]
expect !update(init(0), 1, "shoe men 9.3").ok
expect !update(init(0), 1, "shoe men 20").ok
expect !update(init(0), 1, "shoe kids 9").ok
expect !update(init(0), 1, "clothing XS").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "clothing M"))) == update(init(0), 1, "clothing M")
expect Str.contains(records(update(init(0), 1, "shoe women 8")), "EU 39.0")
expect Str.contains(view(example(init(0))), "Shoe & Clothing Size Converter")
