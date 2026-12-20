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
update = |model, _pid, raw| match Commands.read(raw, 4000) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 4000 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Count pasted text with count followed by the text. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Text Counter"
app_id = "text-counter"
help = "Enter count followed by your text to count its words, characters and sentences."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["count", "The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog.", "The", "dog", "was", "not", "amused."])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "count" {
        { ..model, ok: Bool.False, message: "Try count followed by the text to analyse." }
    } else if List.len(words) < 2 {
        { ..model, ok: Bool.False, message: "Enter some text after count." }
    } else {
        { words: List.drop_first(words, 1), ok: Bool.True, message: "Counted the text below." }
    }
}

## Words are the whitespace-separated tokens of the submitted line; the
## character count restores the single spaces between them.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        count = List.len(model.words)
        chars = List.fold(model.words, 0, |sum, word| sum + Str.count_utf8_bytes(word)) + (count - 1)
        sentences : U64
        sentences = List.fold(model.words, 0, |sum, word| sum + if ends_sentence(word) { 1 } else { 0 })
        top = top_word(model.words)
        [
            "Words: ${count.to_str()}",
            "Characters: ${chars.to_str()}",
            "Sentences: ${sentences.to_str()}",
            "Paragraphs: 1",
            "Lines: 1",
            "Reading time: ${decimal1(count * 3)} seconds at 200 wpm",
            "Speaking time: ${decimal1(count * 4)} seconds at 150 wpm",
            "Top word: ${top.word} (${top.count.to_str()})",
        ]
    }
}

ends_sentence : Str -> Bool
ends_sentence = |word| match List.last(Str.to_utf8(word)) {
    Ok(b) => b == 46 or b == 33 or b == 63
    Err(_) => Bool.False
}

## Normalise a token for frequency counting: ASCII-lowercase it and strip
## trailing sentence punctuation, so "Dog." and "dog" count together.
clean : Str -> Str
clean = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(drop_trailing_punct(bytes))
}

drop_trailing_punct : List(U8) -> List(U8)
drop_trailing_punct = |bytes| match List.last(bytes) {
    Ok(b) => if b == 46 or b == 44 or b == 33 or b == 63 or b == 59 or b == 58 { drop_trailing_punct(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => bytes
}

top_word : List(Str) -> { word : Str, count : U64 }
top_word = |words| {
    entries = List.fold(words, [], |acc, word| bump(acc, clean(word)))
    List.fold(entries, { word: "", count: 0 }, |best, entry| if entry.count > best.count { entry } else { best })
}

bump : List({ word : Str, count : U64 }), Str -> List({ word : Str, count : U64 })
bump = |entries, word| {
    if List.any(entries, |entry| entry.word == word) {
        List.map(entries, |entry| if entry.word == word { { ..entry, count: entry.count + 1 } } else { entry })
    } else {
        List.append(entries, { word, count: 1 })
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| if List.is_empty(model.words) { "" } else { Str.concat("count ", Str.join_with(model.words, " ")) }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "count ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the fixture paragraph counted by hand (14 words, 68 characters
## including the 13 spaces, 2 sentences, "the" three times), 200 wpm
## reading and 150 wpm speaking rates, and round-trip equality.
expect lines(example(init(0))) == ["Words: 14", "Characters: 68", "Sentences: 2", "Paragraphs: 1", "Lines: 1", "Reading time: 4.2 seconds at 200 wpm", "Speaking time: 5.6 seconds at 150 wpm", "Top word: the (3)"]
expect lines(update(init(0), 1, "count One")) == ["Words: 1", "Characters: 3", "Sentences: 0", "Paragraphs: 1", "Lines: 1", "Reading time: 0.3 seconds at 200 wpm", "Speaking time: 0.4 seconds at 150 wpm", "Top word: one (1)"]
expect !update(init(0), 1, "count").ok
expect !update(init(0), 1, "tally some words").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Top word: the (3)")
expect Str.contains(view(example(init(0))), "Text Counter")
