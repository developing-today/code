# Citadel Race
import lib.RocText
import primitives.Cohort


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str,
    hints : U64, undos : U64, autos : U64, debt : U64,
    abandons : U64, notice : U64, hint_turn : U64,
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
    else if side == 3 { "C" } else if side == 4 { "D" } else { "." }

init : U64 -> Model
init = |seed| {
    board: opening, choices: legal(opening, 1), turns: [],
    cursor: 0, seat: 1, humans: 1, difficulty: 2,
    seed: seed % 100, outcome: "in_progress",
    hints: 0, undos: 0, autos: 0, debt: 0,
    abandons: 0, notice: 0, hint_turn: 99,
}

## Assistance is never free: a hint or undo costs 5 debt, letting the
## computer play a human turn costs 8, abandoning a live run costs
## 10. Debt is capped so snapshots stay fixed-width; it only lowers
## the final grade, never the board score that decides a points pass.
min_u : U64, U64 -> U64
min_u = |a, b| if a < b { a } else { b }

debt_after : U64, U64 -> U64
debt_after = |debt, cost| min_u(debt + cost, 999)

# Directions run NW, N, NE, W, E, SW, S, SE. Adding 1 before the
# offset keeps the boundary arithmetic unsigned. 49 is off-board.
step : U64, U64 -> U64
step = |i, dir| {
    x = i % 7 + dir % 3
    y = i / 7 + dir / 3
    if x == 0 or x > 7 or y == 0 or y > 7 { 49 }
    else { (y - 1) * 7 + x - 1 }
}

opening : List(U64)
opening = [
    0,0,3,3,3,0,0,
    0,0,0,0,0,0,0,
    2,0,0,0,0,0,4,
    2,0,0,0,0,0,4,
    2,0,0,0,0,0,4,
    0,0,0,0,0,0,0,
    0,0,1,1,1,0,0,
]

# Each origin has three move codes. The middle code is a straight
# push. Screen-left/right or up/down diagonal steps are captures.
source : U64 -> U64
source = |move| move / 3

destination : U64, U64 -> U64
destination = |move, side| {
    action = move % 3
    dir = if side == 1 { action }
        else if side == 2 { 2 + action * 3 }
        else if side == 3 { 6 + action }
        else { action * 3 }
    step(source(move), dir)
}

valid : List(U64), U64, U64 -> Bool
valid = |board, side, move| {
    dst = destination(move, side)
    stone = at(board, dst)
    if dst >= 49 or at(board, source(move)) != side { Bool.False }
    else if move % 3 == 1 { stone == 0 }
    else { stone != 0 and stone != side }
}

legal : List(U64), U64 -> List(U64)
legal = |board, side| {
    positions = List.map_with_index(board, |_stone, i| i)
    origins = List.keep_if(positions, |i| at(board, i) == side)
    List.fold(origins, [], |moves, i|
        List.fold([0, 1, 2], moves, |acc, action| {
            move = i * 3 + action
            if valid(board, side, move) { List.append(acc, move) } else { acc }
        }))
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move| {
    dst = destination(move, side)
    List.map_with_index(board, |stone, i|
        if i == source(move) { 0 } else if i == dst { side } else { stone })
}

rank : U64, U64 -> U64
rank = |i, side|
    if side == 1 { 6 - i / 7 }
    else if side == 2 { i % 7 }
    else if side == 3 { i / 7 }
    else { 6 - i % 7 }

# Each surviving pawn is worth its rank (one through seven).
score : Model, U64 -> U64
score = |m, side| {
    values = List.map_with_index(m.board, |stone, i|
        if stone == side { 1 + rank(i, side) } else { 0 })
    bonus = if m.outcome == "p${side.to_str()}" { 50 } else { 0 }
    List.fold(values, bonus, |total, n| total + n)
}

## A full pass ends the match on points: the unique score leader wins,
## a tied lead is a draw. (Was: always "draw", however far ahead a side was.)
winner : Model -> Str
winner = |m| {
    scores = List.map(seats, |side| score(m, side))
    best = List.fold(scores, 0, |acc, n| if n > acc { n } else { acc })
    leaders = List.keep_if(seats, |side| score(m, side) == best)
    if List.len(leaders) == 1 { "p${(at(leaders, 0)).to_str()}" } else { "draw" }
}

finish_turn : Model, U64 -> Model
finish_turn = |m, move| {
    goal = rank(destination(move, m.seat), m.seat) == 6
    rival = List.any(m.board, |stone| stone != 0 and stone != m.seat)
    if goal or !rival { { ..m, outcome: "p${m.seat.to_str()}" } }
    else { seek(m, m.seat % 4 + 1, 4) }
}

# Hard looks at every rival's possible reply and avoids losing a
# runner or conceding a finish. It also recognizes a final capture.
danger : List(U64), U64, U64 -> Bool
danger = |board, side, dst|
    List.any(seats, |other|
        other != side and List.any(legal(board, other), |reply| {
            target = destination(reply, other)
            target == dst or rank(target, other) == 6
        }))

rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    dst = destination(move, side)
    progress = rank(dst, side)
    capture = if move % 3 == 1 { 0 } else { 10 }
    # Master (level 4, reached by winning on Hard) also prizes taking
    # an advanced runner over taking a pawn still near its home edge.
    prey = at(board, dst)
    threat = if level == 4 and prey != 0 { rank(dst, prey) * 3 } else { 0 }
    value = progress + capture + threat
    if progress == 6 { 200 }
    else if level == 2 { value }
    else {
        next = apply_move(board, side, move)
        if !List.any(next, |stone| stone != 0 and stone != side) { 200 }
        else if danger(next, side, dst) { value }
        else { 40 + value }
    }
}

