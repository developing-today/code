import kit.Commands
import kit.Panel
import textkit.AsciiWords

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
    Example => apply_convert(model, "Hello, World App!")
    Submit(words) => submit(model, words)
}

Model : { input : Str, saved : List(Str), message : Str, ok : Bool }

title = "Text Case & Slug Converter"
app_id = "case-slug-convert"
help = "Enter convert followed by text to see every case, the URL slug and identifier forms. Enter save to keep the current text. Try convert Hello, World App!"

init : U64 -> Model
init = |_seed| { input: "", saved: [], message: help, ok: Bool.True }

submit : Model, List(Str) -> Model
submit = |model, words| {
    verb = arg(words, 0)
    if verb == "convert" {
        apply_convert(model, Str.join_with(List.sublist(words, { start: 1, len: List.len(words) }), " "))
    } else if verb == "save" and List.len(words) == 1 {
        apply_save(model)
    } else {
        { ..model, ok: Bool.False, message: "Try convert followed by text, or save on its own. ${help}" }
    }
}

## Invalid input is a typed error in the panel: it never crashes and it
## leaves the previous input and saved entries untouched.
apply_convert : Model, Str -> Model
apply_convert = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Enter the text to convert after convert." }
    } else if List.is_empty(words_of(text)) {
        { ..model, ok: Bool.False, message: "That text has no letters or digits to convert. Try convert Hello, World App!" }
    } else {
        { ..model, input: text, ok: Bool.True, message: "Converted: ${slug(text)}" }
    }
}

apply_save : Model -> Model
apply_save = |model| {
    if model.input == "" {
        { ..model, ok: Bool.False, message: "Convert some text before saving it." }
    } else if List.contains(model.saved, model.input) {
        { ..model, ok: Bool.True, message: "Already saved: ${model.input}" }
    } else {
        { ..model, saved: List.append(model.saved, model.input), ok: Bool.True, message: "Saved: ${model.input}" }
    }
}

words_of : Str -> List(Str)
words_of = |source_text| AsciiWords.split(source_text, 4096) ?? []

slug : Str -> Str
slug = |source_text| AsciiWords.format_words(words_of(source_text), AsciiWords.Style.Kebab)

formats : Str -> List(Str)
formats = |source_text| {
    words = words_of(source_text)
    sentence = Str.join_with(List.map_with_index(words, |word, i|
        if i == 0 { AsciiWords.format_words([word], AsciiWords.Style.Title) } else { word }), " ")
    [
        "Sentence: ${sentence}",
        "Title: ${AsciiWords.format_words(words, AsciiWords.Style.Title)}",
        "camelCase: ${AsciiWords.format_words(words, AsciiWords.Style.Camel)}",
        "PascalCase: ${AsciiWords.format_words(words, AsciiWords.Style.Pascal)}",
        "snake_case: ${AsciiWords.format_words(words, AsciiWords.Style.Snake)}",
        "kebab-case: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
        "SCREAMING_SNAKE: ${AsciiWords.format_words(words, AsciiWords.Style.Constant)}",
        "Slug: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
    ]
}

## One panel: the converted forms for the current input, then the
## saved-entries section. Nothing is rendered before the first convert.
lines : Model -> List(Str)
lines = |model| {
    results = if model.input == "" { [] } else { formats(model.input) }
    List.concat(results, List.map(model.saved, |entry| "Saved: ${entry}"))
}

## Snapshot the input and the saved entries, never the derived formats.
## One entry per line; inputs are single-line commands, so no escaping
## is needed and restore reproduces the identical state.
snapshot : Model -> Str
snapshot = |model| {
    saved_lines = List.map(model.saved, |entry| "saved ${entry}")
    all = if model.input == "" { saved_lines } else { List.append(saved_lines, "input ${model.input}") }
    Str.join_with(all, "\n")
}

restore : Str -> Model
restore = |text| {
    step = |model, line| {
        words = Str.split_on(line, " ")
        rest = Str.join_with(List.sublist(words, { start: 1, len: List.len(words) }), " ")
        if arg(words, 0) == "saved" and rest != "" {
            { ..model, saved: List.append(model.saved, rest) }
        } else if arg(words, 0) == "input" and rest != "" {
            { ..model, input: rest }
        } else {
            model
        }
    }
    done = List.fold(Str.split_on(text, "\n"), init(0), step)
    { ..done, message: help, ok: Bool.True }
}

## Oracles: the filed worked example, boundary and malformed inputs,
## and the snapshot/restore round-trip.
expect slug("Hello, World App!") == "hello-world-app"
expect List.contains(formats("Hello, World App!"), "camelCase: helloWorldApp")
expect List.contains(formats("Hello, World App!"), "SCREAMING_SNAKE: HELLO_WORLD_APP")
expect List.contains(formats("helloWorldApp"), "Slug: hello-world-app")
expect List.contains(formats("already_snake-case 42"), "snake_case: already_snake_case_42")
expect !update(init(0), 1, "convert").ok
expect !update(init(0), 1, "convert !!!").ok
expect update(init(0), 1, "convert !!!").input == ""
expect update(init(0), 1, "save").ok == Bool.False
expect restore(snapshot(update(update(init(0), 1, "convert Hello, World App!"), 1, "save"))) == { input: "Hello, World App!", saved: ["Hello, World App!"], message: help, ok: Bool.True }
expect Str.contains(records(update(init(0), 1, "convert Hello, World App!")), "hello-world-app")
expect Str.contains(view(update(init(0), 1, "convert Hello, World App!")), "Text Case & Slug Converter")

expect {
    converted = update(init(0), 1, "convert HTTPServer2Mode")
    saved = update(converted, 1, "save")
    recovered = restore(snapshot(saved))
    converted.ok and converted.message == "Converted: http-server2-mode"
        and List.contains(formats(converted.input), "SCREAMING_SNAKE: HTTP_SERVER2_MODE")
        and List.contains(formats(converted.input), "PascalCase: HttpServer2Mode")
        and recovered.input == "HTTPServer2Mode" and recovered.saved == ["HTTPServer2Mode"]
}
