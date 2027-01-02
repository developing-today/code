import lib.RocText
import lib.RocJson
import lib.Pointer
import primitives.Cohort

# Single-player word search. Board coordinates are row-major indices (0..99).
Placement : { word : Str, start : U64, direction : U64, cells : List(U64) }

Model : {
    seed : U64,
    board : Str,
    requested_words : List(Str),
    words : List(Str),
    placements : List(Placement),
    found : List(Str),
    selected : List(U64),
    anchor : U64,
    history : List(Str),
    won : Bool,
    mistakes : U64,
    hints : U64,
    cursor : U64,
    difficulty : Str,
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

empty_board : Str
empty_board = Str.join_with(List.repeat("", 100), "")

init : U64 -> Model
init = |seed| deal(seed, ["ROCKET", "PLANET", "ORBIT", "COMET", "STAR"])

deal : U64, List(Str) -> Model
deal = |seed, requested| {
    words = clean_words(requested)
    blank = List.repeat(0, 100)
    target_letters = concat_bytes(List.map(words, |word| Str.to_utf8(word)))
    distribution = if List.len(target_letters) == 0 { Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZ") } else { target_letters }
    placed = place_words(blank, words, seed, 0, [])
    filled = List.map_with_index(placed.board, |cell, i|
        if cell == 0 { RocText.byte_at(distribution, (seed % List.len(distribution) + i) % List.len(distribution)) } else { cell })
    board = bytes_to_str(filled, empty_board)
    { difficulty: "normal",
        seed: seed,
        board: board,
        requested_words: words,
        words: List.map(placed.placements, |p| p.word),
        placements: placed.placements,
        found: [],
        selected: [],
        anchor: 100,
        history: [],
        won: List.len(placed.placements) == 0,
        mistakes: 0,
        hints: 0,
        cursor: 0,
    }
}

score : Model -> U64
score = |model| {
    points = List.fold(model.found, 0, |n, word| n + 100 + 10 * List.len(Str.to_utf8(word)))
    deductions = 25 * model.hints + 10 * model.mistakes
    if points > deductions { points - deductions } else { 0 }
}

## A real attempt that misses costs points; invalid paths stay free.
select_attempt : Model, U64, U64 -> Model
select_attempt = |model, start, finish| {
    next = select_path(model, start, finish)
    if List.len(next.found) > List.len(model.found) { next }
    else if already_found(model, start, finish) { model }
    else if !model.won and List.len(path_cells(start, finish)) >= 2 {
        { ..model, mistakes: model.mistakes + 1, anchor: 100, selected: [] }
    } else { model }
}

hint : Model -> Model
hint = |model| match List.find_first(model.placements, |p| !List.contains(model.found, p.word)) {
    Ok(placement) if !model.won => { ..model, hints: model.hints + 1, selected: [placement.start], anchor: 100, cursor: placement.start }
    _ => model
}

tap_cell : Model, U64 -> Model
tap_cell = |model, cell|
    if model.anchor >= 100 {
        { ..model, anchor: cell, selected: [cell], cursor: cell, history: List.append(model.history, "anchor ${cell.to_str()}") }
    } else {
        next = select_attempt(model, model.anchor, cell)
        if List.len(next.found) > List.len(model.found) { { ..next, cursor: cell } }
        else { { ..next, anchor: 100, selected: [], cursor: cell } }
    }

move_cursor : Model, Str -> Model
move_cursor = |model, key| {
    row = model.cursor / 10
    col = model.cursor % 10
    next =
        if key == "w" and row > 0 { model.cursor - 10 }
        else if key == "s" and row < 9 { model.cursor + 10 }
        else if key == "a" and col > 0 { model.cursor - 1 }
        else if key == "d" and col < 9 { model.cursor + 1 }
        else { model.cursor }
    { ..model, cursor: next }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(trim(raw), " "), |part| part != "")
    command = List.get(args, 0) ?? ""
    if command == "reset" {
        deal(model.seed, model.requested_words)
    } else if command == "hint" {
        hint(model)
    } else if command == "w" or command == "a" or command == "s" or command == "d" {
        move_cursor(model, command)
    } else if command == "x" {
        tap_cell(model, model.cursor)
    } else if command == "select" and List.len(args) == 3 {
        start = parse_index(List.get(args, 1) ?? "")
        finish = parse_index(List.get(args, 2) ?? "")
        select_attempt(model, start, finish)
    } else {
        update_pointer(model, raw)
    }
}

## Two click-classified primary pointer releases select the start and end cell.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid_release = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        button_y = 13 + List.len(model.words)
        if !valid_release {
            model
        } else if y == button_y or y == button_y + 1 {
            if x < 7 { hint(model) }
            else if x < 15 { deal(model.seed, model.requested_words) }
            else { model }
        } else if x >= 10 or y >= 10 {
            model
        } else {
            tap_cell(model, y * 10 + x)
        }
    }
    Err(_) => model
}

