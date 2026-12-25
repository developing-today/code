import lib.RocJson
import rng.Rng
import lib.RocText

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
    selected : List(U64),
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
    { seed: seed, rng: rng, dice: [], left: 6, turn_points: 0, x_score: 0, o_score: 0, turn: "X", phase: "roll", winner: "", farkled: "", selected: [] }
}

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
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
        } else if model.phase == "keep" and action == "confirm" {
            keep(model, keep_action(model.selected))
        } else if model.phase == "keep" {
            keep_phase(model, action)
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
            next = Rng.step(acc.rng)
            { rng: next, dice: List.append(acc.dice, 1 + next % 6) }
        },
    )
    if scores_anything(result.dice) {
        { ..model, rng: result.rng, dice: result.dice, left: count, phase: "keep", farkled: "" }
    } else {
        { ..model, rng: result.rng, dice: [], left: 6, turn_points: 0, turn: other(model.turn), phase: "roll", farkled: model.turn }
    }
}

## Set aside the dice at the given positions ("k" then digits 1-6, with spaces
## or commas between them if you like). Every chosen die has to score, or
## nothing happens.
keep : Model, Str -> Model
keep = |model, action| {
    bytes = Str.to_utf8(action)
    digits = List.keep_if(List.drop_first(bytes, 1), |b| b != 32 and b != 44)
    in_range = List.all(digits, |b| b >= 49 and b <= 54)
    # Only digits have a position: subtracting 48 from anything lower overflows.
    positions = if in_range { List.map(digits, |b| b.to_u64() - 48) } else { [] }
    first_is_k = match List.first(bytes) {
        Ok(b) => b == 107
        Err(_) => Bool.False
    }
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
            { ..model, dice: remaining, left: List.len(remaining), turn_points: model.turn_points + points, phase: "decide", selected: [] }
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
    dice = (List.fold(model.dice, { text: "", position: 1 }, |acc, d| {
        marked = if List.len(List.keep_if(model.selected, |p| p == acc.position)) > 0 {
            "[${d.to_str()}] "
        } else {
            " ${d.to_str()}  "
        }
        { text: "${acc.text}${marked}", position: acc.position + 1 }
    })).text
    preview = selection_score(List.map(model.selected, |p| die_at(model.dice, p - 1)))
    turn = if model.winner != "" "-" else model.turn
    next = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.phase == "keep" {
        "next=keep keep_score=${preview.to_str()}"
    } else if model.phase == "decide" {
        "next=roll or bank"
    } else {
        "next=roll"
    }
    note = if model.farkled != "" " (${model.farkled} farkled)" else ""
    "${dice}\n[roll] [bank] [keep]\nX ${model.x_score.to_str()} | O ${model.o_score.to_str()}\nturn ${turn} ${model.turn_points.to_str()} points ${model.left.to_str()} dice left\n${next}${note}"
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
    dice = (List.fold(model.dice, { text: "", position: 1 }, |acc, d| {
        ch = if List.len(List.keep_if(model.selected, |p| p == acc.position)) > 0 {
            match List.get(["a", "b", "c", "d", "e", "f"], d - 1) {
                Ok(s) => s
                Err(_) => "0"
            }
        } else {
            d.to_str()
        }
        { text: "${acc.text}${ch}", position: acc.position + 1 }
    })).text
    padding = RocText.text_of(List.drop_last(twenty_zeros, 14 + List.len(model.dice)))
    farkled = if model.farkled == "" "-" else model.farkled
    "${model.turn}${phase}${model.left.to_str()}${dice}${padding}${RocText.zero_pad(model.turn_points, 5)}${RocText.zero_pad(model.x_score, 5)}${RocText.zero_pad(model.o_score, 5)}${farkled}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}"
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
    shown = List.keep_if(List.map([3, 4, 5, 6, 7, 8], |i| face_at(bytes, i)), |d| d != 0)
    selected = List.keep_if([1, 2, 3, 4, 5, 6], |p| byte_at(bytes, p + 2) >= 97 and byte_at(bytes, p + 2) <= 102)
    padded_ok = List.all([3, 4, 5, 6, 7, 8], |i| {
        b = byte_at(bytes, i)
        (b == 48 or (b >= 49 and b <= 54) or (b >= 97 and b <= 102)) and ((i - 3 < List.len(shown)) == (face_at(bytes, i) != 0))
    })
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
    shape_ok = List.len(bytes) == 65 and (turn == "X" or turn == "O") and phase != "" and left <= 6 and padded_ok and fifty and rng != 0 and (phase == "keep" or List.len(selected) == 0)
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
        { seed: seed, rng: rng, dice: shown, left: left, turn_points: turn_points, x_score: x_score, o_score: o_score, turn: turn, phase: phase, winner: winner, farkled: who, selected: selected }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "farkle attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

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
        Ok(b) => RocText.text_of([b])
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

## The keep action naming exactly the selected positions.
keep_action : List(U64) -> Str
keep_action = |positions| List.fold(positions, "k", |acc, p| "${acc}${p.to_str()}")

## In the keep phase, "t<position>" toggles a die in or out of the
## selection (what a die click sends); anything else is a keep action.
keep_phase : Model, Str -> Model
keep_phase = |model, action| {
    first_is_t = match List.first(Str.to_utf8(action)) {
        Ok(b) => b == 116
        Err(_) => Bool.False
    }
    if first_is_t toggle(model, action) else keep(model, action)
}

toggle : Model, Str -> Model
toggle = |model, action| {
    bytes = Str.to_utf8(action)
    digit = digit_at(bytes, 1)
    if List.len(bytes) != 2 or digit < 1 or digit > List.len(model.dice) {
        model
    } else if List.len(List.keep_if(model.selected, |p| p == digit)) > 0 {
        { ..model, selected: List.keep_if(model.selected, |p| p != digit) }
    } else {
        { ..model, selected: List.append(model.selected, digit) }
    }
}

## A primary click: die i of row 0 (four columns per die) selects that die,
## and the buttons on row 1 roll (columns 0-5) or bank (columns 7-12).
## Only the click-classified primary `release` counts.
click_action : RocJson -> Str
click_action = |doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    x = RocJson.get_number_u64_or(doc, "x", 255)
    y = RocJson.get_number_u64_or(doc, "y", 255)
    die = x / 4 + 1
    if !is_click {
        ""
    } else if y == 0 and x <= 23 {
        "t${die.to_str()}"
    } else if y == 1 and x <= 5 {
        "roll"
    } else if y == 1 and x >= 7 and x <= 12 {
        "bank"
    } else if y == 1 and x >= 14 and x <= 19 {
        "confirm"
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

## The byte at `index` as a number; 0 when absent.
byte_at : List(U8), U64 -> U64
byte_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b.to_u64()
        Err(_) => 0
    }

## A die face in a snapshot slot: a digit, or a letter a-f for a selected
## die showing 1-6; 0 for padding or anything else.
face_at : List(U8), U64 -> U64
face_at = |bytes, index| {
    b = byte_at(bytes, index)
    if b >= 49 and b <= 54 b - 48 else if b >= 97 and b <= 102 b - 96 else 0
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
expect view(run(3, ["roll"])) == " 4   1   4   2   6   3  \n[roll] [bank] [keep]\nX 0 | O 0\nturn X 0 points 6 dice left\nnext=keep keep_score=0"

# Text that is not a list of dice is ignored, whatever bytes it holds.
expect List.all(["X 0", "k 0", "k/", "k!", "k", "k 7", "1 3"], |text| run(3, ["roll", text]) == run(3, ["roll"]))
expect run(5, ["roll", "k 1, 2, 4 5 6"]) == run(5, ["roll", "k12456"]) and run(5, ["roll", "k12456"]).phase == "decide"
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
expect view(whole) == "\n[roll] [bank] [keep]\nX 10050 | O 8350\nturn - 0 points 6 dice left\nwinner=X"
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
expect update(run(3, ["roll"]), 1, click_release("5", "0")).selected == [2] and update(update(run(3, ["roll"]), 1, click_release("5", "0")), 1, click_release("15", "1")) == run(3, ["roll", "k2"])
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

# Clicking dice selects them and [keep] confirms, so a triple (worthless
# one die at a time) is keepable by click; the selection round-trips.
expect {
    triple = restore("Xk6222155000000000000000-0000000000012345678900000000000000000009")
    picked = List.fold(["t1", "t2", "t3"], triple, |m, ev| update(m, 1, ev))
    kept = update(picked, 1, "confirm")
    triple.dice == [2, 2, 2, 1, 5, 5] and selection_score([2]) == 0
        and picked.selected == [1, 2, 3] and restore(snapshot(picked)) == picked
        and Str.contains(view(picked), "[2] [2] [2]") and Str.contains(view(picked), "keep_score=200")
        and kept.turn_points == 200 and kept.left == 3 and kept.phase == "decide" and kept.selected == []
}
expect {
    m = run(3, ["roll", "t2", "t2"])
    m.selected == [] and update(m, 1, "confirm") == m and update(m, 1, "t9") == m
}
