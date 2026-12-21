import kit.Commands
import kit.Panel
import semver.VersionRange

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

    stdio_program : { init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }
    stdio_program = { init, update: |model, line| update(model, 1, line), view: stdio_view }
}

Model : {
    query : Str, expression : Str, highest : Str, results : List(Str),
    saved : List(Str), message : Str, ok : Bool,
}

app_id = "semver-range"
title = "SemVer Range Calculator"
help = "Enter check RANGE -- VERSION [VERSION ...]. Try example, save, load 1, clear-saved, or reset."
example_query = "check ^1.2.3 -- 1.2.3 1.9.0 2.0.0"
maximum_line : U64
maximum_line = 2048

init : U64 -> Model
init = |_seed| {
    query: "", expression: "", highest: "", results: [],
    saved: [], message: help, ok: Bool.True,
}

invalid : Model, Str -> Model
invalid = |model, message| { ..model, message, ok: Bool.False }

separator : List(Str), U64 -> U64
separator = |words, i| {
    if i >= List.len(words) or Commands.arg(words, i) == "--" { i }
    else { separator(words, i + 1) }
}

check : Model, List(Str) -> Model
check = |model, words| {
    rest = List.drop_first(words, 1)
    boundary = separator(rest, 0)
    candidates = List.drop_first(rest, boundary + 1)
    if boundary == 0 or boundary >= List.len(rest) or List.is_empty(candidates) or List.len(candidates) > 64 {
        invalid(model, "Use check RANGE -- VERSION with 1 to 64 versions.")
    } else {
        expression = Str.join_with(List.take_first(rest, boundary), " ")
        match VersionRange.highest(expression, candidates) {
            Err(InvalidRange) => invalid(model, "Enter one exact, caret, tilde, hyphen, or wildcard range.")
            Err(InvalidVersion) => invalid(model, "Each candidate must be a complete SemVer version, for example 1.2.3.")
            Ok(result) => {
                highest = match result {
                    Found(version) => version
                    NoMatch => "No match"
                }
                results = List.map(candidates, |candidate| {
                    status = if VersionRange.satisfies(expression, candidate) == Ok(Bool.True) { "match" } else { "outside range" }
                    "${candidate}: ${status}"
                })
                { ..model, expression, highest, results, query: Str.join_with(words, " "), message: "Range checked.", ok: Bool.True }
            }
        }
    }
}

load_index : Str -> U64
load_index = |text| match text {
    "1" => 0
    "2" => 1
    "3" => 2
    "4" => 3
    "5" => 4
    _ => 5
}

has_disallowed_control : Str -> Bool
has_disallowed_control = |text| {
    seen = List.fold(Str.to_utf8(text), { c2: Bool.False, found: Bool.False }, |state, byte| {
        c0_or_del = (byte < 32 and byte != 9 and byte != 10 and byte != 13) or byte == 127
        c1 = state.c2 and byte >= 128 and byte <= 159
        { c2: byte == 194, found: state.found or c0_or_del or c1 }
    })
    seen.found
}

check_text : Model, Str -> Model
check_text = |model, text| if has_disallowed_control(text) {
    invalid(model, "Remove invisible control characters and retry.")
} else match Commands.read(text, maximum_line) {
    Submit(words) => if Commands.arg(words, 0) == "check" {
        check(model, words)
    } else { invalid(model, help) }
    _ => invalid(model, help)
}

