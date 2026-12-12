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

Model : { start : U64, finish : U64, pause : U64, count : U64, message : Str, ok : Bool }

title = "Shift Hours"
app_id = "shift-hours"
help = "Enter start, end, unpaid minutes and shifts. Try shift 22:30 06:15 30 4"

init : U64 -> Model
init = |_seed| { start: 0, finish: 0, pause: 0, count: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["shift", "22:30", "06:15", "30", "4"])

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = arg(parts, 0)
    mm = arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

## Valid clocks are 0..1439, so adding a day before subtraction
## makes the unsigned calculation work on both sides of midnight.
elapsed : U64, U64 -> U64
elapsed = |start, finish| (finish + 1440 - start) % 1440

apply : Model, List(Str) -> Model
apply = |model, words| {
    start = clock(arg(words, 1))
    finish = clock(arg(words, 2))
    pause = Portions.amount(arg(words, 3), 0)
    count = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "shift" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if start == Portions.invalid or finish == Portions.invalid {
        { ..model, ok: Bool.False, message: "Use two 24-hour times from 00:00 to 23:59." }
    } else if start == finish {
        { ..model, ok: Bool.False, message: "Choose different start and end times." }
    } else if pause >= elapsed(start, finish) {
        { ..model, ok: Bool.False, message: "Use whole unpaid minutes shorter than the shift." }
    } else if count < 1 or count > 31 {
        { ..model, ok: Bool.False, message: "Choose 1 to 31 identical shifts." }
    } else {
        { start, finish, pause, count, ok: Bool.True, message: "Uses clock times without daylight saving adjustments." }
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

time_text : U64 -> Str
time_text = |n| "${pair(n / 60)}:${pair(n % 60)}"

duration : U64 -> Str
duration = |n| {
    hours = n / 60
    minutes = n % 60
    hundredths = (n * 100 + 30) / 60
    whole = hundredths / 100
    "${hours.to_str()} h ${minutes.to_str()} min (${whole.to_str()}.${pair(hundredths % 100)} hours)"
}

## Multiply minutes first. Three 20-minute shifts are 1.00 hours,
## even when each shift displays as 0.33 hours.
lines : Model -> List(Str)
lines = |m| {
    if m.count == 0 or !m.ok {
        []
    } else {
        worked = elapsed(m.start, m.finish) - m.pause
        kind = if m.start > m.finish { "Overnight shift" } else { "Same-day shift" }
        [
            "Per shift: ${duration(worked)}",
            "Total: ${duration(worked * m.count)}",
            kind,
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.count == 0 { "" } else {
    "shift ${time_text(m.start)} ${time_text(m.finish)} ${m.pause.to_str()} ${m.count.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "shift ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-counted minutes crossing midnight and final-only rounding.
expect lines(example(init(0))) == ["Per shift: 7 h 15 min (7.25 hours)", "Total: 29 h 0 min (29.00 hours)", "Overnight shift"]
expect lines(restore("shift 09:00 09:20 0 3")) == ["Per shift: 0 h 20 min (0.33 hours)", "Total: 1 h 0 min (1.00 hours)", "Same-day shift"]
expect lines(restore("shift 23:59 00:00 0 31")) == ["Per shift: 0 h 1 min (0.02 hours)", "Total: 0 h 31 min (0.52 hours)", "Overnight shift"]
expect !restore("shift 15:30 15:30 0 1").ok
expect !restore("shift 09:00 09:30 30 1").ok
expect !restore("shift 9:00 11:30 0 1").ok
expect !restore("shift 23:59 24:00 0 1").ok
expect !restore("shift 09:00 16:60 0 1").ok
expect !restore("shift 09:00 16:00 0.5 1").ok
expect !restore("shift 09:00 16:00 0 32").ok
expect !restore("shift 09:00 16:00 0 0").ok
expect snapshot(restore("shift 00:01 23:59 1 31")) == "shift 00:01 23:59 1 31"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Shift Hours")