# Skip blocked and eliminated sides. A full pass including the
# original mover is the terminal position.
seek : Model, U64, U64 -> Model
seek = |m, side, remaining|
    if remaining == 0 {
        { ..m, outcome: winner(m) }
    } else {
        choices = legal(m.board, side)
        if List.len(choices) > 0 { { ..m, seat: side, choices: choices } }
        else { seek(m, side % 4 + 1, remaining - 1) }
    }

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# through an occupied square, fabricate a capture or bypass a pass.
commit : Model, U64 -> Model
commit = |m, i|
    if !playing(m) or i >= List.len(m.choices) {
        m
    } else {
        move = at(m.choices, i)
        board = apply_move(m.board, m.seat, move)
        turns = List.append(m.turns, i)
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [] }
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

## Replay the first n turns from the same setup. Assistance counters
## carry over, so undo can never refund a hint, auto or earlier undo.
replay_to : Model, U64 -> Model
replay_to = |m, n| {
    fresh = {
        ..init(m.seed), humans: m.humans, difficulty: m.difficulty,
        hints: m.hints, undos: m.undos, autos: m.autos, debt: m.debt,
        abandons: m.abandons, notice: 0, hint_turn: m.hint_turn,
    }
    List.fold(List.take_first(m.turns, n), fresh, commit)
}

## Undo back to the last human decision: drop the human move and every
## CPU reply after it, so it is a human seat to move again.
undo : Model -> Model
undo = |m| undo_from(m, List.len(m.turns))

undo_from : Model, U64 -> Model
undo_from = |m, n|
    if n == 0 { m }
    else {
        candidate = replay_to(m, n - 1)
        if cpu(candidate) and n > 1 { undo_from(m, n - 1) } else { candidate }
    }

## Play every CPU seat in a row until a human is to move or the match ends.
cpu_all : Model -> Model
cpu_all = |m| List.fold(List.repeat("", 61), m, |acc, _| if cpu(acc) { auto_play(acc) } else { acc })