submit : Model, List(Str) -> Model
submit = |model, words| {
    name = Commands.arg(words, 0)
    count = List.len(words)
    if name == "check" {
        check(model, words)
    } else if name == "save" and count == 1 {
        if model.query == "" {
            invalid(model, "Check a range before saving it.")
        } else if List.any(model.saved, |query| query == model.query) {
            { ..model, message: "That query is already saved.", ok: Bool.True }
        } else if List.len(model.saved) >= 5 {
            invalid(model, "Five queries are saved. Use clear-saved to make room.")
        } else {
            { ..model, saved: List.append(model.saved, model.query), message: "Query saved.", ok: Bool.True }
        }
    } else if name == "load" and count == 2 {
        query = List.get(model.saved, load_index(Commands.arg(words, 1))) ?? ""
        if query == "" { invalid(model, "No saved query at that number.") } else { check_text(model, query) }
    } else if name == "clear-saved" and count == 1 {
        { ..model, saved: [], message: "Saved queries cleared; current result kept.", ok: Bool.True }
    } else {
        invalid(model, help)
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| if has_disallowed_control(raw) {
    invalid(model, "Remove invisible control characters and retry.")
} else match Commands.read(raw, maximum_line) {
    TooLong => invalid(model, "Use at most 2048 UTF-8 bytes in one command.")
    Multiline => invalid(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => check_text(model, example_query)
    Submit(words) => submit(model, words)
}

lines : Model -> List(Str)
lines = |model| {
    current = if model.query == "" { [] } else {
        List.concat(["Range: ${model.expression}", "Highest: ${model.highest}"], model.results)
    }
    history = saved_lines(model.saved, 0, [])
    List.concat(current, List.concat(["Saved queries:"], if List.is_empty(history) { ["None"] } else { history }))
}

saved_lines : List(Str), U64, List(Str) -> List(Str)
saved_lines = |saved, index, acc| match List.get(saved, index) {
    Err(_) => acc
    Ok(query) => saved_lines(saved, index + 1, List.append(acc, "${(index + 1).to_str()}: ${query}"))
}

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.with_help(panel(model), "Compare versions against a range")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| if model.query == "" { "" } else {
    Str.join_with(List.concat([model.query], model.saved), "\n")
}

restore : Str -> Model
restore = |text| {
    if text == "" or List.len(Str.to_utf8(text)) > 12300 {
        init(0)
    } else {
        rows = Str.split_on(text, "\n")
        current = check_text(init(0), List.first(rows) ?? "")
        if !current.ok { init(0) } else {
            saved = List.fold(List.take_first(List.drop_first(rows, 1), 5), [], |acc, row| {
                checked = check_text(init(0), row)
                if checked.ok and !List.any(acc, |query| query == checked.query) {
                    List.append(acc, checked.query)
                } else { acc }
            })
            { ..current, saved }
        }
    }
}

expect {
    model = update(init(0), 1, "example")
    model.highest == "1.9.0" and model.results == ["1.2.3: match", "1.9.0: match", "2.0.0: outside range"]
}

expect update(init(0), 1, "check ~1.2.3 -- 1.2.2 1.2.8 1.3.0").highest == "1.2.8"
expect update(init(0), 1, "check 1.0 - 2.3 -- 1.0.0 2.3.9 2.4.0").highest == "2.3.9"
expect update(init(0), 1, "check * -- 2.0.0-beta").highest == "No match"
expect update(init(0), 1, "check ^0.0.3 -- 0.0.3 0.0.4").highest == "0.0.3"

expect {
    valid = update(init(0), 1, "example")
    invalid_candidate = update(valid, 1, "check ^1.2.3 -- 1.9")
    unsupported = update(valid, 1, "check >=1 -- 1.2.3")
    !invalid_candidate.ok and !unsupported.ok and snapshot(valid) == snapshot(invalid_candidate) and lines(valid) == lines(unsupported)
}

expect {
    original = update(update(init(0), 1, "example"), 1, "save")
    changed = update(original, 1, "check ~1.2 -- 1.2.7 1.3.0")
    restored = restore(snapshot(changed))
    loaded = update(restored, 1, "load 1")
    restored == changed and view(restored) == view(changed) and loaded.highest == "1.9.0"
        and snapshot(update(loaded, 1, "reset")) == "" and List.is_empty(update(loaded, 1, "clear-saved").saved)
}

expect {
    original = update(init(0), 1, "example")
    original == restore(snapshot(original)) and Str.contains(records(original), app_id)
        and Str.contains(stdio_view(original), "Highest: 1.9.0") and wants(original) == "{}"
}

expect {
    valid = update(init(0), 1, "example")
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(Str.from_utf8_lossy([0]), "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot(rejected) == snapshot(valid)
        and rejected.message == "Remove invisible control characters and retry."
}

expect {
    valid = update(init(0), 1, "example")
    c1 = Str.from_utf8_lossy([194, 133])
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(c1, "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot(rejected) == snapshot(valid)
        and rejected.message == "Remove invisible control characters and retry."
}
