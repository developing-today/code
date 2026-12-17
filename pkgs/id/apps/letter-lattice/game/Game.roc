import lib.RocJson

# Letter Lattice: a seeded 4x4 grid of letter dice. Players find words of three
# or more letters by chaining dice that touch (sideways or diagonally), using
# each die at most once per word, either by typing the word or by tracing its
# dice. Words score by length against the bundled word list; a round lasts 180
# ticks of one second, and when it ends the words nobody found are revealed.

Command : [
    Reset,
    NewBoard,
    Tick,
    EndRound,
    Enter,
    ClearPath,
    Back,
    Die(U64),
    Guess(Str),
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    grid : List(U8),
    words : List(Str),
    found : List(Str),
    path : List(U64),
    score : U64,
    seconds : U64,
    misses : U64,
    over : Bool,
    message : Str,
    history : List(Str),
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
side = 4

round_seconds : U64
round_seconds = 180

min_words : U64
min_words = 15

help_line : Str
help_line = "Type a word, or trace one: A1 B2 C3 then enter (or the last die again), back, clear, tick, end, new, reset"

intro : Str
intro = "Find words of three or more letters by chaining touching dice, each die once per word."

## Letter frequencies for one die face: 64 letters, vowels and common
## consonants weighted up.
bag : List(U8)
bag = Str.to_utf8("EEEEEEEEAAAAAAIIIIIOOOOOTTTTTNNNNRRRRSSSSLLLUUDDGGCCMMPPHHBFYWKV")

dice : List(U64)
dice = List.map_with_index(List.repeat(0, 16), |_zero, i| i)

four : List(U64)
four = [0, 1, 2, 3]

# --- the board -----------------------------------------------------------------

init : U64 -> Model
init = |seed| board_model(seed, seed, intro)

board_model : U64, U64, Str -> Model
board_model = |seed, puzzle, message| {
    dealt = deal(puzzle, 0)
    {
        seed: seed,
        puzzle: dealt.puzzle,
        grid: dealt.grid,
        words: dealt.words,
        found: [],
        path: [],
        score: 0,
        seconds: round_seconds,
        misses: 0,
        over: Bool.False,
        message: message,
        history: [],
    }
}

## Sixteen dice rolled from the board number.
roll : U64 -> List(U8)
roll = |puzzle| {
    rolled = List.fold(dice, { faces: [], r: U64.bitwise_xor(puzzle, 5871781006564002453) }, |acc, _die| {
        r = xorshift(acc.r)
        { faces: List.append(acc.faces, List.get(bag, r % 64) ?? 69), r: r }
    })
    rolled.faces
}

## The first board along the chain from this number that holds at least
## fifteen words from the list, trying twenty before settling.
deal : U64, U64 -> { puzzle : U64, grid : List(U8), words : List(Str) }
deal = |puzzle, tries| {
    grid = roll(puzzle)
    words = List.keep_if(corpus, |w| traceable(grid, Str.to_utf8(w)))
    if List.len(words) >= min_words or tries >= 20 {
        { puzzle: puzzle, grid: grid, words: words }
    } else {
        deal(xorshift(puzzle), tries + 1)
    }
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

adjacent : U64, U64 -> Bool
adjacent = |a, b| a != b and gap(a % side, b % side) <= 1 and gap(a / side, b / side) <= 1

die_bit : U64 -> U64
die_bit = |die| U64.shl_wrap(1, die.to_u8_wrap())

## Whether the word can be traced through touching dice, each used once.
traceable : List(U8), List(U8) -> Bool
traceable = |grid, word| List.any(dice, |die| trace_from(grid, word, 0, die, 0))

trace_from : List(U8), List(U8), U64, U64, U64 -> Bool
trace_from = |grid, word, i, die, used| {
    if (List.get(grid, die) ?? 0) != (List.get(word, i) ?? 1) {
        Bool.False
    } else if i + 1 == List.len(word) {
        Bool.True
    } else {
        now = U64.bitwise_or(used, die_bit(die))
        List.any(dice, |next| U64.bitwise_and(now, die_bit(next)) == 0 and adjacent(die, next) and trace_from(grid, word, i + 1, next, now))
    }
}

points : Str -> U64
points = |word| {
    n = Str.count_utf8_bytes(word)
    if n <= 4 { 1 } else if n == 5 { 2 } else if n == 6 { 3 } else if n == 7 { 5 } else { 11 }
}

plural : U64, Str -> Str
plural = |n, one| if n == 1 { "${n.to_str()} ${one}" } else { "${n.to_str()} ${one}s" }

summary : Model -> Str
summary = |model| "${plural(List.len(model.found), "word")} for ${plural(model.score, "point")}"

path_word : Model -> Str
path_word = |model| bytes_to_str(List.map(model.path, |die| List.get(model.grid, die) ?? 63), "")

path_message : List(U64), Model -> Str
path_message = |path, model| if List.len(path) == 0 { "Cleared the path." } else { "Path: ${path_word({ ..model, path: path })}." }

# --- commands --------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(command)) }
        }
    }
}

## Scores a word, or counts a miss when it is off the board or not a word.
guess : Model, Str -> Model
guess = |model, word| {
    base = { ..model, path: [] }
    if List.contains(model.found, word) {
        { ..base, message: "${word} is already found." }
    } else if List.contains(model.words, word) {
        p = points(word)
        { ..base, found: List.append(model.found, word), score: model.score + p, message: "${word} scores ${plural(p, "point")}." }
    } else if List.contains(corpus, word) {
        { ..base, misses: model.misses + 1, message: "${word} is not on the board." }
    } else {
        { ..base, misses: model.misses + 1, message: "${word} is not in the word list." }
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewBoard => board_model(model.seed, xorshift(model.puzzle), "New board.")
    Invalid => model
    _ => if model.over { model } else { play_move(model, command) }
}

play_move : Model, Command -> Model
play_move = |model, command| match command {
    Tick =>
        if model.seconds <= 1 {
            { ..model, seconds: 0, over: Bool.True, path: [], message: "Time is up: ${summary(model)}." }
        } else {
            { ..model, seconds: model.seconds - 1 }
        }
    EndRound => { ..model, over: Bool.True, path: [], message: "Round over: ${summary(model)}." }
    ClearPath => if List.len(model.path) == 0 { model } else { { ..model, path: [], message: "Cleared the path." } }
    Back =>
        if List.len(model.path) == 0 {
            model
        } else {
            path = List.drop_last(model.path, 1)
            { ..model, path: path, message: path_message(path, model) }
        }
    Enter => if List.len(model.path) >= 3 { guess(model, path_word(model)) } else { model }
    Die(die) => {
        n = List.len(model.path)
        last = List.last(model.path) ?? 99
        if n > 0 and die == last {
            if n >= 3 { guess(model, path_word(model)) } else { model }
        } else if List.contains(model.path, die) or (n > 0 and !adjacent(last, die)) {
            model
        } else {
            path = List.append(model.path, die)
            { ..model, path: path, message: path_message(path, model) }
        }
    }
    Guess(word) => guess(model, word)
    _ => model
}

canonical : Command -> Str
canonical = |command| match command {
    Reset => "reset"
    NewBoard => "new"
    Tick => "tick"
    EndRound => "end"
    Enter => "enter"
    ClearPath => "clear"
    Back => "back"
    Die(die) => die_name(die)
    Guess(word) => word
    Invalid => ""
}

die_name : U64 -> Str
die_name = |die| {
    letter = bytes_to_str([(die / side + 65).to_u8_wrap()], "?")
    "${letter}${(die % side + 1).to_str()}"
}

## A die name such as b3: row letter a-d, then column 1-4.
parse_die : Str -> U64
parse_die = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 100 and digit >= 49 and digit <= 52 {
        (letter - 97).to_u64() * side + (digit - 49).to_u64()
    } else {
        16
    }
}

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        bytes = Str.to_utf8(text)
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewBoard
        } else if text == "tick" {
            Tick
        } else if text == "end" {
            EndRound
        } else if text == "enter" {
            Enter
        } else if text == "clear" {
            ClearPath
        } else if text == "back" {
            Back
        } else if parse_die(text) < 16 {
            Die(parse_die(text))
        } else if List.len(bytes) >= 3 and List.len(bytes) <= 16 and List.all(bytes, |b| b >= 97 and b <= 122) {
            Guess(bytes_to_str(List.map(bytes, |b| b - 32), ""))
        } else {
            Invalid
        }
    }
}