## Accept either endpoint order, but only the exact straight path of a target.
path_word : Str, List(U64) -> Str
path_word = |board, cells| {
    letters = Str.to_utf8(board)
    bytes_to_str(List.map(cells, |cell| RocText.byte_at(letters, cell)), "")
}

## True when the path spells a word the player already found, either way
## round. Finding it again scores nothing and costs nothing.
already_found : Model, U64, U64 -> Bool
already_found = |model, start, finish| {
    cells = path_cells(start, finish)
    reversed = reverse_cells(cells)
    forward = path_word(model.board, cells)
    backward = path_word(model.board, reversed)
    List.any(model.placements, |p| List.contains(model.found, p.word) and (p.cells == cells or p.cells == reversed or p.word == forward or p.word == backward))
}

select_path : Model, U64, U64 -> Model
select_path = |model, start, finish| {
    cells = path_cells(start, finish)
    reversed = reverse_cells(cells)
    forward = path_word(model.board, cells)
    backward = path_word(model.board, reversed)
    # Preserve planted-path precedence and orientation for existing replays.
    target = match List.find_first(model.placements, |p| p.cells == cells or p.cells == reversed) {
        Ok(planted) => Ok(planted)
        Err(_) => List.find_first(model.placements, |p| p.word == forward or p.word == backward)
    }
    match target {
        Ok(placement) if !List.contains(model.found, placement.word) and !model.won => {
            found = List.append(model.found, placement.word)
            {
                ..model,
                found: found,
                selected: if placement.cells == reversed or placement.word != forward { reversed } else { cells },
                anchor: 100,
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
            List.map_with_index(List.repeat(0, count), |_zero, offset| {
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
            letter = bytes_to_str([RocText.byte_at(Str.to_utf8(model.board), index)], "?")
            if List.contains(model.selected, index) { "[${letter}]" } else if model.cursor == index { "(${letter})" } else { " ${letter} " }
        })
        Str.join_with(cells, "")
    })
    word_list = List.map(model.words, |word|
        if List.contains(model.found, word) { "✓ ${word}" } else { "  ${word}" })
    status = if model.won { "WIN  Score ${score(model).to_str()}" } else { "Found ${List.len(model.found).to_str()}/${List.len(model.words).to_str()}  Score ${score(model).to_str()}  Mistakes ${model.mistakes.to_str()}" }
    "WORD SEARCH  seed=${model.seed.to_str()}\n${Str.join_with(rows, "\n")}\n${Str.join_with(word_list, "\n")}\n${status}\nselect <start-index> <end-index>  WASD cursor  X select  hint -25\n[Hint] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("word-search") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "board", value: RocJson.String(model.board) },
    { key: "words", value: RocJson.from_strings(model.words) },
    { key: "found", value: RocJson.from_strings(model.found) },
    { key: "placements", value: json_placements(model.placements) },
    { key: "selected", value: json_numbers(model.selected) },
    { key: "anchor", value: RocJson.Number(model.anchor.to_str()) },
    { key: "won", value: RocJson.Bool(model.won) },
    { key: "score", value: RocJson.Number(score(model).to_str()) },
    { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("word-search") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "summary", value: RocJson.String("${List.len(model.found).to_str()}/${List.len(model.words).to_str()} words found") },
    ]) },
]), "{}")

