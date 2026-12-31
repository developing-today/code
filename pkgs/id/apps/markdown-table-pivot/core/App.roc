import kit.Commands
import kit.Panel
import primitives.OptionalCap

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

## `table` holds every row, the first being the header, and `before` the
## table as it was before the last change, for undo.
Model : { table : List(List(Str)), before : List(List(Str)), shape : Shape, message : Str, ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_status : U64,
    game_hints : U64,
    game_streak : U64,
    game_pick : U64,
    game_variant : U64,
    game_tier : U64,
}

Shape : [Markdown, Csv, Tsv]

## A signed number in millionths, with the decimal places it was written with.
Amount : { negative : Bool, micros : U64, places : U64 }

title = "Markdown Table & CSV Pivot"
app_id = "markdown-table-pivot"
help = "Enter row and a line of CSV, TSV or a Markdown table row, once per row; the first row is the header. Then transpose, pivot <group column> <value column> [sum|count|min|max], sort <column> [desc], undo, clear, or as markdown|csv|tsv."

limit : U64
limit = 2048

max_rows : U64
max_rows = 200

max_columns : U64
max_columns = 30

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
## The primary action and every label are verbatim commands live in
## that state, so the default-controls deck, the auto text box and the
## Quake terminal all drive the identical parser; no dead buttons.
layout = |model, _w, _h| if model.game_status == 1 and model.game_hints >= 1 {
    Panel.with_actions(panel(model), "+", [
        { id: "minus", action: "-", label: "-" },
        { id: "up", action: "up", label: "up" },
        { id: "down", action: "down", label: "down" },
        { id: "guess", action: "guess", label: "guess" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
} else if model.game_status == 1 {
    Panel.with_actions(panel(model), "+", [
        { id: "minus", action: "-", label: "-" },
        { id: "up", action: "up", label: "up" },
        { id: "down", action: "down", label: "down" },
        { id: "guess", action: "guess", label: "guess" },
        { id: "hint", action: "hint", label: "hint" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
} else if model.game_status == 0 {
    Panel.with_actions(panel(model), "example", [
        { id: "play", action: "play", label: "play" },
        { id: "reset", action: "reset", label: "reset" },
        { id: "help", action: "help", label: "help" },
    ])
} else {
    Panel.with_actions(panel(model), "next", [
        { id: "score", action: "score", label: "score" },
        { id: "example", action: "example", label: "example" },
        { id: "reset", action: "reset", label: "reset" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| emit(model.table, model.shape)

init : U64 -> Model
init = |seed| { table: [], before: [], shape: Markdown, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1 + seed % 20, game_variant: seed % 5, game_tier: 0 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 2048 bytes per line. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one row at a time, each after row and a space.")
    Help => if raw_word_count(raw) == 1 { { ..model, ok: Bool.True, message: help } } else { Commands.fail(model, "help takes no extra words. Enter help on its own.") }
    Reset => if raw_word_count(raw) == 1 { do_reset(model) } else { Commands.fail(model, "reset takes no extra words; nothing was reset. Enter reset on its own.") }
    Example => if raw_word_count(raw) == 1 { do_example(model, raw) } else { Commands.fail(model, "example takes no extra words; nothing was loaded. Enter example on its own.") }
    Submit(words) => apply(model, line_of(raw), words)
}

raw_word_count : Str -> U64
raw_word_count = |raw| {
    spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(Str.trim(line_of(raw))), |b| if b == 9 { 32 } else { b }))
    List.len(List.keep_if(Str.split_on(spaced, " "), |w| w != ""))
}

## Reset and example reshape the table only: they never wipe or reveal
## challenge progression, and both pause while a round is live (the
## example pivot would otherwise hand over a round answer for free).
preserve_game : Model, Model -> Model
preserve_game = |fresh, model| { ..fresh, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_variant: model.game_variant, game_tier: model.game_tier }

do_reset : Model -> Model
do_reset = |model| if model.game_status == 1 {
    Commands.fail(model, "The tool is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first; reset would wipe the campaign.")
} else if model.game_status == 0 {
    { ..init(0), shape: model.shape, before: if List.is_empty(model.table) { model.before } else { model.table }, game_pick: model.game_pick, game_variant: model.game_variant, game_tier: model.game_tier, message: "Reset the table. Enter undo to bring it back." }
} else {
    { ..preserve_game(init(0), model), shape: model.shape, before: if List.is_empty(model.table) { model.before } else { model.table }, message: "Reset the table. Enter undo to bring it back. Challenge score ${model.game_score.to_str()} kept; type next to play again or quit to return to the tool." }
}

do_example : Model, Str -> Model
do_example = |model, raw| if model.game_status == 1 {
    Commands.fail(model, "The tool is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first; the example would give answers away.")
} else {
    loaded = List.fold(["region,sales", "North,100", "South,250", "North,50"], init(0), |m, text| add_row(m, text))
    { ..preserve_game(apply(loaded, line_of(raw), ["pivot", "region", "sales"]), model), shape: model.shape, before: model.table }
}

## Replace the table, keeping the old one for undo.
change : Model, List(List(Str)), Str -> Model
change = |model, table, message| { ..model, table, before: model.table, ok: Bool.True, message }

apply : Model, Str, List(Str) -> Model
apply = |model, line, words| {
    cmd = lowered(List.first(words) ?? "")
    if challenge_is_cmd(cmd) or model.game_status == 1 {
        challenge_route(model, words)
    } else {
        apply_tool(model, line, words)
    }
}

apply_tool : Model, Str, List(Str) -> Model
apply_tool = |model, line, raw_words| {
    words = List.map_with_index(raw_words, |w, i| if i == 0 { lowered(w) } else { w })
    match words {
    ["row", ..] => add_row(model, after_words(line, 1))
    ["help"] => { ..model, ok: Bool.True, message: help }
    ["help", ..] => Commands.fail(model, "help takes no extra words. Enter help on its own.")
    ["reset"] => do_reset(model)
    ["reset", ..] => Commands.fail(model, "reset takes no extra words; nothing was reset. Enter reset on its own.")
    ["example"] => do_example(model, line)
    ["example", ..] => Commands.fail(model, "example takes no extra words; nothing was loaded. Enter example on its own.")
    ["transpose"] => transposed(model)
    ["pivot", group_name, value_name] => pivot(model, group_name, value_name, "sum")
    ["pivot", group_name, value_name, how] => pivot(model, group_name, value_name, lowered(how))
    ["sort", name] => sorted(model, name, Bool.False)
    ["sort", name, direction] => match lowered(direction) {
        "asc" => sorted(model, name, Bool.False)
        "desc" => sorted(model, name, Bool.True)
        _ => Commands.fail(model, "Sort with sort <column>, sort <column> asc or sort <column> desc.")
    }
    ["undo"] => {
        if model.before == model.table {
            Commands.fail(model, "There is nothing to undo.")
        } else {
            { ..model, table: model.before, before: model.table, ok: Bool.True, message: "Undid the last change. Enter undo again to redo it." }
        }
    }
    ["clear"] => if List.is_empty(model.table) { Commands.fail(model, "The table is already empty.") } else { change(model, [], "Cleared the table. Enter undo to bring it back.") }
    ["as", name] => match shape_of(name) {
        Ok(shape) => { ..model, shape, ok: Bool.True, message: "Showing the table as ${shape_title(shape)}." }
        Err(_) => Commands.fail(model, "Choose as markdown, as csv or as tsv.")
    }
    _ => Commands.fail(model, "Unknown command. ${help}")
    }
}

shape_of : Str -> Try(Shape, [Unknown])
shape_of = |name| match lowered(name) {
    "markdown" => Ok(Markdown)
    "md" => Ok(Markdown)
    "csv" => Ok(Csv)
    "tsv" => Ok(Tsv)
    _ => Err(Unknown)
}

shape_title : Shape -> Str
shape_title = |shape| match shape {
    Markdown => "Markdown"
    Csv => "CSV"
    Tsv => "TSV"
}

shape_word : Shape -> Str
shape_word = |shape| match shape {
    Markdown => "markdown"
    Csv => "csv"
    Tsv => "tsv"
}

## The raw line without its LF or CRLF terminator.
line_of : Str -> Str
line_of = |raw| {
    bytes = Str.to_utf8(raw)
    no_lf = if (List.last(bytes) ?? 0) == 10 { List.drop_last(bytes, 1) } else { bytes }
    Str.from_utf8_lossy(if (List.last(no_lf) ?? 0) == 13 { List.drop_last(no_lf, 1) } else { no_lf })
}

## The text after `count` space-separated words and the one space that
## follows the last of them; later spaces belong to the text.
after_words : Str, U64 -> Str
after_words = |line, count| Str.from_utf8_lossy(skip_words(Str.to_utf8(line), count))

skip_words : List(U8), U64 -> List(U8)
skip_words = |bytes, count| {
    if count == 0 {
        bytes
    } else {
        rest = drop_word(drop_spaces(bytes))
        if count == 1 {
            match List.first(rest) {
                Ok(32) => List.drop_first(rest, 1)
                _ => rest
            }
        } else {
            skip_words(rest, count - 1)
        }
    }
}

drop_spaces : List(U8) -> List(U8)
drop_spaces = |bytes| match List.first(bytes) {
    Ok(32) => drop_spaces(List.drop_first(bytes, 1))
    _ => bytes
}

drop_word : List(U8) -> List(U8)
drop_word = |bytes| match List.first(bytes) {
    Ok(32) => bytes
    Ok(_) => drop_word(List.drop_first(bytes, 1))
    Err(_) => bytes
}

# --- Reading rows ---

add_row : Model, Str -> Model
add_row = |model, text| {
    trimmed = Str.trim(text)
    bytes = Str.to_utf8(trimmed)
    cells = if List.first(bytes) == Ok(124) {
        markdown_cells(bytes)
    } else if List.contains(bytes, 9) {
        Ok(List.map(Str.split_on(trimmed, "\t"), Str.trim))
    } else {
        csv_cells(bytes)
    }
    header_size = List.len(List.first(model.table) ?? [])
    count = List.len(model.table)
    match cells {
        Err(Unclosed) => Commands.fail(model, "A quoted cell is never closed. Write a quote inside a quoted cell as two quotes, like \"say \"\"hi\"\"\".")
        Err(StrayQuote(at)) => Commands.fail(model, "A quote at character ${(at + 1).to_str()} is inside an unquoted cell. Quote the whole cell, like \"5\"\" tall\".")
        Err(Separator) => { ..model, ok: Bool.True, message: "Skipped the Markdown separator row; it is written for you." }
        Ok(row) => {
            if trimmed == "" {
                Commands.fail(model, "Enter row and the cells, like row North,100.")
            } else if List.len(row) > max_columns {
                Commands.fail(model, "A row can have at most 30 cells; this one has ${List.len(row).to_str()}.")
            } else if count >= max_rows {
                Commands.fail(model, "The table can have at most 200 rows.")
            } else if count == 0 {
                change(model, [row], "Added the header with ${plural(List.len(row), "column")}. Add each data row the same way.")
            } else if List.len(row) != header_size {
                Commands.fail(model, "This row has ${plural(List.len(row), "cell")} but the header has ${header_size.to_str()}. Leave a cell empty with two commas in a row, like a,,c.")
            } else {
                change(model, List.append(model.table, row), "Added row ${(count + 1).to_str()}.")
            }
        }
    }
}

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

## CSV in the RFC 4180 style. Unquoted cells are trimmed; quoted cells
## keep their spaces and write a quote as two quotes.
csv_cells : List(U8) -> Try(List(Str), [Unclosed, StrayQuote(U64), Separator])
csv_cells = |bytes| {
    start = { cells: [], cell: [], mode: Start, problem: None, at: 0 }
    after = List.fold(bytes, start, csv_step)
    match (after.problem, after.mode) {
        (Stray(at), _) => Err(StrayQuote(at))
        (None, Quoted) => Err(Unclosed)
        (None, Plain) => Ok(List.append(after.cells, Str.trim(Str.from_utf8_lossy(after.cell))))
        (None, _) => Ok(List.append(after.cells, Str.from_utf8_lossy(after.cell)))
    }
}

Scan : { cells : List(Str), cell : List(U8), mode : [Start, Plain, Quoted, Closed], problem : [None, Stray(U64)], at : U64 }

csv_step : Scan, U8 -> Scan
csv_step = |scan, b| {
    next = { ..scan, at: scan.at + 1 }
    match (scan.problem, scan.mode) {
        (Stray(_), _) => next
        (_, Start) => {
            if b == 34 {
                { ..next, mode: Quoted }
            } else if b == 44 {
                { ..next, cells: List.append(scan.cells, "") }
            } else if b == 32 {
                next
            } else {
                { ..next, mode: Plain, cell: [b] }
            }
        }
        (_, Plain) => {
            if b == 44 {
                { ..next, mode: Start, cells: List.append(scan.cells, Str.trim(Str.from_utf8_lossy(scan.cell))), cell: [] }
            } else if b == 34 {
                { ..next, problem: Stray(scan.at) }
            } else {
                { ..next, cell: List.append(scan.cell, b) }
            }
        }
        (_, Quoted) => if b == 34 { { ..next, mode: Closed } } else { { ..next, cell: List.append(scan.cell, b) } }
        (_, Closed) => {
            if b == 34 {
                { ..next, mode: Quoted, cell: List.append(scan.cell, 34) }
            } else if b == 44 {
                { ..next, mode: Start, cells: List.append(scan.cells, Str.from_utf8_lossy(scan.cell)), cell: [] }
            } else if b == 32 {
                next
            } else {
                { ..next, problem: Stray(scan.at) }
            }
        }
    }
}

## A Markdown table row: cells between pipes, `\|` for a pipe in a cell.
markdown_cells : List(U8) -> Try(List(Str), [Unclosed, StrayQuote(U64), Separator])
markdown_cells = |bytes| {
    inner = List.drop_first(bytes, 1)
    escaped_end = List.len(inner) >= 2 and List.get(inner, List.len(inner) - 2) == Ok(92)
    body = if List.last(inner) == Ok(124) and !escaped_end { List.drop_last(inner, 1) } else { inner }
    cells = split_pipes(body, [], [], Bool.False)
    if !List.is_empty(cells) and List.all(cells, is_separator) { Err(Separator) } else { Ok(cells) }
}

split_pipes : List(U8), List(Str), List(U8), Bool -> List(Str)
split_pipes = |bytes, done, cell, escaping| match List.first(bytes) {
    Err(_) => List.append(done, Str.trim(Str.from_utf8_lossy(cell)))
    Ok(b) => {
        rest = List.drop_first(bytes, 1)
        if escaping {
            kept = if b == 124 { [124] } else { [92, b] }
            split_pipes(rest, done, List.concat(cell, kept), Bool.False)
        } else if b == 92 {
            split_pipes(rest, done, cell, Bool.True)
        } else if b == 124 {
            split_pipes(rest, List.append(done, Str.trim(Str.from_utf8_lossy(cell))), [], Bool.False)
        } else {
            split_pipes(rest, done, List.append(cell, b), Bool.False)
        }
    }
}

is_separator : Str -> Bool
is_separator = |cell| {
    bytes = Str.to_utf8(cell)
    core = List.drop_last(List.drop_first(bytes, if List.first(bytes) == Ok(58) { 1 } else { 0 }), if List.last(bytes) == Ok(58) and List.len(bytes) > 1 { 1 } else { 0 })
    !List.is_empty(core) and List.all(core, |b| b == 45)
}

# --- Columns and numbers ---

## A column by its header, ignoring ASCII case, or by its number from 1.
column_of : List(List(Str)), Str -> Try(U64, Str)
column_of = |table, name| {
    header = List.first(table) ?? []
    wanted = lowered(name)
    by_name = position(header, wanted, 0)
    by_number = match digits_value(Str.to_utf8(name)) {
        Ok(n) if n >= 1 and n <= List.len(header) => Ok(n - 1)
        _ => Err(None)
    }
    match (by_name, by_number) {
        (Ok(i), _) => Ok(i)
        (_, Ok(i)) => Ok(i)
        _ => Err("No column is named ${name}. The columns are ${Str.join_with(header, ", ")}; a number from 1 to ${List.len(header).to_str()} works too.")
    }
}

position : List(Str), Str, U64 -> Try(U64, [None])
position = |cells, wanted, index| match List.get(cells, index) {
    Ok(cell) => if lowered(cell) == wanted { Ok(index) } else { position(cells, wanted, index + 1) }
    Err(_) => Err(None)
}

lowered : Str -> Str
lowered = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

digits_value : List(U8) -> Try(U64, [Invalid])
digits_value = |bytes| {
    if !List.is_empty(bytes) and List.len(bytes) <= 18 and List.all(bytes, |b| b >= 48 and b <= 57) {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    } else {
        Err(Invalid)
    }
}

## A decimal like 12, -3.5 or +0.25: at most 10 digits before the point
## and 6 after.
amount : Str -> Try(Amount, [Invalid])
amount = |text| {
    bytes = Str.to_utf8(text)
    sign = List.first(bytes) ?? 0
    negative = sign == 45
    body = if sign == 45 or sign == 43 { List.drop_first(bytes, 1) } else { bytes }
    parts = Str.split_on(Str.from_utf8_lossy(body), ".")
    pieces = match parts {
        [whole] => Ok((whole, ""))
        [whole, fraction] if fraction != "" => Ok((whole, fraction))
        _ => Err(Invalid)
    }
    match pieces {
        Ok((whole, fraction)) => {
            places = Str.count_utf8_bytes(fraction)
            if Str.count_utf8_bytes(whole) > 10 or places > 6 {
                Err(Invalid)
            } else {
                match (digits_value(Str.to_utf8(whole)), digits_value(Str.to_utf8(Str.concat(fraction, Str.join_with(List.repeat("0", 6 - places), ""))))) {
                    (Ok(w), Ok(f)) => {
                        micros = w * 1000000 + f
                        Ok({ negative: negative and micros != 0, micros, places })
                    }
                    _ => Err(Invalid)
                }
            }
        }
        Err(_) => Err(Invalid)
    }
}

is_amount : Str -> Bool
is_amount = |text| match amount(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

powers : List(U64)
powers = [1, 10, 100, 1000, 10000, 100000, 1000000]

## Written with `places` decimals, which every summed value fits.
shown : Amount -> Str
shown = |value| {
    whole = value.micros / 1000000
    scale = List.get(powers, 6 - value.places) ?? 1
    fraction = (value.micros % 1000000) / scale
    digits = fraction.to_str()
    used = Str.count_utf8_bytes(digits)
    pad = if used >= value.places { 0 } else { value.places - used }
    filled = Str.concat(Str.join_with(List.repeat("0", pad), ""), digits)
    sign = if value.negative { "-" } else { "" }
    if value.places == 0 { "${sign}${whole.to_str()}" } else { "${sign}${whole.to_str()}.${filled}" }
}

total : List(Amount) -> Amount
total = |values| {
    sums = List.fold(values, { up: 0, down: 0, places: 0 }, |acc, v| {
        places = if v.places > acc.places { v.places } else { acc.places }
        if v.negative { { ..acc, down: acc.down + v.micros, places } } else { { ..acc, up: acc.up + v.micros, places } }
    })
    if sums.up >= sums.down {
        { negative: Bool.False, micros: sums.up - sums.down, places: sums.places }
    } else {
        { negative: Bool.True, micros: sums.down - sums.up, places: sums.places }
    }
}

## Before when `a` is smaller.
order_amounts : Amount, Amount -> [Before, Same, After]
order_amounts = |a, b| {
    if a.negative and !b.negative {
        Before
    } else if !a.negative and b.negative {
        After
    } else if a.micros == b.micros {
        Same
    } else if (a.micros < b.micros) != a.negative {
        Before
    } else {
        After
    }
}

order_text : List(U8), List(U8), U64 -> [Before, Same, After]
order_text = |first, second, index| match (List.get(first, index), List.get(second, index)) {
    (Err(_), Err(_)) => Same
    (Err(_), Ok(_)) => Before
    (Ok(_), Err(_)) => After
    (Ok(a), Ok(b)) => if a < b { Before } else if a > b { After } else { order_text(first, second, index + 1) }
}

cell_at : List(Str), U64 -> Str
cell_at = |row, index| List.get(row, index) ?? ""

## A column is numeric when it has a value and every non-empty cell is a number.
numeric : List(List(Str)), U64 -> Bool
numeric = |body, index| {
    filled = List.keep_if(List.map(body, |row| cell_at(row, index)), |cell| cell != "")
    !List.is_empty(filled) and List.all(filled, is_amount)
}

# --- Changes ---

transposed : Model -> Model
transposed = |model| {
    width = List.len(List.first(model.table) ?? [])
    if List.is_empty(model.table) {
        Commands.fail(model, "Add rows before transposing. ${help}")
    } else {
        flipped = List.map_with_index(List.repeat(0, width), |_, c| List.map(model.table, |row| cell_at(row, c)))
        change(model, flipped, "Transposed ${plural(List.len(model.table), "row")} by ${plural(width, "column")} into ${plural(width, "row")} by ${plural(List.len(model.table), "column")}.")
    }
}

pivot : Model, Str, Str, Str -> Model
pivot = |model, group_name, value_name, how| {
    body = List.drop_first(model.table, 1)
    header = List.first(model.table) ?? []
    if List.is_empty(body) {
        Commands.fail(model, "Add a header and at least one data row before pivoting.")
    } else if how != "sum" and how != "count" and how != "min" and how != "max" {
        Commands.fail(model, "Pivot with sum, count, min or max, like pivot region sales sum.")
    } else {
        match (column_of(model.table, group_name), column_of(model.table, value_name)) {
            (Err(e), _) => Commands.fail(model, e)
            (_, Err(e)) => Commands.fail(model, e)
            (Ok(g), Ok(v)) => {
                checked = check_values(body, v, how, cell_at(header, v), 0)
                match checked {
                    Err(e) => Commands.fail(model, e)
                    Ok(_) => {
                        keys = List.fold(body, [], |acc, row| if List.contains(acc, cell_at(row, g)) { acc } else { List.append(acc, cell_at(row, g)) })
                        result = List.map(keys, |key| {
                            members = List.keep_if(body, |row| cell_at(row, g) == key)
                            [key, combined(List.map(members, |row| cell_at(row, v)), how)]
                        })
                        label = if how == "count" { "count" } else { "${cell_at(header, v)} (${how})" }
                        doing = match how {
                            "count" => "counting rows"
                            "min" => "taking the smallest ${cell_at(header, v)}"
                            "max" => "taking the largest ${cell_at(header, v)}"
                            _ => "summing ${cell_at(header, v)}"
                        }
                        change(model, List.prepend(result, [cell_at(header, g), label]), "Pivoted ${plural(List.len(body), "row")} into ${plural(List.len(keys), "group")} by ${cell_at(header, g)}, ${doing}.")
                    }
                }
            }
        }
    }
}

## Every value a sum, min or max reads must be a number or empty.
check_values : List(List(Str)), U64, Str, Str, U64 -> Try({}, Str)
check_values = |body, column, how, name, index| match List.get(body, index) {
    Err(_) => Ok({})
    Ok(row) => {
        cell = cell_at(row, column)
        if how == "count" or cell == "" or is_amount(cell) {
            check_values(body, column, how, name, index + 1)
        } else {
            Err("Data row ${(index + 1).to_str()} has ${name} '${cell}', which is not a number. Numbers look like 12, -3.5 or 0.25, with at most 10 digits before the point and 6 after; use count to count rows instead.")
        }
    }
}

## The value of one group: a row count, or the sum, smallest or largest
## of its non-empty numbers.
combined : List(Str), Str -> Str
combined = |cells, how| {
    values = List.keep_oks(List.keep_if(cells, |cell| cell != ""), amount)
    if how == "count" {
        List.len(cells).to_str()
    } else if how == "sum" {
        shown(total(values))
    } else {
        picked = List.fold(values, Err(None), |best, value| match best {
            Err(_) => Ok(value)
            Ok(current) => {
                order = order_amounts(value, current)
                better = if how == "min" { order_name(order) == "before" } else { order_name(order) == "after" }
                if better { Ok(value) } else { Ok(current) }
            }
        })
        match picked {
            Ok(value) => shown(value)
            Err(_) => ""
        }
    }
}

sorted : Model, Str, Bool -> Model
sorted = |model, name, descending| {
    body = List.drop_first(model.table, 1)
    if List.is_empty(body) {
        Commands.fail(model, "Add a header and at least one data row before sorting.")
    } else {
        match column_of(model.table, name) {
            Err(e) => Commands.fail(model, e)
            Ok(c) => {
                by_number = numeric(body, c)
                indexed = List.map_with_index(body, |row, i| { row, i })
                ordered = List.sort_with(indexed, |a, b| compare_rows(a, b, c, by_number, descending))
                header = List.first(model.table) ?? []
                kind = if by_number { "as numbers" } else { "as text, ignoring case" }
                direction = if descending { "largest first" } else { "smallest first" }
                change(model, List.prepend(List.map(ordered, |entry| entry.row), header), "Sorted ${plural(List.len(body), "row")} by ${cell_at(header, c)} ${kind}, ${direction}; empty cells go last.")
            }
        }
    }
}

## Empty cells last, then by value, then in their original order.
compare_rows : { row : List(Str), i : U64 }, { row : List(Str), i : U64 }, U64, Bool, Bool -> [Before, Same, After]
compare_rows = |a, b, column, by_number, descending| {
    x = cell_at(a.row, column)
    y = cell_at(b.row, column)
    first = if x == "" and y == "" {
        Same
    } else if x == "" {
        After
    } else if y == "" {
        Before
    } else {
        raw = if by_number {
            match (amount(x), amount(y)) {
                (Ok(p), Ok(q)) => order_amounts(p, q)
                _ => Same
            }
        } else {
            match order_text(Str.to_utf8(lowered(x)), Str.to_utf8(lowered(y)), 0) {
                Same => order_text(Str.to_utf8(x), Str.to_utf8(y), 0)
                other => other
            }
        }
        if descending { flip(raw) } else { raw }
    }
    match first {
        Same => if a.i < b.i { Before } else if a.i > b.i { After } else { Same }
        other => other
    }
}

order_name : [Before, Same, After] -> Str
order_name = |order| match order {
    Before => "before"
    Same => "same"
    After => "after"
}

flip : [Before, Same, After] -> [Before, Same, After]
flip = |order| match order {
    Before => After
    After => Before
    Same => Same
}

# --- Writing tables ---

emit : List(List(Str)), Shape -> List(Str)
emit = |table, shape| {
    if List.is_empty(table) {
        []
    } else {
        match shape {
            Markdown => markdown(table)
            Csv => List.map(table, csv_row)
            Tsv => List.map(table, |row| Str.join_with(List.map(row, |cell| Str.from_utf8_lossy(List.map(Str.to_utf8(cell), |b| if b == 9 { 32 } else { b }))), "\t"))
        }
    }
}

csv_row : List(Str) -> Str
csv_row = |row| Str.join_with(List.map(row, csv_cell), ",")

## Quote a cell that holds a comma, a quote or spaces at either end.
csv_cell : Str -> Str
csv_cell = |cell| {
    bytes = Str.to_utf8(cell)
    edge = List.first(bytes) == Ok(32) or List.last(bytes) == Ok(32)
    if edge or List.contains(bytes, 44) or List.contains(bytes, 34) {
        doubled = List.fold(bytes, [], |acc, b| if b == 34 { List.concat(acc, [34, 34]) } else { List.append(acc, b) })
        "\"${Str.from_utf8_lossy(doubled)}\""
    } else {
        cell
    }
}

## Characters, not bytes, so accented text still lines up.
width_of : Str -> U64
width_of = |text| List.count_if(Str.to_utf8(text), |b| b < 128 or b >= 192)

escape_pipes : Str -> Str
escape_pipes = |cell| Str.join_with(Str.split_on(cell, "|"), "\\|")

padded : Str, U64, Bool -> Str
padded = |cell, size, right| {
    gap = Str.join_with(List.repeat(" ", size - width_of(cell)), "")
    if right { Str.concat(gap, cell) } else { Str.concat(cell, gap) }
}

## A Markdown table with padded columns; number columns align right.
markdown : List(List(Str)) -> List(Str)
markdown = |table| {
    cells = List.map(table, |row| List.map(row, escape_pipes))
    body = List.drop_first(table, 1)
    count = List.len(List.first(table) ?? [])
    widths = List.map_with_index(List.repeat(0, count), |_, c| List.fold(cells, 3, |widest, row| {
        w = width_of(cell_at(row, c))
        if w > widest { w } else { widest }
    }))
    rights = List.map_with_index(List.repeat(0, count), |_, c| numeric(body, c))
    line = |row| {
        parts = List.map_with_index(row, |cell, c| padded(cell, List.get(widths, c) ?? 3, List.get(rights, c) ?? Bool.False))
        "| ${Str.join_with(parts, " | ")} |"
    }
    rule = List.map_with_index(widths, |w, c| {
        dashes = Str.join_with(List.repeat("-", if List.get(rights, c) ?? Bool.False { w - 1 } else { w }), "")
        if List.get(rights, c) ?? Bool.False { "${dashes}:" } else { dashes }
    })
    rows = List.map(cells, line)
    List.concat([List.first(rows) ?? "", "| ${Str.join_with(rule, " | ")} |"], List.drop_first(rows, 1))
}

# --- Snapshots ---

snapshot : Model -> Str
snapshot = |model| {
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    head = ["markdown-table-pivot 1", "shape ${shape_word(model.shape)}", ok_line, "message ${model.message}", "rows ${List.len(model.table).to_str()}"]
    tail = List.prepend(List.map(model.before, csv_row), "before ${List.len(model.before).to_str()}")
    game_base = "game ${model.game_level.to_str()} ${model.game_score.to_str()} ${model.game_lives.to_str()} ${model.game_tries.to_str()} ${model.game_status.to_str()} ${model.game_hints.to_str()} ${model.game_streak.to_str()} ${model.game_pick.to_str()}"
    ## Variant/tier are additive: omitted at their defaults, so legacy
    ## idle and non-idle snapshots keep their exact old bytes. When
    ## present they sit before the checksum, which then covers them.
    game_fields = [model.game_level, model.game_score, model.game_lives, model.game_tries, model.game_status, model.game_hints, model.game_streak, model.game_pick]
    game_line = if model.game_variant == 0 and model.game_tier == 0 {
        if model.game_status == 0 { game_base } else { "${game_base} ${challenge_check(game_fields).to_str()}" }
    } else {
        "${game_base} ${model.game_variant.to_str()} ${model.game_tier.to_str()} ${challenge_check(List.concat(game_fields, [model.game_variant, model.game_tier])).to_str()}"
    }
    Str.join_with(List.concat(List.concat(List.concat(head, List.map(model.table, csv_row)), tail), [game_line]), "\n")
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    shape_line = rest_of(cell_at(parts, 1), "shape ")
    message = rest_of(cell_at(parts, 3), "message ")
    row_count = digits_value(Str.to_utf8(rest_of(cell_at(parts, 4), "rows ")))
    rebuilt = match (shape_of(shape_line), row_count) {
        (Ok(shape), Ok(n)) if cell_at(parts, 0) == "markdown-table-pivot 1" and n <= max_rows => {
            table = rows_from(List.sublist(parts, { start: 5, len: n }))
            before_count = digits_value(Str.to_utf8(rest_of(cell_at(parts, 5 + n), "before ")))
            match (table, before_count) {
                (Ok(rows), Ok(m)) if m <= max_rows => match rows_from(List.sublist(parts, { start: 6 + n, len: m })) {
                    Ok(earlier) if List.len(earlier) == m and List.len(rows) == n and rectangular(rows) and rectangular(earlier) => Ok(challenge_apply_state({ table: rows, before: earlier, shape, message, ok: cell_at(parts, 2) == "ok 1", game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: 0, game_tier: 0 }, rest_of(cell_at(parts, 6 + n + m), "game ")))
                    _ => Err(Invalid)
                }
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text or Str.drop_suffix(snapshot(state), "\ngame 0 0 3 3 0 0 0 1") == text => state
        _ => init(0)
    }
}

rest_of : Str, Str -> Str
rest_of = |line, prefix| if Str.starts_with(line, prefix) { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(line), Str.count_utf8_bytes(prefix))) } else { "" }

## Real play only ever holds rectangular tables of at most 30 cells;
## a forged ragged or oversized snapshot table is rejected whole.
rectangular : List(List(Str)) -> Bool
rectangular = |rows| {
    width = List.len(List.first(rows) ?? [])
    width <= max_columns and List.all(rows, |row| List.len(row) == width)
}

rows_from : List(Str) -> Try(List(List(Str)), [Invalid])
rows_from = |texts| List.fold(texts, Ok([]), |acc, text| match (acc, csv_cells(Str.to_utf8(text))) {
    (Ok(rows), Ok(row)) => Ok(List.append(rows, row))
    _ => Err(Invalid)
})

# --- Tests ---

enter : Model, List(Str) -> Model
enter = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

fixture = update(init(0), 1, "example")

# The issue's worked example: pivoting the region/sales CSV sums sales per region.
expect fixture.table == [["region", "sales (sum)"], ["North", "150"], ["South", "250"]]
expect lines(fixture) == [
    "| region | sales (sum) |",
    "| ------ | ----------: |",
    "| North  |         150 |",
    "| South  |         250 |",
]
expect fixture.message == "Pivoted 3 rows into 2 groups by region, summing sales."
expect lines(update(fixture, 1, "as csv")) == ["region,sales (sum)", "North,150", "South,250"]
expect lines(update(fixture, 1, "as tsv")) == ["region\tsales (sum)", "North\t150", "South\t250"]

# Transposing a 2-by-3 table gives 3 by 2.
small = enter(init(0), ["row a,b,c", "row 1,2,3"])
expect update(small, 1, "transpose").table == [["a", "1"], ["b", "2"], ["c", "3"]]
expect update(small, 1, "transpose").message == "Transposed 2 rows by 3 columns into 3 rows by 2 columns."
expect update(update(small, 1, "transpose"), 1, "transpose").table == small.table

# Markdown, TSV and quoted CSV rows all read.
mixed = enter(init(0), ["row | Name | Note |", "row |---|:---:|", "row | Ann | a \\| b |", "row Bo\t two words ", "row \"Cy, Jr.\",\"say \"\"hi\"\"\""])
expect mixed.table == [["Name", "Note"], ["Ann", "a | b"], ["Bo", "two words"], ["Cy, Jr.", "say \"hi\""]]
expect lines(update(mixed, 1, "as csv")) == ["Name,Note", "Ann,a | b", "Bo,two words", "\"Cy, Jr.\",\"say \"\"hi\"\"\""]
expect List.get(lines(mixed), 2) == Ok("| Ann     | a \\| b    |")
expect enter(init(0), ["row | Name | Note |", "row |---|---|"]).message == "Skipped the Markdown separator row; it is written for you."

# Pivots: count, min, max, decimals, negatives and empty cells.
sales = enter(init(0), ["row team,score,note", "row red,1.5,x", "row blue,-2,", "row red,,y", "row blue,0.25,z", "row red,3,"])
expect update(sales, 1, "pivot team score").table == [["team", "score (sum)"], ["red", "4.5"], ["blue", "-1.75"]]
expect update(sales, 1, "pivot TEAM 2 count").table == [["team", "count"], ["red", "3"], ["blue", "2"]]
expect update(sales, 1, "pivot team score min").table == [["team", "score (min)"], ["red", "1.5"], ["blue", "-2"]]
expect update(sales, 1, "pivot team score max").table == [["team", "score (max)"], ["red", "3"], ["blue", "0.25"]]
expect update(sales, 1, "pivot team note").message == "Data row 1 has note 'x', which is not a number. Numbers look like 12, -3.5 or 0.25, with at most 10 digits before the point and 6 after; use count to count rows instead."
expect update(sales, 1, "pivot team note count").table == [["team", "count"], ["red", "3"], ["blue", "2"]]

# Sorting: numbers as numbers, text ignoring case, empty cells last, ties stable.
expect List.map(List.drop_first(update(sales, 1, "sort score").table, 1), |row| cell_at(row, 1)) == ["-2", "0.25", "1.5", "3", ""]
expect List.map(List.drop_first(update(sales, 1, "sort score desc").table, 1), |row| cell_at(row, 1)) == ["3", "1.5", "0.25", "-2", ""]
expect List.map(List.drop_first(update(sales, 1, "sort team").table, 1), |row| cell_at(row, 1)) == ["-2", "0.25", "1.5", "", "3"]
expect List.map(List.drop_first(update(enter(init(0), ["row w", "row b", "row A", "row a", "row B"]), 1, "sort w").table, 1), |row| cell_at(row, 0)) == ["A", "a", "B", "b"]

# Undo swaps back and forth; clear can be undone. Example keeps the
# user's own (here empty) table for undo, not its raw rows.
expect update(update(fixture, 1, "undo"), 1, "undo").table == fixture.table
expect update(fixture, 1, "undo").table == []
expect update(update(fixture, 1, "clear"), 1, "undo").table == fixture.table

# Mistakes keep the table and say what is wrong.
expect update(small, 1, "row 1,2").message == "This row has 2 cells but the header has 3. Leave a cell empty with two commas in a row, like a,,c."
expect update(small, 1, "row \"open").message == "A quoted cell is never closed. Write a quote inside a quoted cell as two quotes, like \"say \"\"hi\"\"\"."
expect update(small, 1, "row a\"b,c,d").message == "A quote at character 2 is inside an unquoted cell. Quote the whole cell, like \"5\"\" tall\"."
expect update(small, 1, "sort size").message == "No column is named size. The columns are a, b, c; a number from 1 to 3 works too."
expect update(small, 1, "pivot a b median").message == "Pivot with sum, count, min or max, like pivot region sales sum."
expect update(init(0), 1, "transpose").ok == Bool.False
expect update(init(0), 1, "undo").message == "There is nothing to undo."
expect List.all(["row 1,2", "row \"x", "sort zz", "pivot a zz", "as html", "nonsense", "row"], |command| {
    after = update(small, 1, command)
    !after.ok and after.table == small.table
})

# Snapshots restore the same state, including undo.
expect restore(snapshot(fixture)) == fixture
expect restore(snapshot(mixed)) == mixed
expect restore(snapshot(update(sales, 1, "pivot team score min"))) == update(sales, 1, "pivot team score min")
expect restore(snapshot(init(0))) == init(0)
expect restore("markdown-table-pivot 1\nshape csv\nok 1\nmessage hi\nrows 9") == init(0)

## --- Challenge mode (lane UK, tranche DG) ----------------------------------
## Eight escalating rounds over this tool's own subject matter. Guess the
## exact whole-number answer: three tries a round (two in rounds 7-8),
## three lives a campaign, one priced hint a round, streaks raise the
## award. Status: 0 idle, 1 playing, 2 won, 3 lost, 4 retired. The tool
## (including reset and example) pauses while a round is live; quit
## retires with the score kept and never resumes. Variant (seed at init,
## rotated on life-loss, restart and quit-to-idle) shifts every round's
## numbers, so memorised or revealed answers do not farm the next
## attempt; variant 0 is the original set. Tier rises on each win-next
## (fewer lives, then fewer tries, +25 pts a round a tier).
challenge_prompt : U64, U64 -> Str
challenge_prompt = |level, v| if level == 1 { "A table has a header plus ${(3 + v).to_str()} data rows: total rows?" } else if level == 2 { "Pivot sums North sales ${(100 + 10 * v).to_str()} and ${(50 + 5 * v).to_str()}: group total?" } else if level == 3 { "Group totals are 10, 20 and ${(30 + 10 * v).to_str()}: grand total?" } else if level == 4 { "Transposing a 3-row by ${(5 + v).to_str()}-column table: rows afterwards?" } else if level == 5 { "Pivot count: ${(7 + 4 * v).to_str()} data rows in 3 groups, largest group has ${(3 + 2 * v).to_str()}, others share the rest equally: each other group?" } else if level == 6 { "Values total ${(240 + 40 * v).to_str()} across 4 rows: mean value?" } else if level == 7 { "Sorting descending, values 45, ${(90 + 10 * v).to_str()}, 12, ${(90 + 10 * v).to_str()}: second value shown?" } else if level == 8 { "The row cap is 200 and ${(137 - 10 * v).to_str()} rows are loaded: rows remaining?" } else { "No round." }

challenge_answer : U64, U64 -> U64
challenge_answer = |level, v| if level == 1 { 4 + v } else if level == 2 { 150 + 15 * v } else if level == 3 { 60 + 10 * v } else if level == 4 { 5 + v } else if level == 5 { 2 + v } else if level == 6 { 60 + 10 * v } else if level == 7 { 90 + 10 * v } else if level == 8 { 63 + 10 * v } else { 0 }

## Hints name the method only; restating the round's arithmetic would
## hand over the answer the hint is merely meant to cheapen.
challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "The header counts as a row." } else if level == 2 { "Add the group's values together." } else if level == 3 { "Add every group total." } else if level == 4 { "Rows and columns swap places." } else if level == 5 { "Take the largest group out, then split what is left evenly." } else if level == 6 { "Divide the total by the number of rows." } else if level == 7 { "Ties stay adjacent when sorted." } else if level == 8 { "Cap minus what is already loaded." } else { "No hint." }

## Perfect-play maximum at a tier: 1980 base, +25 a round a tier,
## less the try each round loses from tier 2 (index) on.
challenge_max_score : U64 -> U64
challenge_max_score = |tier| 1980 + 200 * tier - (if tier >= 2 { 160 } else { 0 })

## S is for winning near-perfectly (90% of the tier maximum, so hints
## on every round already forfeit it); a loss or retirement caps at A
## however many points were banked before the fall.
challenge_grade : Model -> Str
challenge_grade = |m| {
    pct = m.game_score * 100 / challenge_max_score(m.game_tier)
    if m.game_status == 2 and pct >= 90 { "S" } else if pct >= 75 { "A" } else if pct >= 60 { "B" } else if pct >= 40 { "C" } else { "D" }
}

challenge_tries_for : U64, U64 -> U64
challenge_tries_for = |level, tier| {
    base = if level >= 7 { 2 } else { 3 }
    if tier >= 2 { base - 1 } else { base }
}

## What a correct guess pays right now, hint debt included.
challenge_paid : Model -> U64
challenge_paid = |m| {
    award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 25 * m.game_tier
    cost = challenge_hint_cost(m.game_level) * m.game_hints
    if award > cost + 10 { award - cost } else { 10 }
}

challenge_buttons : Model -> Str
challenge_buttons = |m| if m.game_status == 1 {
    if m.game_hints >= 1 { "Buttons: [+] [-] [up] [down] [guess] [score] [quit] [help]" } else { "Buttons: [+] [-] [up] [down] [guess] [hint] [score] [quit] [help]" }
} else if m.game_status == 0 {
    "Buttons: [example] [play] [reset] [help]"
} else {
    "Buttons: [next] [score] [example] [reset] [quit] [help]"
}

challenge_hint_cost : U64 -> U64
challenge_hint_cost = |level| 10 + 5 * level

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Tier: ${(m.game_tier + 1).to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Grade: ${challenge_grade(m)}. Type next for a harder set, or quit to return to the tool."
} else if m.game_status == 3 {
    "GAME OVER at round ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: ${challenge_grade(m)}. Type next to retry, or quit to return to the tool."
} else if m.game_status == 4 {
    "Retired at round ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}. Grade: ${challenge_grade(m)}. Type next to play again, or quit to return to the tool."
} else {
    "No game running. Type play to start the 8-round challenge."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["Challenge: type play for 8 rounds, guess the exact answer, hint helps for a price, next restarts with fresh numbers.", challenge_buttons(m)]
} else if m.game_status == 1 {
    danger = if m.game_lives == 1 or m.game_tries == 1 { ["DANGER: last ${if m.game_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if m.game_tries == 1 { "a life" } else { "a try" }}!"] } else { [] }
    List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level, m.game_variant)}", challenge_score_text(m), "Correct now pays ${challenge_paid(m).to_str()} pts (later rounds, streaks and tiers pay more; hint costs ${challenge_hint_cost(m.game_level).to_str()} award, once per round).", "Guess with guess <n> or a bare number; + / - / up / down moves the pick, guess commits it.", challenge_buttons(m)], danger)
} else if m.game_status == 2 {
    [challenge_score_text(m), "GOAL cleared. Next is a harder tier with ${challenge_next_lives(m).to_str()} ${if challenge_next_lives(m) == 1 { "life" } else { "lives" }} and fresh numbers; reset only clears the table and keeps this score.", challenge_buttons(m)]
} else {
    [challenge_score_text(m), "Type next to play again with fresh numbers, or quit to return to the tool; reset only clears the table and keeps this score.", challenge_buttons(m)]
}

challenge_next_lives : Model -> U64
challenge_next_lives = |m| if m.game_status == 2 and m.game_lives > 1 { m.game_lives - 1 } else if m.game_status == 2 { 1 } else { 3 }

challenge_finish : Model -> Model
challenge_finish = |m| m

challenge_start : Model -> Model
challenge_start = |m| {
    lives = challenge_next_lives(m)
    tier = if m.game_status == 2 and m.game_tier < 4 { m.game_tier + 1 } else { m.game_tier }
    variant = if m.game_status == 0 { m.game_variant } else { (m.game_variant + 1) % 5 }
    pick = if m.game_status == 0 and m.game_pick >= 1 and m.game_pick <= 1000000 { m.game_pick } else { 1 }
    lead = if m.game_status == 2 { "Harder set with ${lives.to_str()} ${if lives == 1 { "life" } else { "lives" }}! " } else { "" }
    challenge_finish({ ..m, game_level: 1, game_score: 0, game_lives: lives, game_tries: challenge_tries_for(1, tier), game_status: 1, game_hints: 0, game_streak: 0, game_pick: pick, game_variant: variant, game_tier: tier, ok: Bool.True, message: "${lead}Round 1/8: ${challenge_prompt(1, variant)} Guess the exact whole number." })
}

## Quitting mid-round retires the campaign with its score kept (status 4);
## it never resumes, so the tool cannot be used as an oracle between quit
## and play. Quitting a finished campaign returns to the idle tool.
challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else if m.game_status == 1 {
    challenge_finish({ ..m, game_status: 4, ok: Bool.True, message: "Retired at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Grade: ${challenge_grade(m)}. Type next to play again, or use the tool." })
} else {
    challenge_finish({ ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: (m.game_variant + 1) % 5, ok: Bool.True, message: "Left the challenge with final score ${m.game_score.to_str()} (grade ${challenge_grade(m)}). Type play to start again with fresh numbers, or use the tool." })
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 1 {
    { ..m, ok: Bool.False, message: "Hint already shown this round (-${challenge_hint_cost(m.game_level).to_str()} award, no extra charge): ${challenge_hint(m.game_level)}" }
} else {
    challenge_finish({ ..m, game_hints: 1, ok: Bool.True, message: "Hint (-${challenge_hint_cost(m.game_level).to_str()} award): ${challenge_hint(m.game_level)}" })
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up and m.game_pick + step <= 1000000 { m.game_pick + step } else if up { 1000000 } else if m.game_pick > step { m.game_pick - step } else { 1 }
    challenge_finish({ ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." })
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level, m.game_variant) {
        paid = challenge_paid(m)
        score = m.game_score + paid
        if m.game_level >= 8 {
            challenge_finish({ ..m, game_score: score, game_status: 2, game_hints: 0, game_streak: m.game_streak + 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. YOU WIN! Final score: ${score.to_str()}. Grade: ${challenge_grade({ ..m, game_score: score, game_status: 2 })}. Type next for a harder set, or quit to return to the tool." })
        } else {
            next_level = m.game_level + 1
            challenge_finish({ ..m, game_level: next_level, game_score: score, game_tries: challenge_tries_for(next_level, m.game_tier), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level, m.game_variant)}" })
        }
    } else {
        answer = challenge_answer(m.game_level, m.game_variant)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            challenge_finish({ ..m, game_tries: tries, game_pick: guess, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." })
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            variant = (m.game_variant + 1) % 5
            challenge_finish({ ..m, game_lives: lives, game_tries: challenge_tries_for(m.game_level, m.game_tier), game_streak: 0, game_pick: 1, game_hints: 0, game_variant: variant, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction} - round failed, that answer was ${answer.to_str()}. ${lives.to_str()} lives left; same round, fresh numbers: ${challenge_prompt(m.game_level, variant)}" })
        } else {
            challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_hints: 0, game_streak: 0, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()}. Grade: ${challenge_grade(m)}. Type next to retry, or quit to return to the tool." })
        }
    }
}

challenge_parse : Str -> U64
challenge_parse = |s| {
    bs = Str.to_utf8(s)
    if List.is_empty(bs) or List.len(bs) > 9 {
        0
    } else {
        List.fold(bs, 0, |acc, b| if b >= 48 and b <= 57 { acc * 10 + U8.to_u64(b - 48) } else { 0 })
    }
}

challenge_is_number : Str -> Bool
challenge_is_number = |s| {
    bs = Str.to_utf8(s)
    !List.is_empty(bs) and List.all(bs, |b| b >= 48 and b <= 57)
}

challenge_word : List(Str), U64 -> Str
challenge_word = |words, i| List.get(words, i) ?? ""

challenge_bad : Model, Str -> Model
challenge_bad = |model, message| { ..model, ok: Bool.False, message }

challenge_guess_word : Model, List(Str) -> Model
challenge_guess_word = |model, words| if List.len(words) == 1 {
    challenge_guess(model, model.game_pick)
} else if List.len(words) == 2 and challenge_is_number(challenge_word(words, 1)) and Str.count_utf8_bytes(challenge_word(words, 1)) <= 7 and challenge_parse(challenge_word(words, 1)) <= 1000000 {
    challenge_guess(model, challenge_parse(challenge_word(words, 1)))
} else if List.len(words) == 2 {
    challenge_bad(model, "Guess a whole number from 0 to 1000000, like guess 42; no try was used.")
} else {
    challenge_bad(model, "guess takes one number at most, like guess 42; no try was used.")
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| {
    cmd = lowered(challenge_word(words, 0))
    single = List.len(words) == 1
    busy = "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit."
    if !single and challenge_is_cmd(cmd) and cmd != "guess" and cmd != "answer" {
        challenge_bad(model, "${cmd} takes no extra words; nothing changed. Enter ${cmd} on its own.")
    } else {
        match cmd {
            "play" => if model.game_status == 1 { challenge_bad(model, busy) } else { challenge_start(model) }
            "start" => if model.game_status == 1 { challenge_bad(model, busy) } else { challenge_start(model) }
            "next" => if model.game_status == 1 { challenge_bad(model, "${busy} Next starts a new set after a win, loss or retirement.") } else { challenge_start(model) }
            "again" => if model.game_status == 1 { challenge_bad(model, busy) } else { challenge_start(model) }
            "hint" => challenge_hint_cmd(model)
            "clue" => challenge_hint_cmd(model)
            "score" => challenge_finish({ ..model, ok: Bool.True, message: challenge_score_text(model) })
            "help" => { ..model, ok: Bool.True, message: "Challenge: play starts, guess <n> or a bare number answers, + / - / up / down moves the pick, hint costs award once per round, score shows progress, quit retires with your score kept, next starts a new set with fresh numbers (harder tier after a win). ${help}" }
            "quit" => challenge_quit(model)
            "stop" => challenge_quit(model)
            "+" => challenge_adjust(model, 1, Bool.True)
            "more" => challenge_adjust(model, 1, Bool.True)
            "up" => challenge_adjust(model, 10, Bool.True)
            "-" => challenge_adjust(model, 1, Bool.False)
            "less" => challenge_adjust(model, 1, Bool.False)
            "down" => challenge_adjust(model, 10, Bool.False)
            "guess" => challenge_guess_word(model, words)
            "answer" => challenge_guess_word(model, words)
            "enter" => challenge_guess(model, model.game_pick)
            "go" => challenge_guess(model, model.game_pick)
            _ => if model.game_status == 1 and single and challenge_is_number(challenge_word(words, 0)) and Str.count_utf8_bytes(challenge_word(words, 0)) <= 7 and challenge_parse(challenge_word(words, 0)) <= 1000000 {
                challenge_guess(model, challenge_parse(challenge_word(words, 0)))
            } else if model.game_status == 1 and single and challenge_is_number(challenge_word(words, 0)) {
                challenge_bad(model, "Guess a whole number from 0 to 1000000, like guess 42; no try was used.")
            } else if model.game_status == 1 {
                challenge_bad(model, "The tool is paused during round ${model.game_level.to_str()}/8 - guess <n>, hint, score, or quit first; nothing changed.")
            } else {
                challenge_bad(model, "Unknown challenge command. Type play to start, or help for the tool.")
            }
        }
    }
}

challenge_is_cmd : Str -> Bool
challenge_is_cmd = |cmd| List.contains(["play", "start", "next", "again", "hint", "clue", "score", "help", "quit", "stop", "+", "more", "up", "-", "less", "down", "guess", "answer", "enter", "go"], lowered(cmd))

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Button-only play: from pick 1, up/+ presses reach the answer, guess commits.
press_to : U64 -> List(Str)
press_to = |answer| List.concat(List.concat(List.repeat("up", (answer - 1) / 10), List.repeat("+", (answer - 1) % 10)), ["guess"])

## Challenge: a full winning campaign, a losing one, hint/quit/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 4", "guess 150", "guess 60", "guess 5", "guess 2", "guess 60", "guess 90", "guess 63"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 4"]), ["quit"]).game_status == 4
expect {
    mid = challenge_play(init(0), ["play", "guess 4", "hint"])
    restored = restore(snapshot(mid))
    restored.game_level == mid.game_level and restored.game_score == mid.game_score and restored.game_status == 1 and restored.game_hints == 1
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## Second pass: capitalization, arity, invalid guesses, hint pricing,
## oracle/reset guards, retirement, harder next set, seed, forgery.
expect {
    caps = challenge_play(init(0), ["PLAY", "Guess 4"])
    caps.game_level == 2 and update(small, 1, "TRANSPOSE").table == [["a", "1"], ["b", "2"], ["c", "3"]] and update(sales, 1, "pivot team score SUM").table == update(sales, 1, "pivot team score").table and lines(update(fixture, 1, "AS CSV")) == ["region,sales (sum)", "North,150", "South,250"]
}
expect {
    arity = challenge_play(init(0), ["play now", "play", "hint please", "guess 4 5", "quit now", "score x"])
    arity.game_status == 1 and arity.game_hints == 0 and arity.game_tries == 3 and update(fixture, 1, "reset now").table == fixture.table and update(fixture, 1, "example now").table == fixture.table and update(fixture, 1, "RESET NOW").table == fixture.table
}
expect {
    invalid = challenge_play(init(0), ["play", "guess abc", "guess 4x", "guess -1", "guess 9999999", "guess 12345678901", "9999999"])
    invalid.game_tries == 3 and invalid.game_lives == 3 and !invalid.ok
}
expect {
    hinted = challenge_play(init(0), ["play", "hint", "hint", "hint", "guess 4"])
    hinted.game_score == 115 and hinted.game_level == 2
}
expect {
    guarded = challenge_play(init(0), ["play", "guess 4", "example", "reset", "EXAMPLE", "RESET"])
    guarded.game_status == 1 and guarded.game_level == 2 and guarded.game_score > 0 and List.is_empty(guarded.table)
}
expect {
    won2 = challenge_play(init(0), ["play", "guess 4", "guess 150", "guess 60", "guess 5", "guess 2", "guess 60", "guess 90", "guess 63"])
    reset_won = update(won2, 1, "reset")
    harder = update(won2, 1, "next")
    reset_won.game_status == 2 and reset_won.game_score == won2.game_score and harder.game_status == 1 and harder.game_lives == 2 and harder.game_score == 0 and Str.contains(view(won2), "Grade:")
}
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = update(lost, 1, "next")
    lost.game_status == 3 and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0 and Str.contains(view(lost), "GAME OVER")
}
expect {
    retired = challenge_play(init(0), ["play", "guess 4", "quit"])
    tooled = update(retired, 1, "row a,b")
    replayed = update(retired, 1, "play")
    retired.game_status == 4 and retired.game_score > 0 and tooled.table == [["a", "b"]] and replayed.game_status == 1 and replayed.game_score == 0 and replayed.game_level == 1
}
expect init(5).game_pick == 6 and challenge_play(init(5), ["play"]).game_pick == 6 and init(0).game_pick == 1
expect {
    late = challenge_play(init(0), ["play", "guess 4", "guess 150", "guess 60", "guess 5", "guess 2", "guess 60"])
    late.game_level == 7 and late.game_tries == 2
}
expect {
    mid2 = challenge_play(init(0), ["play", "guess 4", "hint"])
    forged_check = restore(Str.concat(snapshot(mid2), " 1"))
    forged_typed = restore(Str.concat(Str.drop_suffix(snapshot(init(0)), "game 0 0 3 3 0 0 0 1"), "game 8 3000 3 3 2 0 8 1"))
    forged_idle = restore(Str.concat(Str.drop_suffix(snapshot(init(0)), "game 0 0 3 3 0 0 0 1"), "game 8 3000 3 3 0 0 8 1"))
    forged_check == init(0) and forged_typed == init(0) and forged_idle == init(0) and restore(snapshot(mid2)) == mid2
}
expect {
    capped = update({ ..init(0), game_status: 1, game_level: 1, game_pick: 1000000 }, 1, "+")
    wrong = challenge_play(init(0), ["play", "guess 9"])
    capped.game_pick == 1000000 and !wrong.ok and wrong.game_tries == 2
}

## Third pass: seed variants rotate on life-loss/restart/quit, tiers
## escalate past the lives floor, S needs a near-perfect win, buttons
## are state-aware verbatim commands, reset/example are undoable.
expect {
    presses = List.fold([4, 150, 60, 5, 2, 60, 90, 63], ["play"], |acc, answer| List.concat(acc, press_to(answer)))
    won_buttons = challenge_play(init(0), presses)
    won_buttons.game_status == 2 and won_buttons.game_score == 1980 and Str.contains(view(won_buttons), "Grade: S") and Str.contains(view(won_buttons), "Buttons: [next] [score] [example] [reset] [quit] [help]")
}
expect {
    lost_buttons = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 9)))
    lost_buttons.game_status == 3 and lost_buttons.game_score == 0 and Str.contains(view(lost_buttons), "GAME OVER")
}
expect {
    seeded = challenge_play(init(1), ["play", "guess 5", "guess 165"])
    init(1).game_variant == 1 and seeded.game_level == 3 and challenge_play(init(1), ["play", "guess 4"]).game_tries == 2
}
expect {
    failed = challenge_play(init(0), ["play", "hint", "guess 999999", "guess 999999", "guess 999999"])
    recovered = challenge_play(failed, ["hint", "guess 5"])
    failed.game_lives == 2 and failed.game_variant == 1 and failed.game_hints == 0 and Str.contains(failed.message, "fresh numbers") and recovered.game_level == 2 and recovered.game_score == 115
}
expect {
    won_tier0 = challenge_play(init(0), ["play", "guess 4", "guess 150", "guess 60", "guess 5", "guess 2", "guess 60", "guess 90", "guess 63"])
    harder = update(won_tier0, 1, "next")
    won_tier1 = challenge_play(harder, ["guess 5", "guess 165", "guess 70", "guess 6", "guess 3", "guess 70", "guess 100", "guess 73"])
    tier2 = update(won_tier1, 1, "next")
    harder.game_tier == 1 and harder.game_variant == 1 and harder.game_lives == 2 and won_tier1.game_status == 2 and tier2.game_tier == 2 and tier2.game_variant == 2 and tier2.game_lives == 1 and tier2.game_tries == 2 and challenge_play(tier2, ["guess 6"]).game_level == 2
}
expect {
    near = challenge_play(init(0), ["play", "guess 4", "guess 150", "guess 60", "guess 5", "guess 2", "guess 60", "guess 90"])
    fallen = challenge_play(near, List.repeat("guess 999999", 6))
    fallen.game_status == 3 and fallen.game_score == 1625 and Str.contains(view(fallen), "Grade: A") and !Str.contains(view(fallen), "Grade: S")
}
expect {
    idle_view = view(init(0))
    live_view = view(challenge_play(init(0), ["play"]))
    hinted_view = view(challenge_play(init(0), ["play", "hint"]))
    Str.contains(idle_view, "Buttons: [example] [play] [reset] [help]") and Str.contains(live_view, "Buttons: [+] [-] [up] [down] [guess] [hint] [score] [quit] [help]") and !Str.contains(hinted_view, "[hint]") and Str.contains(live_view, "Correct now pays 130 pts")
}
expect {
    mid_variant = challenge_play(init(1), ["play", "guess 5"])
    snapshot(init(0)) == "markdown-table-pivot 1\nshape markdown\nok 1\nmessage ${help}\nrows 0\nbefore 0\ngame 0 0 3 3 0 0 0 1" and restore(snapshot(init(1))) == init(1) and restore(snapshot(mid_variant)) == mid_variant and restore(Str.concat(snapshot(mid_variant), " 1")) == init(0)
}
expect {
    update(small, 1, "reset\tjunk").table == small.table and update(small, 1, "example\tjunk").table == small.table and !update(small, 1, "help\tjunk").ok and update(update(small, 1, "example"), 1, "undo").table == small.table and update(update(small, 1, "reset"), 1, "undo").table == small.table and restore("markdown-table-pivot 1\nshape markdown\nok 1\nmessage hi\nrows 2\na,b\nc\nbefore 0\ngame 0 0 3 3 0 0 0 1") == init(0)
}
expect {
    hinted_all = challenge_play(init(0), ["play", "hint", "guess 4", "hint", "guess 150", "hint", "guess 60", "hint", "guess 5", "hint", "guess 2", "hint", "guess 60", "hint", "guess 90", "hint", "guess 63"])
    hint_msg = challenge_play(init(0), ["play", "guess 4", "hint"]).message
    hinted_all.game_status == 2 and hinted_all.game_score == 1720 and Str.contains(view(hinted_all), "Grade: A") and !Str.contains(hint_msg, "100")
}
expect {
    retired2 = challenge_play(init(0), ["play", "guess 4", "quit"])
    back_idle = update(retired2, 1, "quit")
    reset_seeded = update(enter(init(1), ["row a,b", "as csv"]), 1, "reset")
    back_idle.game_status == 0 and back_idle.game_variant == 1 and challenge_play(back_idle, ["play", "guess 5"]).game_level == 2 and reset_seeded.game_variant == 1 and reset_seeded.game_pick == 2 and reset_seeded.shape == Csv
}

## A checksum over the game fields, present on every non-idle snapshot
## game line (and whenever variant/tier are non-default), so a typed or
## tampered segment cannot bank a score. Idle-default and legacy (no
## game line) snapshots keep their exact old bytes.
challenge_check : List(U64) -> U64
challenge_check = |fields| List.fold(fields, 7919, |acc, field| (acc * 33 + field + 7) % 99991)

## Only states real play can reach: score is bounded by the rounds
## already cleared, lives/tries/streak agree with the status.
challenge_state_ok : U64, U64, U64, U64, U64, U64, U64, U64, U64, U64 -> Bool
challenge_state_ok = |level, score, lives, tries, status, hints, streak, pick, variant, tier| {
    pick_ok = pick >= 1 and pick <= 1000000 and hints <= 1 and variant <= 4 and tier <= 4
    cap = (400 + 25 * tier) * (if level >= 1 { level - 1 } else { 0 })
    if status == 0 {
        pick_ok and level == 0 and score == 0 and lives == 3 and tries == 3 and hints == 0 and streak == 0
    } else if status == 1 or status == 4 {
        pick_ok and level >= 1 and level <= 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= challenge_tries_for(level, tier) and streak < level and score >= 10 * (level - 1) and score <= cap
    } else if status == 2 {
        pick_ok and level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= challenge_tries_for(8, tier) and streak >= 1 and streak <= 8 and hints == 0 and score >= 80 and score <= challenge_max_score(tier)
    } else if status == 3 {
        pick_ok and level >= 1 and level <= 8 and lives == 0 and tries == 0 and streak == 0 and hints == 0 and score >= 10 * (level - 1) and score <= cap
    } else {
        Bool.False
    }
}

challenge_apply_state : Model, Str -> Model
challenge_apply_state = |m, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    level = challenge_parse(challenge_word(words, 0))
    score = challenge_parse(challenge_word(words, 1))
    lives = challenge_parse(challenge_word(words, 2))
    tries = challenge_parse(challenge_word(words, 3))
    status = challenge_parse(challenge_word(words, 4))
    hints = challenge_parse(challenge_word(words, 5))
    streak = challenge_parse(challenge_word(words, 6))
    pick = challenge_parse(challenge_word(words, 7))
    variant = if List.len(words) == 11 { challenge_parse(challenge_word(words, 8)) } else { 0 }
    tier = if List.len(words) == 11 { challenge_parse(challenge_word(words, 9)) } else { 0 }
    fields = [level, score, lives, tries, status, hints, streak, pick]
    all_numeric = List.all(words, challenge_is_number)
    checksummed = (List.len(words) == 9 and status != 0 and challenge_parse(challenge_word(words, 8)) == challenge_check(fields)) or (List.len(words) == 11 and (variant != 0 or tier != 0) and challenge_parse(challenge_word(words, 10)) == challenge_check(List.concat(fields, [variant, tier])))
    if text == "" {
        m
    } else if all_numeric and challenge_state_ok(level, score, lives, tries, status, hints, streak, pick, variant, tier) and ((List.len(words) == 8 and status == 0) or checksummed) {
        { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, game_variant: variant, game_tier: tier }
    } else {
        { ..m, game_status: 99 }
    }
}
