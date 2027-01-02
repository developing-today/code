# Domino Docks
# ABI boundary: pure Roc game logic module (`domino-docks`); defines no host
# FFI exports, ABI shims, or platform bindings. Audited against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
import lib.RocText
import primitives.Cohort


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str, totals : List(U64),
    last_seat : U64, last_gain : U64, last_bonus : U64,
    notice : Str, round : U64, hints : List(U64), owed : List(U64),
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        # The Buttons row only declares controls that work in the
        # current state, with lower-case labels the parser accepts
        # verbatim, so the deck never offers a dead button.
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

axis : List(U64)
axis = [0, 1, 2, 3, 4, 5, 6]

seats : List(U64)
seats = [1, 2, 3, 4]

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 0
}

mark : U64 -> Str
mark = |side|
    if side == 1 { "A" } else if side == 2 { "B" }
    else if side == 3 { "C" } else if side == 4 { "D" } else { (side - 4).to_str() }

# Harbour credit rebalances the first move. Seat A claims first and
# often takes an extra domino, so the later docks start ahead:
# B +2, C +4, D +8 (auto-vs-auto Normal, seeds 0-99: A fell from
# 87 wins to 23, with B 20, C 17, D 10 and 30 draws). Each later
# round adds +1 to every rival credit, capped at +3, so `next`
# escalates instead of replaying the same stakes.
credit_for : U64 -> List(U64)
credit_for = |round| {
    bonus = if round == 0 { 0 } else if round > 4 { 3 } else { round - 1 }
    [0, 2 + bonus, 4 + bonus, 8 + bonus]
}

start_match : U64, U64, U64, U64, List(U64), List(U64) -> Model
start_match = |seed, humans, difficulty, round, hints, owed| {
    board: opening(seed % 100), choices: legal(opening(seed % 100)), turns: [],
    totals: credit_for(round),
    cursor: 0, seat: 1, humans: humans, difficulty: difficulty,
    seed: seed % 100, outcome: "in_progress",
    last_seat: 0, last_gain: 0, last_bonus: 0,
    notice: "", round: round, hints: hints, owed: owed,
}

init : U64 -> Model
init = |seed| start_match(seed, 1, 2, 1, [0, 0, 0, 0], [0, 0, 0, 0])

# Values 1..4 identify claimed cargo owners. Values 5..8 are the
# four unclaimed colors, printed as their face values 1..4.
opening : U64 -> List(U64)
opening = |seed| {
    labels = [
        1,1,2,3,4,4,2,
        3,4,1,1,2,2,3,
        2,3,4,4,1,3,4,
        4,2,2,3,3,1,4,
        1,2,4,2,1,1,3,
        2,2,1,3,4,2,2,
        3,1,1,2,3,4,1,
    ]
    List.map_with_index(labels, |_value, i| {
        j = (i + seed * 13) % 49
        5 + (at(labels, j) + 3 + seed / 7) % 4
    })
}

# Enumerate right and down pairs only. Thus the two orientations
# are unique and no domino spans a row break.
source : U64 -> U64
source = |move| move / 2

destination : U64 -> U64
destination = |move| if move % 2 == 0 { source(move) + 1 } else { source(move) + 7 }

legal : List(U64) -> List(U64)
legal = |board| {
    positions = List.map_with_index(board, |_tile, i| i)
    List.fold(positions, [], |moves, i| {
        if at(board, i) <= 4 { moves }
        else {
            across = if i % 7 < 6 and at(board, i + 1) > 4 {
                List.append(moves, i * 2)
            } else { moves }
            if i < 42 and at(board, i + 7) > 4 { List.append(across, i * 2 + 1) }
            else { across }
        }
    })
}