## Canonical complete state. restore recomputes placements from seed and words.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "requested_words", value: RocJson.from_strings(model.requested_words) },
    { key: "words", value: RocJson.from_strings(model.words) },
    { key: "found", value: RocJson.from_strings(model.found) },
    { key: "selected", value: json_numbers(model.selected) },
    { key: "anchor", value: RocJson.Number(model.anchor.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "won", value: RocJson.Bool(model.won) },
    { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "cursor", value: RocJson.Number(model.cursor.to_str()) },
]), "{}")

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        seed = RocJson.get_number_u64_or(doc, "seed", 0)
        requested_words = RocJson.get_strings_or(doc, "requested_words", [])
        words = RocJson.get_strings_or(doc, "words", [])
        found_types_valid = strings_field_valid(doc, "found")
        found = RocJson.get_strings_or(doc, "found", [])
        selected = numbers_field(doc, "selected")
        anchor = RocJson.get_number_u64_or(doc, "anchor", 0)
        history = RocJson.get_strings_or(doc, "history", [])
        won = RocJson.get_bool_or(doc, "won", Bool.False)
        mistakes = RocJson.get_number_u64_or(doc, "mistakes", 0)
        hints = RocJson.get_number_u64_or(doc, "hints", 0)
        cursor = RocJson.get_number_u64_or(doc, "cursor", 0)
        base = deal(seed, requested_words)
        unique_found = List.len(unique_strings(found)) == List.len(found)
        paths_valid = List.all(found, |w| List.contains(base.words, w))
        selection_valid = anchor_selection_valid(base, selected, anchor, found) or (anchor == 100 and hints > 0 and valid_hint_selection(base, found, selected))
        complete = List.len(found) == List.len(base.words)
        fields_valid = List.all(["version", "seed", "requested_words", "words", "found", "selected", "anchor", "history", "won"], |key| has_field(doc, key))
        arrays_valid = List.all(["requested_words", "words", "found", "selected", "history"], |key| has_array_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "anchor")
        valid = fields_valid and arrays_valid and numbers_valid and RocJson.get_number_u64_or(doc, "version", 0) == 1 and requested_words == base.requested_words and words == base.words and found_types_valid and unique_found and paths_valid and selection_valid and won == complete and cursor < 100
        if !valid { init(0) } else {
            { ..base, found: found, selected: selected, anchor: anchor, history: history, won: complete, mistakes: mistakes, hints: hints, cursor: cursor }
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
                place_words(result.board, List.drop_first(words, 1), seed, offset + 1, List.append(placements, result.placement))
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
            RocText.byte_at(board, pair.cell) == 0 or RocText.byte_at(board, pair.cell) == RocText.byte_at(word_bytes, pair.i))
        if fits {
            next_board = List.fold(List.map_with_index(cells, |cell, i| {cell:cell, letter:RocText.byte_at(word_bytes, i)}), board, |acc, pair|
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
        List.map_with_index(List.repeat(0, length), |_zero, offset| {
            r = if direction == 1 or direction == 2 or direction == 3 { row + offset }
                else if direction == 5 or direction == 6 or direction == 7 { row - offset } else { row }
            c = if direction == 0 or direction == 1 or direction == 7 { col + offset }
                else if direction == 3 or direction == 4 or direction == 5 { col - offset } else { col }
            r * 10 + c
        })
    }
}

# --- serialization and small helpers ---------------------------------------

concat_bytes : List(List(U8)) -> List(U8)
concat_bytes = |chunks| List.fold(chunks, [], |acc, chunk| List.concat(acc, chunk))

