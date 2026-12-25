import lib.RocJson
import lib.RocText

# Mancala (Kalah) against a CPU rival playing O (press V before the
# first move for two-player hotseat). Reset after a finished game
# starts the next round; the CPU minimax deepens each round (3, 5,
# then 6 plies) and series wins tally in the status line.
#
# The board is fourteen counts: X's six pits (0-5), X's store (6), O's six
# pits (7-12) and O's store (13), with four seeds in every pit at the start.
# The mover sends one of their pits as a digit "1"-"6", counted in sowing
# order, clicks it on the rendered board, or sends "reset". The pit's seeds
# are sown one per pit counter-clockwise, skipping the opponent's store. A
# last seed in the mover's own store earns another turn; a last seed in one
# of the mover's empty pits captures it and the pit opposite, if that pit
# holds seeds. When one side's pits are all empty, each side banks what is
# left on its own side and the bigger store wins.

Model : {
    pits : List(U64),
    turn : Str,
    plays : U64,
    winner : Str,
    mode : Str,
    round : U64,
    wins_x : U64,
    wins_o : U64,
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

start_pits : List(U64)
start_pits = [4, 4, 4, 4, 4, 4, 0, 4, 4, 4, 4, 4, 4, 0]

init : U64 -> Model
init = |_seed| { pits: start_pits, turn: "X", plays: 0, winner: "", mode: "cpu", round: 1, wins_x: 0, wins_o: 0 }

fresh : Model, U64 -> Model
fresh = |m, round| { pits: start_pits, turn: "X", plays: 0, winner: "", mode: m.mode, round: round, wins_x: m.wins_x, wins_o: m.wins_o }


move_board : List(U64), Str, U64 -> { pits : List(U64), turn : Str, winner : Str }
move_board = |pits, turn, index| {
    base = side_base(turn)
    own_store = base + 6
    opp_store = (own_store + 7) % 14
    sown = sow(set_pit(pits, index, 0), index, pit(pits, index), opp_store)
    last = sown.last
    captured = if last >= base and last <= base + 5 and pit(sown.pits, last) == 1 and pit(sown.pits, 12 - last) > 0 {
        gained = 1 + pit(sown.pits, 12 - last)
        emptied = set_pit(set_pit(sown.pits, last, 0), 12 - last, 0)
        set_pit(emptied, own_store, pit(emptied, own_store) + gained)
    } else {
        sown.pits
    }
    if side_total(captured, 0) == 0 or side_total(captured, 7) == 0 {
        x_store = pit(captured, 6) + side_total(captured, 0)
        o_store = pit(captured, 13) + side_total(captured, 7)
        swept = [0, 0, 0, 0, 0, 0, x_store, 0, 0, 0, 0, 0, 0, o_store]
        { pits: swept, turn: "-", winner: final_winner(swept) }
    } else if last == own_store {
        { pits: captured, turn: turn, winner: "" }
    } else {
        { pits: captured, turn: other(turn), winner: "" }
    }
}

apply_move : Model, U64 -> Model
apply_move = |model, index| {
    base = side_base(model.turn)
    if model.winner != "" or index < base or index > base + 5 or pit(model.pits, index) == 0 {
        model
    } else {
        next = move_board(model.pits, model.turn, index)
        {
            ..model, pits: next.pits, turn: next.turn, plays: model.plays + 1, winner: next.winner,
            wins_x: model.wins_x + (if next.winner == "X" { 1 } else { 0 }),
            wins_o: model.wins_o + (if next.winner == "O" { 1 } else { 0 }),
        }
    }
}

eval_o : List(U64), Str -> U64
eval_o = |pits, turn|
    if turn == "-" {
        10000 + pit(pits, 13) * 100 - pit(pits, 6) * 100
    } else {
        10000 + pit(pits, 13) * 10 + side_total(pits, 7) - (pit(pits, 6) * 10 + side_total(pits, 0))
    }

search_value : List(U64), Str, U64 -> U64
search_value = |pits, turn, depth|
    if depth == 0 or turn == "-" {
        eval_o(pits, turn)
    } else {
        base = side_base(turn)
        List.fold([0, 1, 2, 3, 4, 5], if turn == "O" { 0 } else { 999999999 }, |best, k| {
            index = base + k
            if pit(pits, index) == 0 {
                best
            } else {
                next = move_board(pits, turn, index)
                v = search_value(next.pits, next.turn, depth - 1)
                if turn == "O" { if v > best { v } else { best } } else if v < best { v } else { best }
            }
        })
    }

cpu_depth : Model -> U64
cpu_depth = |m| if m.round == 1 { 3 } else if m.round == 2 { 5 } else { 6 }

best_cpu : Model -> U64
best_cpu = |m| {
    picked = List.fold([0, 1, 2, 3, 4, 5], { index: 255, score: 0 }, |best, k| {
        index = 7 + k
        if pit(m.pits, index) == 0 {
            best
        } else {
            next = move_board(m.pits, "O", index)
            v = search_value(next.pits, next.turn, cpu_depth(m) - 1)
            if v > best.score { { index: index, score: v } } else { best }
        }
    })
    picked.index
}

cpu_turn : Model -> Model
cpu_turn = |m|
    if m.mode == "cpu" and m.winner == "" and m.turn == "O" {
        cpu_turn(apply_move(m, best_cpu(m)))
    } else {
        m
    }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        if model.winner != "" { fresh(model, model.round + 1) } else { fresh(model, model.round) }
    } else if (trimmed == "v" or trimmed == "V") and model.plays == 0 {
        { ..model, mode: if model.mode == "cpu" { "duo" } else { "cpu" } }
    } else if model.mode == "cpu" and model.turn != "X" {
        model
    } else {
        cpu_turn(apply_move(model, move_of(model.turn, trimmed)))
    }
}