reward : List(U64), U64 -> U64
reward = |board, move| {
    first = at(board, source(move))
    second = at(board, destination(move))
    bonus = if first == second { 4 } else { 0 }
    first + second + bonus - 8
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move|
    List.map_with_index(board, |cell, i|
        if i == source(move) or i == destination(move) { side } else { cell })

# Net points for comparisons: gross cargo plus harbour credit,
# minus hint debt. Debt is capped (3 hints x 2 per seat), so the
# +10 offset keeps every comparison safely inside U64.
points : Model, U64 -> U64
points = |m, side| at(m.totals, side - 1) + 10 - at(m.owed, side - 1)

score_text : Model, U64 -> Str
score_text = |m, side|
    if at(m.totals, side - 1) >= at(m.owed, side - 1) {
        (at(m.totals, side - 1) - at(m.owed, side - 1)).to_str()
    } else {
        "-${(at(m.owed, side - 1) - at(m.totals, side - 1)).to_str()}"
    }

winner : Model -> Str
winner = |m| {
    high = List.fold(seats, 0, |best, side| if points(m, side) > best { points(m, side) } else { best })
    top = List.keep_if(seats, |side| points(m, side) == high)
    if List.len(top) == 1 { "p${at(top, 0).to_str()}" } else { "draw" }
}

finish_turn : Model, U64 -> Model
finish_turn = |m, _move| {
    remaining = legal(m.board)
    if List.len(remaining) == 0 { { ..m, outcome: winner(m) } }
    else { { ..m, seat: m.seat % 4 + 1, choices: remaining } }
}

# Normal takes the highest immediate return. Hard also subtracts
# the value of the best remaining domino available to the next seat.
rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    gain = reward(board, move)
    if level == 2 { gain }
    else {
        next = apply_move(board, side, move)
        reply = List.fold(legal(next), 0, |best, choice| {
            value = reward(next, choice)
            if value > best { value } else { best }
        })
        12 + gain * 2 - reply
    }
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# onto a claimed square or award points twice for one dock.
commit : Model, U64 -> Model
commit = |m, i|
    if !playing(m) or i >= List.len(m.choices) {
        m
    } else {
        move = at(m.choices, i)
        board = apply_move(m.board, m.seat, move)
        gain = reward(m.board, move)
        bonus = if at(m.board, source(move)) == at(m.board, destination(move)) { 4 } else { 0 }
        totals = List.map_with_index(m.totals, |n, pos| if pos + 1 == m.seat { n + gain } else { n })
        turns = List.append(m.turns, i)
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [], totals: totals, last_seat: m.seat, last_gain: gain, last_bonus: bonus, notice: "" }
        finish_turn(landed, move)
    }

# Rotate the starting candidate to break ties reproducibly. Easy
# takes that candidate outright. Other levels score every legal move.
auto_play : Model -> Model
auto_play = |m| {
    count = List.len(m.choices)
    start = (m.seed + List.len(m.turns) * 13 + m.seat * 7) % count
    if m.difficulty == 1 {
        commit(m, start)
    } else {
        order = List.map_with_index(m.choices, |_move, i| (start + i) % count)
        best = List.fold(order, { index: start, rating: 0 }, |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), m.difficulty)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        })
        commit(m, best.index)
    }
}

# Commands canonicalise before dispatch: ASCII case folds, one pair
# of brackets and surrounding spaces are stripped, and word/button
# aliases map to one token each. The button deck, text box and
# terminal therefore drive identical moves. Anything with an inner
# space is more than one command and is rejected, never half-run.
byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(v) => v
    Err(_) => 0
}

trim_spaces : List(U8) -> List(U8)
trim_spaces = |bytes|
    if List.len(bytes) > 0 and byte_at(bytes, 0) == 32 {
        trim_spaces(List.sublist(bytes, { start: 1, len: List.len(bytes) - 1 }))
    } else if List.len(bytes) > 0 and byte_at(bytes, List.len(bytes) - 1) == 32 {
        trim_spaces(List.sublist(bytes, { start: 0, len: List.len(bytes) - 1 }))
    } else {
        bytes
    }

normalize : Str -> Str
normalize = |key| {
    lowered = List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    trimmed = trim_spaces(lowered)
    bare = if List.len(trimmed) >= 2 and byte_at(trimmed, 0) == 91 and byte_at(trimmed, List.len(trimmed) - 1) == 93 {
        trim_spaces(List.sublist(trimmed, { start: 1, len: List.len(trimmed) - 2 }))
    } else {
        trimmed
    }
    text = match Str.from_utf8(bare) {
        Ok(t) => t
        Err(_) => "?"
    }
    if Str.contains(text, " ") or Str.contains(text, "\t") { "multi" }
    else if text == "left" or text == "a" or text == "arrowleft" { "left" }
    else if text == "right" or text == "d" or text == "arrowright" { "right" }
    else if text == "up" or text == "w" or text == "arrowup" { "up" }
    else if text == "down" or text == "s" or text == "arrowdown" { "down" }
    else if text == "play" or text == "x" or text == "enter" or text == "space" { "play" }
    else if text == "auto" or text == "b" { "auto" }
    else if text == "cpu" or text == "c" or text == "computer" { "cpu" }
    else if text == "humans" or text == "u" or text == "players" { "humans" }
    else if text == "level" or text == "v" or text == "difficulty" { "level" }
    else if text == "hint" or text == "h" { "hint" }
    else if text == "next" or text == "n" { "next" }
    else if text == "reset" or text == "restart" { "reset" }
    else { text }
}

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, key| if key == "" { m } else { step(m, pid, normalize(key)) }

# A rejected command changes nothing but the notice: loud, never a
# silent no-op, and the raw input is never echoed into the view.
reject : Model, Str -> Model
reject = |m, msg| { ..m, notice: msg }

