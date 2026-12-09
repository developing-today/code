import lib.RocJson

# A two-player game of Farkle with six dice, first to 10,000 points.
#
# On a turn the player rolls the dice, sets aside at least one scoring
# combination, then either rolls the rest again or banks the points
# gathered this turn. A roll with nothing that scores is a farkle: the
# turn's points are lost and play passes to the other player. Setting
# aside all six dice ("hot dice") lets the next roll use all six again.
# The dice come from a xorshift generator seeded by the host, so a game
# replays the same rolls from the same seed on every peer.
#
# Scoring: a single 1 is 100 and a single 5 is 50; three of a kind is the
# face times 100 (three 1s are 1,000), and each die past three doubles it;
# a 1-6 straight or three pairs among six dice is 1,500. Every die set
# aside has to score.
#
# Inputs: "roll", "bank", "k" and the positions of the dice to set aside
# ("k15" keeps the first and fifth dice shown), clicks on a die (keeps that
# one die) or on the roll and bank buttons, and "reset".

Model : {
    seed : U64,
    rng : U64,
    dice : List(U64),
    left : U64,
    turn_points : U64,
    x_score : U64,
    o_score : U64,
    turn : Str,
    phase : Str,
    winner : Str,
    farkled : Str,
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

target : U64
target = 10000

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    { seed: seed, rng: rng, dice: [], left: 6, turn_points: 0, x_score: 0, o_score: 0, turn: "X", phase: "roll", winner: "", farkled: "" }
}

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if model.winner != "" {
        model
    } else {
        action = action_of(trimmed)
        if action == "roll" and (model.phase == "roll" or model.phase == "decide") {
            roll(model)
        } else if action == "bank" and model.phase == "decide" {
            bank(model)
        } else if model.phase == "keep" {
            keep(model, action)
        } else {
            model
        }
    }
}

## Roll the dice still in play (all six at the start of a turn or after
## hot dice). A roll with nothing that scores ends the turn as a farkle.
roll : Model -> Model
roll = |model| {
    count = if model.left == 0 6 else model.left
    result = List.fold(
        List.drop_last(six_slots, 6 - count),
        { rng: model.rng, dice: [] },
        |acc, _i| {
            next = xorshift(acc.rng)
            { rng: next, dice: List.append(acc.dice, 1 + next % 6) }
        },
    )
    if scores_anything(result.dice) {
        { ..model, rng: result.rng, dice: result.dice, left: count, phase: "keep", farkled: "" }
    } else {
        { ..model, rng: result.rng, dice: [], left: 6, turn_points: 0, turn: other(model.turn), phase: "roll", farkled: model.turn }
    }
}

## Set aside the dice at the given positions ("k" then digits 1-6). Every
## chosen die has to score, or nothing happens.
keep : Model, Str -> Model
keep = |model, action| {
    bytes = Str.to_utf8(action)
    positions = List.map(List.drop_first(bytes, 1), |b| b.to_u64() - 48)
    first_is_k = match List.first(bytes) {
        Ok(b) => b == 107
        Err(_) => Bool.False
    }
    in_range = List.all(List.drop_first(bytes, 1), |b| b >= 49 and b <= 54)
    distinct = List.all(positions, |p| List.len(List.keep_if(positions, |q| q == p)) == 1)
    shown = List.len(model.dice)
    if !first_is_k or List.len(positions) == 0 or !in_range or !distinct or !List.all(positions, |p| p <= shown) {
        model
    } else {
        chosen = List.map(positions, |p| die_at(model.dice, p - 1))
        points = selection_score(chosen)
        if points == 0 {
            model
        } else {
            rest = List.keep_if(
                List.map_with_index(model.dice, |d, i| { die: d, position: i + 1 }),
                |entry| List.all(positions, |p| p != entry.position),
            )
            remaining = List.map(rest, |entry| entry.die)
            { ..model, dice: remaining, left: List.len(remaining), turn_points: model.turn_points + points, phase: "decide" }
        }
    }
}