## Canonicalise before anything else: fold case and drop spaces,
## tabs, brackets, hyphens and underscores, so a button label typed
## verbatim ("Play", "[CPU-All]", " cpu ") lands on the same key as
## the single-letter controls. Extra words fuse into an unknown
## token ("play now" -> "playnow") and are rejected, never half-run.
normalize : Str -> Str
normalize = |raw| {
    kept = List.keep_if(Str.to_utf8(raw), |b|
        b != 32 and b != 9 and b != 91 and b != 93 and b != 45 and b != 95)
    folded = List.map(kept, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(folded) {
        Ok(s) => s
        Err(_) => ""
    }
}

## Arrows, words and the button row land on the same keys as A/D/X/B/C.
canon : Str -> Str
canon = |key| {
    k = normalize(key)
    if k == "left" or k == "<" or k == "arrowleft" { "a" }
    else if k == "right" or k == ">" or k == "arrowright" { "d" }
    else if k == "play" or k == "enter" or k == "space" { "x" }
    else if k == "auto" { "b" } else if k == "cpu" { "c" }
    else if k == "cpuall" or k == "allcpu" { "f" } else if k == "undo" { "z" }
    else if k == "hint" { "h" } else if k == "humans" or k == "human" { "u" }
    else if k == "level" or k == "difficulty" { "v" }
    else if k == "rematch" or k == "restart" { "reset" }
    else if k == "new" or k == "nextmatch" { "next" }
    else { k }
}

known : Str -> Bool
known = |key|
    key == "a" or key == "d" or key == "x" or key == "b" or key == "c"
    or key == "f" or key == "z" or key == "h" or key == "u" or key == "v"
    or key == "reset" or key == "next"

## Best legal move by the Hard rating (capture, advance, safety).
## Ties keep the earliest move, so the hint is stable for a position.
best_index : Model -> U64
best_index = |m| {
    best = List.fold(List.map_with_index(m.choices, |_move, i| i), { index: 0, rating: 0 }, |acc, i| {
        value = rate(m.board, m.seat, at(m.choices, i), 3)
        if value > acc.rating { { index: i, rating: value } } else { acc }
    })
    best.index
}

## Winning a solo match raises the computer level on the next match
## (Easy -> Normal -> Hard -> Master, capped); losing eases it one
## step (floored at Easy) so a retry is winnable; a draw or hot-seat
## play keeps the level.
next_difficulty : Model -> U64
next_difficulty = |m|
    if m.humans == 1 and m.outcome == "p1" and m.difficulty < 4 { m.difficulty + 1 }
    else if m.humans == 1 and m.outcome != "p1" and m.outcome != "draw" and m.difficulty > 1 {
        m.difficulty - 1
    } else { m.difficulty }

## Reset preserves the setup (seed, humans, level) and every
## assistance counter, so debt and caps survive a retry. Abandoning
## a live run is recorded and costs 10 more debt; resetting a
## finished or untouched match is a plain rematch, still carrying
## the debt already owed, so a hinted win cannot be replayed clean.
reset_match : Model -> Model
reset_match = |m| {
    abandoned = playing(m) and List.len(m.turns) > 0
    {
        ..init(m.seed), humans: m.humans, difficulty: m.difficulty,
        hints: m.hints, undos: m.undos, autos: m.autos,
        debt: if abandoned { debt_after(m.debt, 10) } else { m.debt },
        abandons: if abandoned { min_u(m.abandons + 1, 99) } else { m.abandons },
        notice: if abandoned { 7 } else { 0 },
    }
}

## Hint: at most 3 per match, 5 debt each. Re-asking in the same
## position re-selects the move already paid for, free of charge.
hint_action : Model -> Model
hint_action = |m|
    if m.hint_turn == List.len(m.turns) {
        { ..m, cursor: best_index(m), notice: 6 }
    } else if m.hints >= 3 {
        { ..m, notice: 3 }
    } else {
        {
            ..m, cursor: best_index(m), hints: m.hints + 1,
            debt: debt_after(m.debt, 5), notice: 0,
            hint_turn: List.len(m.turns),
        }
    }

## Undo: at most 3 per match, 5 debt each, never refunds assistance
## and never resurrects a finished match.
undo_action : Model -> Model
undo_action = |m|
    if !playing(m) { { ..m, notice: 5 } }
    else if m.undos >= 3 { { ..m, notice: 4 } }
    else {
        candidate = undo(m)
        if List.len(candidate.turns) == List.len(m.turns) { { ..m, notice: 5 } }
        else {
            {
                ..candidate, undos: m.undos + 1,
                debt: debt_after(m.debt, 5), notice: 0, hint_turn: 99,
            }
        }
    }

## Auto (computer plays this human turn): 8 debt every time, so
## auto-playing a whole match still finishes it, at grade F.
auto_action : Model -> Model
auto_action = |m|
    auto_play({
        ..m, autos: min_u(m.autos + 1, 99),
        debt: debt_after(m.debt, 8), notice: 0,
    })

## Invalid or mistimed input changes nothing but the notice: no
## turn, debt or counter is spent on a rejected command.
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
id_cohort_base_update = |m, pid, raw| {
    key = canon(raw)
    if pid == 0 { m }
    else if !known(key) { { ..m, notice: 1 } }
    else if key == "reset" { reset_match(m) }
    else if key == "next" {
        if playing(m) { { ..m, notice: 9 } }
        else { { ..init(m.seed + 1), humans: m.humans, difficulty: next_difficulty(m) } }
    }
    else if key == "z" { undo_action(m) }
    else if !playing(m) { { ..m, notice: 2 } }
    else if key == "u" {
        if List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1, notice: 0 } }
        else { { ..m, notice: 8 } }
    }
    else if key == "v" {
        if List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 4 + 1, notice: 0 } }
        else { { ..m, notice: 8 } }
    }
    else if cpu(m) {
        if key == "c" { auto_play({ ..m, notice: 0 }) }
        else if key == "f" { cpu_all({ ..m, notice: 0 }) }
        else { { ..m, notice: 2 } }
    }
    else if key == "b" { auto_action(m) }
    else if key == "h" { hint_action(m) }
    else if key == "x" { commit({ ..m, notice: 0 }, m.cursor) }
    else if key == "a" {
        { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices), notice: 0 }
    }
    else if key == "d" {
        { ..m, cursor: (m.cursor + 1) % List.len(m.choices), notice: 0 }
    }
    else { { ..m, notice: 2 } }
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

## Steps from a side's furthest pawn to its gate; 99 = eliminated.
gate_steps : Model, U64 -> U64
gate_steps = |m, side| {
    ranks = List.map_with_index(m.board, |stone, i| if stone == side { rank(i, side) } else { 0 })
    if !List.any(m.board, |stone| stone == side) { 99 }
    else { 6 - List.fold(ranks, 0, |acc, n| if n > acc { n } else { acc }) }
}

## Arcade escalation: the race heats up as moves pile up, and a pawn
## one step from a gate turns the endgame into a scramble to block it.
heat : Model -> Str
heat = |m|
    if List.len(m.turns) < 8 { "HEAT 1/4 OPENING" }
    else if List.len(m.turns) < 16 { "HEAT 2/4 CLASH" }
    else if List.len(m.turns) < 24 { "HEAT 3/4 GATE RUSH" }
    else { "HEAT 4/4 SUDDEN GATE" }

## What just happened, replayed from the stored move indices so the
## snapshot format needs no extra field for it.
last_feedback : Model -> Str
last_feedback = |m|
    if List.len(m.turns) == 0 { "First move: pick a pawn, push it toward your gate." }
    else {
        prior = replay_to(m, List.len(m.turns) - 1)
        move = at(prior.choices, at(m.turns, List.len(m.turns) - 1))
        dst = destination(move, prior.seat)
        if at(prior.board, dst) != 0 { "Last: ${mark(prior.seat)} CAPTURED a pawn!" }
        else { "Last: ${mark(prior.seat)} advanced to rank ${(rank(dst, prior.seat) + 1).to_str()}/7." }
    }