step : Model, U64, Str -> Model
step = |m, pid, key|
    if pid == 0 { m }
    else if key == "multi" {
        reject(m, "One command at a time - nothing was played.")
    }
    else if key == "reset" {
        # A fresh dock every reset (seed advances), so a known layout
        # cannot be farmed. Seats, level, round, spent hints and
        # hint debt all survive; only a finished match settles them.
        fresh = start_match(m.seed + 1, m.humans, m.difficulty, m.round, m.hints, m.owed)
        { ..fresh, notice: "Reset: new dock; seats, level and hint debt kept." }
    }
    else if key == "next" {
        if playing(m) {
            reject(m, "Next opens only after the match ends.")
        } else {
            round = if m.round >= 99 { 99 } else { m.round + 1 }
            fresh = start_match(m.seed + 1, m.humans, m.difficulty, round, [0, 0, 0, 0], [0, 0, 0, 0])
            { ..fresh, notice: "Round ${round.to_str()}: rival harbour credit rises, hints refill." }
        }
    }
    else if !playing(m) {
        reject(m, "Match over - use next for a harder round or reset for a new dock.")
    }
    else if key == "humans" {
        if List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1, notice: "" } }
        else { reject(m, "Humans can only change before the first move.") }
    }
    else if key == "level" {
        if List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1, notice: "" } }
        else { reject(m, "Level can only change before the first move.") }
    }
    else if cpu(m) {
        if key == "cpu" or key == "auto" { auto_play(m) }
        else { reject(m, "CPU ${mark(m.seat)} to play - cpu advances it.") }
    }
    else if key == "cpu" or key == "auto" {
        reject(m, "${mark(m.seat)} is a human seat - auto only moves CPU seats.")
    }
    else if key == "hint" {
        if at(m.hints, m.seat - 1) >= 3 {
            reject(m, "No hints left for ${mark(m.seat)} this round (max 3, debt kept).")
        } else {
            best = List.fold(List.map_with_index(m.choices, |_move, i| i), 0, |acc, i|
                if reward(m.board, at(m.choices, i)) > reward(m.board, at(m.choices, acc)) { i } else { acc })
            hints = List.map_with_index(m.hints, |n, pos| if pos + 1 == m.seat { n + 1 } else { n })
            owed = List.map_with_index(m.owed, |n, pos| if pos + 1 == m.seat { n + 2 } else { n })
            { ..m, cursor: best, hints: hints, owed: owed, notice: "" }
        }
    }
    else if key == "play" { commit(m, m.cursor) }
    else if key == "up" { { ..m, cursor: (m.cursor + List.len(m.choices) * 8 - 8) % List.len(m.choices), notice: "" } }
    else if key == "down" { { ..m, cursor: (m.cursor + 8) % List.len(m.choices), notice: "" } }
    else if key == "left" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices), notice: "" } }
    else if key == "right" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices), notice: "" } }
    else {
        reject(m, "Unknown command - use a Buttons label below.")
    }

status : Model -> Str
status = |m|
    if cpu(m) { "CPU ${mark(m.seat)} to play" }
    else if playing(m) { "${mark(m.seat)} to play" }
    else if m.outcome == "draw" { "Draw" }
    else if m.outcome == "p1" { "A wins" }
    else if m.outcome == "p2" { "B wins" }
    else if m.outcome == "p3" { "C wins" }
    else { "D wins" }

# Best pair the next seat could take if the selected domino is played.
reply_reward : Model -> U64
reply_reward = |m|
    if !playing(m) { 0 }
    else {
        next_board = apply_move(m.board, m.seat, at(m.choices, m.cursor))
        List.fold(legal(next_board), 0, |best, choice| {
            value = reward(next_board, choice)
            if value > best { value } else { best }
        })
    }

# The dock empties as dominoes land, so the phase names the squeeze:
# fewer crates, fewer pairs, and every rich pair left is contested.
phase : Model -> Str
phase = |m| {
    crates = List.len(List.keep_if(m.board, |cell| cell > 4))
    if !playing(m) { "Match over" }
    else if crates > 32 { "Opening" }
    else if crates > 20 { "Mid-dock" }
    else if crates > 10 { "Closing dock" }
    else { "Endgame" }
}

leader_text : Model -> Str
leader_text = |m|
    if List.len(m.turns) == 0 {
        credit = credit_for(m.round)
        "Harbour credit B+${at(credit, 1).to_str()} C+${at(credit, 2).to_str()} D+${at(credit, 3).to_str()} for the later docks"
    } else {
        high = List.fold(seats, 0, |best, side| if points(m, side) > best { points(m, side) } else { best })
        top = List.keep_if(seats, |side| points(m, side) == high)
        names = List.fold(top, "", |t, side| if t == "" { mark(side) } else { "${t}/${mark(side)}" })
        if List.len(top) == 1 { "Leader ${names} ${score_text(m, at(top, 0))}" }
        else { "Tied lead ${names} ${score_text(m, at(top, 0))}" }
    }