## A primary click on a die of the text view adds it to the path.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        valid = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y")
        x = number_field(doc, "x")
        y = number_field(doc, "y")
        if valid and x >= 2 and y >= 2 and (x - 2) / 4 < side and y - 2 < side {
            Die((y - 2) * side + (x - 2) / 4)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

die_text : Model, U64 -> Str
die_text = |model, die| {
    face = bytes_to_str([List.get(model.grid, die) ?? 63], "?")
    last = List.last(model.path) ?? 99
    if die == last { "[${face}] " } else if List.contains(model.path, die) { "(${face}) " } else { " ${face}  " }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "  ${Str.join_with(List.map(four, |c| " ${(c + 1).to_str()}  "), "")}"
    rows = List.map(four, |r| {
        letter = bytes_to_str([(r + 65).to_u8_wrap()], "?")
        "${letter} ${Str.join_with(List.map(four, |c| die_text(model, r * side + c)), "")}"
    })
    List.concat([header], rows)
}

missed : Model -> List(Str)
missed = |model| if model.over { List.keep_if(model.words, |w| !List.contains(model.found, w)) } else { [] }

list_or : List(Str), Str -> Str
list_or = |items, none| if List.len(items) == 0 { none } else { Str.join_with(items, ", ") }

view : Model -> Str
view = |model| {
    state = if model.over { "over" } else { "playing" }
    title = "LETTER LATTICE 4x4  seed=${model.seed.to_str()}  board ${model.puzzle.to_str()}  ${state}"
    status = "Time ${model.seconds.to_str()}s · Score ${model.score.to_str()} · Words ${List.len(model.found).to_str()}/${List.len(model.words).to_str()} · Misses ${model.misses.to_str()}"
    shown_path = if List.len(model.path) == 0 { "none" } else { path_word(model) }
    lines = List.concat(List.concat([title], grid_lines(model)), [status, "Path: ${shown_path}", "Found: ${list_or(model.found, "none")}"])
    reveal = if model.over { ["Missed: ${list_or(missed(model), "none")}"] } else { [] }
    Str.join_with(List.concat(List.concat(lines, reveal), [model.message, help_line]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## A deterministic digest of the board and the round.
hash : Model -> U64
hash = |model| {
    over_flag = if model.over { 1 } else { 0 }
    found_words = List.fold(model.found, [], |acc, w| List.append(List.concat(acc, List.map(Str.to_utf8(w), |b| b.to_u64())), 0))
    words = List.concat(List.concat(List.concat(List.map(model.grid, |b| b.to_u64()), found_words), List.concat([999], model.path)), [model.score, model.seconds, model.misses, over_flag])
    List.fold(words, xorshift(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| xorshift(U64.bitwise_xor(h, w)))
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |item| RocJson.String(item)))

## Public records hold the board and the round; the word list for the board
## appears only once the round is over.
records : Model -> Str
records = |model| {
    outcome = if model.over { "finished" } else { "in_progress" }
    rows = List.map(four, |r| bytes_to_str(List.sublist(model.grid, { start: r * side, len: side }), ""))
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("letter-lattice") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "board", value: RocJson.String(model.puzzle.to_str()) },
        { key: "grid", value: json_strings(rows) },
        { key: "path", value: RocJson.String(path_word(model)) },
        { key: "path_cells", value: json_strings(List.map(model.path, die_name)) },
        { key: "found", value: json_strings(model.found) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "seconds_left", value: RocJson.Number(model.seconds.to_str()) },
        { key: "misses", value: RocJson.Number(model.misses.to_str()) },
        { key: "over", value: RocJson.Bool(model.over) },
        { key: "words_total", value: RocJson.Number(List.len(model.words).to_str()) },
        { key: "missed_words", value: json_strings(missed(model)) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "view_grid", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("letter-lattice") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String(summary(model)) },
        ]) },
    ]))
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.Array(List.map(model.history, |step| RocJson.String(step))) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and rebuilt.history == history and hash(rebuilt).to_str() == string_field(doc, "hash")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
has_array_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

letters : Model -> Str
letters = |model| bytes_to_str(model.grid, "")

expect {
    m = init(0)
    letters(m) == "EOISAKEEAHFLNPOT" and m.puzzle == 0 and m.words == ["EEL", "ELF", "FEE", "FEEL", "FEES", "FELT", "HEEL", "HOLE", "HOP", "HOT", "LEFT", "LOFT", "LOP", "LOT", "NAP", "OAK", "OFT", "PAN", "POLE", "POT", "SEE", "SEEK", "SELF", "TOP"] and hash(m) == 7173094678567215767
}

expect {
    m = init(7)
    m.puzzle == 7575888327 and letters(m) == "EACSADSDAALOPYGW" and List.len(m.words) == 40
}

# Every dealt word traces on its board, and boards hold at least fifteen.
expect List.all([1, 2, 3, 42], |seed| {
    m = init(seed)
    List.len(m.words) >= 15 and List.all(m.words, |w| traceable(m.grid, Str.to_utf8(w)) and List.contains(corpus, w))
})

expect traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("HOP")) and !traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("HOPE")) and !traceable(Str.to_utf8("EOISAKEEAHFLNPOT"), Str.to_utf8("TOOT"))

expect {
    m = play(0, ["hop", "hop", "eel", "zzz", "rats"])
    m.found == ["HOP", "EEL"] and m.score == 2 and m.misses == 2 and m.message == "RATS is not on the board." and hash(m) == 4868320366060742656 and m.history == ["HOP", "HOP", "EEL", "ZZZ", "RATS"] and update(m, 0, "hop").message == "HOP is already found."
}

expect {
    m = play(0, ["c2", "d3", "d2", "enter"])
    m.found == ["HOP"] and m.message == "HOP scores 1 point." and m.history == ["C2", "D3", "D2", "enter"] and hash(m) == 13214812895984391387 and hash(play(0, ["c2", "d3", "d2", "d2"])) == hash(m)
}

expect {
    m = play(0, ["c2", "d1", "d2", "c3"])
    m.path == [9, 12, 13, 10] and m.message == "Path: HNPF." and hash(m) == 10400297088312459587 and update(m, 0, "a1") == m and update(m, 0, "d1") == m and (List.get(grid_lines(m), 3) ?? "") == "C  A  (H) [F]  L  "
}

expect {
    m = play(0, List.append(List.map(init(0).words, |w| lower_ascii(w)), "end"))
    m.score == 24 and m.message == "Round over: 24 words for 24 points." and hash(m) == 14145550455599293131 and missed(m) == []
}

expect {
    m = play(0, List.concat(["oak"], List.repeat("tick", 180)))
    m.over and m.seconds == 0 and m.message == "Time is up: 1 word for 1 point." and hash(m) == 9401318893945087626 and List.len(m.history) == 181 and update(m, 0, "tick") == m and update(m, 0, "hop").message == "HOP is already found."
}

expect {
    m = play(0, ["hop", "end"])
    lines = Str.split_on(view(m), "\n")
    hash(m) == 13214812894918915226 and (List.get(lines, 9) ?? "") == "Missed: EEL, ELF, FEE, FEEL, FEES, FELT, HEEL, HOLE, HOT, LEFT, LOFT, LOP, LOT, NAP, OAK, OFT, PAN, POLE, POT, SEE, SEEK, SELF, TOP" and (List.get(lines, 10) ?? "") == "Round over: 1 word for 1 point."
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and letters(m) == "TEMOMIPAHYDLSSTL" and List.len(m.words) == 50 and hash(m) == 7054502400168027573 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    lines = Str.split_on(view(play(0, ["c2", "d2", "c3"])), "\n")
    lines == ["LETTER LATTICE 4x4  seed=0  board 0  playing", "   1   2   3   4  ", "A  E   O   I   S  ", "B  A   K   E   E  ", "C  A  (H) [F]  L  ", "D  N  (P)  O   T  ", "Time 180s · Score 0 · Words 0/24 · Misses 0", "Path: HPF", "Found: none", "Path: HPF.", help_line]
}