## Final grade: a clean fast win is S; assistance debt drags it
## down through A/B/C/D to F. A close loss still earns D.
grade : Model -> Str
grade = |m|
    if playing(m) { "" }
    else if m.outcome == "draw" {
        if m.debt == 0 { "C" } else if m.debt <= 15 { "D" } else { "F" }
    } else if m.humans == 1 and m.outcome != "p1" {
        if gate_steps(m, 1) == 1 and m.debt <= 15 { "D" } else { "F" }
    } else if m.debt == 0 and List.len(m.turns) <= 32 { "S" }
    else if m.debt <= 5 { "A" }
    else if m.debt <= 15 { "B" }
    else if m.debt <= 30 { "C" }
    else if m.debt <= 60 { "D" }
    else { "F" }

notice_text : Model -> Str
notice_text = |m|
    if m.notice == 1 { "NOTICE: unknown command - use a Buttons label or key; nothing changed.\n" }
    else if m.notice == 2 { "NOTICE: that control is not live now; nothing changed.\n" }
    else if m.notice == 3 { "NOTICE: hint limit reached (3 per match); nothing changed.\n" }
    else if m.notice == 4 { "NOTICE: undo limit reached (3 per match); nothing changed.\n" }
    else if m.notice == 5 { "NOTICE: nothing to undo - a finished match stays finished.\n" }
    else if m.notice == 6 { "NOTICE: hint already paid for in this position - reselected free.\n" }
    else if m.notice == 7 { "NOTICE: live run abandoned (+10 debt, recorded). Setup and debt carried over.\n" }
    else if m.notice == 8 { "NOTICE: humans/level lock after the first move; nothing changed.\n" }
    else if m.notice == 9 { "NOTICE: Next starts after the match ends; Reset abandons a live run (+10 debt).\n" }
    else { "" }

## One loud line: result, imminent gate, danger, else last move.
alert : Model -> Str
alert = |m| {
    gate_open = playing(m) and gate_steps(m, m.seat) == 1
    threat = List.fold(seats, "", |s, side|
        if s == "" and side != m.seat and gate_steps(m, side) == 1 { mark(side) } else { s })
    move = at(m.choices, m.cursor)
    exposed = playing(m) and !cpu(m) and List.len(m.choices) > 0
        and danger(apply_move(m.board, m.seat, move), m.seat, destination(move, m.seat))
    if !playing(m) {
        if m.outcome == "draw" { "DRAW - tied on points. Next match?" }
        else if m.humans == 1 and m.outcome == "p1" { "YOU WIN! +50 winner bonus." }
        else if m.humans == 1 { "YOU LOSE - ${status(m)}. Run it back?" }
        else { "${status(m)}! +50 winner bonus." }
    } else if m.humans == 1 and gate_steps(m, 1) == 99 {
        "DANGER: your army is eliminated - CPU seats finish the match. Undo if any left, or Reset to abandon."
    } else if gate_open { "GATE OPEN: ${mark(m.seat)} can win this turn!" }
    else if threat != "" { "DANGER: ${threat} is one step from its gate - capture or block it!" }
    else if exposed { "DANGER: selected move can be captured, or lets a rival finish." }
    else { last_feedback(m) }
}