unique_strings : List(Str) -> List(Str)
unique_strings = |items| List.fold(items, [], |acc, item| if List.contains(acc, item) { acc } else { List.append(acc, item) })

# A hint highlights the first unfound word without starting a two-tap selection.
valid_hint_selection : Model, List(Str), List(U64) -> Bool
valid_hint_selection = |model, found, selected| match List.find_first(model.placements, |p| !List.contains(found, p.word)) {
    Ok(placement) => selected == [placement.start]
    Err(_) => Bool.False
}

anchor_selection_valid : Model, List(U64), U64, List(Str) -> Bool
anchor_selection_valid = |model, selected, anchor, found|
    if anchor < 100 { selected == [anchor] }
    else if anchor != 100 { Bool.False }
    else if selected == [] { Bool.True }
    else {
        start = List.first(selected) ?? 100
        finish = List.last(selected) ?? 100
        selected == path_cells(start, finish) and List.contains(found, path_word(model.board, selected))
    }

reverse_cells : List(U64) -> List(U64)
reverse_cells = |cells| List.fold(cells, [], |acc, cell| List.prepend(acc, cell))
json_numbers : List(U64) -> RocJson
json_numbers = |items| RocJson.Array(List.map(items, |n| RocJson.Number(n.to_str())))
json_placements : List(Placement) -> RocJson
json_placements = |items| RocJson.Array(List.map(items, |p| RocJson.Object([
    { key: "word", value: RocJson.String(p.word) },
    { key: "start", value: RocJson.Number(p.start.to_str()) },
    { key: "direction", value: RocJson.Number(p.direction.to_str()) },
    { key: "cells", value: json_numbers(p.cells) },
])))
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
strings_field_valid = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) {
    Ok(values) => List.all(values, |value| match RocJson.as_string(value) { Ok(_) => Bool.True Err(_) => Bool.False })
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
numbers_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(values) => List.map(values, number_value) Err(_) => [] }

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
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
expect update(fixture, 0, "reset") == fixture
expect restore(snapshot(update(fixture, 0, "reset"))) == fixture
expect {
    progressed = List.fold(fixture.placements, fixture, |m, p| select_path(m, p.start, List.last(p.cells) ?? 100))
    update(progressed, 0, "reset") == fixture
}
expect List.len(fixture.words) == 2 and List.len(fixture.placements) == 2
expect List.all(Str.to_utf8(fixture.board), |letter| List.contains(Str.to_utf8("CATDOG"), letter))
expect List.all(fixture.placements, |p| List.len(p.cells) == List.len(Str.to_utf8(p.word)))
expect List.all(fixture.placements, |p| List.all(List.map_with_index(p.cells, |cell, i| {cell:cell, i:i}), |pair| RocText.byte_at(Str.to_utf8(fixture.board), pair.cell) == RocText.byte_at(Str.to_utf8(p.word), pair.i)))
expect select_path(fixture, (List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).start, List.last((List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).cells) ?? 100).found == ["CAT"]
expect select_path(fixture, 0, 99) == fixture
expect select_path(fixture, 100, 101) == fixture
expect update(fixture, 0, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":-1,\"y\":0}") == fixture
expect {
    target = List.first(fixture.placements) ?? { word: "", start: 100, direction: 0, cells: [] }
    finish = List.last(target.cells) ?? 100
    tap_start = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":${(target.start % 10).to_str()},\"y\":${(target.start / 10).to_str()}}"
    tap_end = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":${(finish % 10).to_str()},\"y\":${(finish / 10).to_str()}}"
    first = update(fixture, 0, tap_start)
    rejected = update(first, 0, tap_start)
    restarted = update(rejected, 0, tap_start)
    second = update(restarted, 0, tap_end)
    first.anchor == target.start and restore(snapshot(first)) == first and rejected.anchor == 100 and second.found == [target.word]
}
expect deal(1, ["", "123", "TOO-LONG-WORD", "OK"]).words == ["OK"] and deal(1, ["", "123", "TOO-LONG-WORD", "OK"]).requested_words == ["OK"]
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