final_text : Model -> Str
final_text = |m|
    if playing(m) { "" }
    else if m.outcome == "draw" { "DRAW - shared richest dock" }
    else if m.humans == 1 and m.outcome == "p1" { "YOU WIN - richest dock" }
    else if m.humans == 1 { "YOU LOSE - ${status(m)}" }
    else { "${status(m)} - richest dock" }

# Dock A's grade: margin first, thrift second. S needs a rout with
# at most one hint; a shared lead still earns a B.
grade : Model -> Str
grade = |m|
    if playing(m) { "" }
    else {
        rival = List.fold([2, 3, 4], 0, |best, side| if points(m, side) > best { points(m, side) } else { best })
        mine = points(m, 1)
        if m.outcome == "p1" and mine >= rival + 8 and at(m.hints, 0) <= 1 { "S" }
        else if m.outcome == "p1" and mine >= rival + 4 { "A" }
        else if m.outcome == "p1" or m.outcome == "draw" { "B" }
        else if rival <= mine + 3 { "C" }
        else if rival <= mine + 8 { "D" }
        else { "F" }
    }

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    crates = List.len(List.keep_if(m.board, |cell| cell > 4))
    setup = "Round ${m.round.to_str()}  ${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}  ${phase(m)}  ${List.len(m.choices).to_str()} pairs  ${crates.to_str()} crates"
    move = at(m.choices, m.cursor)
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |t, col| {
            i = row * 7 + col
            symbol = mark(at(m.board, i))
            if playing(m) and destination(move) == i { "${t}[${symbol}]" }
            else if playing(m) and source(move) == i { "${t}[${symbol}]" }
            else { "${t} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |t, side| "${t}${mark(side)} ${score_text(m, side)}  ")
    last = if m.last_seat == 0 { "No moves yet" }
        else if m.last_bonus > 0 { "Last: ${mark(m.last_seat)} took +${m.last_gain.to_str()} (match +4)" }
        else { "Last: ${mark(m.last_seat)} took +${m.last_gain.to_str()}" }
    hints_left = 3 - at(m.hints, m.seat - 1)
    help = if !playing(m) { "next: harder round, hints refill   reset: new dock, same round, debt kept" }
        else if cpu(m) { "cpu advances the computer   reset: new dock, debt kept" }
        else if List.len(m.turns) == 0 { "left/right choose   up/down skip 8   play   hint costs 2 (max 3)   humans/level before move 1" }
        else { "left/right choose   up/down skip 8   play   hint costs 2 (max 3 per seat)" }
    buttons = if !playing(m) { "Buttons: [next] [reset]" }
        else if cpu(m) { "Buttons: [cpu] [reset]" }
        else if List.len(m.turns) == 0 and hints_left > 0 { "Buttons: [left] [right] [up] [down] [play] [hint] [humans] [level] [reset]" }
        else if List.len(m.turns) == 0 { "Buttons: [left] [right] [up] [down] [play] [humans] [level] [reset]" }
        else if hints_left > 0 { "Buttons: [left] [right] [up] [down] [play] [hint] [reset]" }
        else { "Buttons: [left] [right] [up] [down] [play] [reset]" }
    price = if playing(m) and cpu(m) { "CPU ${mark(m.seat)} is eyeing the dock   Hints left for ${mark(m.seat)}: ${hints_left.to_str()}" }
        else if playing(m) { "Cargo +${reward(m.board, move).to_str()} selected   Hints left for ${mark(m.seat)}: ${hints_left.to_str()} (hint costs 2)" }
        else { "No pairs left   ${final_text(m)}   Grade: ${grade(m)}" }
    # Danger is qualitative: the board is face-up, but the view does
    # not do the reply arithmetic for the player.
    danger = if !playing(m) { "DANGER: none - the dock is settled.\n" }
        else if cpu(m) { "DANGER: CPU ${mark(m.seat)} claims next; cpu advances it.\n" }
        else if reply_reward(m) >= 10 { "DANGER: playing this leaves ${mark(m.seat % 4 + 1)} a rich pair (10+).\n" }
        else { "DANGER: no rich reply (under 10) for ${mark(m.seat % 4 + 1)} if you play this.\n" }
    notice = if m.notice == "" { "" } else { "NOTICE: ${m.notice}\n" }
    "DOMINO DOCKS   ${status(m)}\n${setup}${grid}\n${scores}\nGOAL: finish richest of four docks. Equal cargo pays +4; later docks start with harbour credit.\n${leader_text(m)}   ${last}\n${price}\n${danger}${notice}${help}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    pts = List.fold(seats, "", |t, side| "${t}\"p${side.to_str()}\":${score_text(m, side)},")
    summary = "Domino Docks / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"domino-docks\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score_text(m, 1)},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${pts}\"score\":${score_text(m, 1)},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"round\":${m.round.to_str()},\"grade\":\"${grade(m)}\",\"hints\":${at(m.hints, 0).to_str()},\"owed\":${at(m.owed, 0).to_str()},\"app_result\":${result}}"
}