## Assistance prices, stated up front. The view never reveals what
## the hint would pick - that is what the 5 debt buys.
costs_line : Model -> Str
costs_line = |m|
    if !playing(m) { "" }
    else {
        "Hint H 5 debt (${m.hints.to_str()}/3)   Auto B 8 debt   Undo Z 5 debt (${m.undos.to_str()}/3)   Debt lowers the final grade.\n"
    }

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" }
        else if m.difficulty == 3 { "Hard" } else { "Master" }
    move_no = if playing(m) { List.len(m.turns) + 1 } else { List.len(m.turns) }
    setup = "${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}  ${heat(m)}  move ${move_no.to_str()}"
    move = at(m.choices, m.cursor)
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 7 + col
            symbol = mark(at(m.board, i))
            if playing(m) and destination(move, m.seat) == i { "${s}[${symbol}]" }
            else if playing(m) and source(move) == i { "${s}(${symbol})" }
            else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    gates = List.fold(seats, "", |s, side|
        if gate_steps(m, side) == 99 { "${s}${mark(side)} out  " }
        else { "${s}${mark(side)} ${gate_steps(m, side).to_str()}  " })
    # Declared button row: only live controls, each label also a
    # verbatim text command. Undo vanishes when spent or terminal,
    # Hint when its cap is spent, </> when there is one legal move.
    hint_btn = if m.hints < 3 or m.hint_turn == List.len(m.turns) { " [Hint]" } else { "" }
    undo_btn = if m.undos < 3 and List.len(m.turns) > 0 { " [Undo]" } else { "" }
    cycle_btns = if List.len(m.choices) > 1 { "[<] [>] " } else { "" }
    buttons = if !playing(m) { "Buttons: [Next] [Reset]" }
        else if cpu(m) { "Buttons: [CPU] [CPU-All]${undo_btn} [Reset]" }
        else if List.len(m.turns) == 0 {
            "Buttons: ${cycle_btns}[Play] [Auto]${hint_btn} [Humans] [Level]"
        } else { "Buttons: ${cycle_btns}[Play] [Auto]${hint_btn}${undo_btn} [Reset]" }
    help = if !playing(m) {
            if next_difficulty(m) > m.difficulty { "Next = new match, level up!   Reset = rematch (debt carried)" }
            else if next_difficulty(m) < m.difficulty { "Next = new match, level eased   Reset = rematch (debt carried)" }
            else { "Next = new match   Reset = rematch (debt carried)" }
        }
        else if cpu(m) { "C computer move   F all CPU   Z undo (5 debt)   Reset abandons (+10)" }
        else { "A/D or arrows choose   X/Enter play   B auto (8 debt)   H hint (5)   Z undo (5)   Reset abandons (+10)" }
    setup_hint = if List.len(m.turns) == 0 and playing(m) { "U humans   V level (before first move)\n" } else { "" }
    debt_line = if m.debt > 0 {
            "Debt ${m.debt.to_str()} (hints ${m.hints.to_str()}, undos ${m.undos.to_str()}, autos ${m.autos.to_str()}, abandons ${m.abandons.to_str()}) - lowers grade, survives Reset.\n"
        } else { "" }
    grade_line = if playing(m) { "" } else { "GRADE ${grade(m)}   debt ${m.debt.to_str()}\n" }
    "CITADEL RACE   ${status(m)}\nGOAL: first pawn to the opposite edge wins (A top, B right, C bottom, D left), or capture the last rival.\n${alert(m)}\n${notice_text(m)}${grade_line}${setup}${grid}\nScore ${scores}(pawn = rank 1-7, winner +50)\nSteps to gate: ${gates}\n() to []  Straight = push, diagonal = capture only.\n${debt_line}${costs_line(m)}${buttons}\n${setup_hint}${help}"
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
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Citadel Race / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"citadel-race\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"undos\":${m.undos.to_str()},\"autos\":${m.autos.to_str()},\"abandons\":${m.abandons.to_str()},\"grade\":\"${grade(m)}\",\"app_result\":${result}}"
}

## Legacy snapshots (no assistance used, no notice) are byte-for-byte
## the old format. Otherwise an additive suffix records the counters:
## S hints undos autos debt(3) abandons notice hint_turn, fixed width.
snapshot : Model -> Str
snapshot = |m| {
    header = "R1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
    base = List.fold(m.turns, header, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    clean = m.hints == 0 and m.undos == 0 and m.autos == 0 and m.debt == 0
        and m.abandons == 0 and m.notice == 0 and m.hint_turn == 99
    if clean { base }
    else {
        "${base}S${RocText.zero_pad(m.hints, 2)}${RocText.zero_pad(m.undos, 2)}${RocText.zero_pad(m.autos, 2)}${RocText.zero_pad(m.debt, 3)}${RocText.zero_pad(m.abandons, 2)}${RocText.zero_pad(m.notice, 2)}${RocText.zero_pad(m.hint_turn, 2)}"
    }
}

number : List(U8), U64 -> U64
number = |bytes, i| match Str.from_utf8(List.sublist(bytes, { start: i, len: 2 })) {
    Err(_) => 99
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 99
    }
}