## O's pits across the top, right to left in sowing order (pit 12 first),
## the two stores, then X's pits along the bottom, left to right, then the
## status line. Each pit is three characters wide, so pit column c covers
## surface cells 3c to 3c + 2 of its row.
view : Model -> Str
view = |model| {
    top = List.fold([12, 11, 10, 9, 8, 7], "", |acc, i| "${acc} ${two_digits(pit(model.pits, i))}")
    bottom = List.fold([0, 1, 2, 3, 4, 5], "", |acc, i| "${acc} ${two_digits(pit(model.pits, i))}")
    stores = "O store ${two_digits(pit(model.pits, 13))}  X store ${two_digits(pit(model.pits, 6))}"
    state = if model.winner == "draw" {
        "draw"
    } else if model.winner != "" {
        "winner=${model.winner}"
    } else {
        "next=${model.turn}"
    }
    hint = if model.winner != "" { " reset=next round" } else if model.plays == 0 { " v=duo/cpu" } else { "" }
    "${top}\n${stores}\n${bottom}\nplays=${model.plays.to_str()} ${state} ${model.mode} round=${model.round.to_str()} wins=${model.wins_x.to_str()}-${model.wins_o.to_str()}${hint}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model| if model.winner != "" model.winner else "in_progress"

result_summary : Model -> Str
result_summary = |model| {
    score = "${pit(model.pits, 6).to_str()}-${pit(model.pits, 13).to_str()}"
    if model.winner == "draw" {
        "Draw at ${score} after ${model.plays.to_str()} moves"
    } else if model.winner != "" {
        "${model.winner} wins ${score} after ${model.plays.to_str()} moves"
    } else {
        "In progress (${model.plays.to_str()} moves, stores ${score})"
    }
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "pits", value: RocJson.Array(List.map(model.pits, |n| RocJson.Number(n.to_str()))) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(pit(model.pits, 6).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("mancala") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## A snapshot is the side to move ("X", "O", or "-" once the game is
## over), the fourteen counts as two digits each, then the move count. The
## winner follows from the stores, so it is not stored.
snapshot : Model -> Str
snapshot = |model| {
    counts = List.fold(model.pits, "", |acc, n| "${acc}${two_digits(n)}")
    mode = if model.mode == "cpu" { "c" } else { "d" }
    "${model.turn}${counts}${model.plays.to_str()}${mode}${(model.round % 10).to_str()}${(model.wins_x % 10).to_str()}${(model.wins_o % 10).to_str()}"
}

## A snapshot is only taken back if play could leave it: fourteen counts
## holding all 48 seeds, and either a side to move whose row and the other
## row both still hold seeds, or "-" with every seed banked. Anything else
## restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    turn = match List.first(bytes) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }
    pits = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], |i| digit_at(bytes, 1 + 2 * i) * 10 + digit_at(bytes, 2 + 2 * i))
    total = List.len(bytes)
    suffix = total >= 34 and (match List.get(bytes, total - 4) { Ok(b) => b == 99 or b == 100 Err(_) => Bool.False })
    plays_text = if suffix {
        RocText.text_of(List.sublist(bytes, { start: 29, len: total - 33 }))
    } else {
        RocText.text_of(List.drop_first(bytes, 29))
    }
    suffix_digit = |back| match List.get(bytes, total - back) { Ok(b) => if b >= 48 and b <= 57 { b.to_u64() - 48 } else { 99 } Err(_) => 99 }
    suffix_ok = !suffix or (suffix_digit(3) >= 1 and suffix_digit(3) <= 9 and suffix_digit(2) <= 9 and suffix_digit(1) <= 9)
    plays = match U64.from_str(plays_text) {
        Ok(n) => n
        Err(_) => 0
    }
    digits_ok = List.len(bytes) > 29 and List.all(pits, |n| n <= 48)
    seeds_ok = seed_total(pits) == 48
    banked = side_total(pits, 0) == 0 and side_total(pits, 7) == 0
    live = side_total(pits, 0) > 0 and side_total(pits, 7) > 0
    turn_ok = if turn == "X" or turn == "O" {
        live
    } else if turn == "-" {
        banked
    } else {
        Bool.False
    }
    plays_ok = match U64.from_str(plays_text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    if !digits_ok or !seeds_ok or !turn_ok or !plays_ok or !suffix_ok {
        init(0)
    } else {
        base = {
            pits: pits, turn: "X", plays: plays, winner: "",
            mode: if suffix and (match List.get(bytes, total - 4) { Ok(b) => b == 99 Err(_) => Bool.False }) { "cpu" } else { "duo" },
            round: if suffix { suffix_digit(3) } else { 1 },
            wins_x: if suffix { suffix_digit(2) } else { 0 },
            wins_o: if suffix { suffix_digit(1) } else { 0 },
        }
        if turn == "-" {
            { ..base, turn: "-", winner: final_winner(pits) }
        } else {
            { ..base, turn: turn, winner: "" }
        }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "mancala attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

pit : List(U64), U64 -> U64
pit = |pits, index|
    match List.get(pits, index) {
        Ok(n) => n
        Err(_) => 0
    }

set_pit : List(U64), U64, U64 -> List(U64)
set_pit = |pits, index, value|
    match List.set(pits, index, value) {
        Ok(updated) => updated
        Err(_) => pits
    }

seed_total : List(U64) -> U64
seed_total = |pits| List.fold(pits, 0, |acc, n| acc + n)

## The seeds left in a row of six pits starting at `base`.
side_total : List(U64), U64 -> U64
side_total = |pits, base| List.fold([0, 1, 2, 3, 4, 5], 0, |acc, k| acc + pit(pits, base + k))

side_base : Str -> U64
side_base = |turn| if turn == "O" 7 else 0

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

## Sow `seeds` one per pit after `pos`, counter-clockwise, never into
## `skip` (the opponent's store). Returns the board and where the last
## seed landed.
sow : List(U64), U64, U64, U64 -> { pits : List(U64), last : U64 }
sow = |pits, pos, seeds, skip|
    if seeds == 0 {
        { pits: pits, last: pos }
    } else {
        next = (pos + 1) % 14
        if next == skip {
            sow(pits, next, seeds, skip)
        } else {
            sow(set_pit(pits, next, pit(pits, next) + 1), next, seeds - 1, skip)
        }
    }

final_winner : List(U64) -> Str
final_winner = |pits| {
    xs = pit(pits, 6)
    os = pit(pits, 13)
    if xs > os {
        "X"
    } else if os > xs {
        "O"
    } else {
        "draw"
    }
}

two_digits : U64 -> Str
two_digits = |n| if n < 10 "0${n.to_str()}" else n.to_str()

## A decimal digit at `index` of `bytes`; 99 when it is not a digit, which
## no valid count can match.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

## The board index an input names for the side to move: a digit "1"-"6"
## counts that side's pits in sowing order, or a click lands on one of its
## pits. 255 means "not a move"; `update` also rejects the other side's pits.
move_of : Str, Str -> U64
move_of = |turn, ev| {
    bytes = Str.to_utf8(ev)
    digit = if List.len(bytes) == 1 digit_at(bytes, 0) else 99
    if digit >= 1 and digit <= 6 {
        side_base(turn) + digit - 1
    } else {
        click_pit(ev)
    }
}

## A primary click on a pit plays it. `view` draws O's pits 12 to 7 on
## surface row 0 and X's pits 0 to 5 on row 2, three cells per pit, so a
## click at (x, y) with x <= 17 names pit x / 3 of that row. Only the
## click-classified primary `release` counts: the press before it, drags,
## long presses, other buttons, and clicks on the store or status lines are
## not moves.
click_pit : Str -> U64
click_pit = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if !is_click or x > 17 {
            255
        } else if y == 0 {
            12 - x / 3
        } else if y == 2 {
            x / 3
        } else {
            255
        }
    }
    Err(_) => 255
}

# --- expects ---------------------------------------------------------------

play : Str -> Model
play = |moves| List.fold(Str.to_utf8(moves), update(init(0), 1, "v"), |m, b| update(m, 1, RocText.text_of([b])))

expect init(0).pits == start_pits
expect view(init(0)) == " 04 04 04 04 04 04\nO store 00  X store 00\n 04 04 04 04 04 04\nplays=0 next=X cpu round=1 wins=0-0 v=duo/cpu"

# Sowing goes one seed per pit; ending in your own store plays again,
# ending anywhere else passes the turn.
expect play("1").pits == [0, 5, 5, 5, 5, 4, 0, 4, 4, 4, 4, 4, 4, 0] and play("1").turn == "O"
expect play("3").pits == [4, 4, 0, 5, 5, 5, 1, 4, 4, 4, 4, 4, 4, 0] and play("3").turn == "X"
expect play("31").pits == [0, 5, 1, 6, 6, 5, 1, 4, 4, 4, 4, 4, 4, 0] and play("31").turn == "O"

# A last seed in your own empty pit takes it and the seeds opposite.
capture : Model
capture = play("651")

expect capture.pits == [0, 6, 5, 5, 5, 0, 7, 0, 5, 5, 4, 0, 5, 1] and capture.turn == "O" and capture.plays == 3
expect view(capture) == " 05 00 04 05 05 00\nO store 01  X store 07\n 00 06 05 05 05 00\nplays=3 next=O duo round=1 wins=0-0"

# Sowing skips the opponent's store.
expect {
    skipped = play("553256")
    skipped.pits == [6, 0, 1, 6, 0, 0, 5, 6, 6, 5, 5, 1, 6, 1] and skipped.turn == "O"
}

# Empty pits, the other side's pits, off-board pits and anything that is
# not a pit are ignored.
expect update(play("1"), 1, "7") == play("1")
expect update(capture, 1, "5") == capture
expect update(init(0), 1, "0") == init(0)
expect update(init(0), 1, "7") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "12") == init(0)
expect update(init(0), 1, "{not json") == init(0)

