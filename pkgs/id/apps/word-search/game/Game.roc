import lib.RocJson

# Single-player word search. Board coordinates are row-major indices (0..99).
Placement : { word : Str, start : U64, direction : U64, cells : List(U64) }

Model : {
    seed : U64,
    board : Str,
    words : List(Str),
    placements : List(Placement),
    found : List(Str),
    selected : List(U64),
    history : List(Str),
    won : Bool,
}

Game := {}.{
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

side : U64
side = 10
empty_board : Str
empty_board = Str.join_with(List.repeat("", 100), "")

init : U64 -> Model
init = |seed| deal(seed, ["ROCKET", "PLANET", "ORBIT", "COMET", "STAR"])

deal : U64, List(Str) -> Model
deal = |seed, requested| {
    words = clean_words(requested)
    blank = List.repeat(0, 100)
    decoys = List.map_with_index(blank, |_v, i| alphabet_at((seed % 26 + i * 17 + i / 10 * 3) % 26))
    placed = place_words(decoys, words, seed, 0, [])
    board = bytes_to_str(placed.board, empty_board)
    {
        seed: seed,
        board: board,
        words: List.map(placed.placements, |p| p.word),
        placements: placed.placements,
        found: [],
        selected: [],
        history: [],
        won: List.len(placed.placements) == 0,
    }
}

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(trim(raw), " "), |part| part != "")
    command = List.get(args, 0) ?? ""
    if command == "reset" {
        init(model.seed)
    } else if command == "select" and List.len(args) == 3 {
        start = parse_index(List.get(args, 1) ?? "")
        finish = parse_index(List.get(args, 2) ?? "")
        select_path(model, start, finish)
    } else {
        model
    }
}

## Accept either endpoint order, but only the exact straight path of a target.
select_path : Model, U64, U64 -> Model
select_path = |model, start, finish| {
    cells = path_cells(start, finish)
    match List.find_first(model.placements, |placement|
        placement.cells == cells or placement.cells == List.reverse(cells)) {
        Ok(placement) if !List.contains(model.found, placement.word) and !model.won => {
            found = List.append(model.found, placement.word)
            {
                ..model,
                found: found,
                selected: placement.cells,
                history: List.append(model.history, "select ${start.to_str()} ${finish.to_str()}"),
                won: List.len(found) == List.len(model.words),
            }
        }
        _ => model
    }
}

path_cells : U64, U64 -> List(U64)
path_cells = |start, finish| {
    if start >= 100 or finish >= 100 {
        []
    } else {
        sr = start / 10
        sc = start % 10
        er = finish / 10
        ec = finish % 10
        dr = if er > sr { 1 } else if er < sr { 2 } else { 0 }
        dc = if ec > sc { 1 } else if ec < sc { 2 } else { 0 }
        rows_match = dr == 0 or dc == 0 or abs_diff(er, sr) == abs_diff(ec, sc)
        if !rows_match {
            []
        } else {
            count = max_u64(abs_diff(sr, er), abs_diff(sc, ec)) + 1
            List.map(seq(count), |offset| {
                row = if dr == 1 { sr + offset } else if dr == 2 { sr - offset } else { sr }
                col = if dc == 1 { sc + offset } else if dc == 2 { sc - offset } else { sc }
                row * 10 + col
            })
        }
    }
}