# Snapshots keep the legacy D1 body (seed, humans, difficulty,
# cursor, then each turn's legal-move index) byte-identical while a
# match is in round 1 with no hints spent. Round, hint counts and
# hint debt ride in an additive checksummed suffix:
# -R<round>H<hints x4>O<owed x4>K<check>, each field two digits.
# Restore replays the turns through commit, so only reachable
# positions validate, and the canonical re-snapshot must match the
# input exactly - forged fields, checksums or turn indices fail.
snapshot : Model -> Str
snapshot = |m| {
    header = "D1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
    body = List.fold(m.turns, header, |t, n| "${t}${RocText.zero_pad(n, 2)}")
    if m.round == 1 and List.all(m.hints, |n| n == 0) and List.all(m.owed, |n| n == 0) {
        body
    } else {
        turn_sum = List.fold(List.map_with_index(m.turns, |n, i| n * (i + 3)), 0, |a, n| a + n)
        check = (m.seed * 31 + m.humans * 17 + m.difficulty * 13 + m.cursor * 7 + m.round * 11
            + at(m.hints, 0) * 3 + at(m.hints, 1) * 5 + at(m.hints, 2) * 7 + at(m.hints, 3) * 11
            + at(m.owed, 0) * 13 + at(m.owed, 1) * 17 + at(m.owed, 2) * 19 + at(m.owed, 3) * 23
            + turn_sum) % 97
        hints = List.fold(m.hints, "", |t, n| "${t}${RocText.zero_pad(n, 2)}")
        owed = List.fold(m.owed, "", |t, n| "${t}${RocText.zero_pad(n, 2)}")
        "${body}-R${RocText.zero_pad(m.round, 2)}H${hints}O${owed}K${RocText.zero_pad(check, 2)}"
    }
}