## Bank the turn's points; reaching the target wins.
bank : Model -> Model
bank = |model| {
    x_score = if model.turn == "X" model.x_score + model.turn_points else model.x_score
    o_score = if model.turn == "O" model.o_score + model.turn_points else model.o_score
    banked = if model.turn == "X" x_score else o_score
    if banked >= target {
        { ..model, dice: [], left: 6, turn_points: 0, x_score: x_score, o_score: o_score, phase: "over", winner: model.turn, farkled: "" }
    } else {
        { ..model, dice: [], left: 6, turn_points: 0, x_score: x_score, o_score: o_score, turn: other(model.turn), phase: "roll", farkled: "" }
    }
}

## The dice in play (four columns each, so a click at column x is die
## x / 4 + 1), the buttons, the scores, the turn so far, then what comes
## next and who last farkled.
view : Model -> Str
view = |model| {
    dice = List.fold(model.dice, "", |acc, d| "${acc} ${d.to_str()}  ")
    turn = if model.winner != "" "-" else model.turn
    next = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.phase == "keep" {
        "next=keep"
    } else if model.phase == "decide" {
        "next=roll or bank"
    } else {
        "next=roll"
    }
    note = if model.farkled != "" " (${model.farkled} farkled)" else ""
    "${dice}\n[roll] [bank]\nX ${model.x_score.to_str()} | O ${model.o_score.to_str()}\nturn ${turn} ${model.turn_points.to_str()} points ${model.left.to_str()} dice left\n${next}${note}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    outcome = if model.winner != "" model.winner else "in_progress"
    score_text = "${model.x_score.to_str()}-${model.o_score.to_str()}"
    summary = if model.winner != "" {
        "${model.winner} wins ${score_text}"
    } else {
        "In progress (${score_text})"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array(List.map(model.dice, |d| RocJson.Number(d.to_str()))) },
            { key: "turn", value: RocJson.String(model.turn) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "turn_points", value: RocJson.Number(model.turn_points.to_str()) },
            { key: "scores", value: RocJson.Object([{ key: "X", value: RocJson.Number(model.x_score.to_str()) }, { key: "O", value: RocJson.Number(model.o_score.to_str()) }]) },
            { key: "winner", value: RocJson.String(model.winner) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("farkle") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the side to move, the phase (r, k, d or o),
## the dice left, the dice shown (padded with 0 to six), the turn's points
## and both scores as five digits, who last farkled (or -), then the
## generator state and the seed as twenty digits each.
snapshot : Model -> Str
snapshot = |model| {
    phase = if model.phase == "keep" {
        "k"
    } else if model.phase == "decide" {
        "d"
    } else if model.phase == "over" {
        "o"
    } else {
        "r"
    }
    dice = List.fold(model.dice, "", |acc, d| "${acc}${d.to_str()}")
    padding = bytes_to_str(List.drop_last(twenty_zeros, 14 + List.len(model.dice)), "")
    farkled = if model.farkled == "" "-" else model.farkled
    "${model.turn}${phase}${model.left.to_str()}${dice}${padding}${pad(model.turn_points, 5)}${pad(model.x_score, 5)}${pad(model.o_score, 5)}${farkled}${pad(model.rng, 20)}${pad(model.seed, 20)}"
}

## A snapshot is only taken back if play could leave it: a known side and
## phase, dice shown only when there is a choice to make and all of them
## left in play, points in steps of 50, and a winner only past the target.
## Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    phase_code = byte_str(bytes, 1)
    left = digit_at(bytes, 2)
    shown = List.keep_if(List.map([3, 4, 5, 6, 7, 8], |i| digit_at(bytes, i)), |d| d != 0)
    padded_ok = List.all([3, 4, 5, 6, 7, 8], |i| digit_at(bytes, i) <= 6)
    turn_points = number_at(bytes, 9, 5)
    x_score = number_at(bytes, 14, 5)
    o_score = number_at(bytes, 19, 5)
    farkled = byte_str(bytes, 24)
    rng = number_at(bytes, 25, 20)
    seed = number_at(bytes, 45, 20)
    phase = if phase_code == "k" {
        "keep"
    } else if phase_code == "d" {
        "decide"
    } else if phase_code == "o" {
        "over"
    } else if phase_code == "r" {
        "roll"
    } else {
        ""
    }
    count = List.len(shown)
    fifty = turn_points % 50 == 0 and x_score % 50 == 0 and o_score % 50 == 0
    mover = if turn == "X" x_score else o_score
    shape_ok = List.len(bytes) == 65 and (turn == "X" or turn == "O") and phase != "" and left <= 6 and padded_ok and fifty and rng != 0
    farkle_ok = farkled == "-" or farkled == "X" or farkled == "O"
    phase_ok = if phase == "roll" {
        count == 0 and left == 6 and turn_points == 0
    } else if phase == "keep" {
        count >= 1 and count == left and scores_anything(shown)
    } else if phase == "decide" {
        count == left and turn_points > 0
    } else {
        count == 0 and turn_points == 0 and mover >= target
    }
    below = (phase == "over") or (x_score < target and o_score < target)
    if !shape_ok or !farkle_ok or !phase_ok or !below {
        init(0)
    } else {
        winner = if phase == "over" turn else ""
        who = if farkled == "-" "" else farkled
        { seed: seed, rng: rng, dice: shown, left: left, turn_points: turn_points, x_score: x_score, o_score: o_score, turn: turn, phase: phase, winner: winner, farkled: who }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "farkle attempted to encode an invalid or oversized JSON value"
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

## One entry per die rolled; only the count matters.
six_slots : List(U64)
six_slots = [1, 2, 3, 4, 5, 6]

## The fourth, fifth and sixth die of a kind, each doubling the set.
extra_dice : List(U64)
extra_dice = [4, 5, 6]

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => bytes_to_str([b], "")
        Err(_) => ""
    }

die_at : List(U64), U64 -> U64
die_at = |dice, i|
    match List.get(dice, i) {
        Ok(d) => d
        Err(_) => 0
    }

## How many of `dice` show `face`.
face_count : List(U64), U64 -> U64
face_count = |dice, face| List.len(List.keep_if(dice, |d| d == face))

counts_of : List(U64) -> List(U64)
counts_of = |dice| List.map([1, 2, 3, 4, 5, 6], |face| face_count(dice, face))

## Six dice showing every face, or three pairs.
six_dice_special : List(U64) -> Bool
six_dice_special = |dice| {
    counts = counts_of(dice)
    List.len(dice) == 6 and (List.all(counts, |c| c == 1) or List.all(counts, |c| c == 0 or c == 2))
}

## Whether a roll holds anything that scores; if not, it is a farkle.
scores_anything : List(U64) -> Bool
scores_anything = |dice| {
    counts = counts_of(dice)
    face_count(dice, 1) > 0 or face_count(dice, 5) > 0 or !List.all(counts, |c| c < 3) or six_dice_special(dice)
}

## Three or more of a kind: the face times 100 (1,000 for ones), doubled
## for each die past three.
set_score : U64, U64 -> U64
set_score = |face, n| {
    base = if face == 1 1000 else face * 100
    List.fold(List.drop_last(extra_dice, 6 - n), base, |acc, _extra| acc * 2)
}

## The points for setting aside exactly `dice`; 0 when any of them does not
## score.
selection_score : List(U64) -> U64
selection_score = |dice|
    if List.len(dice) == 0 {
        0
    } else if six_dice_special(dice) {
        1500
    } else {
        result = List.fold(
            [1, 2, 3, 4, 5, 6],
            { points: 0, valid: Bool.True },
            |acc, face| {
                n = face_count(dice, face)
                if n >= 3 {
                    { points: acc.points + set_score(face, n), valid: acc.valid }
                } else if face == 1 {
                    { points: acc.points + 100 * n, valid: acc.valid }
                } else if face == 5 {
                    { points: acc.points + 50 * n, valid: acc.valid }
                } else if n > 0 {
                    { points: acc.points, valid: Bool.False }
                } else {
                    acc
                }
            },
        )
        if result.valid result.points else 0
    }

## What an input asks for: "roll", "bank", a keep ("k" and positions), or a
## click turned into one of those.
action_of : Str -> Str
action_of = |ev|
    if ev == "roll" or ev == "ROLL" {
        "roll"
    } else if ev == "bank" or ev == "BANK" {
        "bank"
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => click_action(doc)
            Err(_) => ev
        }
    }

## A primary click: die i of row 0 (four columns per die) keeps that die,
## and the buttons on row 1 roll (columns 0-5) or bank (columns 7-12).
## Only the click-classified primary `release` counts.
click_action : RocJson -> Str
click_action = |doc| {
    is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
    is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
    x = u64_field(doc, "x")
    y = u64_field(doc, "y")
    die = x / 4 + 1
    if !is_click {
        ""
    } else if y == 0 and x <= 23 {
        "k${die.to_str()}"
    } else if y == 1 and x <= 5 {
        "roll"
    } else if y == 1 and x >= 7 and x <= 12 {
        "bank"
    } else {
        ""
    }
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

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

expect init(3).phase == "roll" and init(3).dice == [] and init(3).left == 6

# Scoring sets aside only dice that all score.
expect selection_score([1]) == 100 and selection_score([5]) == 50 and selection_score([1, 5]) == 150
expect selection_score([1, 1, 1]) == 1000 and selection_score([2, 2, 2]) == 200 and selection_score([2, 2, 2, 2]) == 400
expect selection_score([5, 5, 5, 5, 5, 5]) == 4000 and selection_score([3, 3, 3, 3, 3]) == 1200
expect selection_score([1, 2, 3, 4, 5, 6]) == 1500 and selection_score([2, 2, 3, 3, 4, 4]) == 1500
expect selection_score([1, 5, 2]) == 0 and selection_score([2, 2]) == 0 and selection_score([]) == 0
expect scores_anything([2, 3, 4, 6, 6, 2]) == Bool.False and scores_anything([2, 3, 4, 6, 6, 5])
expect scores_anything([2, 2, 3, 3, 4, 4]) and scores_anything([4, 4, 4, 2])

# A roll shows dice from the seed; keeping scoring dice moves to a choice.
expect run(3, ["roll"]).dice  == [4, 1, 4, 2, 6, 3] and run(3, ["roll"]).phase == "keep"
expect view(run(3, ["roll"])) == " 4   1   4   2   6   3  \n[roll] [bank]\nX 0 | O 0\nturn X 0 points 6 dice left\nnext=keep"
expect {
    kept = run(3, ["roll", "k2"])
    kept.dice == [4, 4, 2, 6, 3] and kept.turn_points == 100 and kept.left == 5 and kept.phase == "decide"
}
expect run(3, ["roll", "k1"]) == run(3, ["roll"])
expect run(3, ["roll", "k22"]) == run(3, ["roll"])
expect run(3, ["roll", "k7"]) == run(3, ["roll"])
expect run(3, ["roll", "k"]) == run(3, ["roll"])
expect run(3, ["roll", "bank"]) == run(3, ["roll"])
expect run(3, ["bank"]) == init(3)
expect run(3, ["roll", "roll"]) == run(3, ["roll"])
expect run(3, ["roll", "k2", "bank"]).x_score == 100 and run(3, ["roll", "k2", "bank"]).turn == "O"

# A roll with nothing that scores is a farkle: the turn's points are lost.
expect {
    before = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234"])
    after = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll"])
    before.turn_points == 200 and after.turn_points == 0 and after.farkled == "O" and after.turn != before.turn and after.phase == "roll"
}

# A whole game to 10,000.
whole : Model
whole = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll", "roll", "k12456", "bank", "roll", "k123", "bank", "roll", "k1236", "bank", "roll", "k25", "roll", "k12", "roll", "k2", "bank", "roll", "k3456", "bank", "roll", "k1456", "bank", "roll", "k12456", "bank", "roll", "k45", "roll", "k13", "bank", "roll", "k134", "roll", "k2", "roll", "roll", "k56", "roll", "k1", "roll", "k3", "bank", "roll", "k45", "roll", "k3", "bank", "roll", "k235", "roll", "roll", "k156", "roll", "k2", "bank", "roll", "k123456", "bank", "roll", "k1235", "bank", "roll", "k34", "roll", "k124", "bank", "roll", "k236", "roll", "k1", "roll", "k12", "bank", "roll", "k5", "roll", "k13", "roll", "k2", "bank", "roll", "k135", "bank", "roll", "k235", "roll", "k1", "roll", "roll", "k46", "roll", "k1", "roll", "k2", "bank", "roll", "k126", "bank", "roll", "k125", "roll", "k1", "bank", "roll", "k24", "roll", "k34", "roll", "k12", "bank", "roll", "k234", "roll", "k12", "bank"])

expect whole.winner == "X" and whole.x_score == 10050 and whole.o_score == 8350 and whole.phase == "over"
expect view(whole) == "\n[roll] [bank]\nX 10050 | O 8350\nturn - 0 points 6 dice left\nwinner=X"
expect update(whole, 1, "roll") == whole
expect Str.contains(records(whole), "\"summary\":\"X wins 10050-8350\"")
expect Str.contains(records(whole), "\"outcome\":\"X\"")
expect update(whole, 1, "reset") == init(5)

# Banking past the target wins at once.
expect {
    near = restore("Xd3234000001500990000500-0000000000012345678900000000000000000009")
    won = update(near, 1, "bank")
    near.phase == "decide" and won.winner == "X" and won.x_score == 10050
}

# Snapshots round-trip, and states play could not leave restore a new game.
expect snapshot(run(3, ["roll"])) == "Xk6414263000000000000000-1339394665809848985800000000000000000003"
expect restore(snapshot(init(3))) == init(3)
expect restore(snapshot(run(3, ["roll"]))) == run(3, ["roll"])
expect restore(snapshot(run(3, ["roll", "k2"]))) == run(3, ["roll", "k2"])
expect restore(snapshot(whole)) == whole
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("Xz6414263000000000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xk6714263000000000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xk6414263000100000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xo6000000000000900000000-0000000000000000000500000000000000000005") == init(0)

## Pointer clicks: a die keeps that one die; the buttons roll and bank.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":0,\"y\":1}"

expect update(init(3), 1, click_release("2", "1")) == run(3, ["roll"])
expect update(run(3, ["roll"]), 1, click_release("5", "0")) == run(3, ["roll", "k2"])
expect update(run(3, ["roll", "k2"]), 1, click_release("9", "1")) == run(3, ["roll", "k2", "bank"])
expect update(init(3), 1, press_at) == init(3)
expect update(init(3), 1, click_release("6", "1")) == init(3)

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    checkpoint = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll", "roll", "k12456", "bank", "roll", "k123", "bank", "roll", "k1236", "bank", "roll", "k25", "roll", "k12", "roll", "k2", "bank", "roll", "k3456", "bank", "roll", "k1456", "bank", "roll", "k12456", "bank", "roll", "k45", "roll", "k13", "bank", "roll", "k134", "roll", "k2", "roll", "roll", "k56", "roll", "k1", "roll", "k3", "bank", "roll", "k45"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(["roll", "k3", "bank", "roll", "k235", "roll", "roll", "k156", "roll", "k2", "bank", "roll", "k123456", "bank", "roll", "k1235", "bank", "roll", "k34", "roll", "k124", "bank", "roll", "k236", "roll", "k1", "roll", "k12", "bank", "roll", "k5", "roll", "k13", "roll", "k2", "bank", "roll", "k135", "bank", "roll", "k235", "roll", "k1", "roll", "roll", "k46", "roll", "k1", "roll", "k2", "bank", "roll", "k126", "bank", "roll", "k125", "roll", "k1", "bank", "roll", "k24", "roll", "k34", "roll", "k12", "bank", "roll", "k234", "roll", "k12", "bank"], restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == whole and records(finished) == records(whole)
}
