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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use 1 to 100 people and a whole tip percent. Omit currency and percent signs. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { cents : U64, people : U64, percent : U64, message : Str, ok : Bool }

title = "Bill Split"
app_id = "bill-split"
help = "Enter the bill, people and tip percent. Try split 42.50 3 18"

init : U64 -> Model
init = |_seed| { cents: 0, people: 0, percent: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["split", "42.50", "3", "18"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cents = Portions.amount(arg(words, 1), 2)
    people = Portions.amount(arg(words, 2), 0)
    percent = Portions.amount(arg(words, 3), 0)
    if arg(words, 0) != "split" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try split 42.50 3 18 for three people and an 18% tip." }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a bill from 0 to 999999.99 with up to two decimal places." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Choose 1 to 100 people." }
    } else if percent > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole tip percentage from 0 to 100." }
    } else {
        { cents, people, percent, ok: Bool.True, message: "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip." }
    }
}

decimal : U64 -> Str
decimal = |cents| {
    whole = cents / 100
    part = cents % 100
    zero = if part < 10 { "0" } else { "" }
    "${whole.to_str()}.${zero}${part.to_str()}"
}

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${decimal(cents)}" } else { "${count.to_str()} people pay $${decimal(cents)}" }
}

## Round the tip once. Each extra penny goes to a different person.
lines : Model -> List(Str)
lines = |model| {
    if model.people == 0 {
        []
    } else {
        tip = (model.cents * model.percent + 50) / 100
        total = model.cents + tip
        base = total / model.people
        extra = total % model.people
        header = ["Total: $${decimal(total)}", "Tip: $${decimal(tip)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

## Snapshot the validated input, never the calculated result.
snapshot : Model -> Str
snapshot = |model| if model.people == 0 { "" } else { "split ${decimal(model.cents)} ${model.people.to_str()} ${model.percent.to_str()}" }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "split ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact known splits, half-up tip rounding and round-trip equality.
expect lines(example(init(0))) == ["Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect lines(update(init(0), 1, "split 0.05 2 10")) == ["Total: $0.06", "Tip: $0.01", "2 people pay $0.03"]
expect !update(init(0), 1, "split 10 0 0").ok
expect !update(init(0), 1, "split 1.111 3 0").ok
expect !update(init(0), 1, "split 1 3 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "$16.72")
expect Str.contains(view(example(init(0))), "Bill Split")
