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
        Ui.action("example", "example", "Try a two-week reading plan"),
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

Model : { pages : U64, done : U64, days : U64, pace : U64, message : Str, ok : Bool }

title = "Reading Pace"
app_id = "reading-pace"
help = "Enter book length, pages finished, available days and pages per hour. Try read 320 72 14 30"

init : U64 -> Model
init = |_seed| { pages: 0, done: 0, days: 0, pace: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["read", "320", "72", "14", "30"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    pages = Portions.amount(arg(words, 1), 0)
    done = Portions.amount(arg(words, 2), 0)
    days = Portions.amount(arg(words, 3), 0)
    pace = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "read" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if pages == 0 or pages > 999999 {
        { ..model, ok: Bool.False, message: "Use 1 to 999999 pages." }
    } else if done > pages {
        { ..model, ok: Bool.False, message: "Pages finished cannot exceed the book length." }
    } else if days == 0 or days > 365 {
        { ..model, ok: Bool.False, message: "Choose 1 to 365 reading days." }
    } else if pace == 0 or pace > 1000 {
        { ..model, ok: Bool.False, message: "Enter 1 to 1000 pages per hour." }
    } else {
        { pages, done, days, pace, ok: Bool.True, message: "Update pages finished and days left to make a new plan." }
    }
}

duration : U64, U64 -> Str
duration = |count, pace| {
    minutes = (count * 60 + pace - 1) / pace
    if minutes < 60 { "${minutes.to_str()} min" }
    else { "${(minutes / 60).to_str()} h ${(minutes % 60).to_str()} min" }
}

pages_text : U64 -> Str
pages_text = |n| if n == 1 { "1 page" } else { "${n.to_str()} pages" }

## The first remainder days get one extra page each. The cumulative
## target includes the already-finished prefix of the book.
through : Model, U64 -> U64
through = |m, day| {
    left = m.pages - m.done
    extra = left % m.days
    m.done + (left / m.days) * day + (if day < extra { day } else { extra })
}

segment : Model, U64, U64 -> Str
segment = |m, first, last| {
    per = through(m, first) - through(m, first - 1)
    label = if first == last { "Day ${first.to_str()}" } else { "Days ${first.to_str()} to ${last.to_str()}" }
    "${label} at ${pages_text(per)} per day (${duration(per, m.pace)}). Finish page ${through(m, last).to_str()}."
}

lines : Model -> List(Str)
lines = |m| {
    if m.pages == 0 or !m.ok { [] }
    else if m.pages == m.done { ["Book finished", "0 pages left"] }
    else {
        left = m.pages - m.done
        first = m.done + 1
        target = through(m, 1)
        today = if first == target { "Today, read page ${first.to_str()}" }
            else { "Today, read pages ${first.to_str()} to ${target.to_str()}" }
        extra = left % m.days
        plan =
            if extra == 0 { [segment(m, 1, m.days)] }
            else if left < m.days { [segment(m, 1, left), "Finish early on day ${left.to_str()}"] }
            else { [segment(m, 1, extra), segment(m, extra + 1, m.days)] }
        List.concat(["${pages_text(left)} left", today, "Estimated time remaining is ${duration(left, m.pace)}"], plan)
    }
}

snapshot : Model -> Str
snapshot = |m| if m.pages == 0 { "" } else {
    "read ${m.pages.to_str()} ${m.done.to_str()} ${m.days.to_str()} ${m.pace.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "read ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 248 = 10 * 18 + 4 * 17. The first interval ends after page 252.
expect lines(example(init(0))) == [
    "248 pages left", "Today, read pages 73 to 90", "Estimated time remaining is 8 h 16 min",
    "Days 1 to 10 at 18 pages per day (36 min). Finish page 252.",
    "Days 11 to 14 at 17 pages per day (34 min). Finish page 320.",
]
expect lines(restore("read 50 49 4 20")) == [
    "1 page left", "Today, read page 50", "Estimated time remaining is 3 min",
    "Day 1 at 1 page per day (3 min). Finish page 50.", "Finish early on day 1",
]
expect lines(restore("read 123 123 1 20")) == ["Book finished", "0 pages left"]
expect arg(lines(restore("read 500 0 2 20")), 3) == "Days 1 to 2 at 250 pages per day (12 h 30 min). Finish page 500."
expect duration(1, 1000) == "1 min" and duration(1, 7) == "9 min"
expect List.all(["read 0 0 10 2", "read 200 201 1 1", "read 50 2 0 5", "read 50 2 366 10", "read 10 0 3 0", "read 10 2 1 1001", "read 1 0 1.5 2", "read 1 0 1"], |text| !restore(text).ok)
expect List.all([1, 2, 5, 17, 42, 365], |days| {
    m = restore("read 999999 1 ${days.to_str()} 1000")
    through(m, 0) == 1 and through(m, days) == 999999 and restore(snapshot(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot(rejected) == snapshot(m)
    and restore(snapshot(m)) == m and snapshot(update(m, 1, "reset")) == ""
    and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
    and Str.contains(view(m), title) and wants(m) == "{}"
}
