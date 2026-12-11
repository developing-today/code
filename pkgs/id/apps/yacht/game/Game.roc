import lib.RocJson

# A one-player game of Yacht, the dice game Yahtzee grew out of.
#
# Each turn the player rolls five dice up to three times, holding any dice
# between rolls, then scores the dice in one of thirteen categories. Every
# category is used once, so the game lasts thirteen turns. The dice come
# from a xorshift generator seeded by the host, so a game replays the same
# rolls from the same seed and every peer sees the same dice.
#
# Inputs: "roll"; a die number "1"-"5" to hold or release it after a roll;
# a category name ("ones" .. "sixes", "three_kind", "four_kind",
# "full_house", "small_straight", "large_straight", "yacht", "chance") to
# score the dice there; clicks on the dice, the roll line or a category;
# and "reset". An upper section of 63 or more earns a 35-point bonus.

Model : {
    seed : U64,
    rng : U64,
    dice : List(U64),
    held : List(Bool),
    rolls : U64,
    scores : List(U64),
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
}

## A category not scored yet.
unused : U64
unused = 255

categories : List(Str)
categories = [
    "ones",
    "twos",
    "threes",
    "fours",
    "fives",
    "sixes",
    "three_kind",
    "four_kind",
    "full_house",
    "small_straight",
    "large_straight",
    "yacht",
    "chance",
]

labels : List(Str)
labels = [
    "ones           ",
    "twos           ",
    "threes         ",
    "fours          ",
    "fives          ",
    "sixes          ",
    "three kind     ",
    "four kind      ",
    "full house     ",
    "small straight ",
    "large straight ",
    "yacht          ",
    "chance         ",
]

no_dice : List(U64)
no_dice = [0, 0, 0, 0, 0]

none_held : List(Bool)
none_held = [Bool.False, Bool.False, Bool.False, Bool.False, Bool.False]

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    { seed: seed, rng: rng, dice: no_dice, held: none_held, rolls: 0, scores: [unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused] }
}

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if over(model) {
        model
    } else {
        action = action_of(trimmed)
        if action == 100 {
            roll(model)
        } else if action >= 1 and action <= 5 {
            toggle(model, action - 1)
        } else if action >= 10 and action <= 22 {
            score_in(model, action - 10)
        } else {
            model
        }
    }
}

## Roll every die that is not held; the first roll of a turn rolls all
## five. Three rolls is the most a turn allows.
roll : Model -> Model
roll = |model|
    if model.rolls >= 3 {
        model
    } else {
        fresh = model.rolls == 0
        result = List.fold(
            [0, 1, 2, 3, 4],
            { rng: model.rng, dice: [] },
            |acc, i| {
                if fresh or !held_at(model.held, i) {
                    next = xorshift(acc.rng)
                    { rng: next, dice: List.append(acc.dice, 1 + next % 6) }
                } else {
                    { rng: acc.rng, dice: List.append(acc.dice, die_at(model.dice, i)) }
                }
            },
        )
        held = if fresh none_held else model.held
        { seed: model.seed, rng: result.rng, dice: result.dice, held: held, rolls: model.rolls + 1, scores: model.scores }
    }

## Hold or release a die. Only between rolls: after the first roll and
## before the third.
toggle : Model, U64 -> Model
toggle = |model, i|
    if model.rolls < 1 or model.rolls > 2 {
        model
    } else {
        held = match List.set(model.held, i, !held_at(model.held, i)) {
            Ok(updated) => updated
            Err(_) => model.held
        }
        { seed: model.seed, rng: model.rng, dice: model.dice, held: held, rolls: model.rolls, scores: model.scores }
    }

## Score the dice in category `k` if the turn has rolled and the category
## is free, then start the next turn.
score_in : Model, U64 -> Model
score_in = |model, k|
    if model.rolls < 1 or score_at(model.scores, k) != unused {
        model
    } else {
        scores = match List.set(model.scores, k, score_of(k, model.dice)) {
            Ok(updated) => updated
            Err(_) => model.scores
        }
        { seed: model.seed, rng: model.rng, dice: no_dice, held: none_held, rolls: 0, scores: scores }
    }

