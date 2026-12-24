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

## A room's heating load. Lengths are centimetres and window area is in
## hundredths of a square metre, so every figure is a whole number. A room
## side of 0 means no room has been entered yet. `insulation` is good,
## standard or poor, and `delta` is the design temperature difference
## between inside and outside in whole degrees Celsius.
Model : {
    length : U64,
    width : U64,
    height : U64,
    insulation : Str,
    delta : U64,
    windows : U64,
    message : Str,
    ok : Bool,
}

title = "Room BTU & Heater Sizing"
app_id = "btu-sizing"
help = "Try room 5 4 2.6; insulation good, standard or poor; delta 25; windows 3.5."

## The rule of thumb this app uses: at a 20 C design difference a room
## needs 80, 100 or 130 BTU/h per cubic metre for good, standard or poor
## insulation, and each square metre of window adds 120 BTU/h. Both scale
## in proportion to the difference.
window_rate : U64
window_rate = 120

## Common room-heater and mini-split sizes, in BTU/h.
sizes : List(U64)
sizes = [5000, 6000, 8000, 10000, 12000, 14000, 18000, 24000, 30000, 36000]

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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "The load is a rule-of-thumb heating estimate. ${help}", { reset: init, example, apply })

init : U64 -> Model
init = |_seed| { length: 0, width: 0, height: 0, insulation: "standard", delta: 20, windows: 0, message: start_message, ok: Bool.True }

start_message = "Enter the room size in metres, like room 5 4 2.6."

## The worked example: a 5 by 4 by 2.6 m room, standard insulation, a
## 20 C difference and no windows.
example : Model -> Model
example = |_model| apply(init(0), ["room", "5", "4", "2.6"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message: message }

## Accepted commands leave a message that depends only on the state, so a
## restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = if model.length == 0 {
        start_message
    } else {
        "Heating load: ${load(model).to_str()} BTU/h."
    }
    { ..model, ok: Bool.True, message: message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "room" and count == 4 {
        l = Portions.amount(arg(words, 1), 2)
        w = Portions.amount(arg(words, 2), 2)
        h = Portions.amount(arg(words, 3), 2)
        if l < 50 or l > 5000 or w < 50 or w > 5000 {
            refuse(model, "Length and width run from 0.5 to 50 m, with at most two decimals.")
        } else if h < 150 or h > 1000 {
            refuse(model, "Height runs from 1.5 to 10 m, with at most two decimals.")
        } else {
            settle({ ..model, length: l, width: w, height: h })
        }
    } else if command == "insulation" and count == 2 {
        level = arg(words, 1)
        if level == "good" or level == "standard" or level == "poor" {
            settle({ ..model, insulation: level })
        } else {
            refuse(model, "Insulation is good, standard or poor.")
        }
    } else if command == "delta" and count == 2 {
        d = whole(arg(words, 1), 2) ?? 0
        if d >= 1 and d <= 60 {
            settle({ ..model, delta: d })
        } else {
            refuse(model, "Enter the design temperature difference as 1 to 60 whole degrees C.")
        }
    } else if command == "windows" and count == 2 {
        area = Portions.amount(arg(words, 1), 2)
        if area > 10000 {
            refuse(model, "Window area runs from 0 to 100 square metres, with at most two decimals.")
        } else {
            settle({ ..model, windows: area })
        }
    } else {
        refuse(model, help)
    }
}

## Whole numbers of at most `width` digits, with no sign or leading zero.
whole : Str, U64 -> Try(U64, [Bad])
whole = |text, width| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    first = List.first(bytes) ?? 0
    if size == 0 or size > width or (size > 1 and first == 48) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Bad)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + b.to_u64() - 48))
    }
}

## BTU/h per cubic metre at the reference difference.
rate : Str -> U64
rate = |level| if level == "good" { 80 } else if level == "poor" { 130 } else { 100 }