# Snapshots replay to the same round and refuse tampering.
expect {
    m = play(3, ["a1", "a2", "back", "clear", "end", "new", "b2"])
    text = snapshot(m)
    forged = encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.Array(List.map(m.history, |line| RocJson.String(line))) },
        { key: "hash", value: RocJson.String("1") },
    ]))
    m.history == ["A1", "A2", "back", "clear", "end", "new", "B2"] and m.message == "Path: A." and hash(m) == 3976548215525606633 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "e1", "a5", "ab", "a1 b2", "x7y", "enter", "back", "clear", "reset", "fly!", "abcdefghijklmnopq", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":1,\"y\":3}"], |bad| update(m, 0, bad) == m)
}


## The bundled word list: 3158 common English words of three to seven letters,
## in upper case and sorted. Command words (new, end, back, clear, reset)
## are left out so they never read as guesses.
corpus : List(Str)
corpus = [
    "ABIDE", "ABLE", "ABOUT", "ABOVE", "ABSENT", "ACCENT", "ACCEPT", "ACCESS", "ACE", "ACHE", "ACID", "ACNE",
    "ACORN", "ACRE", "ACROSS", "ACT", "ACTION", "ACTIVE", "ACTOR", "ACTUAL", "ACUTE", "ADAPT", "ADD", "ADEPT",
    "ADJUST", "ADMIRE", "ADMIT", "ADO", "ADOBE", "ADOPT", "ADORE", "ADULT", "ADVENT", "ADVICE", "AFFORD", "AFRAID",
    "AFT", "AFTER", "AGAIN", "AGE", "AGED", "AGENDA", "AGENT", "AGILE", "AGING", "AGLOW", "AGO", "AGREE",
    "AHEAD", "AID", "AIDE", "AIDED", "AIDS", "AIL", "AILS", "AIM", "AIMS", "AIR", "AIRS", "AIRY",
    "AISLE", "AJAR", "AKIN", "ALARM", "ALAS", "ALBUM", "ALE", "ALERT", "ALES", "ALGAE", "ALIEN", "ALIGN",
    "ALIKE", "ALIVE", "ALL", "ALLEY", "ALLOT", "ALLOW", "ALLOY", "ALMOND", "ALMOST", "ALMS", "ALOE", "ALOFT",
    "ALONE", "ALONG", "ALOUD", "ALP", "ALPHA", "ALSO", "ALT", "ALTAR", "ALTER", "ALTO", "ALWAYS", "AMBER",
    "AMEND", "AMISS", "AMONG", "AMOUNT", "AMP", "AMPLE", "ANCHOR", "AND", "ANGEL", "ANGER", "ANGLE", "ANGRY",
    "ANIMAL", "ANKLE", "ANNOY", "ANNUAL", "ANSWER", "ANT", "ANTS", "ANYONE", "ANYWAY", "APART", "APE", "APES",
    "APPEAL", "APPEAR", "APPLE", "APPLY", "APRON", "APT", "ARC", "ARCADE", "ARCH", "ARCTIC", "ARE", "AREA",
    "ARENA", "ARGUE", "ARID", "ARISE", "ARK", "ARM", "ARMOR", "ARMS", "ARMY", "AROMA", "AROSE", "AROUND",
    "ARRAY", "ARRIVE", "ARROW", "ART", "ARTIST", "ARTS", "ASCENT", "ASH", "ASIDE", "ASK", "ASP", "ASPECT",
    "ASSENT", "ASSERT", "ASSET", "ASSIST", "ASSURE", "ATE", "ATLAS", "ATOM", "ATTACH", "ATTAIN", "ATTEND", "ATTIC",
    "AUDIO", "AUDIT", "AUNT", "AURA", "AUTHOR", "AUTO", "AUTUMN", "AVENUE", "AVERT", "AVID", "AVOID", "AWAKE",
    "AWARD", "AWARE", "AWAY", "AWE", "AWED", "AWFUL", "AWL", "AXE", "AXES", "AXIS", "AXLE", "AYE",
    "BABBLE", "BABE", "BABY", "BACKER", "BACON", "BAD", "BADE", "BADGE", "BADGER", "BADLY", "BAG", "BAGEL",
    "BAGS", "BAIL", "BAIT", "BAKE", "BAKER", "BALD", "BALE", "BALL", "BALLAD", "BALM", "BAN", "BANANA",
    "BAND", "BANE", "BANG", "BANK", "BANNER", "BANS", "BAR", "BARE", "BARELY", "BARK", "BARN", "BARREL",
    "BARS", "BASE", "BASH", "BASIC", "BASIN", "BASK", "BASKET", "BASS", "BAT", "BATCH", "BATH", "BATS",
    "BATTLE", "BAY", "BEACH", "BEACON", "BEAD", "BEAK", "BEAKER", "BEAM", "BEAN", "BEAR", "BEARD", "BEAST",
    "BEAT", "BEAUTY", "BECAME", "BECOME", "BED", "BEDS", "BEE", "BEEF", "BEEN", "BEER", "BEES", "BEET",
    "BEFORE", "BEG", "BEGAN", "BEGIN", "BEGUN", "BEHALF", "BEHAVE", "BEHIND", "BEING", "BELL", "BELLY", "BELONG",
    "BELOW", "BELT", "BENCH", "BEND", "BENT", "BERRY", "BEST", "BET", "BETS", "BETTER", "BEYOND", "BIAS",
    "BIB", "BID", "BIDE", "BIG", "BIKE", "BILE", "BILL", "BIN", "BIND", "BINS", "BIRD", "BIRTH",
    "BISHOP", "BIT", "BITE", "BITS", "BITTER", "BLACK", "BLADE", "BLAME", "BLAND", "BLANK", "BLANKET", "BLAST",
    "BLAZE", "BLAZER", "BLEAK", "BLEND", "BLESS", "BLIND", "BLINK", "BLISS", "BLOCK", "BLOND", "BLONDE", "BLOOD",
    "BLOOM", "BLOT", "BLOW", "BLOWN", "BLUE", "BLUES", "BLUNT", "BLUR", "BLURT", "BOA", "BOAR", "BOARD",
    "BOAST", "BOAT", "BOB", "BODE", "BODILY", "BODY", "BOG", "BOIL", "BOLD", "BOLT", "BONE", "BONUS",
    "BOO", "BOOK", "BOOM", "BOON", "BOOST", "BOOT", "BOOTH", "BOP", "BORDER", "BORE", "BORN", "BORROW",
    "BOSS", "BOT", "BOTH", "BOTTLE", "BOTTOM", "BOUGHT", "BOUNCE", "BOUND", "BOUT", "BOW", "BOWL", "BOX",
    "BOY", "BRAG", "BRAIN", "BRAKE", "BRAN", "BRANCH", "BRAND", "BRASS", "BRAT", "BRAVE", "BREAD", "BREAK",
    "BREATH", "BREED", "BREEZE", "BREW", "BRICK", "BRIDE", "BRIDGE", "BRIEF", "BRIGHT", "BRIM", "BRING", "BRINK",
    "BRISK", "BROAD", "BROIL", "BROKE", "BROKEN", "BRONZE", "BROOK", "BROOM", "BROTH", "BROWN", "BRUSH", "BUBBLE",
    "BUCKET", "BUD", "BUDGET", "BUG", "BUILD", "BUILT", "BULB", "BULK", "BULL", "BUMP", "BUN", "BUNCH",
    "BUNDLE", "BUNK", "BUOY", "BURDEN", "BUREAU", "BURN", "BURST", "BUS", "BUSH", "BUST", "BUSY", "BUT",
    "BUTTER", "BUTTON", "BUY", "BUYS", "BYE", "CAB", "CABIN", "CABLE", "CACHE", "CACTUS", "CAD", "CAFE",
    "CAGE", "CAKE", "CALF", "CALL", "CALM", "CAM", "CAME", "CAMEL", "CAMERA", "CAMP", "CAN", "CANAL",
    "CANDLE", "CANDY", "CANE", "CANOE", "CANS", "CANVAS", "CAP", "CAPE", "CAR", "CARBON", "CARD", "CARE",
    "CAREER", "CARGO", "CAROL", "CARPET", "CARROT", "CART", "CARVE", "CASE", "CASH", "CAST", "CASTLE", "CASUAL",
    "CAT", "CATCH", "CATS", "CATTLE", "CAUGHT", "CAUSE", "CAVE", "CAW", "CEASE", "CELERY", "CELL", "CELLAR",
    "CEMENT", "CENT", "CENTER", "CEREAL", "CHAIN", "CHAIR", "CHALK", "CHAMP", "CHANCE", "CHANGE", "CHANT", "CHAOS",
    "CHAPEL", "CHARGE", "CHARM", "CHART", "CHASE", "CHAT", "CHEAP", "CHEAT", "CHECK", "CHEEK", "CHEER", "CHEESE",
    "CHEF", "CHERRY", "CHESS", "CHEST", "CHIEF", "CHILD", "CHILL", "CHIME", "CHIN", "CHIP", "CHOICE", "CHOIR",
    "CHOOSE", "CHOP", "CHORD", "CHORE", "CHOSEN", "CHURCH", "CINDER", "CIRCLE", "CITE", "CITY", "CIVIC", "CLAD",
    "CLAIM", "CLAM", "CLAMP", "CLAN", "CLAP", "CLASH", "CLASP", "CLASS", "CLAW", "CLAY", "CLEAN", "CLERK",
    "CLEVER", "CLICK", "CLIENT", "CLIFF", "CLIMB", "CLING", "CLINIC", "CLIP", "CLOAK", "CLOCK", "CLOD", "CLOG",
    "CLOSE", "CLOSET", "CLOT", "CLOTH", "CLOUD", "CLOWN", "CLUB", "CLUE", "COACH", "COAL", "COAST", "COAT",
    "COB", "COBALT", "COCOA", "COD", "CODE", "COFFEE", "COG", "COIL", "COIN", "COLD", "COLE", "COLLAR",
    "COLON", "COLOR", "COLT", "COLUMN", "COMB", "COMBAT", "COME", "COMEDY", "COMET", "COMIC", "COMMIT", "COMMON",
    "CON", "CONE", "COO", "COOK", "COOKIE", "COOL", "COP", "COPE", "COPPER", "CORAL", "CORD", "CORE",
    "CORK", "CORN", "CORNER", "COST", "COSY", "COT", "COTS", "COTTON", "COUCH", "COUGH", "COULD", "COUNT",
    "COUNTY", "COUPLE", "COURSE", "COURT", "COUSIN", "COVE", "COVER", "COW", "COWS", "COY", "CRAB", "CRACK",
    "CRAFT", "CRANE", "CRASH", "CRATE", "CRAWL", "CRAYON", "CRAZY", "CREAM", "CREATE", "CREDIT", "CREEK", "CREST",
    "CREW", "CRIB", "CRIME", "CRISIS", "CRISP", "CROP", "CROSS", "CROW", "CROWD", "CROWN", "CRUDE", "CRUEL",
    "CRUISE", "CRUMB", "CRUSH", "CRUST", "CRY", "CUB", "CUBE", "CUD", "CUE", "CULT", "CUP", "CUR",
    "CURB", "CURE", "CURL", "CURVE", "CUSTOM", "CUT", "CUTE", "CYCLE", "DAB", "DAD", "DAILY", "DAIRY",
    "DAISY", "DALE", "DAM", "DAMAGE", "DAME", "DAMP", "DANCE", "DANCER", "DANGER", "DARE", "DARING", "DARK",
    "DARN", "DART", "DASH", "DATA", "DATE", "DATED", "DAWN", "DAY", "DAYS", "DEAD", "DEAF", "DEAL",
    "DEALER", "DEALT", "DEAN", "DEAR", "DEATH", "DEBATE", "DEBT", "DEBUT", "DECADE", "DECAL", "DECAY", "DECENT",
    "DECIDE", "DECK", "DECOR", "DECOY", "DECREE", "DEED", "DEEM", "DEEP", "DEER", "DEFEAT", "DEFEND", "DEFINE",
    "DEGREE", "DELAY", "DELTA", "DEMAND", "DEN", "DENSE", "DENT", "DENTAL", "DENY", "DEPART", "DEPEND", "DEPOT",
    "DEPTH", "DESERT", "DESIGN", "DESIRE", "DESK", "DETAIL", "DETECT", "DEVICE", "DEW", "DIAL", "DIARY", "DICE",
    "DID", "DIE", "DIET", "DIG", "DIM", "DIME", "DIN", "DINE", "DINER", "DING", "DINNER", "DIP",
    "DIRE", "DIRECT", "DIRT", "DIRTY", "DISC", "DISH", "DISK", "DITCH", "DIVE", "DIVER", "DIVIDE", "DIZZY",
    "DOCK", "DOCTOR", "DODGE", "DOE", "DOES", "DOG", "DOING", "DOLE", "DOLL", "DOLLAR", "DOMAIN", "DOME",
    "DON", "DONATE", "DONE", "DONOR", "DOOM", "DOOR", "DOSE", "DOT", "DOTS", "DOUBLE", "DOUBT", "DOUGH",
    "DOVE", "DOWN", "DOZE", "DOZEN", "DRAFT", "DRAG", "DRAGON", "DRAIN", "DRAMA", "DRANK", "DRAPE", "DRAW",
    "DRAWER", "DRAWN", "DREAM", "DRESS", "DREW", "DRIED", "DRIFT", "DRILL", "DRINK", "DRIP", "DRIVE", "DRIVER",
    "DRONE", "DROP", "DROVE", "DROWN", "DRUM", "DRY", "DRYER", "DUAL", "DUB", "DUCK", "DUCT", "DUD",
    "DUDE", "DUE", "DUEL", "DUES", "DUET", "DUG", "DULL", "DULY", "DUMB", "DUN", "DUNE", "DUNG",
    "DUO", "DURING", "DUSK", "DUST", "DUTY", "DYE", "EACH", "EAGER", "EAGLE", "EAR", "EARL", "EARLY",
    "EARN", "EARS", "EARTH", "EASE", "EASEL", "EASILY", "EAST", "EASY", "EAT", "EATEN", "EATING", "EATS",
    "EBB", "EBONY", "ECHO", "EDGE", "EDIT", "EDITOR", "EEL", "EELS", "EFFECT", "EFFORT", "EGG", "EGGS",
    "EGO", "EIGHT", "EIGHTY", "EITHER", "ELBOW", "ELDER", "ELECT", "ELEVEN", "ELF", "ELITE", "ELK", "ELM",
    "ELSE", "EMIT", "EMPIRE", "EMPTY", "EMU", "ENABLE", "ENDS", "ENDURE", "ENERGY", "ENGINE", "ENJOY", "ENOUGH",
    "ENSURE", "ENTIRE", "ENTITY", "ENTRY", "ENVY", "EPIC", "EQUAL", "EQUITY", "ERA", "ERE", "ERR", "ERROR",
    "ERUPT", "ESCAPE", "ESSAY", "ESTATE", "EVE", "EVEN", "EVENING", "EVENT", "EVER", "EVERY", "EVIL", "EWE",
    "EXACT", "EXAM", "EXCEED", "EXCEPT", "EXCITE", "EXCUSE", "EXIST", "EXIT", "EXPAND", "EXPECT", "EXPERT", "EXPORT",
    "EXTEND", "EXTRA", "EYE", "EYES", "FABLE", "FABRIC", "FACE", "FACET", "FACIAL", "FACT", "FACTOR", "FAD",
    "FADE", "FAIL", "FAINT", "FAIR", "FAIRLY", "FAIRY", "FAITH", "FAKE", "FALL", "FALLEN", "FALSE", "FAME",
    "FAMILY", "FAMOUS", "FAN", "FANCY", "FANG", "FAR", "FARE", "FARM", "FARMER", "FAST", "FAT", "FATAL",
    "FATE", "FATHER", "FAULT", "FAX", "FEAR", "FEAST", "FEAT", "FED", "FEE", "FEED", "FEEL", "FEES",
    "FEET", "FELL", "FELLOW", "FELT", "FEMALE", "FEN", "FENCE", "FERN", "FERRY", "FETCH", "FEUD", "FEVER",
    "FEW", "FIBER", "FIELD", "FIEND", "FIERCE", "FIFTH", "FIFTY", "FIG", "FIGHT", "FIGURE", "FILE", "FILL",
    "FILM", "FILTER", "FIN", "FINAL", "FIND", "FINE", "FINGER", "FINISH", "FINS", "FIR", "FIRE", "FIRM",
    "FISH", "FIST", "FIT", "FITS", "FIVE", "FIX", "FLAG", "FLAME", "FLANK", "FLAP", "FLARE", "FLASH",
    "FLASK", "FLAT", "FLAVOR", "FLAW", "FLEA", "FLED", "FLEET", "FLESH", "FLEW", "FLICK", "FLIGHT", "FLING",
    "FLINT", "FLIP", "FLIT", "FLOAT", "FLOCK", "FLOG", "FLOOD", "FLOOR", "FLOUR", "FLOW", "FLOWER", "FLU",
    "FLUID", "FLUSH", "FLUTE", "FLY", "FOAM", "FOCUS", "FOE", "FOES", "FOG", "FOLD", "FOLK", "FOLLOW",
    "FOND", "FONT", "FOOD", "FOOL", "FOOT", "FOR", "FORCE", "FORD", "FORE", "FOREST", "FORGE", "FORGET",
    "FORK", "FORM", "FORMAL", "FORMAT", "FORMER", "FORT", "FORTH", "FORTY", "FORUM", "FOSTER", "FOUL", "FOUND",
    "FOUR", "FOURTH", "FOWL", "FOX", "FRAME", "FRANK", "FRAUD", "FREE", "FREELY", "FRESH", "FRIED", "FRIEND",
    "FROG", "FROM", "FRONT", "FROST", "FROZE", "FROZEN", "FRUIT", "FRY", "FUDGE", "FUEL", "FULL", "FUME",
    "FUN", "FUND", "FUNNY", "FUR", "FUSE", "FUTURE", "GAB", "GAG", "GAIN", "GAIT", "GAL", "GALA",
    "GALAXY", "GALE", "GAME", "GANG", "GAP", "GAPE", "GARAGE", "GARDEN", "GARLIC", "GAS", "GASH", "GATE",
    "GATHER", "GAUGE", "GAVE", "GAZE", "GEAR", "GEL", "GEM", "GEMS", "GENDER", "GENE", "GENTLE", "GERM",
    "GET", "GHOST", "GIANT", "GIFT", "GIG", "GILD", "GILT", "GIN", "GINGER", "GIRL", "GIST", "GIVE",
    "GIVEN", "GLAD", "GLANCE", "GLAND", "GLARE", "GLASS", "GLEAM", "GLEE", "GLEN", "GLIDE", "GLOBAL", "GLOBE",
    "GLOOM", "GLORY", "GLOVE", "GLOW", "GLUE", "GNAT", "GNU", "GOAL", "GOAT", "GOB", "GOD", "GOES",
    "GOLD", "GOLDEN", "GOLF", "GONE", "GONG", "GOOD", "GOOSE", "GORE", "GOSPEL", "GOT", "GOVERN", "GOWN",
    "GRAB", "GRACE", "GRADE", "GRAIN", "GRAM", "GRAND", "GRANT", "GRAPE", "GRAPH", "GRASP", "GRASS", "GRASSY",
    "GRATE", "GRAVE", "GRAVEL", "GRAVY", "GRAY", "GREAT", "GREED", "GREEN", "GREET", "GREW", "GRID", "GRIEF",
    "GRILL", "GRIM", "GRIN", "GRIND", "GRIP", "GRIT", "GROAN", "GROOM", "GROUP", "GROVE", "GROW", "GROWN",
    "GRUB", "GUARD", "GUESS", "GUEST", "GUIDE", "GUILD", "GUITAR", "GULF", "GULL", "GUM", "GUN", "GUST",
    "GUT", "GUY", "GYM", "HABIT", "HAD", "HAG", "HAIL", "HAIR", "HALE", "HALF", "HALL", "HALO",
    "HALT", "HAM", "HAMMER", "HAND", "HANDLE", "HANG", "HAPPEN", "HAPPY", "HARBOR", "HARD", "HARDLY", "HARE",
    "HARM", "HARP", "HARSH", "HAS", "HASTE", "HAT", "HATCH", "HATE", "HAUL", "HAUNT", "HAVE", "HAVEN",
    "HAWK", "HAY", "HAZE", "HAZY", "HEAD", "HEAL", "HEALTH", "HEAP", "HEAR", "HEARD", "HEART", "HEAT",
    "HEATER", "HEAVY", "HEDGE", "HEED", "HEEL", "HEIGHT", "HELD", "HELL", "HELLO", "HELM", "HELMET", "HELP",
    "HEM", "HEN", "HENCE", "HENS", "HER", "HERB", "HERBAL", "HERD", "HERE", "HEREBY", "HERO", "HERON",
    "HEW", "HID", "HIDDEN", "HIDE", "HIGH", "HIKE", "HILL", "HILT", "HIM", "HIND", "HINGE", "HINT",
    "HIP", "HIRE", "HIS", "HIT", "HIVE", "HOB", "HOBBY", "HOE", "HOG", "HOLD", "HOLE", "HOLLOW",
    "HOLY", "HOME", "HONE", "HONEST", "HONEY", "HONOR", "HOOD", "HOOF", "HOOK", "HOOP", "HOP", "HOPE",
    "HORN", "HORSE", "HOSE", "HOST", "HOT", "HOTEL", "HOUND", "HOUR", "HOUSE", "HOVER", "HOW", "HUB",
    "HUE", "HUG", "HULK", "HULL", "HUM", "HUMAN", "HUMID", "HUMOR", "HUNG", "HUNGER", "HUNT", "HUNTER",
    "HURL", "HURRY", "HURT", "HUSH", "HUT", "HYMN", "ICE", "ICON", "ICY", "IDEA", "IDEAL", "IDLE",
    "IDOL", "ILL", "IMAGE", "IMP", "IMPACT", "IMPORT", "INCH", "INCOME", "INDEED", "INFORM", "INJURY", "INK",
    "INLET", "INN", "INNER", "INPUT", "INSECT", "INSIDE", "INSIST", "INTEND", "INTO", "INVENT", "ION", "IRE",
    "IRK", "IRON", "IRONY", "ISLAND", "ISLE", "ISSUE", "ITEM", "ITS", "ITSELF", "IVORY", "IVY", "JAB",
    "JACKET", "JADE", "JAIL", "JAM", "JAR", "JARS", "JAW", "JAY", "JAZZ", "JEER", "JELLY", "JERSEY",
    "JEST", "JET", "JEWEL", "JIG", "JOB", "JOBS", "JOG", "JOIN", "JOINT", "JOKE", "JOLT", "JOT",
    "JOY", "JUDGE", "JUG", "JUICE", "JUMBO", "JUNGLE", "JUNIOR", "JUST", "JUT", "KAYAK", "KEEN", "KEEP",
    "KEG", "KELP", "KEN", "KEPT", "KETTLE", "KEY", "KID", "KIDNEY", "KIDS", "KILL", "KILN", "KIN",
    "KIND", "KING", "KISS", "KIT", "KITE", "KITTEN", "KNEE", "KNEW", "KNIFE", "KNIT", "KNOB", "KNOCK",
    "KNOT", "KNOW", "KNOWN", "LAB", "LABEL", "LABOR", "LACE", "LACK", "LACY", "LAD", "LADDER", "LADY",
    "LAG", "LAID", "LAIN", "LAIR", "LAKE", "LAMB", "LAME", "LAMP", "LANCE", "LAND", "LANE", "LAP",
    "LARD", "LARGE", "LARK", "LASER", "LASH", "LAST", "LATE", "LATER", "LAUGH", "LAUNCH", "LAVA", "LAW",
    "LAWN", "LAWS", "LAWYER", "LAY", "LAYER", "LAZY", "LEA", "LEAD", "LEADER", "LEAF", "LEAGUE", "LEAK",
    "LEAN", "LEAP", "LEARN", "LEASE", "LEAST", "LEAVE", "LED", "LEDGE", "LEER", "LEFT", "LEG", "LEGEND",
    "LEMON", "LEND", "LENGTH", "LENS", "LENT", "LESS", "LESSON", "LET", "LETTER", "LEVEL", "LEVER", "LIAR",
    "LICK", "LID", "LIE", "LIED", "LIES", "LIFE", "LIFT", "LIGHT", "LIKE", "LIKELY", "LILT", "LILY",
    "LIMB", "LIME", "LIMIT", "LIMP", "LINE", "LINEAR", "LINEN", "LINER", "LINING", "LINK", "LINT", "LION",
    "LIP", "LIPS", "LIQUID", "LIST", "LISTEN", "LIT", "LITTER", "LITTLE", "LIVE", "LIVELY", "LIVING", "LIZARD",
    "LOAD", "LOAF", "LOAN", "LOBE", "LOCATE", "LOCK", "LOCKER", "LODGE", "LOFT", "LOFTY", "LOG", "LOGIC",
    "LOGO", "LONE", "LONELY", "LONG", "LOOK", "LOOM", "LOOP", "LOOSE", "LOP", "LORE", "LORRY", "LOSE",
    "LOSS", "LOST", "LOT", "LOUD", "LOUT", "LOVE", "LOVELY", "LOVER", "LOW", "LOWER", "LOYAL", "LUCK",
    "LUCKY", "LUG", "LULL", "LUMP", "LUNAR", "LUNCH", "LUNG", "LURE", "LURK", "LUSH", "LUST", "LUXURY",
    "MAD", "MADE", "MAGIC", "MAGNET", "MAID", "MAIL", "MAIN", "MAJOR", "MAKE", "MAKER", "MALE", "MALT",
    "MAN", "MANAGE", "MANE", "MANNER", "MANOR", "MANY", "MAP", "MAPLE", "MAR", "MARBLE", "MARCH", "MARE",
    "MARGIN", "MARINE", "MARK", "MARKET", "MARSH", "MART", "MASH", "MASK", "MAST", "MASTER", "MAT", "MATCH",
    "MATE", "MATTER", "MAW", "MAY", "MAYOR", "MAZE", "MEADOW", "MEAL", "MEAN", "MEANT", "MEAT", "MEDAL",
    "MEDIA", "MEDIUM", "MEEK", "MEET", "MELON", "MELT", "MEMBER", "MEMO", "MEMORY", "MEN", "MEND", "MENTAL",
    "MENU", "MERCY", "MERE", "MERELY", "MERIT", "MESH", "MESS", "MET", "METAL", "METER", "METHOD", "MICE",
    "MID", "MIDDLE", "MIDST", "MIGHT", "MIGHTY", "MILD", "MILE", "MILK", "MILL", "MIME", "MIND", "MINE",
    "MINOR", "MINT", "MINUS", "MINUTE", "MIRE", "MIRROR", "MIRTH", "MISS", "MIST", "MIX", "MOAN", "MOAT",
    "MOB", "MOCK", "MOD", "MODE", "MODEL", "MODERN", "MODEST", "MOIST", "MOLD", "MOLE", "MOMENT", "MONEY",
    "MONK", "MONTH", "MOOD", "MOON", "MOOR", "MOOSE", "MOP", "MORAL", "MORE", "MOSS", "MOST", "MOTH",
    "MOTHER", "MOTION", "MOTOR", "MOTTO", "MOUND", "MOUNT", "MOUSE", "MOUTH", "MOVE", "MOVIE", "MOW", "MUCH",
    "MUD", "MUDDY", "MUG", "MULE", "MUM", "MUSE", "MUSIC", "MUST", "MUTE", "MYSELF", "MYTH", "NAB",
    "NAG", "NAIL", "NAIVE", "NAME", "NAP", "NAPE", "NARROW", "NATION", "NATURE", "NAY", "NEAR", "NEARBY",
    "NEARLY", "NEAT", "NECK", "NEED", "NEEDLE", "NEPHEW", "NERVE", "NEST", "NET", "NETS", "NEVER", "NEWS",
    "NEXT", "NIB", "NICE", "NICKEL", "NIGHT", "NIL", "NINE", "NIP", "NIT", "NOBLE", "NOBODY", "NOD",
    "NODE", "NOISE", "NONE", "NOON", "NOR", "NORM", "NORMAL", "NORTH", "NOSE", "NOT", "NOTCH", "NOTE",
    "NOTICE", "NOUN", "NOVEL", "NOW", "NUDE", "NULL", "NUMBER", "NUN", "NURSE", "NUT", "OAK", "OAR",
    "OASIS", "OAT", "OATH", "OBEY", "OBJECT", "OBTAIN", "OCEAN", "ODD", "ODDS", "ODE", "ODOR", "OFF",
    "OFFER", "OFFICE", "OFT", "OFTEN", "OGRE", "OHM", "OIL", "OILS", "OILY", "OLD", "OLIVE", "OMEN",
    "OMIT", "ONCE", "ONE", "ONES", "ONION", "ONLINE", "ONLY", "ONTO", "OOZE", "OPEN", "OPERA", "OPPOSE",
    "OPT", "OPUS", "ORAL", "ORANGE", "ORB", "ORBIT", "ORBS", "ORDER", "ORE", "ORES", "ORGAN", "ORIGIN",
    "OTHER", "OTTER", "OUGHT", "OUNCE", "OUR", "OUT", "OUTER", "OUTPUT", "OVEN", "OVER", "OWE", "OWED",
    "OWL", "OWLS", "OWN", "OWNER", "OWNS", "OXIDE", "OXYGEN", "PACE", "PACK", "PACKET", "PACT", "PAD",
    "PAGE", "PAID", "PAIL", "PAIN", "PAINT", "PAIR", "PAL", "PALACE", "PALE", "PALM", "PAN", "PANE",
    "PANEL", "PANIC", "PANS", "PANT", "PAPER", "PAR", "PARADE", "PARCEL", "PARE", "PARENT", "PARK", "PARROT",
    "PART", "PARTY", "PASS", "PAST", "PASTE", "PAT", "PATCH", "PATH", "PATROL", "PAUSE", "PAVE", "PAW",
    "PAWN", "PAY", "PEA", "PEACE", "PEACH", "PEAK", "PEAL", "PEAR", "PEARL", "PEAS", "PEAT", "PEBBLE",
    "PECK", "PEDAL", "PEEL", "PEER", "PEG", "PEN", "PENCIL", "PENNY", "PENS", "PEOPLE", "PEP", "PEPPER",
    "PER", "PERCH", "PERIL", "PERIOD", "PERMIT", "PERSON", "PERT", "PEST", "PET", "PETAL", "PETS", "PEW",
    "PHASE", "PHONE", "PHOTO", "PIANO", "PICK", "PICKLE", "PICNIC", "PIE", "PIECE", "PIER", "PIES", "PIG",
    "PIKE", "PILE", "PILL", "PILLOW", "PILOT", "PIN", "PINCH", "PINE", "PINK", "PINS", "PINT", "PIPE",
    "PIT", "PITCH", "PITS", "PITY", "PIVOT", "PIXEL", "PIZZA", "PLACE", "PLAIN", "PLAN", "PLANE", "PLANET",
    "PLANK", "PLANT", "PLATE", "PLAY", "PLAZA", "PLEA", "PLEAD", "PLEAT", "PLENTY", "PLOD", "PLOT", "PLOW",
    "PLOY", "PLUG", "PLUM", "PLUME", "PLUMP", "PLUS", "PLY", "POCKET", "POD", "PODS", "POEM", "POET",
    "POETRY", "POINT", "POLAR", "POLE", "POLICE", "POLICY", "POLITE", "POLL", "POND", "PONY", "POOL", "POOR",
    "POP", "POPE", "PORCH", "PORE", "PORK", "PORT", "POSE", "POST", "POT", "POTATO", "POTS", "POUND",
    "POUR", "POW", "POWDER", "POWER", "PRAY", "PREFER", "PRESS", "PRETTY", "PREY", "PRICE", "PRIDE", "PRIM",
    "PRIME", "PRINT", "PRIOR", "PRIZE", "PRO", "PROBE", "PROD", "PROFIT", "PROMPT", "PRONE", "PROOF", "PROP",
    "PROPER", "PROS", "PROSE", "PROUD", "PROVE", "PRUNE", "PRY", "PUB", "PUBLIC", "PUFF", "PUG", "PULL",
    "PULP", "PULSE", "PUMP", "PUN", "PUNCH", "PUNT", "PUP", "PUPIL", "PUPPY", "PURE", "PURSE", "PUS",
    "PUSH", "PUT", "PUZZLE", "QUIET", "QUILT", "QUIT", "QUITE", "QUOTA", "QUOTE", "RABBIT", "RACE", "RACK",
    "RACKET", "RADAR", "RADIO", "RAFT", "RAG", "RAGE", "RAID", "RAIL", "RAIN", "RAINY", "RAISE", "RAKE",
    "RALLY", "RAM", "RAMP", "RAN", "RANCH", "RANDOM", "RANG", "RANGE", "RANK", "RANT", "RAP", "RAPID",
    "RARE", "RARELY", "RASH", "RAT", "RATE", "RATHER", "RATIO", "RATS", "RAVE", "RAVEN", "RAW", "RAY",
    "RAYS", "REACH", "REACT", "READ", "READER", "READY", "REAL", "REALM", "REAM", "REAP", "REAR", "REASON",
    "REBEL", "RECALL", "RECENT", "RECIPE", "RECORD", "RED", "REDUCE", "REED", "REEF", "REEL", "REFER", "REFORM",
    "REFUSE", "REGARD", "REGION", "REIGN", "RELATE", "RELAX", "RELAY", "RELIEF", "RELY", "REMAIN", "REMIT", "REMOTE",
    "REMOVE", "REND", "RENEW", "RENT", "REPAIR", "REPAY", "REPEAT", "REPLY", "REPORT", "RESCUE", "RESORT", "REST",
    "RESULT", "RETAIL", "RETURN", "REVEAL", "REVIEW", "REWARD", "RHYME", "RIB", "RIBBON", "RICE", "RICH", "RID",
    "RIDDLE", "RIDE", "RIDER", "RIDGE", "RIFE", "RIFLE", "RIFT", "RIG", "RIGHT", "RIGID", "RIM", "RING",
    "RINSE", "RIOT", "RIP", "RIPE", "RIPPLE", "RISE", "RISEN", "RISK", "RISKY", "RITE", "RIVAL", "RIVER",
    "ROAD", "ROAM", "ROAR", "ROAST", "ROB", "ROBE", "ROBIN", "ROBOT", "ROCK", "ROCKET", "ROCKY", "ROD",
    "RODE", "ROE", "ROGUE", "ROLE", "ROLL", "ROOF", "ROOM", "ROOST", "ROOT", "ROPE", "ROSE", "ROSY",
    "ROT", "ROTE", "ROUND", "ROUT", "ROUTE", "ROVE", "ROW", "ROWS", "ROYAL", "RUB", "RUBBER", "RUDE",
    "RUG", "RUIN", "RULE", "RULER", "RUM", "RUMP", "RUN", "RUNE", "RUNG", "RUNS", "RURAL", "RUSE",
    "RUSH", "RUST", "RUT", "RYE", "SACK", "SAD", "SADDLE", "SADLY", "SAFE", "SAFETY", "SAG", "SAGA",
    "SAGE", "SAID", "SAIL", "SAINT", "SAKE", "SALAD", "SALE", "SALMON", "SALON", "SALT", "SAME", "SAMPLE",
    "SAND", "SANDY", "SANE", "SANG", "SANK", "SAP", "SAT", "SAUCE", "SAVE", "SAVING", "SAW", "SAY",
    "SCALE", "SCAN", "SCAR", "SCARE", "SCARF", "SCENE", "SCENT", "SCHEME", "SCHOOL", "SCONE", "SCOOP", "SCOPE",
    "SCORE", "SCOUT", "SCRAP", "SCREEN", "SCRIPT", "SEA", "SEAL", "SEAM", "SEAR", "SEARCH", "SEAS", "SEASON",
    "SEAT", "SECOND", "SECRET", "SECT", "SECURE", "SEE", "SEED", "SEEK", "SEEM", "SEEN", "SEEP", "SEIZE",
    "SELECT", "SELF", "SELL", "SEMI", "SEND", "SENIOR", "SENSE", "SENT", "SERIES", "SERVE", "SET", "SETS",
    "SETTLE", "SETUP", "SEVEN", "SEVERE", "SEW", "SHADE", "SHADOW", "SHADY", "SHAFT", "SHAKE", "SHALL", "SHAME",
    "SHAPE", "SHARE", "SHARK", "SHARP", "SHAVE", "SHAWL", "SHE", "SHED", "SHEEP", "SHEET", "SHELF", "SHELL",
    "SHIELD", "SHIFT", "SHIN", "SHINE", "SHINY", "SHIP", "SHIRT", "SHIVER", "SHOCK", "SHOE", "SHOP", "SHORE",
    "SHORT", "SHOT", "SHOUT", "SHOW", "SHOWN", "SHRUB", "SHUT", "SHY", "SICK", "SIDE", "SIFT", "SIGH",
    "SIGHT", "SIGN", "SIGNAL", "SILENT", "SILK", "SILL", "SILLY", "SILO", "SILT", "SILVER", "SIMPLE", "SIN",
    "SINCE", "SING", "SINGLE", "SINK", "SIP", "SIR", "SIRE", "SIREN", "SISTER", "SIT", "SITE", "SIX",
    "SIXTH", "SIXTY", "SIZE", "SKATE", "SKETCH", "SKI", "SKILL", "SKIN", "SKIP", "SKIRT", "SKULL", "SKY",
    "SLAB", "SLAM", "SLAP", "SLATE", "SLED", "SLEEP", "SLEPT", "SLICE", "SLID", "SLIDE", "SLIGHT", "SLIM",
    "SLIP", "SLIT", "SLOPE", "SLOT", "SLOTH", "SLOW", "SLUG", "SLY", "SMART", "SMELL", "SMILE", "SMOKE",
    "SMOOTH", "SNACK", "SNAIL", "SNAKE", "SNAP", "SNEAK", "SNIP", "SNOW", "SNUG", "SOAK", "SOAP", "SOAR",
    "SOB", "SOCCER", "SOCIAL", "SOCK", "SOD", "SODA", "SODIUM", "SOFA", "SOFT", "SOIL", "SOLAR", "SOLD",
    "SOLE", "SOLID", "SOLO", "SOLVE", "SOME", "SON", "SONG", "SONIC", "SOON", "SOOT", "SOP", "SORE",
    "SORRY", "SORT", "SOUL", "SOUND", "SOUP", "SOUR", "SOUTH", "SOW", "SOWN", "SOY", "SPA", "SPACE",
    "SPADE", "SPAN", "SPAR", "SPARE", "SPARK", "SPEAK", "SPEAR", "SPED", "SPEED", "SPELL", "SPEND", "SPENT",
    "SPICE", "SPICY", "SPIKE", "SPIN", "SPINE", "SPIRIT", "SPIT", "SPLASH", "SPOIL", "SPOKE", "SPOON", "SPORT",
    "SPOT", "SPRAY", "SPREAD", "SPRING", "SPUR", "SPY", "SQUAD", "SQUARE", "STAB", "STABLE", "STACK", "STAFF",
    "STAG", "STAGE", "STAIN", "STAIR", "STAKE", "STALE", "STALK", "STALL", "STAMP", "STAND", "STAR", "STARCH",
    "STARE", "STARK", "START", "STATE", "STAY", "STEADY", "STEAK", "STEAL", "STEAM", "STEEL", "STEEP", "STEER",
    "STEM", "STEP", "STERN", "STEW", "STICK", "STIFF", "STILL", "STING", "STIR", "STOCK", "STOLE", "STOLEN",
    "STONE", "STOOD", "STOOL", "STOP", "STORE", "STORM", "STORY", "STOVE", "STRAIN", "STRAP", "STRAW", "STRAY",
    "STREAM", "STREET", "STRESS", "STRICT", "STRIKE", "STRING", "STRIP", "STRONG", "STUCK", "STUDIO", "STUDY", "STUMP",
    "STUN", "STY", "STYLE", "SUB", "SUBMIT", "SUCH", "SUDDEN", "SUE", "SUFFER", "SUGAR", "SUIT", "SUITE",
    "SUM", "SUMMER", "SUMMIT", "SUN", "SUNG", "SUNK", "SUNNY", "SUP", "SUPER", "SUPPLY", "SURE", "SURELY",
    "SURF", "SURGE", "SURVEY", "SWAMP", "SWAN", "SWAP", "SWARM", "SWAY", "SWEAR", "SWEAT", "SWEEP", "SWEET",
    "SWEPT", "SWIFT", "SWIM", "SWING", "SWITCH", "SWORD", "SYMBOL", "SYSTEM", "TAB", "TABLE", "TABLET", "TACK",
    "TACT", "TAD", "TAG", "TAIL", "TAKE", "TAKEN", "TALE", "TALENT", "TALK", "TALL", "TALLY", "TAME",
    "TAN", "TANGO", "TANK", "TAP", "TAPE", "TAPS", "TAR", "TARE", "TARGET", "TART", "TASK", "TASTE",
    "TAT", "TAUT", "TEA", "TEACH", "TEAL", "TEAM", "TEAR", "TEAS", "TEASE", "TEE", "TEEN", "TEETH",
    "TELL", "TEMPLE", "TEMPO", "TEN", "TEND", "TENDER", "TENNIS", "TENOR", "TENS", "TENSE", "TENT", "TENTH",
    "TERM", "TEST", "TEXT", "THAN", "THANK", "THAT", "THAW", "THE", "THEFT", "THEIR", "THEM", "THEME",
    "THEN", "THERE", "THESE", "THEY", "THICK", "THIEF", "THIGH", "THIN", "THING", "THINK", "THIRD", "THIRTY",
    "THIS", "THOSE", "THREAD", "THREAT", "THREE", "THREW", "THRONE", "THROW", "THUMB", "THUS", "THY", "TICKET",
    "TIDAL", "TIDE", "TIDY", "TIE", "TIED", "TIER", "TIES", "TIGER", "TIGHT", "TILE", "TILL", "TILT",
    "TIMBER", "TIME", "TIMER", "TIN", "TINE", "TINT", "TINY", "TIP", "TIRE", "TIRED", "TISSUE", "TITLE",
    "TOAD", "TOAST", "TODAY", "TOE", "TOES", "TOG", "TOIL", "TOKEN", "TOLD", "TOLL", "TOMB", "TON",
    "TONE", "TONS", "TOO", "TOOK", "TOOL", "TOOTH", "TOP", "TOPIC", "TOPS", "TORCH", "TORE", "TORN",
    "TOSS", "TOT", "TOTAL", "TOUCH", "TOUGH", "TOUR", "TOW", "TOWARD", "TOWEL", "TOWER", "TOWN", "TOXIC",
    "TOY", "TOYS", "TRACE", "TRACK", "TRADE", "TRAIL", "TRAIN", "TRAIT", "TRAM", "TRAP", "TRAVEL", "TRAY",
    "TREAD", "TREAT", "TREATY", "TREE", "TREK", "TREND", "TRIAL", "TRIBE", "TRICK", "TRIED", "TRIM", "TRIO",
    "TRIP", "TROD", "TROOP", "TROUT", "TRUCK", "TRUE", "TRULY", "TRUNK", "TRUST", "TRUTH", "TRY", "TSAR",
    "TUB", "TUBE", "TUCK", "TUG", "TULIP", "TUMOR", "TUNA", "TUNE", "TUNNEL", "TURKEY", "TURN", "TURTLE",
    "TUSK", "TUTOR", "TWELVE", "TWENTY", "TWICE", "TWIG", "TWIN", "TWIST", "TWO", "TYPE", "UGLY", "ULTRA",
    "UNCLE", "UNDER", "UNDO", "UNION", "UNIQUE", "UNIT", "UNITE", "UNITY", "UNLESS", "UNTIL", "UNTO", "UPDATE",
    "UPON", "UPPER", "UPSET", "URBAN", "URGE", "URN", "USAGE", "USE", "USED", "USEFUL", "USER", "USES",
    "USUAL", "UTTER", "VAIN", "VALE", "VALID", "VALLEY", "VALUE", "VALVE", "VAN", "VANE", "VAPOR", "VARY",
    "VASE", "VAST", "VAT", "VAULT", "VEIL", "VEIN", "VELVET", "VENT", "VENUE", "VERB", "VERSE", "VERY",
    "VESSEL", "VEST", "VET", "VETO", "VEX", "VIA", "VICE", "VIDEO", "VIE", "VIEW", "VIGOR", "VILE",
    "VINE", "VINYL", "VIOLA", "VIOLET", "VIPER", "VIRTUE", "VIRUS", "VISA", "VISION", "VISIT", "VITAL", "VIVID",
    "VOCAL", "VOICE", "VOID", "VOLE", "VOLT", "VOLUME", "VOTE", "VOTER", "VOW", "VOYAGE", "WAD", "WADE",
    "WAG", "WAGE", "WAGON", "WAIL", "WAIST", "WAIT", "WAKE", "WALK", "WALL", "WALNUT", "WAND", "WANDER",
    "WANT", "WAR", "WARD", "WARM", "WARMTH", "WARN", "WARP", "WARS", "WART", "WARY", "WAS", "WASH",
    "WASP", "WASTE", "WATCH", "WATER", "WAVE", "WAVY", "WAX", "WAY", "WAYS", "WEAK", "WEALTH", "WEAN",
    "WEAPON", "WEAR", "WEARY", "WEAVE", "WEB", "WED", "WEDGE", "WEED", "WEEK", "WEEKLY", "WEEP", "WEIGH",
    "WEIGHT", "WEIRD", "WELD", "WELL", "WENT", "WERE", "WEST", "WET", "WHALE", "WHAT", "WHEAT", "WHEEL",
    "WHEN", "WHERE", "WHICH", "WHILE", "WHIM", "WHIP", "WHIRL", "WHITE", "WHO", "WHOLE", "WHOM", "WHOSE",
    "WHY", "WICK", "WIDE", "WIDEN", "WIDOW", "WIDTH", "WIELD", "WIFE", "WIG", "WILD", "WILL", "WILT",
    "WILY", "WIN", "WIND", "WINDOW", "WINDY", "WINE", "WING", "WINK", "WINNER", "WINTER", "WIPE", "WIRE",
    "WISDOM", "WISE", "WISH", "WIT", "WITCH", "WITH", "WITHIN", "WOE", "WOK", "WOKE", "WOLF", "WOMAN",
    "WOMB", "WOMEN", "WON", "WONDER", "WOO", "WOOD", "WOODEN", "WOOL", "WORD", "WORE", "WORK", "WORKER",
    "WORLD", "WORM", "WORN", "WORRY", "WORSE", "WORST", "WORTH", "WOULD", "WOUND", "WOVEN", "WOW", "WRAP",
    "WRATH", "WRECK", "WREN", "WRIST", "WRITE", "WRITER", "WRONG", "WROTE", "YACHT", "YAK", "YAM", "YAP",
    "YARD", "YARN", "YAW", "YEA", "YEAR", "YEARN", "YEAST", "YELL", "YELLOW", "YES", "YET", "YEW",
    "YIELD", "YOU", "YOUNG", "YOUR", "YOUTH", "ZAP", "ZEAL", "ZEBRA", "ZERO", "ZEST", "ZINC", "ZIP",
    "ZONE", "ZOO",
]
