import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText

## Wallpaper roll estimator.
##
## Rolls come from two independent readings of the same wall:
##
## - the strip reading cuts vertical drops, ceil(wall length / roll width),
##   each as tall as the wall plus one pattern repeat so seams match, and
##   divides that strip length by the roll length;
## - the area reading divides the wall area left after opening deductions
##   by the roll area.
##
## The plan buys the larger of the two, so dropped openings never claim
## fewer rolls than the strips still demand. Every input is a fixed-point
## integer, so no step passes through floating point.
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

Model : {
    length : U64,
    height : U64,
    width : U64,
    roll : U64,
    repeat : U64,
    openings : U64,
    message : Str,
    ok : Bool,
}

title = "Wallpaper Rolls"
app_id = "wallpaper-rolls"
help = "Enter total wall length, wall height, roll width, roll length, pattern repeat and opening area in metres: roll 14 2.4 0.53 10.05 0.53 1.5"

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

init : U64 -> Model
init = |_seed| {
    length: 0,
    height: 0,
    width: 0,
    roll: 0,
    repeat: 0,
    openings: 0,
    message: help,
    ok: Bool.True,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Measure every length in metres and opening area in square metres. Use 0 for an unpatterned or unbroken wall. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["roll", "14", "2.4", "0.53", "10.05", "0.53", "1.5"])

## Smallest accepted measurement in hundredths: 0.01 m.
smallest = 1
## Largest accepted length in hundredths: 9999.99 m.
largest = 999999
## Largest accepted pattern repeat in hundredths: 1000.00 m.
largest_repeat = 100000

apply : Model, List(Str) -> Model
apply = |model, words| {
    length = Portions.amount(arg(words, 1), 2)
    height = Portions.amount(arg(words, 2), 2)
    width = Portions.amount(arg(words, 3), 2)
    roll = Portions.amount(arg(words, 4), 2)
    repeat = Portions.amount(arg(words, 5), 2)
    openings = Portions.amount(arg(words, 6), 2)
    bad = Portions.invalid
    shape = arg(words, 0)
    if shape != "roll" or List.len(words) != 7 {
        { ..model, ok: Bool.False, message: help }
    } else if length == bad or height == bad or width == bad or roll == bad {
        { ..model, ok: Bool.False, message: "Use lengths from 0.01 to 9999.99 with at most two decimal places." }
    } else if repeat == bad or openings == bad {
        { ..model, ok: Bool.False, message: "Use a repeat and opening area from 0 to 9999.99 with at most two decimal places." }
    } else if length < smallest or height < smallest or width < smallest or roll < smallest {
        { ..model, ok: Bool.False, message: "Wall length, wall height, roll width and roll length must each be at least 0.01." }
    } else if length > largest or height > largest or width > largest or roll > largest {
        { ..model, ok: Bool.False, message: "Use lengths from 0.01 to 9999.99 with at most two decimal places." }
    } else if repeat > largest_repeat {
        { ..model, ok: Bool.False, message: "Use a pattern repeat from 0 to 1000.00." }
    } else if openings > largest {
        { ..model, ok: Bool.False, message: "Use an opening area from 0 to 9999.99 square metres." }
    } else {
        wall = length * height
        opened = openings * 100
        if opened >= wall {
            { ..model, ok: Bool.False, message: "Openings must be smaller than the wall area." }
        } else {
            {
                length,
                height,
                width,
                roll,
                repeat,
                openings,
                ok: Bool.True,
                message: "Strips and area agree on whole rolls; the larger count is bought.",
            }
        }
    }
}

pair : U64 -> Str
pair = |n| RocText.zero_pad(n, 2)

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

## Square centimetres shown as square metres to two decimal places,
## rounding half up on the third decimal.
area_text : U64 -> Str
area_text = |cm2| hundredths((cm2 + 50) / 100)

ceil_div : U64, U64 -> U64
ceil_div = |total, step| (total + step - 1) / step

## Rolls from the strip reading: drops of roll width, each one pattern
## repeat taller than the wall, divided by the roll length.
strip_rolls : U64, U64, U64, U64, U64 -> U64
strip_rolls = |length, height, width, roll, repeat| {
    drops = ceil_div(length, width)
    strip = drops * (height + repeat)
    ceil_div(strip, roll)
}

## Rolls from the area reading: wall area minus deductions, divided by
## the roll area.
area_rolls : U64, U64, U64, U64, U64 -> U64
area_rolls = |length, height, width, roll, openings| {
    wall = length * height
    roll_area = roll * width
    ceil_div(wall - openings * 100, roll_area)
}

plan : Model -> [TooMany, Planned(U64)]
plan = |m| {
    strips = strip_rolls(m.length, m.height, m.width, m.roll, m.repeat)
    area = area_rolls(m.length, m.height, m.width, m.roll, m.openings)
    rolls = if strips > area { strips } else { area }
    if rolls > 1000000 {
        TooMany
    } else {
        Planned(rolls)
    }
}

lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if m.width == 0 {
        []
    } else {
        match plan(m) {
            TooMany => ["This plan needs more than a million rolls; check the roll size."]
            Planned(rolls) => {
                covered = m.length * m.height - m.openings * 100
                available = rolls * (m.roll * m.width)
                buy = if rolls == 1 { "Buy 1 roll" } else { "Buy ${rolls.to_str()} rolls" }
                [
                    buy,
                    "Drops: ${ceil_div(m.length, m.width).to_str()} at ${hundredths(m.height + m.repeat)} m",
                    "Covered area: ${area_text(covered)} sq m",
                    "Roll coverage: ${area_text(available)} sq m",
                    "Left over: ${area_text(available - covered)} sq m",
                ]
            }
        }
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

snapshot_body : Model -> Str
snapshot_body = |m| if m.width == 0 { "" } else {
    "roll ${hundredths(m.length)} ${hundredths(m.height)} ${hundredths(m.width)} ${hundredths(m.roll)} ${hundredths(m.repeat)} ${hundredths(m.openings)}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "roll ") { update(init(0), 1, text) } else { init(0) }

## Oracle: the worked example is hand-computed below, not derived from
## the implementation.
##
## Wall 14.00 m by 2.40 m is 33.60 sq m; a 1.50 sq m window leaves
## 32.10 sq m, which at 5.3265 sq m per roll needs 7 rolls by area.
## Drops: ceil(14.00 / 0.53) = 27 strips, each 2.40 + 0.53 = 2.93 m,
## so 79.11 m of strip at 10.05 m per roll needs 8 rolls. The plan buys
## 8 rolls: 42.612 sq m of coverage, 10.512 sq m left over.
expect lines(example(init(0))) == [
    "Buy 8 rolls",
    "Drops: 27 at 2.93 m",
    "Covered area: 32.10 sq m",
    "Roll coverage: 42.61 sq m",
    "Left over: 10.51 sq m",
]
## Unpatterned, unbroken wall: 20 drops of 2.40 m are 48.00 m of strip,
## 5 rolls by strip and ceil(25.44 / 5.3265) = 5 by area.
expect lines(restore_body("roll 10.6 2.4 0.53 10.05 0 0")) == [
    "Buy 5 rolls",
    "Drops: 20 at 2.40 m",
    "Covered area: 25.44 sq m",
    "Roll coverage: 26.63 sq m",
    "Left over: 1.19 sq m",
]
## The same wall with one 0.53 m repeat: 27 drops of 2.93 m, 6 rolls.
expect lines(restore_body("roll 10.6 2.4 0.53 10.05 0.53 0")) == [
    "Buy 6 rolls",
    "Drops: 20 at 2.93 m",
    "Covered area: 25.44 sq m",
    "Roll coverage: 31.96 sq m",
    "Left over: 6.52 sq m",
]
## Deductions can only lower the area reading; strips still fix 2 rolls.
expect lines(restore_body("roll 2 3 0.53 10.05 0 4")) == [
    "Buy 2 rolls",
    "Drops: 4 at 3.00 m",
    "Covered area: 2.00 sq m",
    "Roll coverage: 10.65 sq m",
    "Left over: 8.65 sq m",
]
## The smallest accepted measurements still buy one roll.
expect lines(restore_body("roll 0.01 0.01 0.01 0.01 0 0.00")) == [
    "Buy 1 roll",
    "Drops: 1 at 0.01 m",
    "Covered area: 0.00 sq m",
    "Roll coverage: 0.00 sq m",
    "Left over: 0.00 sq m",
]
## No wall area is left when deductions cover the wall.
expect !restore_body("roll 14 2.4 0.53 10.05 0.53 33.6").ok
expect !restore_body("roll 0 2.4 0.53 10.05 0.53 0").ok
expect !restore_body("roll 14 0 0.53 10.05 0.53 0").ok
expect !restore_body("roll 14 2.4 0 10.05 0.53 0").ok
expect !restore_body("roll 14 2.4 0.53 0 0.53 0").ok
expect !restore_body("roll 14 2.4 0.53 10.05 x 0").ok
expect !restore_body("roll 14 2.4 0.53 10.05 0.53").ok
expect !update(init(0), 1, "paint 14 2.4 0.53 10.05 0.53 1.5").ok
## A foreign snapshot restores a fresh empty plan rather than a wrong one.
expect snapshot_body(restore_body("paint 14 2.4 0.53 10.05 0.53 1.5")) == ""
expect !restore_body("roll 14.001 2.4 0.53 10.05 0.53 0").ok
expect !restore_body("roll 10000 2.4 0.53 10.05 0.53 0").ok
## A hundredth-of-a-metre roll cannot cover a ten-kilometre wall.
expect lines(restore_body("roll 9999.99 9999.99 0.01 0.01 0 0")) == ["This plan needs more than a million rolls; check the roll size."]
expect snapshot_body(restore_body("roll 1.5 2.4 0.53 10.05 0.53 0.25")) == "roll 1.50 2.40 0.53 10.05 0.53 0.25"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Wallpaper Rolls")
expect Str.contains(stdio_view(example(init(0))), "Buy 8 rolls")
