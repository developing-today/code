import lib.Ui
import lib.Line
import lib.RocJson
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

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    body = List.concat([Ui.heading(1, title)], List.map(lines(model), |line| Ui.text(line)))
    root = Ui.document([Ui.page(title, List.append(body, Ui.text(model.message)))])
    Ui.render_json(Ui.doc(title, root, [
        Ui.action("example", "example", "Try an example"),
        Ui.action("reset", "reset", "Start over"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(List.concat([title], List.append(lines(model), model.message)))

records : Model -> Str
records = |model| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "message", value: RocJson.String(model.message) },
    { key: "ok", value: RocJson.Bool(model.ok) },
    { key: "lines", value: RocJson.Array(List.map(lines(model), |line| RocJson.String(line))) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

arg : List(Str), U64 -> Str
arg = |args, index| List.get(args, index) ?? ""

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if List.len(Str.to_utf8(raw)) > 160 {
        { ..model, ok: Bool.False, message: "That line is too long." }
    } else {
        text = Str.trim(Line.sanitize(raw))
        if text == "reset" {
            init(0)
        } else if text == "example" {
            example(model)
        } else {
            words = List.keep_if(Str.split_on(text, " "), |word| word != "")
            apply(model, words)
        }
    }
}

Model : { goal : U64, saved : U64, weeks : U64, message : Str, ok : Bool }

title = "Savings Goal"
app_id = "savings-goal"
help = "Enter your goal, current savings and weeks left. Try plan 500 125 8"

init : U64 -> Model
init = |_seed| { goal: 0, saved: 0, weeks: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["plan", "500", "125", "8"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    goal = Portions.amount(arg(words, 1), 2)
    saved = Portions.amount(arg(words, 2), 2)
    weeks = Portions.amount(arg(words, 3), 0)
    if arg(words, 0) != "plan" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if goal == 0 or goal == Portions.invalid or saved == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use a positive goal and nonnegative savings, up to $999999.99." }
    } else if weeks < 1 or weeks > 5200 {
        { ..model, ok: Bool.False, message: "Choose 1 to 5200 whole weeks." }
    } else {
        { goal, saved, weeks, ok: Bool.True, message: "Assumes no interest or fees." }
    }
}

decimal : U64 -> Str
decimal = |cents| {
    whole = cents / 100
    part = cents % 100
    zero = if part < 10 { "0" } else { "" }
    "${whole.to_str()}.${zero}${part.to_str()}"
}

deposit : U64, U64 -> Str
deposit = |weeks, cents| {
    period = if weeks == 1 { "1 week" } else { "${weeks.to_str()} weeks" }
    "$${decimal(cents)} a week for ${period}"
}

## Each extra penny goes into one of the earliest deposits. This
## reaches the exact amount even when there are more weeks than cents.
lines : Model -> List(Str)
lines = |model| {
    if model.weeks == 0 {
        []
    } else if model.saved >= model.goal {
        ["Goal reached", "$${decimal(model.saved - model.goal)} above your goal"]
    } else {
        remaining = model.goal - model.saved
        each = remaining / model.weeks
        extra = remaining % model.weeks
        amount = "$${decimal(remaining)} left to save"
        if extra == 0 {
            [amount, deposit(model.weeks, each)]
        } else {
            [amount, deposit(extra, each + 1), "Then ${deposit(model.weeks - extra, each)}"]
        }
    }
}

snapshot : Model -> Str
snapshot = |m| if m.weeks == 0 { "" } else { "plan ${decimal(m.goal)} ${decimal(m.saved)} ${m.weeks.to_str()}" }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "plan ") { update(init(0), 1, text) } else { init(0) }

## Oracles: cents add to target, deadlines include all weeks, round-trip equality.
expect lines(example(init(0))) == ["$375.00 left to save", "$46.88 a week for 4 weeks", "Then $46.87 a week for 4 weeks"]
expect lines(update(init(0), 1, "plan 10 0 5")) == ["$10.00 left to save", "$2.00 a week for 5 weeks"]
expect lines(update(init(0), 1, "plan 1 0.99 2")) == ["$0.01 left to save", "$0.01 a week for 1 week", "Then $0.00 a week for 1 week"]
expect lines(update(init(0), 1, "plan 10 15 4")) == ["Goal reached", "$5.00 above your goal"]
expect !update(init(0), 1, "plan 0 0 5").ok
expect !update(init(0), 1, "plan 100 0 0").ok
expect !update(init(0), 1, "plan 100 -1 8").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Savings Goal")
