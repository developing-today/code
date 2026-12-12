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
        Ui.action("example", "example", "Try four focus blocks"),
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

Model : { start : U64, work : U64, rest : U64, blocks : U64, message : Str, ok : Bool }

title = "Focus Blocks"
app_id = "focus-blocks"
help = "Enter start time, work minutes, break minutes and blocks. Try focus 09:00 25 5 4"

init : U64 -> Model
init = |_seed| { start: 0, work: 0, rest: 0, blocks: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["focus", "09:00", "25", "5", "4"])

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
    start = clock(arg(words, 1))
    work = Portions.amount(arg(words, 2), 0)
    rest = Portions.amount(arg(words, 3), 0)
    blocks = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "focus" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if start == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a start time from 00:00 to 23:59." }
    } else if work < 1 or work > 180 {
        { ..model, ok: Bool.False, message: "Choose 1 to 180 minutes per work block." }
    } else if rest > 120 {
        { ..model, ok: Bool.False, message: "Allow 0 to 120 minutes between blocks." }
    } else if blocks < 1 or blocks > 12 {
        { ..model, ok: Bool.False, message: "Choose 1 to 12 blocks." }
    } else {
        { start, work, rest, blocks, ok: Bool.True, message: "Wall-clock schedule only. No alarms are set." }
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

stamp : U64 -> Str
stamp = |n| {
    day = n / 1440
    text = "${pair((n / 60) % 24)}:${pair(n % 60)}"
    if day == 0 { text }
    else if day == 1 { "${text} (+1 day)" }
    else { "${text} (+${day.to_str()} days)" }
}

lines : Model -> List(Str)
lines = |m| {
    if m.blocks == 0 or !m.ok {
        []
    } else {
        work = m.work * m.blocks
        rest = m.rest * (m.blocks - 1)
        timeline = List.map_with_index(List.repeat("", m.blocks), |_slot, i| {
            start = m.start + (m.work + m.rest) * i
            "Block ${(i + 1).to_str()} from ${stamp(start)} to ${stamp(start + m.work)}"
        })
        List.concat([
            "Finish at ${stamp(m.start + work + rest)}",
            "Focus for ${work.to_str()} min and rest for ${rest.to_str()} min",
        ], timeline)
    }
}

snapshot : Model -> Str
snapshot = |m| if m.blocks == 0 { "" } else {
    "focus ${stamp(m.start)} ${m.work.to_str()} ${m.rest.to_str()} ${m.blocks.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "focus ") { update(init(0), 1, text) } else { init(0) }

## Oracle: four sessions have three breaks, with no rest after the last.
expect lines(example(init(0))) == [
    "Finish at 10:55",
    "Focus for 100 min and rest for 15 min",
    "Block 1 from 09:00 to 09:25", "Block 2 from 09:30 to 09:55",
    "Block 3 from 10:00 to 10:25", "Block 4 from 10:30 to 10:55",
]
expect lines(restore("focus 23:50 10 5 2")) == [
    "Finish at 00:15 (+1 day)", "Focus for 20 min and rest for 5 min",
    "Block 1 from 23:50 to 00:00 (+1 day)", "Block 2 from 00:05 (+1 day) to 00:15 (+1 day)",
]
expect lines(restore("focus 00:00 1 120 1")) == [
    "Finish at 00:01", "Focus for 1 min and rest for 0 min", "Block 1 from 00:00 to 00:01",
]
expect stamp(4919) == "09:59 (+3 days)"
expect arg(lines(restore("focus 23:59 180 120 12")), 0) == "Finish at 09:59 (+3 days)"
expect List.all(["focus 1:30 1 0 1", "focus 24:00 1 0 1", "focus 00:60 1 0 1", "focus 00:00 181 0 1", "focus 00:00 1 121 1", "focus 00:00 1 0 13", "focus 00:00 0 0 1", "focus 00:00 1 0 0", "focus 00:00 1 0 3 x"], |text| !restore(text).ok)
expect List.all([1, 2, 3, 6, 12], |n| {
    m = restore("focus 07:30 25 0 ${n.to_str()}")
    List.len(lines(m)) == n + 2 and restore(snapshot(m)) == m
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
