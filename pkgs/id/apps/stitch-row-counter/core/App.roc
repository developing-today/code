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
        update: |model, line| update(model, 1, line),
        view: stdio_view,
    }
}

max_count : U64
max_count = 999999

Model : {
    gauge_stitches : U64,
    gauge_rows : U64,
    swatch_mm : U64,
    panel_width_mm : U64,
    panel_height_mm : U64,
    repeat_rows : U64,
    row_count : U64,
    stitch_count : U64,
    message : Str,
    ok : Bool,
}

title = "Stitch & Row Counter"
app_id = "stitch-row-counter"
success_message = "This gauge and counter are saved on this device."
help = "Gauge: gauge <sts> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>. Counter: counter <repeat-rows>, then row, stitch or repeat. Example: 20 stitches per 100 mm gives 100 stitches across a 500 mm panel."

init : U64 -> Model
init = |_seed| {
    gauge_stitches: 0,
    gauge_rows: 0,
    swatch_mm: 0,
    panel_width_mm: 0,
    panel_height_mm: 0,
    repeat_rows: 0,
    row_count: 0,
    stitch_count: 0,
    message: help,
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| {
    app_id,
    title,
    lines: lines(model),
    message: model.message,
    ok: model.ok,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.render(panel(model), [
    { id: "row", action: "row", label: "Add row" },
    { id: "stitch", action: "stitch", label: "Add stitch" },
    { id: "repeat", action: "repeat", label: "Complete repeat" },
    { id: "example", action: "example", label: "Load knitting example" },
    { id: "help", action: "help", label: "How to use" },
    { id: "reset", action: "reset", label: "Reset gauge and counter" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |words, index| Commands.arg(words, index)

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => reject(model, "Command too long. Use at most 160 UTF-8 bytes.")
    Multiline => reject(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => {
        verb = arg(words, 0)
        if words == ["row"] {
            add_rows(model, 1)
        } else if words == ["stitch"] {
            add_stitch(model)
        } else if verb == "counter" {
            set_counter(model, words)
        } else if verb == "repeat" {
            complete_repeats(model, words)
        } else if verb == "gauge" {
            set_gauge(model, words)
        } else {
            reject(model, help)
        }
    }
}

number : Str -> U64
number = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

positive_number : Str -> U64
positive_number = |text| Portions.amount(text, 0)

set_gauge : Model, List(Str) -> Model
set_gauge = |model, words| {
    stitches = positive_number(arg(words, 1))
    rows = positive_number(arg(words, 2))
    swatch = positive_number(arg(words, 3))
    width = positive_number(arg(words, 4))
    height = positive_number(arg(words, 5))
    if List.len(words) != 6 {
        reject(model, "Use gauge <sts> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>.")
    } else if List.any([stitches, rows, swatch, width, height], |n| n == 0 or n == Portions.invalid or n > max_count) {
        reject(model, "Use whole numbers from 1 to 999999 for each gauge and size value.")
    } else {
        {
            ..model,
            gauge_stitches: stitches,
            gauge_rows: rows,
            swatch_mm: swatch,
            panel_width_mm: width,
            panel_height_mm: height,
            message: success_message,
            ok: Bool.True,
        }
    }
}

set_counter : Model, List(Str) -> Model
set_counter = |model, words| {
    repeat = positive_number(arg(words, 1))
    if List.len(words) != 2 {
        reject(model, "Use counter <repeat-rows> to start a fresh counter.")
    } else if repeat == 0 or repeat == Portions.invalid or repeat > max_count {
        reject(model, "Repeat size must be a whole number from 1 to 999999 rows.")
    } else {
        { ..model, repeat_rows: repeat, row_count: 0, stitch_count: 0, message: success_message, ok: Bool.True }
    }
}

add_rows : Model, U64 -> Model
add_rows = |model, amount| {
    if amount == 0 or amount > max_count or model.row_count > max_count - amount {
        reject(model, "Row counter limit reached; the saved count was kept.")
    } else {
        { ..model, row_count: model.row_count + amount, message: success_message, ok: Bool.True }
    }
}

add_stitch : Model -> Model
add_stitch = |model| {
    if model.stitch_count >= max_count {
        reject(model, "Stitch counter limit reached; the saved count was kept.")
    } else {
        { ..model, stitch_count: model.stitch_count + 1, message: success_message, ok: Bool.True }
    }
}

complete_repeats : Model, List(Str) -> Model
complete_repeats = |model, words| {
    count = if List.len(words) == 1 { 1 } else { positive_number(arg(words, 1)) }
    if model.repeat_rows == 0 {
        reject(model, "Set a repeat size first with counter <repeat-rows>.")
    } else if List.len(words) > 2 or count == 0 or count == Portions.invalid or count > max_count {
        reject(model, "Use repeat or repeat <count> with a whole number from 1 to 999999.")
    } else if count > (max_count - model.row_count) / model.repeat_rows {
        reject(model, "Row counter limit reached; the saved count was kept.")
    } else {
        add_rows(model, count * model.repeat_rows)
    }
}

example : Model -> Model
example = |_model| {
    gauge = set_gauge(init(0), ["gauge", "20", "10", "100", "500", "500"])
    counter = set_counter(gauge, ["counter", "8"])
    complete_repeats(counter, ["repeat", "3"])
}

round_ratio : U64, U64, U64 -> U64
round_ratio = |count, target, swatch| (count * target + swatch / 2) / swatch

noun : U64, Str, Str -> Str
noun = |count, singular, plural| if count == 1 { singular } else { plural }

lines : Model -> List(Str)
lines = |model| {
    gauge = if model.gauge_stitches == 0 {
        []
    } else {
        stitches = round_ratio(model.gauge_stitches, model.panel_width_mm, model.swatch_mm)
        rows = round_ratio(model.gauge_rows, model.panel_height_mm, model.swatch_mm)
        [
            "Saved gauge: ${model.gauge_stitches.to_str()} ${noun(model.gauge_stitches, "stitch", "stitches")} and ${model.gauge_rows.to_str()} ${noun(model.gauge_rows, "row", "rows")} per ${model.swatch_mm.to_str()} mm swatch.",
            "Panel target: ${model.panel_width_mm.to_str()} by ${model.panel_height_mm.to_str()} mm needs ${stitches.to_str()} ${noun(stitches, "stitch", "stitches")} across and ${rows.to_str()} ${noun(rows, "row", "rows")} high.",
        ]
    }
    counter = if model.repeat_rows == 0 and model.row_count == 0 and model.stitch_count == 0 {
        []
    } else if model.repeat_rows == 0 {
        [
            "Saved counter: row ${model.row_count.to_str()}, stitches ${model.stitch_count.to_str()}.",
            "Set counter <repeat-rows> to turn on repeat reminders.",
        ]
    } else {
        completed = model.row_count / model.repeat_rows
        partial = model.row_count % model.repeat_rows
        reminder = if model.row_count > 0 and partial == 0 {
            "Repeat ${completed.to_str()} complete at row ${model.row_count.to_str()}."
        } else {
            "Repeat progress: ${completed.to_str()} complete, ${partial.to_str()} of ${model.repeat_rows.to_str()} rows to the next reminder."
        }
        [
            "Saved counter: row ${model.row_count.to_str()}, stitches ${model.stitch_count.to_str()}.",
            "Repeat reminder every ${model.repeat_rows.to_str()} rows. ${reminder}",
        ]
    }
    List.concat(gauge, counter)
}

snapshot : Model -> Str
snapshot = |model| {
    if model.gauge_stitches == 0 and model.repeat_rows == 0 and model.row_count == 0 and model.stitch_count == 0 {
        ""
    } else {
        "state ${model.gauge_stitches.to_str()} ${model.gauge_rows.to_str()} ${model.swatch_mm.to_str()} ${model.panel_width_mm.to_str()} ${model.panel_height_mm.to_str()} ${model.repeat_rows.to_str()} ${model.row_count.to_str()} ${model.stitch_count.to_str()}"
    }
}

valid_state : Model -> Bool
valid_state = |model| {
    gauge_is_empty = model.gauge_stitches == 0
        and model.gauge_rows == 0
        and model.swatch_mm == 0
        and model.panel_width_mm == 0
        and model.panel_height_mm == 0
    gauge_is_full = model.gauge_stitches > 0
        and model.gauge_stitches <= max_count
        and model.gauge_rows > 0
        and model.gauge_rows <= max_count
        and model.swatch_mm > 0
        and model.swatch_mm <= max_count
        and model.panel_width_mm > 0
        and model.panel_width_mm <= max_count
        and model.panel_height_mm > 0
        and model.panel_height_mm <= max_count
    (gauge_is_empty or gauge_is_full)
        and model.repeat_rows <= max_count
        and model.row_count <= max_count
        and model.stitch_count <= max_count
}

restore : Str -> Model
restore = |text| {
    match Commands.read(text, 160) {
        Submit(words) => {
            state = {
                gauge_stitches: number(arg(words, 1)),
                gauge_rows: number(arg(words, 2)),
                swatch_mm: number(arg(words, 3)),
                panel_width_mm: number(arg(words, 4)),
                panel_height_mm: number(arg(words, 5)),
                repeat_rows: number(arg(words, 6)),
                row_count: number(arg(words, 7)),
                stitch_count: number(arg(words, 8)),
                message: success_message,
                ok: Bool.True,
            }
            if List.len(words) == 9 and arg(words, 0) == "state" and valid_state(state) and snapshot(state) == text {
                state
            } else {
                init(0)
            }
        }
        _ => init(0)
    }
}

## Oracle: a 20-stitch/10-row swatch over 100 mm scales to 100 stitches
## and 50 rows on a 500 mm panel. Exact integer rounding is half up.
gauge_fixture = update(init(0), 1, "gauge 20 10 100 500 500")
expect lines(gauge_fixture) == [
    "Saved gauge: 20 stitches and 10 rows per 100 mm swatch.",
    "Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high.",
]
expect lines(update(init(0), 1, "gauge 1 1 1 1 1")) == [
    "Saved gauge: 1 stitch and 1 row per 1 mm swatch.",
    "Panel target: 1 by 1 mm needs 1 stitch across and 1 row high.",
]
expect lines(update(init(0), 1, "gauge 999999 999999 999999 999999 999999")) == [
    "Saved gauge: 999999 stitches and 999999 rows per 999999 mm swatch.",
    "Panel target: 999999 by 999999 mm needs 999999 stitches across and 999999 rows high.",
]

## Oracle: three 8-row repeats complete at row 24, with the reminder saved.
counter_fixture = update(update(gauge_fixture, 1, "counter 8"), 1, "repeat 3")
expect snapshot(counter_fixture) == "state 20 10 100 500 500 8 24 0"
expect List.any(lines(counter_fixture), |line| Str.contains(line, "Repeat 3 complete at row 24"))
expect lines(update(update(gauge_fixture, 1, "counter 8"), 1, "repeat")) == [
    "Saved gauge: 20 stitches and 10 rows per 100 mm swatch.",
    "Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high.",
    "Saved counter: row 8, stitches 0.",
    "Repeat reminder every 8 rows. Repeat 1 complete at row 8.",
]

## Oracle: the browser actions and both compiled adapter records use the same core.
fixture = example(init(0))
expect snapshot(fixture) == "state 20 10 100 500 500 8 24 0"
expect restore(snapshot(fixture)) == fixture
expect view(restore(snapshot(fixture))) == view(fixture)
expect Str.contains(view(fixture), "100 stitches across")
expect Str.contains(stdio_view(fixture), "100 stitches across")
expect Str.contains(records(fixture), "Repeat 3 complete at row 24")

## Oracle: malformed and boundary inputs leave the last saved work intact.
expect !update(init(0), 1, "").ok
expect !update(init(0), 1, "gauge").ok
expect !update(init(0), 1, "gauge 20 10 0 500 500").ok
expect !update(init(0), 1, "gauge 20 10 100 0 500").ok
expect !update(init(0), 1, "gauge 20 10 100 500 1000000").ok
expect !update(init(0), 1, "counter 0").ok
expect !update(init(0), 1, "counter 1000000").ok
expect !update(init(0), 1, "repeat 0").ok
expect !update(init(0), 1, "repeat nope").ok
expect !update(init(0), 1, "counter 8 extra").ok
expect !update(init(0), 1, "row extra").ok
expect !update(init(0), 1, "stitch extra").ok
rejected_gauge = update(counter_fixture, 1, "gauge bad 10 100 500 500")
expect !rejected_gauge.ok and snapshot(rejected_gauge) == snapshot(counter_fixture)
expect !update(counter_fixture, 1, "gauge 20 10 100 500 500\nrow").ok
expect snapshot(update(counter_fixture, 1, "gauge 20 10 100 500 500\nrow")) == snapshot(counter_fixture)
expect !add_rows({ ..counter_fixture, row_count: max_count }, 1).ok
expect !complete_repeats({ ..counter_fixture, row_count: max_count - 3 }, ["repeat", "1"]).ok

## Oracle: the persisted session restores identical visible results and valid resets clear it.
expect snapshot(restore(snapshot(counter_fixture))) == snapshot(counter_fixture)
expect view(restore(snapshot(counter_fixture))) == view(counter_fixture)
expect snapshot(update(counter_fixture, 1, "reset")) == ""
expect restore("example") == init(0)
expect restore("state 20 10 100 500 500 8 024 0") == init(0)