view : Model -> Str
view = |model| {
    rows = List.map_with_index(List.repeat("", 10), |_v, row| {
        cells = List.map_with_index(List.repeat("", 10), |_u, col| {
            index = row * 10 + col
            letter = bytes_to_str([byte_at(Str.to_utf8(model.board), index)], "?")
            if List.contains(model.selected, index) { "[${letter}]" } else { " ${letter} " }
        })
        Str.join_with(cells, "")
    })
    word_list = List.map(model.words, |word|
        if List.contains(model.found, word) { "✓ ${word}" } else { "  ${word}" })
    status = if model.won { "WIN" } else { "Found ${List.len(model.found).to_str()}/${List.len(model.words).to_str()}" }
    "WORD SEARCH  seed=${model.seed.to_str()}\n${Str.join_with(rows, "\n")}\n${Str.join_with(word_list, "\n")}\n${status}\nselect <start-index> <end-index>"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| encode(RocJson.Object([
    { key: "app_id", value: RocJson.String("word-search") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "board", value: RocJson.String(model.board) },
    { key: "words", value: json_strings(model.words) },
    { key: "found", value: json_strings(model.found) },
    { key: "placements", value: json_placements(model.placements) },
    { key: "selected", value: json_numbers(model.selected) },
    { key: "won", value: RocJson.Bool(model.won) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("word-search") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
        { key: "summary", value: RocJson.String("${List.len(model.found).to_str()}/${List.len(model.words).to_str()} words found") },
    ]) },
]))

## Canonical complete state. restore recomputes placements from seed and words.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "words", value: json_strings(model.words) },
    { key: "found", value: json_strings(model.found) },
    { key: "selected", value: json_numbers(model.selected) },
    { key: "history", value: json_strings(model.history) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        seed = number_field(doc, "seed")
        words = strings_field(doc, "words")
        found = strings_field(doc, "found")
        selected = numbers_field(doc, "selected")
        history = strings_field(doc, "history")
        base = deal(seed, words)
        valid = words == base.words and List.all(found, |w| List.contains(base.words, w))
        if !valid { init(0) } else {
            { ..base, found: found, selected: selected, history: history, won: List.len(found) == List.len(base.words) }
        }
    }
    Err(_) => init(0)
}

# --- deal helpers -----------------------------------------------------------

clean_words : List(Str) -> List(Str)
clean_words = |input|
    List.fold(input, [], |acc, raw| {
        word = upper_ascii(raw)
        bytes = Str.to_utf8(word)
        valid = List.len(bytes) >= 2 and List.len(bytes) <= 10 and List.all(bytes, |b| b >= 65 and b <= 90)
        if valid and !List.contains(acc, word) and List.len(acc) < 12 { List.append(acc, word) } else { acc }
    })

place_words : List(U8), List(Str), U64, U64, List(Placement) -> { board : List(U8), placements : List(Placement) }
place_words = |board, words, seed, offset, placements|
    match List.first(words) {
        Err(_) => { board: board, placements: placements }
        Ok(word) => {
            result = find_placement(board, word, (seed + offset * 79) % 800, 0)
            if result.ok {
                place_words(result.board, List.drop_first(words, 1), seed, offset + 1, List.append(placements, [result.placement]))
            } else {
                # A word that cannot fit against earlier overlaps is omitted, never shown as impossible.
                place_words(board, List.drop_first(words, 1), seed, offset + 1, placements)
            }
        }
    }

find_placement : List(U8), Str, U64, U64 -> { board : List(U8), placement : Placement, ok : Bool }
find_placement = |board, word, origin, attempt| {
    if attempt >= 800 {
        { board: board, placement: { word: word, start: 0, direction: 0, cells: [] }, ok: Bool.False }
    } else {
        candidate = (origin + attempt * 113) % 800
        start = candidate % 100
        direction = candidate / 100
        cells = placement_cells(start, direction, List.len(Str.to_utf8(word)))
        word_bytes = Str.to_utf8(word)
        fits = List.len(cells) == List.len(word_bytes) and List.all(List.map_with_index(cells, |cell, i| {cell:cell, i:i}), |pair|
            byte_at(board, pair.cell) == 0 or byte_at(board, pair.cell) == byte_at(word_bytes, pair.i))
        if fits {
            next_board = List.fold(List.map_with_index(cells, |cell, i| {cell:cell, letter:byte_at(word_bytes, i)}), board, |acc, pair|
                match List.set(acc, pair.cell, pair.letter) { Ok(next) => next Err(_) => acc })
            { board: next_board, placement: { word: word, start: start, direction: direction, cells: cells }, ok: Bool.True }
        } else {
            find_placement(board, word, origin, attempt + 1)
        }
    }
}

