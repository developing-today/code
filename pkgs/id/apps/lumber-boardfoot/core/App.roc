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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Board sizes are nominal inches and feet, so a 2x6 is 2 by 6. Deck sizes are metres, and board width and gap are whole millimetres. ${help}", { reset: init, example, apply })

## `lines` holds the last result and `command` the input that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Lumber Board-Foot"
app_id = "lumber-boardfoot"
help = "Enter board thickness and width in inches, length in feet, and optionally a count and price per board foot, like board 2 6 8 10 4.50. For a deck, enter its length and width in metres, then board width and gap in millimetres, like deck 4 3 140 5"

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["board", "2", "6", "8"])

## A whole number of at most six digits, or `Portions.invalid`.
whole : Str -> U64
whole = |text| Portions.amount(text, 0)

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "board" => board(model, words)
    "deck" => deck(model, words)
    _ => Commands.fail(model, help)
}

board : Model, List(Str) -> Model
board = |model, words| {
    count = List.len(words)
    thick = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    long = Portions.amount(Commands.arg(words, 3), 2)
    pieces = if count >= 5 { whole(Commands.arg(words, 4)) } else { 1 }
    price = if count == 6 { Portions.amount(Commands.arg(words, 5), 2) } else { 0 }
    if count < 4 or count > 6 {
        Commands.fail(model, help)
    } else if !within(thick, 1, 2400) {
        Commands.fail(model, "Use a thickness from 0.01 to 24 inches.")
    } else if !within(wide, 1, 4800) {
        Commands.fail(model, "Use a width from 0.01 to 48 inches.")
    } else if !within(long, 1, 10000) {
        Commands.fail(model, "Use a length from 0.01 to 100 feet.")
    } else if !within(pieces, 1, 10000) {
        Commands.fail(model, "Use a whole count of boards from 1 to 10000.")
    } else if count == 6 and !within(price, 1, 100000) {
        Commands.fail(model, "Use a price from 0.01 to 1000 per board foot.")
    } else {
        product = thick * wide * long
        each = rounded(product, 120000)
        total = rounded(product * pieces, 120000)
        first = "${scaled(each, 2)} ${plural(each, "board foot", "board feet")} per board"
        totals = if count >= 5 { ["${pieces.to_str()} ${plural(pieces * 100, "board", "boards")}: ${scaled(total, 2)} ${plural(total, "board foot", "board feet")}"] } else { [] }
        costs = if count == 6 { ["At ${money(price)} per board foot: ${money(rounded(total * price, 100))}"] } else { [] }
        {
            lines: List.concat(List.concat([first], totals), costs),
            command: Str.join_with(words, " "),
            ok: Bool.True,
            message: "Board feet are thickness times width in inches times length in feet, over 12. Use nominal sizes, as yards price them.",
        }
    }
}

deck : Model, List(Str) -> Model
deck = |model, words| {
    long = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    face = whole(Commands.arg(words, 3))
    gap = whole(Commands.arg(words, 4))
    if List.len(words) != 5 {
        Commands.fail(model, help)
    } else if !within(long, 1, 99999) or !within(wide, 1, 99999) {
        Commands.fail(model, "Use a deck length and width from 0.01 to 999.99 metres.")
    } else if !within(face, 1, 1000) {
        Commands.fail(model, "Use a board width from 1 to 1000 millimetres.")
    } else if !within(gap, 0, 100) {
        Commands.fail(model, "Use a gap from 0 to 100 millimetres.")
    } else {
        span = wide * 10
        boards = (span + face + gap - 1) / (face + gap)
        covered = boards * face + (boards - 1) * gap
        last = if covered == span {
            "The boards fit the width exactly"
        } else if covered > span {
            "They cover ${scaled(covered, 3)} m, so trim ${(covered - span).to_str()} mm off the last board"
        } else {
            "They cover ${scaled(covered, 3)} m, leaving a ${(span - covered).to_str()} mm gap at the edge"
        }
        {
            lines: [
                "${boards.to_str()} ${plural(boards * 100, "board", "boards")} across ${scaled(wide, 2)} m, each ${scaled(long, 2)} m long",
                "${scaled(boards * long * 10, 3)} m of decking in total",
                last,
            ],
            command: Str.join_with(words, " "),
            ok: Bool.True,
            message: "Boards run along the deck's length. Allow extra for waste and joins.",
        }
    }
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Picks a word for a quantity in hundredths.
plural : U64, Str, Str -> Str
plural = |hundredths, one, many| if hundredths == 100 { one } else { many }

money : U64 -> Str
money = |cents| {
    pennies = cents % 100
    padding = if pennies < 10 { "0" } else { "" }
    "$${commas((cents / 100).to_str())}.${padding}${pennies.to_str()}"
}

## Groups the digits of a whole number in threes.
commas : Str -> Str
commas = |number| {
    bytes = Str.to_utf8(number)
    size = List.len(bytes)
    grouped = List.fold_with_index(bytes, [], |acc, b, i| if i > 0 and (size - i) % 3 == 0 { List.concat(acc, [44, b]) } else { List.append(acc, b) })
    Str.from_utf8(grouped) ?? number
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = power(places)
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else {
        "${(n / unit).to_str()}.${digits(fraction, places)}"
    }
}

power : U64 -> U64
power = |places| match places {
    1 => 10
    2 => 100
    _ => 1000
}

## The fraction's digits, padded with leading zeros to `places`, trailing zeros dropped.
digits : U64, U64 -> Str
digits = |fraction, places| if fraction % 10 == 0 { digits(fraction / 10, places - 1) } else { pad(fraction.to_str(), places) }

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

lines : Model -> List(Str)
lines = |model| model.lines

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
snapshot_body = |model| model.command

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "board ") or Str.starts_with(text, "deck ") { update(init(0), 1, text) } else { init(0) }