# When a side runs out, both sides bank what is left and the bigger store
# wins.
x_wins : Model
x_wins = play("441364534551623316314114351662264431")

o_wins : Model
o_wins = play("1125243521446455634114642651123346456")

drawn : Model
drawn = play("6434212553335223411645163135344662635")

expect x_wins.pits == [0, 0, 0, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 22] and x_wins.winner == "X" and x_wins.turn == "-" and x_wins.plays == 36
expect o_wins.pits == [0, 0, 0, 0, 0, 0, 13, 0, 0, 0, 0, 0, 0, 35] and o_wins.winner == "O" and o_wins.plays == 37
expect drawn.winner == "draw" and Str.contains(view(drawn), "\nplays=37 draw duo")
expect update(x_wins, 1, "1") == x_wins
expect update(x_wins, 1, "reset").round == 2 and update(x_wins, 1, "reset").pits == start_pits and update(x_wins, 1, "reset").wins_x == 1
expect update(x_wins, 1, "  reset\n").round == 2

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect snapshot(capture) == "O00060505050007000505040005013d100"
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(capture)) == capture
expect restore(snapshot(x_wins)) == x_wins
expect restore(snapshot(drawn)) == drawn
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X0404040404040004040404040400") == init(0)
expect restore("X04040404040400040404040405000") == init(0)
expect restore("X00000000000026000000000000220") == init(0)
expect restore("-04040404040400040404040404000") == init(0)
expect restore("?04040404040400040404040404000") == init(0)
expect restore("X0404040404040004040404040400x") == init(0)