placement_cells : U64, U64, U64 -> List(U64)
placement_cells = |start, direction, length| {
    row = start / 10
    col = start % 10
    span = length - 1
    fits = if direction == 0 { col + span < 10 }
        else if direction == 1 { row + span < 10 and col + span < 10 }
        else if direction == 2 { row + span < 10 }
        else if direction == 3 { row + span < 10 and col >= span }
        else if direction == 4 { col >= span }
        else if direction == 5 { row >= span and col >= span }
        else if direction == 6 { row >= span }
        else if direction == 7 { row >= span and col + span < 10 }
        else { Bool.False }
    if !fits { [] } else {
        List.map(seq(length), |offset| {
            r = if direction == 1 or direction == 2 or direction == 3 { row + offset }
                else if direction == 5 or direction == 6 or direction == 7 { row - offset } else { row }
            c = if direction == 0 or direction == 1 or direction == 7 { col + offset }
                else if direction == 3 or direction == 4 or direction == 5 { col - offset } else { col }
            r * 10 + c
        })
    }
}

# --- serialization and small helpers ---------------------------------------

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, RocJson.String))
json_numbers : List(U64) -> RocJson
json_numbers = |items| RocJson.Array(List.map(items, |n| RocJson.Number(n.to_str())))
json_placements : List(Placement) -> RocJson
json_placements = |items| RocJson.Array(List.map(items, |p| RocJson.Object([
    { key: "word", value: RocJson.String(p.word) },
    { key: "start", value: RocJson.Number(p.start.to_str()) },
    { key: "direction", value: RocJson.Number(p.direction.to_str()) },
    { key: "cells", value: json_numbers(p.cells) },
])))
encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }
numbers_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, number_value) Err(_) => [] }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| List.get(bytes, index) ?? 0
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
alphabet_at = |index| byte_at(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), index)
upper_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), "")
trim = |text| Str.trim(text)
parse_index = |text| match U64.from_str(text) { Ok(n) => n Err(_) => 100 }
abs_diff = |a, b| if a > b { a - b } else { b - a }
max_u64 = |a, b| if a > b { a } else { b }

# --- deterministic test oracle ---------------------------------------------

fixture : Model
fixture = deal(7, ["CAT", "DOG"])
expect deal(7, ["CAT", "DOG"]) == fixture
expect deal(7, ["CAT", "DOG"]).board == deal(7, ["CAT", "DOG"]).board
expect List.len(fixture.words) == 2 and List.len(fixture.placements) == 2
expect List.all(fixture.placements, |p| List.len(p.cells) == List.len(Str.to_utf8(p.word)))
expect List.all(fixture.placements, |p| List.all(List.map_with_index(p.cells, |cell, i| {cell:cell, i:i}), |pair| byte_at(Str.to_utf8(fixture.board), pair.cell) == byte_at(Str.to_utf8(p.word), pair.i)))
expect select_path(fixture, (List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).start, List.last((List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).cells) ?? 100).found == ["CAT"]
expect select_path(fixture, 0, 99) == fixture
expect select_path(fixture, 100, 101) == fixture
expect deal(1, ["", "123", "TOO-LONG-WORD", "OK"]).words == ["OK"]
expect deal(0, []).words == [] and deal(0, []).won
expect {
    found = List.fold(fixture.placements, fixture, |m, p| select_path(m, p.start, List.last(p.cells) ?? 100))
    found.won and List.len(found.found) == 2
}
expect restore(snapshot(fixture)) == fixture
expect restore("not json").seed == 0
expect {
    played = select_path(fixture, (List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).start, List.last((List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).cells) ?? 100)
    restore(snapshot(played)) == played
}
