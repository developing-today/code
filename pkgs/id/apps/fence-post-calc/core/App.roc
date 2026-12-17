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

Model : { words : List(Str), message : Str, ok : Bool }

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

title = "Fence Post & Railing Spacing Calculator"
app_id = "fence-post-calc"
help = "Enter posts 12 1.8 for fence posts on a run, or balusters 2000 90 for railing balusters in millimetres."

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use posts for a fence run or balusters for a railing. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["posts", "12", "1.8"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "posts" {
        apply_posts(model, words)
    } else if arg(words, 0) == "balusters" {
        apply_balusters(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try posts 12 1.8 or balusters 2000 90." }
    }
}

## Lengths are centimetres (Portions with two places): 12 m is 1200 and a
## 1.8 m maximum spacing is 180. Bays are the ceiling of run / spacing, so
## the even spacing never exceeds the maximum.
apply_posts : Model, List(Str) -> Model
apply_posts = |model, words| {
    run = Portions.amount(arg(words, 1), 2)
    max_spacing = Portions.amount(arg(words, 2), 2)
    gate = if List.len(words) == 4 { Portions.amount(arg(words, 3), 2) } else { 0 }
    if List.len(words) != 3 and List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter posts, then run and maximum spacing in metres, plus an optional gate width." }
    } else if run == Portions.invalid or run < 1 {
        { ..model, ok: Bool.False, message: "Enter a run above 0 metres with up to two decimal places." }
    } else if max_spacing == Portions.invalid or max_spacing < 1 {
        { ..model, ok: Bool.False, message: "Enter a maximum spacing above 0 metres with up to two decimal places." }
    } else if gate == Portions.invalid or gate >= run {
        { ..model, ok: Bool.False, message: "Enter a gate width below the run, in metres with up to two decimal places." }
    } else {
        { words, ok: Bool.True, message: "Spacing computed." }
    }
}

apply_balusters : Model, List(Str) -> Model
apply_balusters = |model, words| {
    width = Portions.amount(arg(words, 1), 0)
    baluster = Portions.amount(arg(words, 2), 0)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter balusters, then the railing width and baluster width in millimetres." }
    } else if width == Portions.invalid or width < 1 {
        { ..model, ok: Bool.False, message: "Enter a railing width above 0 millimetres, whole numbers only." }
    } else if baluster == Portions.invalid or baluster < 1 or baluster >= width {
        { ..model, ok: Bool.False, message: "Enter a baluster width above 0 and below the railing width, whole millimetres only." }
    } else {
        { words, ok: Bool.True, message: "Balusters computed." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "posts" {
        posts_lines(model.words)
    } else {
        baluster_lines(model.words)
    }
}

posts_lines : List(Str) -> List(Str)
posts_lines = |words| {
    run = Portions.amount(arg(words, 1), 2)
    max_spacing = Portions.amount(arg(words, 2), 2)
    gate = if List.len(words) == 4 { Portions.amount(arg(words, 3), 2) } else { 0 }
    effective = run - gate
    bays = (effective + max_spacing - 1) / max_spacing
    spacing_mm = (effective * 10 + bays / 2) / bays
    base = ["Posts: ${(bays + 1).to_str()}", "Bays: ${bays.to_str()}", "Even spacing: ${decimal3(spacing_mm)} m"]
    if gate > 0 {
        List.append(base, "Gate opening deducted: ${decimal2(gate)} m; add one post at each side of the gate.")
    } else {
        base
    }
}

## The smallest baluster count whose n + 1 gaps (both ends included) each
## stay at or under 100 mm: n >= (width - 100) / (baluster + 100).
baluster_count : U64, U64 -> U64
baluster_count = |width, baluster| {
    if width <= 100 {
        0
    } else {
        (width - 100 + baluster + 99) / (baluster + 100)
    }
}

baluster_lines : List(Str) -> List(Str)
baluster_lines = |words| {
    width = Portions.amount(arg(words, 1), 0)
    baluster = Portions.amount(arg(words, 2), 0)
    count = baluster_count(width, baluster)
    clear = width - count * baluster
    gaps = count + 1
    gap = (clear + gaps / 2) / gaps
    [
        "Balusters: ${count.to_str()}",
        "Even gap: ${gap.to_str()} mm",
        "Meets the 100 mm maximum-gap rule.",
    ]
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "posts ") or Str.starts_with(text, "balusters ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand division. 12 m at a 1.8 m maximum: ceil(1200 / 180) = 7
## bays, 8 posts, 12000 mm / 7 = 1714 mm even spacing. A 2000 mm railing
## with 90 mm balusters needs 10 balusters: 1100 mm of clear space over
## 11 gaps is exactly 100 mm per gap.
expect lines(example(init(0))) == ["Posts: 8", "Bays: 7", "Even spacing: 1.714 m"]
expect lines(update(init(0), 1, "posts 10 2")) == ["Posts: 6", "Bays: 5", "Even spacing: 2.000 m"]
expect lines(update(init(0), 1, "posts 12 1.8 3")) == ["Posts: 6", "Bays: 5", "Even spacing: 1.800 m", "Gate opening deducted: 3.00 m; add one post at each side of the gate."]
expect lines(update(init(0), 1, "balusters 2000 90")) == ["Balusters: 10", "Even gap: 100 mm", "Meets the 100 mm maximum-gap rule."]
expect lines(update(init(0), 1, "balusters 1000 90")) == ["Balusters: 5", "Even gap: 92 mm", "Meets the 100 mm maximum-gap rule."]
expect !update(init(0), 1, "posts 0 1.8").ok
expect !update(init(0), 1, "posts 12 0").ok
expect !update(init(0), 1, "posts 12 1.8 12").ok
expect !update(init(0), 1, "balusters 90 90").ok
expect !update(init(0), 1, "balusters 2000.5 90").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "balusters 2000 90"))) == update(init(0), 1, "balusters 2000 90")
expect Str.contains(records(update(init(0), 1, "balusters 2000 90")), "Balusters: 10")
expect Str.contains(view(example(init(0))), "Fence Post & Railing Spacing Calculator")