number : List(U8), U64 -> U64
number = |bytes, i| match Str.from_utf8(List.sublist(bytes, { start: i, len: 2 })) {
    Err(_) => 99
    Ok(t) => match U64.from_str(t) {
        Ok(n) => n
        Err(_) => 99
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    # Legacy bodies are even-length; a suffix adds exactly 25 chars.
    base_size = if size % 2 == 0 { size } else if size >= 35 { size - 25 } else { 0 }
    if base_size < 10 or base_size > 58 or base_size % 2 != 0 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        cursor = number(bytes, 8)
        round = if size == base_size { 1 } else { number(bytes, base_size + 2) }
        hints = if size == base_size { [0, 0, 0, 0] }
            else { [number(bytes, base_size + 5), number(bytes, base_size + 7), number(bytes, base_size + 9), number(bytes, base_size + 11)] }
        owed = if size == base_size { [0, 0, 0, 0] }
            else { [number(bytes, base_size + 14), number(bytes, base_size + 16), number(bytes, base_size + 18), number(bytes, base_size + 20)] }
        fresh = start_match(number(bytes, 2), humans, difficulty, round, hints, owed)
        actions = List.map_with_index(List.repeat("", (base_size - 10) / 2), |_slot, i| number(bytes, 10 + i * 2))
        replay = List.fold(actions, fresh, commit)
        candidate = { ..replay, cursor: cursor }
        invalid = if cpu(replay) or !playing(replay) { cursor != 0 } else { cursor >= List.len(replay.choices) }
        forged = round < 1 or round > 99
            or List.any(hints, |n| n > 3)
            or List.any(List.map_with_index(owed, |n, i| n == at(hints, i) * 2), |ok| !ok)
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or invalid or forged or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

# The 7x7 square lattice has 42 horizontal and 42 vertical pairs.
# Harbour credit starts the later docks ahead (see credit_for).
expect {
    m = init(0)
    List.len(m.choices) == 84 and mark(at(m.board, 4)) == "4"
    and m.totals == [0, 2, 4, 8] and m.round == 1
    and List.all(m.choices, |move| {
        i = source(move)
        j = destination(move)
        j < 49 and (j == i + 7 or (j == i + 1 and j / 7 == i / 7))
    })
    and reward(m.board, 0) == 6 and reward(m.board, 1) == 4
    and reward(m.board, 8) == 12 and rate(m.board, 1, 8, 2) == 12
    and rate(m.board, 1, 8, 3) == 24
    and update(m, 1, "w").cursor == 76 and update(update(m, 1, "s"), 1, "w") == m
    and Str.contains(view(m), "[1][1]") and Str.contains(view(m), "Cargo +6")
    and Str.contains(view(m), "GOAL:") and Str.contains(view(m), "DANGER:")
    and Str.contains(view(m), "Harbour credit B+2 C+4 D+8")
    and Str.contains(view(m), "Buttons: [left] [right] [up] [down] [play] [hint] [humans] [level] [reset]")
}

# Greedy reading-order tiling leaves just the southeast corner.
# Totals include harbour credit; the snapshot stays legacy-shaped.
expect {
    m = init(0)
    hot = { ..m, humans: 4 }
    last = List.fold(List.repeat(0, 24), hot, commit)
    List.len(last.turns) == 24 and last.outcome == "p3"
    and last.totals == [42, 30, 50, 41] and at(last.board, 48) == 5
    and List.len(legal(last.board)) == 0 and restore(snapshot(last)) == last
    and Str.starts_with(snapshot(last), "D100040200")
}

# Empty neighbors across the row wrap are not a domino. A tie for
# first is a draw, and hint debt counts against the tied dock.
expect {
    m = init(0)
    board = List.map_with_index(m.board, |n, i| if i == 6 or i == 7 { n } else { 2 })
    List.len(legal(board)) == 0 and winner({ ..m, totals: [10, 20, 20, 1] }) == "draw"
    and winner({ ..m, totals: [22, 20, 0, 0], owed: [2, 0, 0, 0] }) == "draw"
    and List.all([0, 1, 49, 99], |seed| {
        fresh = init(seed)
        List.all(fresh.choices, |move| {
            moved = apply_move(fresh.board, 4, move)
            List.len(List.keep_if(moved, |n| n == 4)) == 2
        })
    })
}

# Model oracle: the cursor stays in the legal list. A CPU and a human
# cannot act for one another, auto never plays a human seat, and
# every invalid command is a loud NOTICE with no state change.
expect {
    start = init(102)
    prev = update(start, 1, "a")
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    bad = update(start, 1, "?")
    prev.cursor + 1 == List.len(start.choices) and update(prev, 1, "d") == start
    and restore(snapshot(prev)) == prev
    and update(start, 0, "x") == start
    and bad.turns == start.turns and bad.cursor == start.cursor
    and Str.contains(view(bad), "NOTICE: Unknown command")
    and List.len(update(a, 1, "play").turns) == 1
    and Str.contains(update(a, 1, "humans").notice, "before the first move")
    and Str.contains(update(a, 1, "level").notice, "before the first move")
    and List.len(update(start, 1, "cpu").turns) == 0
    and Str.contains(update(start, 1, "auto").notice, "human seat")
    and Str.contains(update(start, 1, "play play").notice, "One command at a time")
    and Str.contains(update(start, 1, "next").notice, "after the match ends")
    and List.len(update(a, 1, "auto").turns) == 2
    and cpu(a) and Str.contains(records(a), "\"cpu\":true") and List.len(b.turns) == 2
    and restore(snapshot(b)) == b and commit(start, 99) == start
    and layout(start, 320, 240) == view(start) and Str.starts_with(wants(start), "{")
}

expect {
    m = init(0)
    four = update(update(update(m, 1, "u"), 1, "u"), 1, "u")
    hard = update(four, 1, "v")
    easy = update(hard, 1, "v")
    four.humans == 4 and hard.difficulty == 3 and easy.difficulty == 1
    and update(four, 1, "u") == m and update(easy, 1, "v") == four
    and !cpu(update(four, 1, "x")) and restore(snapshot(hard)) == hard
    and List.len(update(easy, 1, "auto").turns) == 0
    and List.len(update(easy, 1, "play").turns) == 1
}

# Restore rejects junk, out-of-range fields and forged suffixes
# (bad checksum, hint count over the cap, debt not twice the hints,
# a non-canonical suffix on a plain round-1 match).
expect {
    base = init(0)
    fresh = init(1)
    hinted = update(base, 1, "hint")
    restore("junk") == base and restore("D101040299") == base
    and restore("D101010400") == base and restore("D101050200") == base
    and restore("D101000200") == base and restore("D101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
    and snapshot(hinted) == "D100010208-R01H01000000O02000000K42"
    and restore(snapshot(hinted)) == hinted
    and restore("D100010208-R01H01000000O02000000K43") == base
    and restore("D100010208-R01H04000000O02000000K42") == base
    and restore("D100010208-R01H01000000O04000000K42") == base
    and restore("D100010200-R01H00000000O00000000K54") == base
}

# A whole match by button labels; finished boards reject play, reset
# opens a new dock in the same round, next escalates the credit.
expect {
    start = init(6)
    last = List.fold(List.repeat("", 24), start, |m, _| if !playing(m) { m } else if cpu(m) { update(m, 1, "cpu") } else { update(m, 1, "play") })
    reset = update(last, 1, "reset")
    next = update(last, 1, "next")
    !playing(last) and !cpu(last) and last.outcome == "p2"
    and last.totals == [26, 50, 46, 46] and List.len(last.turns) == 23
    and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and List.len(update(last, 1, "play").turns) == 23
    and Str.contains(update(last, 1, "play").notice, "Match over")
    and reset.seed == 7 and reset.round == 1 and reset.totals == [0, 2, 4, 8]
    and next.seed == 7 and next.round == 2 and next.totals == [0, 3, 5, 9]
    and Str.contains(view(last), "Grade: F") and Str.contains(records(last), last.outcome)
}

# Word/button aliases, hint jumps to the richest pair at a price,
# next match escalates.
expect update(init(0), 1, "right") == update(init(0), 1, "d")
    and reward(init(0).board, at(init(0).choices, update(init(0), 1, "hint").cursor)) == 12
    and at(update(init(0), 1, "hint").hints, 0) == 1
    and at(update(init(0), 1, "hint").owed, 0) == 2
    and score_text(update(init(0), 1, "hint"), 1) == "-2"
    and Str.contains(view(init(0)), "[play] [hint]")
    and update({ ..init(0), outcome: "p1", humans: 3 }, 1, "next").seed == 1
    and update({ ..init(0), outcome: "p1", humans: 3 }, 1, "next").humans == 3
    and update({ ..init(0), outcome: "p1", humans: 3 }, 1, "next").totals == [0, 3, 5, 9]

# Every declared button label, capital WASD letter, mixed-case word
# and bracketed label drives the same move as its lower-case form,
# in the text box and the terminal alike.
expect {
    m = init(0)
    done = { ..m, outcome: "p1" }
    update(m, 1, "Right") == update(m, 1, "d") and update(m, 1, "D") == update(m, 1, "d")
    and update(m, 1, "ArrowRight") == update(m, 1, "d")
    and update(m, 1, "Left") == update(m, 1, "a") and update(m, 1, "A") == update(m, 1, "a")
    and update(m, 1, "Up") == update(m, 1, "w") and update(m, 1, "W") == update(m, 1, "w")
    and update(m, 1, "Down") == update(m, 1, "s") and update(m, 1, "S") == update(m, 1, "s")
    and update(m, 1, "Hint") == update(m, 1, "h") and update(m, 1, "H") == update(m, 1, "h")
    and update(m, 1, "Play") == update(m, 1, "x") and update(m, 1, "PLAY") == update(m, 1, "x")
    and update(m, 1, "pLaY") == update(m, 1, "play") and update(m, 1, "[play]") == update(m, 1, "play")
    and update(m, 1, " play ") == update(m, 1, "play")
    and update(m, 1, "Auto") == update(m, 1, "b") and update(m, 1, "Cpu") == update(m, 1, "c")
    and update(m, 1, "Humans") == update(m, 1, "u") and update(m, 1, "Level") == update(m, 1, "v")
    and update(done, 1, "Next") == update(done, 1, "n")
    and update(m, 1, "Reset") == update(m, 1, "reset") and update(m, 1, "RESET") == update(m, 1, "reset")
    and update(m, 1, "[reset]") == update(m, 1, "reset")
}

# The view names the goal, phase, pairs left and the danger of the
# selection without pricing the richest pair, and only declares
# buttons that work in the current state.
expect {
    m = init(0)
    taken = update(update(m, 1, "hint"), 1, "play")
    Str.contains(view(m), "GOAL: finish richest")
    and Str.contains(view(m), "Opening") and Str.contains(view(m), "84 pairs")
    and Str.contains(view(m), "DANGER: playing this leaves B a rich pair")
    and !Str.contains(view(m), "Best pair")
    and Str.contains(view(m), "[humans] [level] [reset]")
    and taken.last_seat == 1 and taken.last_gain == 12 and taken.last_bonus == 4
    and cpu(taken) and Str.contains(view(taken), "Last: A took +12 (match +4)")
    and Str.contains(view(taken), "Leader A 10")
    and Str.contains(view(taken), "Buttons: [cpu] [reset]")
    and !Str.contains(view(taken), "[play]")
    and List.len(update(taken, 1, "auto").turns) == 2
    and Str.contains(records(taken), "\"owed\":2")
    and restore(snapshot(taken)) == taken
}

# Reset keeps seats, level and round but opens a new dock; legacy
# D1 snapshots still restore to the same board and turns (totals now
# include harbour credit), byte-identical while round 1 is hint-free.
expect {
    configured = update(update(init(0), 1, "humans"), 1, "level")
    played = update(configured, 1, "play")
    reset = update(played, 1, "reset")
    configured.humans == 2 and configured.difficulty == 3
    and reset.humans == 2 and reset.difficulty == 3
    and reset.seed == 1 and reset.round == 1 and List.len(reset.turns) == 0
    and reset.totals == [0, 2, 4, 8]
    and snapshot(init(0)) == "D100010200"
    and restore("D100010200") == init(0)
    and restore("D10001020000") == update(init(0), 1, "play")
    and restore("D10001020000").last_gain == 6
    and restore("D100040200000000000000000000000000000000000000000000000000").outcome == "p3"
    and restore("D100040200000000000000000000000000000000000000000000000000").totals == [42, 30, 50, 41]
}

# Play to a win: three paid hints then first-pair play beats the
# Easy CPUs; next starts round 2 with raised rival credit.
expect {
    start = update(update(init(0), 1, "level"), 1, "level")
    last = List.fold(List.repeat("", 24), start, |m, _| if !playing(m) { m } else if cpu(m) { update(m, 1, "cpu") } else if at(m.hints, 0) < 3 { update(update(m, 1, "hint"), 1, "play") } else { update(m, 1, "play") })
    next = update(last, 1, "next")
    start.difficulty == 1
    and last.outcome == "p1" and last.totals == [48, 37, 34, 30]
    and score_text(last, 1) == "42" and List.len(last.turns) == 23 and !playing(last)
    and Str.contains(view(last), "YOU WIN") and Str.contains(view(last), "Grade: A")
    and Str.contains(view(last), "Buttons: [next] [reset]")
    and !Str.contains(view(last), "[play]")
    and restore(snapshot(last)) == last
    and playing(next) and next.seed == 1 and next.round == 2
    and next.humans == 1 and next.difficulty == 1 and next.totals == [0, 3, 5, 9]
    and next.hints == [0, 0, 0, 0] and next.owed == [0, 0, 0, 0]
    and List.len(next.turns) == 0
}

# Play to a loss: always playing the first pair against the Normal
# CPUs loses; reset opens a new dock at the same stakes.
expect {
    last = List.fold(List.repeat("", 24), init(0), |m, _| if !playing(m) { m } else if cpu(m) { update(m, 1, "cpu") } else { update(m, 1, "play") })
    reset = update(last, 1, "reset")
    last.outcome == "p2" and last.totals == [32, 50, 44, 46]
    and List.len(last.turns) == 22 and !playing(last)
    and Str.contains(view(last), "YOU LOSE") and Str.contains(view(last), "B wins")
    and Str.contains(view(last), "Grade: F")
    and restore(snapshot(last)) == last
    and playing(reset) and reset.seed == 1 and reset.round == 1
    and List.len(reset.turns) == 0 and reset.totals == [0, 2, 4, 8]
    and reset.last_seat == 0
}

# Hints are capped at three per seat and the debt survives reset;
# only finishing a match and taking next settles it.
expect {
    m = init(0)
    h3 = update(update(update(m, 1, "hint"), 1, "hint"), 1, "hint")
    h4 = update(h3, 1, "hint")
    reset = update(h3, 1, "reset")
    next = update({ ..h3, outcome: "p2" }, 1, "next")
    at(h3.hints, 0) == 3 and at(h3.owed, 0) == 6 and h3.cursor == 8
    and at(h4.hints, 0) == 3 and Str.contains(h4.notice, "No hints left")
    and !Str.contains(view(h3), "[hint]")
    and reset.seed == 1 and reset.hints == [3, 0, 0, 0] and reset.owed == [6, 0, 0, 0]
    and score_text(reset, 1) == "-6"
    and next.round == 2 and next.hints == [0, 0, 0, 0] and next.owed == [0, 0, 0, 0]
    and restore(snapshot(h3)) == h3
}

# Balance: auto-vs-auto Normal no longer belongs to seat A. Over
# seeds 0-19 every seat wins sometimes and draws are common
# (seeds 0-99: A 23, B 20, C 17, D 10, draws 30; was A 87).
expect {
    results = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19], |seed|
        List.fold(List.repeat("", 24), init(seed), |m, _| if playing(m) { auto_play(m) } else { m }))
    outcomes = List.map(results, |m| m.outcome)
    first = match List.get(results, 0) {
        Ok(m0) => m0
        Err(_) => init(0)
    }
    List.all(results, |m| !playing(m))
    and List.len(List.keep_if(outcomes, |o| o == "p1")) == 6
    and List.len(List.keep_if(outcomes, |o| o == "draw")) == 8
    and List.len(List.keep_if(outcomes, |o| o == "p2")) == 3
    and List.len(List.keep_if(outcomes, |o| o == "p3")) == 2
    and List.len(List.keep_if(outcomes, |o| o == "p4")) == 1
    and first.outcome == "draw" and first.totals == [43, 40, 42, 43]
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