## Volume in cubic centimetres.
volume : Model -> U64
volume = |model| model.length * model.width * model.height

## Each part is rounded half up on its own, then the parts are added.
## Cubic centimetres are a millionth of a cubic metre, and the rate is per
## 20 C, so the room part divides by 20,000,000.
room_load : Model -> U64
room_load = |model| (volume(model) * rate(model.insulation) * model.delta + 10000000) / 20000000

window_load : Model -> U64
window_load = |model| (model.windows * window_rate * model.delta + 1000) / 2000

load : Model -> U64
load = |model| room_load(model) + window_load(model)

## One BTU/h is 0.29307107 W, rounded half up to a whole watt.
watts : U64 -> U64
watts = |btu| (btu * 29307107 + 50000000) / 100000000

## The smallest standard size that covers the load, if any does.
size_for : U64 -> Try(U64, [TooBig])
size_for = |btu| {
    fits = List.keep_if(sizes, |s| s >= btu)
    match List.first(fits) {
        Ok(s) => Ok(s)
        Err(_) => Err(TooBig)
    }
}

lines : Model -> List(Str)
lines = |model| {
    settings = [
        "Insulation: ${model.insulation} (${rate(model.insulation).to_str()} BTU/h per m3 at 20 C)",
        "Design difference: ${model.delta.to_str()} C",
        "Windows: ${hundredths(model.windows)} m2, adds ${window_load(model).to_str()} BTU/h",
    ]
    if model.length == 0 {
        List.prepend(settings, "Room: not entered yet")
    } else {
        total = load(model)
        cubic = (volume(model) + 5000) / 10000
        room = "Room: ${hundredths(model.length)} x ${hundredths(model.width)} x ${hundredths(model.height)} m, ${hundredths(cubic)} m3"
        size_line = match size_for(total) {
            Ok(s) => "Equipment size: ${s.to_str()} BTU/h"
            Err(TooBig) => "Equipment size: over 36000 BTU/h, so split the load across units"
        }
        heat = "Heating load: ${total.to_str()} BTU/h (${watts(total).to_str()} W)"
        List.concat(List.prepend(settings, room), [heat, size_line])
    }
}

