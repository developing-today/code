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
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Ingredient : { label : Str, amount : U64 }
Model : { base : U64, target : U64, items : List(Ingredient), message : Str, ok : Bool }

title = "Recipe Scaler"
app_id = "recipe-scaler"
help = "Use scale 4 6 1.5 cups flour to add or replace an ingredient. Use servings 4 8 to rescale everything or remove cups flour to delete that ingredient."

init : U64 -> Model
init = |_seed| { base: 1, target: 1, items: [], message: "Try scale 4 6 1.5 cups flour to turn four servings into six.", ok: Bool.True }

## Never change the cook's serving counts or ingredients to show an example.
example : Model -> Model
example = |model| {
    if List.is_empty(model.items) and model.base == 1 and model.target == 1 {
        apply(model, ["scale", "4", "6", "1.5", "cups", "flour"])
    } else {
        { ..model, ok: Bool.True, message: "Your recipe is unchanged. For example, scale 4 6 1.5 cups flour turns 1.5 cups into 2.25 cups." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    base = Portions.amount(arg(words, 1), 0)
    target = Portions.amount(arg(words, 2), 0)
    if command == "remove" {
        label = Str.join_with(List.drop_first(words, 1), " ")
        items = List.keep_if(model.items, |item| item.label != label)
        if List.len(items) == List.len(model.items) {
            { ..model, ok: Bool.False, message: "Use the exact ingredient name, including its unit." }
        } else {
            { ..model, items, ok: Bool.True, message: "Ingredient removed." }
        }
    } else if command != "scale" and command != "servings" {
        { ..model, ok: Bool.False, message: help }
    } else if base < 1 or base > 1000 or target < 1 or target > 1000 {
        { ..model, ok: Bool.False, message: "Enter whole serving counts from 1 to 1000." }
    } else if command == "servings" {
        if List.len(words) == 3 {
            { ..model, base, target, ok: Bool.True, message: "All ingredients scaled from ${base.to_str()} servings." }
        } else {
            { ..model, ok: Bool.False, message: "Try servings 4 6." }
        }
    } else {
        amount = Portions.amount(arg(words, 3), 3)
        label = Str.join_with(List.drop_first(words, 4), " ")
        if amount == 0 or amount == Portions.invalid {
            { ..model, ok: Bool.False, message: "Enter a quantity from 0.001 to 999999.999 with up to three decimal places." }
        } else if label == "" or List.len(Str.to_utf8(label)) > 60 {
            { ..model, ok: Bool.False, message: "Give the ingredient a short name with its unit, like cups flour." }
        } else {
            other = List.keep_if(model.items, |item| item.label != label)
            if List.len(other) >= 32 {
                { ..model, ok: Bool.False, message: "There is room for 32 ingredients. Remove one first." }
            } else {
                { base, target, items: List.append(other, { amount, label }), ok: Bool.True, message: "All ingredients scaled from ${base.to_str()} servings." }
            }
        }
    }
}

decimal : U64 -> Str
decimal = |amount| {
    whole = amount / 1000
    fraction = amount % 1000
    padded = fraction + 1000
    if fraction == 0 {
        whole.to_str()
    } else {
        digits = if fraction % 100 == 0 { padded / 100 } else if fraction % 10 == 0 { padded / 10 } else { padded }
        tail = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(digits.to_str()), 1))
        "${whole.to_str()}.${tail}"
    }
}

## Always scale from the original thousandths. Never feed rounded
## display values back into the ingredient list.
scaled : Model, Ingredient -> Str
scaled = |model, item| {
    numerator = item.amount * model.target
    rounded = (numerator + model.base / 2) / model.base
    quantity = if rounded == 0 { "<0.001" } else if numerator % model.base == 0 { decimal(rounded) } else { "about ${decimal(rounded)}" }
    "${quantity} ${item.label}"
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.items) {
        []
    } else {
        header = if model.target == 1 { "For 1 serving" } else { "For ${model.target.to_str()} servings" }
        List.prepend(List.map(model.items, |item| scaled(model, item)), header)
    }
}

snapshot : Model -> Str
snapshot = |model| {
    counts = "${model.base.to_str()} ${model.target.to_str()}"
    entries = List.map(model.items, |item| "scale ${counts} ${decimal(item.amount)} ${item.label}")
    Str.join_with(List.prepend(entries, "servings ${counts}"), "\n")
}

restore : Str -> Model
restore = |text| {
    if List.len(Str.to_utf8(text)) > 4096 or !Str.starts_with(text, "servings ") {
        init(0)
    } else {
        restored = List.fold(Str.split_on(text, "\n"), init(0), |acc, line| {
            if acc.ok { update(acc, 1, line) } else { acc }
        })
        if restored.ok and snapshot(restored) == text { restored } else { init(0) }
    }
}

## Oracles: proportional quantities and stability after save and rescale.
expect lines(example(init(0))) == ["For 6 servings", "2.25 cups flour"]
expect lines(update(init(0), 1, "scale 3 1 1 cup milk")) == ["For 1 serving", "about 0.333 cup milk"]
expect lines(update(init(0), 1, "scale 10 1 0.001 g salt")) == ["For 1 serving", "<0.001 g salt"]
expect !update(init(0), 1, "scale 0 1 5 g salt").ok
expect !update(init(0), 1, "scale 3 1 0 g salt").ok
expect {
    recipe = update(example(init(0)), 1, "scale 4 6 2 eggs")
    restored = restore(snapshot(recipe))
    lines(update(restored, 1, "servings 4 4")) == ["For 4 servings", "1.5 cups flour", "2 eggs"]
    and lines(update(restored, 1, "remove cups flour")) == ["For 6 servings", "3 eggs"]
}
expect Str.contains(records(example(init(0))), "2.25 cups flour")
expect Str.contains(view(example(init(0))), "Recipe Scaler")

## Oracle: requesting an example preserves custom counts and named ingredients.
expect {
    counts = update(init(0), 1, "servings 2 3")
    recipe = update(counts, 1, "scale 2 3 4 eggs")
    shown = update(recipe, 1, "example")
    snapshot(update(counts, 1, "example")) == snapshot(counts) and
        snapshot(shown) == snapshot(recipe) and lines(shown) == ["For 3 servings", "6 eggs"]
}