number3 : List(U8), U64 -> U64
number3 = |bytes, i| match Str.from_utf8(List.sublist(bytes, { start: i, len: 3 })) {
    Err(_) => 9999
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 9999
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    marks = List.keep_if(List.map_with_index(bytes, |b, i| if b == 83 { i } else { 9999 }),
        |i| i != 9999)
    s_pos = if List.len(marks) == 0 { size } else { at(marks, 0) }
    suffixed = List.len(marks) > 0
    if size < 10 or size > 148 or s_pos < 10 or s_pos > 132 or s_pos % 2 != 0
        or (suffixed and size != s_pos + 16) or (!suffixed and size % 2 != 0) {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        cursor = number(bytes, 8)
        fresh = init(number(bytes, 2))
        start = { ..fresh, humans: humans, difficulty: difficulty }
        actions = List.map_with_index(List.repeat("", (s_pos - 10) / 2),
            |_slot, i| number(bytes, 10 + i * 2))
        replay = List.fold(actions, start, commit)
        # Suffix fields are clamped to reachable ranges; the canonical
        # snapshot check below then rejects any forged overflow.
        hints = if suffixed { min_u(number(bytes, s_pos + 1), 3) } else { 0 }
        undos = if suffixed { min_u(number(bytes, s_pos + 3), 3) } else { 0 }
        autos = if suffixed { number(bytes, s_pos + 5) } else { 0 }
        debt = if suffixed { min_u(number3(bytes, s_pos + 7), 999) } else { 0 }
        abandons = if suffixed { number(bytes, s_pos + 10) } else { 0 }
        notice = if suffixed { min_u(number(bytes, s_pos + 12), 9) } else { 0 }
        hint_turn = if suffixed { number(bytes, s_pos + 14) } else { 99 }
        candidate = {
            ..replay, cursor: cursor, hints: hints, undos: undos,
            autos: autos, debt: debt, abandons: abandons,
            notice: notice, hint_turn: hint_turn,
        }
        invalid = if cpu(replay) or !playing(replay) { cursor != 0 }
            else { cursor >= List.len(replay.choices) }
        # Debt is exactly the sum of its costs (saturating counters
        # aside), and a paid hint position needs a hint on record.
        owed = min_u(hints * 5 + undos * 5 + autos * 8 + abandons * 10, 999)
        debt_ok = debt == owed or ((autos == 99 or abandons == 99) and debt >= owed)
        hint_ok = hint_turn == 99 or (hints > 0 and hint_turn <= List.len(replay.turns))
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 4 or invalid
            or !debt_ok or !hint_ok or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

# Rotational symmetry and board boundaries. No pawn can step
# sideways or advance diagonally without a capture.
expect {
    List.all(seats, |side| {
        moves = legal(opening, side)
        List.len(moves) == 3 and List.all(moves, |move|
            move % 3 == 1 and rank(source(move), side) == 0 and rank(destination(move, side), side) == 1)
    })
    and destination(3 * 7, 1) == 49 and destination(3 * 13 + 2, 1) == 49
    and !valid(opening, 1, 3 * 44) and !valid(opening, 3, 3 * 44 + 1)
}

# A at 24 is locked straight ahead and can take B at 16 but not
# its own pawn at 18. The last enemy captured ends the match.
expect {
    board = [
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,2,1,1,0,0,
        0,0,0,1,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    m = init(0)
    next = apply_move(board, 1, 72)
    won = finish_turn({ ..m, board: next }, 72)
    valid(board, 1, 72) and !valid(board, 1, 73) and !valid(board, 1, 74)
    and at(next, 16) == 1 and at(next, 24) == 0 and won.outcome == "p1"
    and score(won, 1) == 65 and rate(board, 1, 72, 3) == 200
    and rate(board, 1, 72, 2) == 14 and danger(board, 1, 24)
}

# A reaches rank seven while C is still alive. A lone blocked pawn
# produces a complete pass, decided on points (A leads, so A wins).
expect {
    m = init(0)
    board = [
        0,0,0,0,0,0,0,
        0,1,0,0,0,0,0,
        0,0,0,3,0,0,0,
        0,0,0,1,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    win = commit({ ..m, board: board, choices: legal(board, 1) }, 0)
    locked = List.map_with_index(board, |stone, i| if i == 8 { 0 } else { stone })
    win.outcome == "p1" and at(win.board, 1) == 1
    and seek({ ..m, board: locked, choices: [] }, 2, 4).outcome == "p1"
    and seek(m, 4, 4).seat == 4
}

# Model oracle: the cursor stays in the legal list. A CPU and a human
# cannot act for one another. Mistimed or unknown input only sets a
# notice - board, turns and debt are untouched.
expect {
    start = init(102)
    prev = update(start, 1, "a")
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    prev.cursor + 1 == List.len(start.choices) and update(prev, 1, "d") == start
    and restore(snapshot(prev)) == prev and update(start, 1, "c").notice == 2
    and List.len(update(start, 1, "c").turns) == 0
    and update(start, 0, "x") == start and update(start, 1, "?").notice == 1
    and update(a, 1, "x").notice == 2 and update(a, 1, "u").notice == 8
    and update(a, 1, "v").notice == 8 and List.len(update(a, 1, "x").turns) == 1
    and cpu(a) and Str.contains(records(a), "\"cpu\":true") and List.len(b.turns) == 2
    and restore(snapshot(b)) == b and commit(start, 99) == start
    and layout(start, 320, 240) == view(start) and Str.starts_with(wants(start), "{")
}

expect {
    m = init(0)
    four = update(update(update(m, 1, "u"), 1, "u"), 1, "u")
    hard = update(four, 1, "v")
    master = update(hard, 1, "v")
    easy = update(master, 1, "v")
    four.humans == 4 and hard.difficulty == 3 and master.difficulty == 4
    and easy.difficulty == 1
    and update(four, 1, "u") == m and update(easy, 1, "v") == four
    and !cpu(update(four, 1, "x")) and restore(snapshot(master)) == master
    and List.len(update(easy, 1, "b").turns) == 1
    and update(easy, 1, "b").debt == 8 and update(easy, 1, "b").autos == 1
}

expect {
    base = init(0)
    fresh = init(1)
    restore("junk") == base and restore("R101040299") == base
    and restore("R101010500") == base and restore("R101050200") == base
    and restore("R101000200") == base and restore("R101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 61), start, |m, _|
        if playing(m) { update(m, 1, if cpu(m) { "c" } else { "b" }) } else { m })
    rematch = update(last, 1, "reset")
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x").notice == 2
    and List.len(update(last, 1, "x").turns) == List.len(last.turns)
    and rematch.seed == 6 and List.len(rematch.turns) == 0 and playing(rematch)
    and rematch.debt == last.debt and rematch.autos == last.autos and last.debt > 0
    and Str.contains(view(last), "new match") and Str.contains(view(last), "GRADE F")
    and Str.contains(records(last), last.outcome)
}

# A runs the center file. B and D split the northern pawns,
# removing C from the rotation. B clears the goal on turn 16.
expect {
    m = init(0)
    hot = { ..m, humans: 4 }
    before = List.fold([1,0,0,0,0,0,2,0,0], hot, commit)
    capture = commit(before, 0)
    won = List.fold([2,0,2,3,0,0,0,0], capture, commit)
    score(before, 3) == 1 and score(capture, 3) == 0 and capture.seat == 4
    and won.outcome == "p1" and List.len(won.turns) == 18
    and score(won, 1) == 59 and score(won, 2) == 8 and score(won, 4) == 8
    and restore(snapshot(won)) == won
}

## Lane RS: undo returns to the human decision (now for 5 debt),
## cpu-all plays out the CPU seats, next/reset keep the setup.
expect {
    start = init(0)
    moved = update(start, 1, "x")
    undone = update(moved, 1, "undo")
    List.len(undone.turns) == 0 and undone.board == start.board
        and undone.undos == 1 and undone.debt == 5
        and update(start, 1, "z").notice == 5 and update(start, 1, "z").debt == 0
        and !cpu(update(moved, 1, "cpu-all"))
        and List.len(update(moved, 1, "f").turns) == 4
        and restore(snapshot(undone)) == undone
}
expect {
    m = init(6)
    last = List.fold(List.repeat("", 61), m, |acc, _|
        if playing(acc) { update(acc, 1, if cpu(acc) { "c" } else { "b" }) } else { acc })
    nxt = update(last, 1, "next")
    last.outcome == "p3" and nxt.seed == 7 and nxt.humans == m.humans
        and nxt.difficulty == 1 and nxt.debt == 0 and playing(nxt)
        and update(init(0), 1, "right").cursor == 1
        and Str.contains(view(init(0)), "Buttons: [<] [>] [Play]")
}

## WIN to completion through update() alone, pressing only declared
## button labels verbatim: solo A (seed 2, Normal) presses Auto, CPU
## seats answer with CPU-All, A gates first. Eight autos cost 64
## debt, so the win grades F; the same board debt-free grades S.
## Next escalates to Hard with debt cleared; Reset rematches with
## debt carried; legacy snapshots restore byte-identically.
expect {
    start = init(2)
    won = List.fold(List.repeat("", 61), start, |m, _|
        if playing(m) { update(m, 1, if cpu(m) { "CPU-All" } else { "Auto" }) } else { m })
    nxt = update(won, 1, "Next")
    rematch = update(won, 1, "Reset")
    won.outcome == "p1" and List.len(won.turns) == 29 and score(won, 1) == 58
        and won.autos == 8 and won.debt == 64 and grade(won) == "F"
        and grade({ ..won, debt: 0, autos: 0 }) == "S"
        and Str.contains(view(won), "YOU WIN") and Str.contains(view(won), "Buttons: [Next] [Reset]")
        and !Str.contains(view(won), "[Undo]")
        and Str.contains(view(won), "HEAT 4/4") and Str.contains(view(won), "level up")
        and Str.contains(view(won), "GRADE F")
        and nxt.seed == 3 and nxt.difficulty == 3 and nxt.debt == 0 and playing(nxt)
        and rematch.seed == 2 and List.len(rematch.turns) == 0 and rematch.debt == 64
        and update(won, 1, "Undo").notice == 5 and update(won, 1, "Undo").outcome == "p1"
        and restore(snapshot(won)) == won
        and snapshot(start) == "R102010200" and restore("R102010200") == start
        and restore("R10201020000") == update(start, 1, "x")
}

## LOSE to completion the same way: solo A (seed 0, Normal) is beaten
## to the gate by C. Next eases the level to Easy for the retry.
expect {
    start = init(0)
    lost = List.fold(List.repeat("", 61), start, |m, _|
        if playing(m) { update(m, 1, if cpu(m) { "cpu-all" } else { "auto" }) } else { m })
    nxt = update(lost, 1, "next")
    lost.outcome == "p3" and List.len(lost.turns) == 42 and score(lost, 1) == 6
        and lost.autos == 11 and lost.debt == 88 and grade(lost) == "F"
        and Str.contains(view(lost), "YOU LOSE") and Str.contains(view(lost), "Buttons: [Next] [Reset]")
        and Str.contains(view(lost), "level eased") and Str.contains(view(lost), "GRADE F")
        and nxt.seed == 1 and nxt.difficulty == 1 and nxt.debt == 0 and playing(nxt)
        and update(lost, 1, "reset").debt == 88 and restore(snapshot(lost)) == lost
}

## Hint selects the capture, DANGER names the rival one step from its
## gate, and every declared button label is a working text command.
## B at 12 is both the threat and capturable by A at 18, so there are
## four choices [52, 55, 56, 72]: the hint is index 2 (56, taking B),
## and "<" wraps to index 3, not 2.
expect {
    board = [
        0,0,0,0,0,0,0,
        0,0,0,0,0,2,0,
        0,0,2,1,1,0,0,
        0,0,0,1,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    m = { ..init(0), board: board, choices: legal(board, 1) }
    update(m, 1, "h").cursor == 2 and update(m, 1, "Hint").cursor == 2
        and update(m, 1, "h").hints == 1 and update(m, 1, "h").debt == 5
        and rate(board, 1, 56, 3) == 55 and rate(board, 1, 56, 4) == 70
        and update(m, 1, ">").cursor == 1 and update(m, 1, "<").cursor == 3
        and Str.contains(view(m), "DANGER: B is one step from its gate")
        and !Str.contains(view(m), "HINT:")
        and Str.contains(view(m), "Hint H 5 debt (0/3)")
        and Str.contains(view(init(0)), "Buttons: [<] [>] [Play] [Auto] [Hint] [Humans] [Level]")
        and !Str.contains(view(init(0)), "[Undo]")
        and Str.contains(view(update(init(0), 1, "x")), "Buttons: [CPU] [CPU-All] [Undo]")
        and update(init(0), 1, "Humans").humans == 2
        and update(init(0), 1, "Level").difficulty == 3
        and gate_steps(init(0), 1) == 6 and Str.contains(view(init(0)), "GOAL:")
}

## Canonicalisation: button labels verbatim, any case, bracketed or
## padded, all drive the same commands. Extra words and junk are
## rejected with a notice and spend no turn, debt or counter.
expect {
    start = init(0)
    played = update(start, 1, "Play")
    played == update(start, 1, "x") and played == update(start, 1, "PLAY")
        and played == update(start, 1, "[Play]") and played == update(start, 1, " play ")
        and played == update(start, 1, "X") and List.len(played.turns) == 1
        and update(start, 1, "ArrowRight").cursor == 1
        and update(start, 1, "D").cursor == 1 and update(start, 1, "A").cursor == 2
        and List.len(update(played, 1, "CPU").turns) == 2
        and List.len(update(played, 1, "CPU-All").turns) == 4
        and update(start, 1, "play now").notice == 1
        and List.len(update(start, 1, "play now").turns) == 0
        and update(start, 1, "").notice == 1 and update(start, 1, "xyz").notice == 1
        and update(start, 1, "xyz").debt == 0
        and update(played, 1, "next").notice == 9
        and Str.contains(view(update(start, 1, "xyz")), "NOTICE: unknown command")
        and restore(snapshot(update(start, 1, "xyz"))) == update(start, 1, "xyz")
}

## Assistance economy: hint capped at 3 and costed, re-asking in the
## same position free; undo capped, never refunds a hint; abandoning
## a live run records +10 debt that survives further resets.
expect {
    start = init(0)
    hinted = update(start, 1, "Hint")
    moved = update(hinted, 1, "Play")
    undone = update(update(moved, 1, "CPU-All"), 1, "Undo")
    abandoned = update(moved, 1, "Reset")
    hinted.hints == 1 and hinted.debt == 5 and hinted.cursor == 0
        and update(hinted, 1, "Hint").notice == 6 and update(hinted, 1, "Hint").debt == 5
        and update(update(hinted, 1, "d"), 1, "Hint").cursor == 0
        and update(update(hinted, 1, "d"), 1, "Hint").debt == 5
        and update({ ..start, hints: 3, debt: 15 }, 1, "Hint").notice == 3
        and !Str.contains(view({ ..start, hints: 3, debt: 15 }), "[Hint]")
        and update({ ..moved, undos: 3, debt: 20 }, 1, "Undo").notice == 4
        and List.len(update({ ..moved, undos: 3, debt: 20 }, 1, "Undo").turns) == 1
        and List.len(undone.turns) == 0 and undone.hints == 1
        and undone.undos == 1 and undone.debt == 10
        and abandoned.abandons == 1 and abandoned.debt == 15 and abandoned.notice == 7
        and List.len(abandoned.turns) == 0 and abandoned.seed == 0
        and abandoned.humans == 1 and abandoned.difficulty == 2
        and update(abandoned, 1, "Reset").debt == 15
        and update(abandoned, 1, "Reset").abandons == 1
        and restore(snapshot(abandoned)) == abandoned
        and restore(snapshot(hinted)) == hinted
}

## Forged suffixes are rejected to a fresh game: debt must equal the
## sum of its costs, caps clamp then fail the canonical check, and a
## paid-hint position needs a hint on record. Master caps the climb,
## a draw/hot-seat keeps the level, grades and eliminated DANGER.
expect {
    base = init(0)
    no_a = List.map(opening, |stone| if stone == 1 { 0 } else { stone })
    out = { ..base, board: no_a, choices: legal(no_a, 2), seat: 2 }
    restore("R100010200S010000005000099") == { ..base, hints: 1, debt: 5 }
        and restore("R100010200S010000000000099") == base
        and restore("R100010200S040000020000099") == base
        and restore("R100010200S000000000000100") == base
        and restore("R100010200S000000000000099") == base
        and update({ ..base, difficulty: 3, outcome: "p1" }, 1, "Next").difficulty == 4
        and update({ ..base, difficulty: 4, outcome: "p1" }, 1, "Next").difficulty == 4
        and update({ ..base, difficulty: 1, outcome: "p3" }, 1, "Next").difficulty == 1
        and update({ ..base, difficulty: 3, outcome: "draw" }, 1, "Next").difficulty == 3
        and update({ ..base, humans: 4, outcome: "p1" }, 1, "Next").difficulty == 2
        and grade({ ..base, outcome: "draw" }) == "C"
        and grade({ ..base, outcome: "p3" }) == "F"
        and Str.contains(view(out), "DANGER: your army is eliminated")
        and Str.contains(view({ ..base, difficulty: 4 }), "Master")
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
