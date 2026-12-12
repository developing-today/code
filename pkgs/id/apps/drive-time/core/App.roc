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

Model : { depart : U64, miles : U64, speed : U64, stops : U64, message : Str, ok : Bool }

title = "Drive Time"
app_id = "drive-time"
help = "Enter departure, miles, average mph and stop minutes. Try drive 22:15 180 60 30"

init : U64 -> Model
init = |_seed| { depart: 0, miles: 0, speed: 0, stops: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["drive", "22:15", "180", "60", "30"])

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

apply : Model, List(Str) -> Model
apply = |model, words| {
    depart = clock(arg(words, 1))
    miles = Portions.amount(arg(words, 2), 2)
    speed = Portions.amount(arg(words, 3), 2)
    stops = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "drive" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if depart == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a departure time from 00:00 to 23:59." }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter 0.01 to 99999.99 miles." }
    } else if speed < 100 or speed > 99999 {
        { ..model, ok: Bool.False, message: "Enter an average speed from 1 to 999.99 mph." }
    } else if stops > 1440 {
        { ..model, ok: Bool.False, message: "Use whole stop minutes from 0 to 1440." }
    } else {
        { depart, miles, speed, stops, ok: Bool.True, message: "Rounds up to the next minute. Uses the departure time zone without clock changes." }
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

time_text : U64 -> Str
time_text = |n| "${pair(n / 60)}:${pair(n % 60)}"

duration : U64 -> Str
duration = |n| "${(n / 60).to_str()} h ${(n % 60).to_str()} min"

day_text : U64 -> Str
day_text = |n|
    if n == 0 { "same day" }
    else if n == 1 { "next day" }
    else { "${n.to_str()} days later" }

## The distance and speed have the same scale. Count full days before
## taking the clock remainder so trips longer than 24 hours stay clear.
lines : Model -> List(Str)
lines = |m| {
    if m.speed == 0 or !m.ok {
        []
    } else {
        driving = (m.miles * 60 + m.speed - 1) / m.speed
        total = driving + m.stops
        arrival = m.depart + total
        [
            "Arrival: ${time_text(arrival % 1440)} ${day_text(arrival / 1440)}",
            "Driving: ${duration(driving)}",
            "Stops: ${m.stops.to_str()} min",
            "Total: ${duration(total)}",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.speed == 0 { "" } else {
    "drive ${time_text(m.depart)} ${hundredths(m.miles)} ${hundredths(m.speed)} ${m.stops.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "drive ") { update(init(0), 1, text) } else { init(0) }

## Oracles: whole-minute boundary, midnight and multi-day rollover.
expect lines(example(init(0))) == ["Arrival: 01:45 next day", "Driving: 3 h 0 min", "Stops: 30 min", "Total: 3 h 30 min"]
expect lines(restore("drive 23:59 0.01 60 0")) == ["Arrival: 00:00 next day", "Driving: 0 h 1 min", "Stops: 0 min", "Total: 0 h 1 min"]
expect lines(restore("drive 00:00 24 1 1440")) == ["Arrival: 00:00 2 days later", "Driving: 24 h 0 min", "Stops: 1440 min", "Total: 48 h 0 min"]
expect lines(restore("drive 11:00 60.01 60 0")) == ["Arrival: 12:01 same day", "Driving: 1 h 1 min", "Stops: 0 min", "Total: 1 h 1 min"]
expect !restore("drive 24:00 1 1 0").ok
expect !restore("drive 12:60 1 1 0").ok
expect !restore("drive 1:00 1 1 0").ok
expect !restore("drive 11:00 0 1 0").ok
expect !restore("drive 11:00 100000 1 0").ok
expect !restore("drive 11:00 1 0.99 0").ok
expect !restore("drive 11:00 1 1000 0").ok
expect !restore("drive 11:00 1 1 1441").ok
expect !restore("drive 11:00 1 1 0.5").ok
expect !restore("drive 11:00 1 1").ok
expect snapshot(restore("drive 01:23 1 2 3")) == "drive 01:23 1.00 2.00 3"
expect snapshot(update(example(init(0)), 1, "drive bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "drive bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("shift 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Drive Time")
expect Str.contains(records(example(init(0))), "01:45")
expect Str.contains(stdio_view(example(init(0))), "next day")