## The dice, one per four columns and held dice in brackets; the roll line;
## a line per category; the totals; then what the player can do next.
view : Model -> Str
view = |model| {
    dice = List.fold(
        [0, 1, 2, 3, 4],
        "",
        |acc, i| {
            value = die_at(model.dice, i)
            cell = if value == 0 {
                " -  "
            } else if held_at(model.held, i) {
                "[${value.to_str()}] "
            } else {
                " ${value.to_str()}  "
            }
            "${acc}${cell}"
        },
    )
    rows = List.fold(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        "",
        |acc, k| {
            value = score_at(model.scores, k)
            shown = if value == unused "-" else value.to_str()
            "${acc}${label_at(k)} ${shown}\n"
        },
    )
    upper = upper_total(model.scores)
    totals = "upper ${upper.to_str()}/63 bonus ${bonus(model.scores).to_str()} total ${total(model.scores).to_str()}"
    next = if over(model) {
        "over"
    } else if model.rolls == 0 {
        "roll"
    } else if model.rolls == 3 {
        "choose"
    } else {
        "roll or choose"
    }
    "${dice}\nroll ${model.rolls.to_str()}/3\n${rows}${totals}\nnext=${next}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    final = total(model.scores)
    outcome = if over(model) "finished" else "in_progress"
    summary = if over(model) {
        "Yacht finished with ${final.to_str()} points"
    } else {
        "Yacht in progress (${used(model.scores).to_str()} of 13 categories, ${final.to_str()} points)"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array(List.map(model.dice, |d| RocJson.Number(d.to_str()))) },
            { key: "rolls", value: RocJson.Number(model.rolls.to_str()) },
            {
                key: "scores",
                value: RocJson.Object(
                    List.map(
                        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
                        |k| {
                            value = score_at(model.scores, k)
                            json = if value == unused RocJson.Null else RocJson.Number(value.to_str())
                            { key: name_at(k), value: json }
                        },
                    ),
                ),
            },
            { key: "total", value: RocJson.Number(final.to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("yacht") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "score", value: RocJson.Number(final.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the rolls (1 digit), the five dice (0 before
## the first roll), the five holds (0 or 1), the thirteen scores (three
## digits each, 255 for unused), then the generator state and the seed as
## twenty digits each.
snapshot : Model -> Str
snapshot = |model| {
    dice = List.fold(model.dice, "", |acc, d| "${acc}${d.to_str()}")
    held = List.fold(model.held, "", |acc, h| if h "${acc}1" else "${acc}0")
    scores = List.fold(model.scores, "", |acc, s| "${acc}${pad(s, 3)}")
    "${model.rolls.to_str()}${dice}${held}${scores}${pad(model.rng, 20)}${pad(model.seed, 20)}"
}

## A snapshot is only taken back if play could leave it: dice showing
## only after a roll, holds only between rolls, every score no higher than
## its category allows, and no turn in progress once all thirteen are
## used. Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    rolls = digit_at(bytes, 0)
    dice = List.map([1, 2, 3, 4, 5], |i| digit_at(bytes, i))
    held_digits = List.map([6, 7, 8, 9, 10], |i| digit_at(bytes, i))
    scores = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| number_at(bytes, 11 + 3 * k, 3))
    rng = number_at(bytes, 50, 20)
    seed = number_at(bytes, 70, 20)
    shape_ok = List.len(bytes) == 90 and rolls <= 3 and List.all(held_digits, |h| h <= 1)
    dice_ok = if rolls == 0 {
        List.all(dice, |d| d == 0) and List.all(held_digits, |h| h == 0)
    } else {
        List.all(dice, |d| d >= 1 and d <= 6)
    }
    holds_ok = rolls == 1 or rolls == 2 or List.all(held_digits, |h| h == 0)
    scores_ok = List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| {
        value = score_at(scores, k)
        value == unused or value <= max_score(k)
    })
    finished = List.all(scores, |s| s != unused)
    if !shape_ok or !dice_ok or !holds_ok or !scores_ok or rng == 0 or (finished and rolls != 0) {
        init(0)
    } else {
        { seed: seed, rng: rng, dice: dice, held: List.map(held_digits, |h| h == 1), rolls: rolls, scores: scores }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "yacht attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

bool_field : RocJson, Str -> Bool
bool_field = |value, key|
    match RocJson.as_bool(field(value, key)) {
        Ok(b) => b
        Err(_) => Bool.False
    }

## A non-negative integer field; 255 when absent or not a U64.
u64_field : RocJson, Str -> U64
u64_field = |value, key|
    match RocJson.as_number(field(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => 255
            }

        Err(_) => 255
    }

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

die_at : List(U64), U64 -> U64
die_at = |dice, i|
    match List.get(dice, i) {
        Ok(d) => d
        Err(_) => 0
    }

held_at : List(Bool), U64 -> Bool
held_at = |held, i|
    match List.get(held, i) {
        Ok(h) => h
        Err(_) => Bool.False
    }

score_at : List(U64), U64 -> U64
score_at = |scores, k|
    match List.get(scores, k) {
        Ok(s) => s
        Err(_) => unused
    }

name_at : U64 -> Str
name_at = |k|
    match List.get(categories, k) {
        Ok(name) => name
        Err(_) => ""
    }

label_at : U64 -> Str
label_at = |k|
    match List.get(labels, k) {
        Ok(label) => label
        Err(_) => ""
    }

over : Model -> Bool
over = |model| List.all(model.scores, |s| s != unused)

used : List(U64) -> U64
used = |scores| List.len(List.keep_if(scores, |s| s != unused))

upper_total : List(U64) -> U64
upper_total = |scores| List.fold([0, 1, 2, 3, 4, 5], 0, |acc, k| {
    s = score_at(scores, k)
    if s == unused acc else acc + s
})

bonus : List(U64) -> U64
bonus = |scores| if upper_total(scores) >= 63 35 else 0

total : List(U64) -> U64
total = |scores| List.fold(scores, bonus(scores), |acc, s| if s == unused acc else acc + s)

## How many dice show `face`.
face_count : List(U64), U64 -> U64
face_count = |dice, face| List.len(List.keep_if(dice, |d| d == face))

## The points the dice score in category `k`.
score_of : U64, List(U64) -> U64
score_of = |k, dice| {
    counts = List.map([1, 2, 3, 4, 5, 6], |face| face_count(dice, face))
    most = List.fold(counts, 0, |acc, c| if c > acc c else acc)
    sum = List.fold(dice, 0, |acc, d| acc + d)
    shows = |face| face_count(dice, face) > 0
    pair_and_three = List.all(counts, |c| c == 0 or c == 2 or c == 3) and !List.all(counts, |c| c != 2) and !List.all(counts, |c| c != 3)
    small = (shows(1) and shows(2) and shows(3) and shows(4)) or (shows(2) and shows(3) and shows(4) and shows(5)) or (shows(3) and shows(4) and shows(5) and shows(6))
    large = (shows(1) and shows(2) and shows(3) and shows(4) and shows(5)) or (shows(2) and shows(3) and shows(4) and shows(5) and shows(6))
    if k <= 5 {
        face_count(dice, k + 1) * (k + 1)
    } else if k == 6 {
        if most >= 3 sum else 0
    } else if k == 7 {
        if most >= 4 sum else 0
    } else if k == 8 {
        if pair_and_three 25 else 0
    } else if k == 9 {
        if small 30 else 0
    } else if k == 10 {
        if large 40 else 0
    } else if k == 11 {
        if most == 5 50 else 0
    } else {
        sum
    }
}

## The most category `k` can score, for checking restored snapshots.
max_score : U64 -> U64
max_score = |k|
    if k <= 5 {
        5 * (k + 1)
    } else if k == 8 {
        25
    } else if k == 9 {
        30
    } else if k == 10 {
        40
    } else if k == 11 {
        50
    } else {
        30
    }

## What an input asks for: 100 is a roll, 1-5 toggles that die, 10-22 scores
## category 0-12, and 0 is "not a move".
action_of : Str -> U64
action_of = |ev|
    if ev == "roll" or ev == "ROLL" {
        100
    } else {
        bytes = Str.to_utf8(ev)
        digit = if List.len(bytes) == 1 digit_at(bytes, 0) else 99
        if digit >= 1 and digit <= 5 {
            digit
        } else {
            named = List.fold(
                [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
                0,
                |found, k| if found == 0 and name_at(k) == ev 10 + k else found,
            )
            if named != 0 named else click_action(ev)
        }
    }

## A primary click: on die i of row 0 (four columns per die) toggles it,
## anywhere on the roll line (row 1) rolls, and on category row 2 + k scores
## category k. Only the click-classified primary `release` counts.
click_action : Str -> U64
click_action = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if !is_click {
            0
        } else if y == 0 and x <= 19 {
            x / 4 + 1
        } else if y == 1 {
            100
        } else if y >= 2 and y <= 14 {
            10 + y - 2
        } else {
            0
        }
    }
    Err(_) => 0
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

## The `width`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, width| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - width), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## `n` in decimal, padded with zeros to `width` digits.
pad : U64, U64 -> Str
pad = |n, width| {
    text = n.to_str()
    short = width - List.len(Str.to_utf8(text))
    zeros = bytes_to_str(List.drop_last(twenty_zeros, 20 - short), "")
    "${zeros}${text}"
}

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

expect init(7).rolls == 0 and init(7).dice == no_dice and List.all(init(7).scores, |s| s == unused)

# Scoring each category from fixed dice.
expect score_of(0, [1, 1, 3, 1, 6]) == 3 and score_of(5, [6, 6, 2, 6, 6]) == 24
expect score_of(6, [2, 2, 2, 5, 6]) == 17 and score_of(7, [2, 2, 2, 5, 6]) == 0
expect score_of(7, [4, 4, 1, 4, 4]) == 17
expect score_of(8, [2, 2, 3, 3, 3]) == 25 and score_of(8, [3, 3, 3, 3, 3]) == 0 and score_of(8, [2, 2, 3, 3, 4]) == 0
expect score_of(9, [1, 3, 4, 2, 6]) == 30 and score_of(9, [1, 2, 3, 5, 6]) == 0
expect score_of(10, [2, 3, 4, 5, 6]) == 40 and score_of(10, [1, 2, 3, 4, 6]) == 0
expect score_of(11, [6, 6, 6, 6, 6]) == 50 and score_of(11, [6, 6, 6, 6, 5]) == 0
expect score_of(12, [6, 6, 6, 6, 5]) == 29

# Rolls come from the seed, held dice stay put, and a turn has three rolls.
expect run(7, ["roll"]).dice== [4, 1, 4, 2, 5]
expect {
    held = run(7, ["roll", "1", "3", "roll"])
    held.dice == [4, 2, 4, 2, 1] and held.held == [Bool.True, Bool.False, Bool.True, Bool.False, Bool.False] and held.rolls == 2
}
expect run(7, ["roll", "roll", "roll", "roll"]) == run(7, ["roll", "roll", "roll"])
expect run(7, ["roll", "roll", "roll"]).dice == [2, 5, 1, 4, 1]
expect run(7, ["roll"]) != run(8, ["roll"])

# Holds only count between rolls, and scoring needs a roll and a free
# category.
expect run(7, ["1"]) == init(7)
expect run(7, ["roll", "roll", "roll", "1"]) == run(7, ["roll", "roll", "roll"])
expect run(7, ["chance"]) == init(7)
expect {
    once = run(7, ["roll", "chance"])
    run(7, ["roll", "chance", "roll", "chance"]).scores == run(7, ["roll", "chance", "roll"]).scores and once.rolls == 0 and once.dice == no_dice
}
expect run(7, ["roll", "sevens"]) == run(7, ["roll"]) and run(7, ["roll", "6"]) == run(7, ["roll"])
expect run(7, ["roll", "{not json"]) == run(7, ["roll"])

# A whole game: roll once each turn and fill the categories in order.
whole : Model
whole = run(42, ["roll", "ones", "roll", "twos", "roll", "threes", "roll", "fours", "roll", "fives", "roll", "sixes", "roll", "three_kind", "roll", "four_kind", "roll", "full_house", "roll", "small_straight", "roll", "large_straight", "roll", "yacht", "roll", "chance"])

expect whole.scores == [2, 4, 0, 4, 10, 0, 0, 0, 0, 30, 0, 0, 16] and total(whole.scores) == 66 and over(whole)
expect update(whole, 1, "roll") == whole
expect Str.contains(records(whole), "\"summary\":\"Yacht finished with 66 points\"")
expect Str.contains(records(whole), "\"result_kind\":\"score\"")
expect Str.contains(records(whole), "\"score\":66")
expect Str.contains(view(whole), "\nupper 20/63 bonus 0 total 66\nnext=over")
expect update(whole, 1, "reset") == init(42)
expect run(42, ["roll", "roll", "roll", "ones", "roll", "roll", "roll", "twos", "roll", "roll", "roll", "threes", "roll", "roll", "roll", "fours", "roll", "roll", "roll", "fives", "roll", "roll", "roll", "sixes", "roll", "roll", "roll", "three_kind", "roll", "roll", "roll", "four_kind", "roll", "roll", "roll", "full_house", "roll", "roll", "roll", "small_straight", "roll", "roll", "roll", "large_straight", "roll", "roll", "roll", "yacht", "roll", "roll", "roll", "chance"]).scores == [1, 0, 0, 4, 10, 12, 17, 0, 25, 0, 0, 0, 16]

expect view(run(7, ["roll", "1", "3"])) == "[4]  1  [4]  2   5  \nroll 1/3\nones            -\ntwos            -\nthrees          -\nfours           -\nfives           -\nsixes           -\nthree kind      -\nfour kind       -\nfull house      -\nsmall straight  -\nlarge straight  -\nyacht           -\nchance          -\nupper 0/63 bonus 0 total 0\nnext=roll or choose"

# The upper bonus: 63 or more in the upper section adds 35.
expect {
    upper = restore("000000000000030060090120150182552552552552552552550000000000000000004200000000000000000042")
    upper.scores == [3, 6, 9, 12, 15, 18, 255, 255, 255, 255, 255, 255, 255] and total(upper.scores) == 98 and bonus(upper.scores) == 35
}

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(7))) == init(7)
expect restore(snapshot(run(7, ["roll", "1", "3"]))) == run(7, ["roll", "1", "3"])
expect restore(snapshot(whole)) == whole
expect snapshot(run(7, ["roll", "1", "3"])) == "141425101002552552552552552552552552552552552552550847407662196147085000000000000000000007"
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("141725101002552552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)
expect restore("041425101002552552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)
expect restore("141425101000262552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)

## Pointer clicks: a die toggles its hold, the roll line rolls, and a
## category row scores it.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":0,\"y\":1}"

expect update(init(7), 1, click_release("3", "1")) == run(7, ["roll"])
expect update(run(7, ["roll"]), 1, click_release("9", "0")) == run(7, ["roll", "3"])
expect update(run(7, ["roll"]), 1, click_release("0", "14")) == run(7, ["roll", "chance"])
expect update(init(7), 1, press_at) == init(7)
expect update(run(7, ["roll"]), 1, click_release("0", "15")) == run(7, ["roll"])

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    checkpoint = run(42, ["roll", "ones", "roll", "twos", "roll", "threes", "roll", "fours", "roll", "fives", "roll", "sixes"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(["roll", "three_kind", "roll", "four_kind", "roll", "full_house", "roll", "small_straight", "roll", "large_straight", "roll", "yacht", "roll", "chance"], restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == whole and records(finished) == records(whole)
}