## Hundredths as a decimal with the trailing zeros of the fraction dropped.
hundredths : U64 -> Str
hundredths = |value| {
    whole_part = value / 100
    cents = value % 100
    if cents == 0 {
        whole_part.to_str()
    } else if cents % 10 == 0 {
        "${whole_part.to_str()}.${(cents / 10).to_str()}"
    } else if cents < 10 {
        "${whole_part.to_str()}.0${cents.to_str()}"
    } else {
        "${whole_part.to_str()}.${cents.to_str()}"
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

## `btu <length> <width> <height> <insulation> <delta> <windows>` in metres,
## degrees and square metres, with dashes for a room not entered yet.
snapshot_body : Model -> Str
snapshot_body = |m| {
    l = if m.length == 0 { "-" } else { hundredths(m.length) }
    w = if m.length == 0 { "-" } else { hundredths(m.width) }
    h = if m.length == 0 { "-" } else { hundredths(m.height) }
    "btu ${l} ${w} ${h} ${m.insulation} ${m.delta.to_str()} ${hundredths(m.windows)}"
}

## Restore replays the snapshot through the same commands a person types,
## so it accepts exactly what those commands accept.
restore_body : Str -> Model
restore_body = |text| {
    parts = Str.split_on(text, " ")
    if List.len(parts) != 7 or (List.first(parts) ?? "") != "btu" {
        init(0)
    } else {
        field = |i| List.get(parts, i) ?? ""
        s1 = apply(init(0), ["insulation", field(4)])
        s2 = if s1.ok { apply(s1, ["delta", field(5)]) } else { s1 }
        s3 = if s2.ok { apply(s2, ["windows", field(6)]) } else { s2 }
        s4 = if !s3.ok or field(1) == "-" { s3 } else { apply(s3, ["room", field(1), field(2), field(3)]) }
        if s4.ok and snapshot_body(s4) == text { s4 } else { init(0) }
    }
}

## Oracle: the issue's worked example by hand. 5 x 4 x 2.6 m is 52 m3; at
## 100 BTU/h per m3 that is 5,200 BTU/h, 5,200 x 0.29307107 = 1,523.97 W,
## and the next standard size up is 6,000 BTU/h.
expect lines(example(init(0))) == [
    "Room: 5 x 4 x 2.6 m, 52 m3",
    "Insulation: standard (100 BTU/h per m3 at 20 C)",
    "Design difference: 20 C",
    "Windows: 0 m2, adds 0 BTU/h",
    "Heating load: 5200 BTU/h (1524 W)",
    "Equipment size: 6000 BTU/h",
]
expect example(init(0)).message == "Heating load: 5200 BTU/h."
## Poor insulation at a 30 C difference with 3.5 m2 of windows:
## 52 x 130 x 30 / 20 = 10,140, plus 3.5 x 120 x 30 / 20 = 630, is 10,770.
expect {
    m = List.fold(["room 5 4 2.6", "insulation poor", "delta 30", "windows 3.5"], init(0), |s, line| update(s, 1, line))
    lines(m) == [
        "Room: 5 x 4 x 2.6 m, 52 m3",
        "Insulation: poor (130 BTU/h per m3 at 20 C)",
        "Design difference: 30 C",
        "Windows: 3.5 m2, adds 630 BTU/h",
        "Heating load: 10770 BTU/h (3156 W)",
        "Equipment size: 12000 BTU/h",
    ]
}
## Good insulation in a small room: 3 x 3 x 2.4 = 21.6 m3, x 80 = 1,728.
expect load(update(update(init(0), 1, "room 3 3 2.4"), 1, "insulation good")) == 1728
## A load exactly on a size uses that size; a very large room needs more
## than one unit.
expect size_for(6000) == Ok(6000)
expect size_for(6001) == Ok(8000)
expect size_for(36001) == Err(TooBig)
expect Str.contains(Str.join_with(lines(update(init(0), 1, "room 20 15 4")), "\n"), "split the load")
## Before a room is entered there is no load to show.
expect List.first(lines(init(0))) == Ok("Room: not entered yet")
## Typed errors leave the state as it was.
expect {
    m = example(init(0))
    bad = update(m, 1, "room 0.4 4 2.6")
    !bad.ok and bad.length == 500
}
expect !update(init(0), 1, "room 5 4 10.01").ok
expect !update(init(0), 1, "room 5 4 1.49").ok
expect update(init(0), 1, "room 50 50 10").ok
expect !update(init(0), 1, "room 5 4").ok
expect !update(init(0), 1, "room 5 four 2.6").ok
expect !update(init(0), 1, "insulation great").ok
expect !update(init(0), 1, "delta 0").ok
expect !update(init(0), 1, "delta 61").ok
expect update(init(0), 1, "delta 60").delta == 60
expect !update(init(0), 1, "windows 100.01").ok
expect !update(init(0), 1, "windows -1").ok
expect update(init(0), 1, "windows 0").ok
expect !update(init(0), 1, "").ok
## Snapshot and restore round-trip exactly; anything else restores fresh.
expect {
    m = List.fold(["room 4.25 3.1 2.45", "insulation good", "delta 35", "windows 2.05"], init(0), |s, line| update(s, 1, line))
    restore_body(snapshot_body(m)) == m
}
expect snapshot_body(init(0)) == "btu - - - standard 20 0"
expect restore_body(snapshot_body(init(0))) == init(0)
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("btu 5 4 2.6 standard 20 0.0") == init(0)
expect restore_body("btu 5 4 2.6 nice 20 0") == init(0)
expect Str.contains(view(example(init(0))), "BTU")