expect Str.contains(records(x_wins), "\"result_kind\":\"match\"")
expect Str.contains(records(x_wins), "\"outcome\":\"X\"")
expect Str.contains(records(x_wins), "\"summary\":\"X wins 26-22 after 36 moves\"")
expect Str.contains(records(init(0)), "\"pits\":[4,4,4,4,4,4,0,4,4,4,4,4,4,0]")
expect Str.contains(records(play("1")), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release on the mover's pit plays it; the press
## before it, slow releases, the other side's pits and the store line leave
## the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":7,\"y\":2}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":7,\"y\":2}"

expect update(play(""), 1, click_release("7", "2")) == play("3")
expect update(play("1"), 1, click_release("0", "0")) == play("16")
expect update(play("1"), 1, click_release("17", "0")) == play("11")
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("7", "0")) == init(0)
expect update(init(0), 1, click_release("7", "1")) == init(0)
expect update(init(0), 1, click_release("18", "2")) == init(0)

# Resume from a mid-game checkpoint and finish: the result matches the
# game played straight through.
expect {
    checkpoint = play("441364534551623316")
    restored = restore(snapshot(checkpoint))
    finished = List.fold(Str.to_utf8("314114351662264431"), restored, |m, b| update(m, 1, RocText.text_of([b])))
    restored == checkpoint and finished == x_wins and records(finished) == records(x_wins)
}

# Solo CPU: X sows 3 (extra turn) then 1; the CPU answers with pit 6
# into its store and hands the turn back. V switches to hotseat.
expect update(init(0), 1, "v").mode == "duo" and update(update(init(0), 1, "v"), 1, "v") == init(0)
expect {
    solo = List.fold(Str.to_utf8("31"), init(0), |m, b| update(m, 1, RocText.text_of([b])))
    solo.pits == [1, 6, 2, 6, 6, 5, 1, 4, 4, 4, 4, 4, 0, 1] and solo.turn == "X" and solo.plays == 3
    and restore(snapshot(solo)) == solo
}