snapshot_with_found = |found, won| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(fixture.seed.to_str()) },
    { key: "requested_words", value: RocJson.from_strings(fixture.requested_words) },
    { key: "words", value: RocJson.from_strings(fixture.words) },
    { key: "found", value: found },
    { key: "selected", value: json_numbers(fixture.selected) },
    { key: "anchor", value: RocJson.Number(fixture.anchor.to_str()) },
    { key: "history", value: RocJson.from_strings(fixture.history) },
    { key: "won", value: RocJson.Bool(won) },
]), "{}")

## Non-string found entries reject the corrupt snapshot instead of producing impossible counts.
expect {
    malformed = snapshot_with_found(RocJson.Array([
        RocJson.String("CAT"), RocJson.String("DOG"), RocJson.Number("123"),
    ]), Bool.False)
    restored = restore(malformed)
    restored.found == [] and !restored.won and List.len(restored.found) <= List.len(restored.words)
}

## Duplicate found targets reject the snapshot even when its raw length implies a win.
expect {
    duplicate = snapshot_with_found(RocJson.Array([
        RocJson.String("CAT"), RocJson.String("CAT"),
    ]), Bool.True)
    restored = restore(duplicate)
    restored.found == [] and !restored.won and List.len(restored.found) <= List.len(restored.words)
}

## Unknown found targets reject the snapshot rather than trusting the raw completion count.
expect {
    unknown = snapshot_with_found(RocJson.Array([
        RocJson.String("CAT"), RocJson.String("NOT-A-TARGET"),
    ]), Bool.True)
    restored = restore(unknown)
    restored.found == [] and !restored.won and List.len(restored.found) <= List.len(restored.words)
}

# Lane QY oracles: score/mistakes/hint, keyboard cursor, button row.
expect {
    hinted = update(fixture, 0, "hint")
    target = List.first(fixture.placements) ?? { word: "", start: 100, direction: 0, cells: [] }
    restore(snapshot(hinted)) == hinted and hinted.hints == 1 and hinted.selected == [target.start] and hinted.cursor == target.start
}
expect {
    missed = update(fixture, 0, "select 0 9")
    found_one = select_attempt(fixture, (List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).start, List.last((List.first(fixture.placements) ?? {word:"",start:0,direction:0,cells:[]}).cells) ?? 100)
    missed.mistakes == 1 and score(found_one) == 130 and score({ ..found_one, hints: 1, mistakes: 1 }) == 95
}
expect update(fixture, 0, "d").cursor == 1 and update(fixture, 0, "s").cursor == 10 and update(fixture, 0, "a").cursor == 0
expect {
    target = List.first(fixture.placements) ?? { word: "", start: 100, direction: 0, cells: [] }
    finish = List.last(target.cells) ?? 100
    via_keys = update(update({ ..fixture, cursor: target.start }, 0, "x"), 0, "x")
    anchored = update({ ..fixture, cursor: target.start }, 0, "x")
    done = tap_cell(anchored, finish)
    anchored.anchor == target.start and done.found == [target.word] and via_keys.mistakes == 0
}
expect {
    played = update(update(fixture, 0, "hint"), 0, "select 0 9")
    restore(snapshot(played)) == played and Str.contains(view(fixture), "[Hint]")
}

# Re-selecting a found word, either way round, costs no mistake (#32066 nightly).
expect {
    g = deal(73, ["ROCKET", "PLANET", "ORBIT", "COMET", "STAR"])
    p = List.first(g.placements) ?? { word: "", start: 0, direction: 0, cells: [] }
    finish = List.last(p.cells) ?? 0
    found = update(g, 1, "select ${p.start.to_str()} ${finish.to_str()}")
    again = update(found, 1, "select ${finish.to_str()} ${p.start.to_str()}")
    List.len(found.found) == 1 and again == found
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