## Hand-checked oracles: 2 x 6 x 8 / 12 = 8 board feet; ten of them at $4.50
## cost $360. A 3 m wide deck of 140 mm boards with 5 mm gaps takes
## ceil(3000 / 145) = 21 boards, covering 21 x 140 + 20 x 5 = 3040 mm.
expect lines(example(init(0))) == ["8 board feet per board"]
expect lines(update(init(0), 1, "board 2 6 8 10 4.50")) == ["8 board feet per board", "10 boards: 80 board feet", "At $4.50 per board foot: $360.00"]
expect lines(update(init(0), 1, "board 1 12 1")) == ["1 board foot per board"]
expect lines(update(init(0), 1, "board 1 12 1 1")) == ["1 board foot per board", "1 board: 1 board foot"]
expect lines(update(init(0), 1, "board 1.25 5.5 10")) == ["5.73 board feet per board"]
expect lines(update(init(0), 1, "board 1.25 5.5 10 3")) == ["5.73 board feet per board", "3 boards: 17.19 board feet"]
expect lines(update(init(0), 1, "board 24 48 100 10000 1000")) == ["9600 board feet per board", "10000 boards: 96000000 board feet", "At $1,000.00 per board foot: $96,000,000,000.00"]
expect lines(update(init(0), 1, "board 0.01 0.01 0.01")) == ["0 board feet per board"]
expect lines(update(init(0), 1, "deck 4 3 140 5")) == ["21 boards across 3 m, each 4 m long", "84 m of decking in total", "They cover 3.04 m, so trim 40 mm off the last board"]
expect lines(update(init(0), 1, "deck 2.5 1.45 140 5")) == ["10 boards across 1.45 m, each 2.5 m long", "25 m of decking in total", "They cover 1.445 m, leaving a 5 mm gap at the edge"]
expect lines(update(init(0), 1, "deck 2 0.7 140 0")) == ["5 boards across 0.7 m, each 2 m long", "10 m of decking in total", "The boards fit the width exactly"]
expect lines(update(init(0), 1, "deck 1 0.01 1000 100")) == ["1 board across 0.01 m, each 1 m long", "1 m of decking in total", "They cover 1 m, so trim 990 mm off the last board"]
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "board 0 6 8").ok
expect !update(init(0), 1, "board 2 48.01 8").ok
expect !update(init(0), 1, "board 2 6 100.01").ok
expect !update(init(0), 1, "board 2 6 8 0").ok
expect !update(init(0), 1, "board 2 6 8 1.5").ok
expect !update(init(0), 1, "board 2 6 8 1 0").ok
expect !update(init(0), 1, "board 2 6").ok
expect !update(init(0), 1, "board 2 6 8 1 1 1").ok
expect !update(init(0), 1, "deck 4 3 140").ok
expect !update(init(0), 1, "deck 4 3 0 5").ok
expect !update(init(0), 1, "deck 4 3 140 101").ok
expect !update(init(0), 1, "deck 4 3 14.5 5").ok
expect !update(init(0), 1, "deck 4 3,5 140 5").ok
expect !update(init(0), 1, "plank 2 6 8").ok
expect lines(update(example(init(0)), 1, "board 2 6 -8")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
expect commas("1") == "1" and commas("1000") == "1,000" and commas("123456789") == "123,456,789"
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "board 2 6 8"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "deck 4 3 140 5"))) == update(init(0), 1, "deck 4 3 140 5")
expect restore_body("") == init(0) and restore_body("plank 1") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body("board 2 6 8 10 4.50")) == view(update(init(0), 1, "board 2 6 8 10 4.50"))
expect Str.contains(view(example(init(0))), "Lumber Board-Foot") and Str.contains(records(example(init(0))), "8 board feet per board")
