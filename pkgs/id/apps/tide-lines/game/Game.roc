import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# Tide Lines. Resolve the shift before checking BOTH colours. The last
# player to act can lose on their own move, or complete two lines at once.
#
# Arcade controls: the view's "Buttons:" row is state-aware and every
# label is a verbatim lowercase command token that fires in that state
# (w/a/s/d/x/z/f/g/p/hint/undo/quit/next/reset). Junk or inapplicable
# input is a loud ERROR and changes nothing but the note -- in
# particular it never triggers a CPU reply. Hint is capped per game
# (fewer at higher levels) and adds priced debt (capped at 9) that
# survives reset, quit, next and restore. Undo is grade-costed and
# cannot refund a hint. Quit forfeits (grade F). Next/reset at a
# result banks the series tally: an X win escalates the level (a
# sharper CPU, fewer hints), a solo loss eases it, a draw holds it.
# Every fresh board bumps the attempt, flipping the starting tide and
# moving the cursor, so reset never re-deals the identical game.
Model : {
    local_only : Bool,
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    anchor_x : Bool,
    anchor_o : Bool,
    outcome : Str,
    first : U64,
    second : U64,
    note : Str,
    hint_debt : U64,
    hints_used : U64,
    undos : U64,
    level : U64,
    wins_x : U64,
    wins_o : U64,
    draws : U64,
    attempt : U64,
    solo : Bool,
    forfeited : Bool,
    difficulty : Str,
    refused_caps : List(Str),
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

init : U64 -> Model
init = |seed| { difficulty: "normal", refused_caps: [],
    local_only: seed == 18446744073709551615,
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    anchor_x: Bool.True,
    anchor_o: Bool.True,
    outcome: "in_progress",
    first: 0,
    second: 0,
    note: "",
    hint_debt: 0,
    hints_used: 0,
    undos: 0,
    level: 2,
    wins_x: 0,
    wins_o: 0,
    draws: 0,
    attempt: 0,
    solo: Bool.False,
    forfeited: Bool.False,
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "X" } else { "O" }

## The attempt salts the deal: each fresh board flips the starting tide
## direction (and starts the cursor elsewhere), so a memorised line
## cannot simply be replayed after a reset.
east : Model, U64 -> Bool
east = |m, row| (row + List.len(m.moves) / 2 + m.attempt) % 2 == 0

start_cursor : U64 -> U64
start_cursor = |attempt| (attempt * 7) % 25

err : Model, Str -> Model
err = |m, msg| { ..m, note: "ERROR: ${msg}" }

cap_u64 : U64, U64 -> U64
cap_u64 = |value, cap| if value > cap { cap } else { value }

debt_cap : U64
debt_cap = 9

## Hints per game shrink as the level escalates: 3 at level 1 down to
## none from level 4. Each hint also adds 1 priced debt (capped),
## which survives reset/quit/next/restore and docks score and grade.
hint_allowance : U64 -> U64
hint_allowance = |level|
    if level <= 1 { 3 }
    else if level == 2 { 2 }
    else if level == 3 { 1 }
    else { 0 }

hints_left : Model -> U64
hints_left = |m|
    if m.hints_used >= hint_allowance(m.level) { 0 } else { hint_allowance(m.level) - m.hints_used }

## Priced penalty: hint debt (grade contribution capped at 3, so a
## long series can still grade), undos, and a long game all cost.
## Score docks the full capped debt.
penalty_points : Model -> U64
penalty_points = |m| {
    extra = if List.len(m.moves) > 15 { List.len(m.moves) - 15 } else { 0 }
    cap_u64(m.hint_debt, 3) * 10 + cap_u64(m.undos, 10) * 5 + extra * 2
}

grade_from_penalty : U64 -> Str
grade_from_penalty = |penalty|
    if penalty <= 10 { "S" }
    else if penalty <= 25 { "A" }
    else if penalty <= 40 { "B" }
    else if penalty <= 60 { "C" }
    else { "D" }

## The match grade is X's (the solo player's): a win grades by priced
## penalty, a draw C/D, any O win -- and every forfeit -- grades F.
## Empty while live; the view shows the projected grade instead.
grade_label : Model -> Str
grade_label = |m|
    if m.outcome == "in_progress" {
        ""
    } else if m.forfeited or m.outcome == "O" {
        "F"
    } else if m.outcome == "draw" {
        if penalty_points(m) <= 25 { "C" } else { "D" }
    } else {
        grade_from_penalty(penalty_points(m))
    }

score_points : Model -> U64
score_points = |m|
    if m.forfeited or m.outcome == "O" {
        0
    } else if m.outcome == "draw" {
        if m.hint_debt * 5 >= 25 { 0 } else { 25 - m.hint_debt * 5 }
    } else {
        base = 100 + (if m.level > 1 { cap_u64(m.level, 5) - 1 } else { 0 }) * 25
        dock = m.hint_debt * 10 + cap_u64(m.undos, 10) * 5
            + (if List.len(m.moves) > 15 { (List.len(m.moves) - 15) * 2 } else { 0 })
        if dock >= base { 0 } else { base - dock }
    }

live_wins : Model, Str -> U64
live_wins = |m, mark|
    (if mark == "X" { m.wins_x } else { m.wins_o })
        + (if m.outcome == mark { 1 } else { 0 })

live_draws : Model -> U64
live_draws = |m| m.draws + (if m.outcome == "draw" { 1 } else { 0 })

## A fresh board for the next attempt: banked series, level and hint
## debt carry over; per-game counters restart. When `bank` is set (a
## finished game leaving via next/reset) the result is banked first so
## it cannot be erased, and the level moves: X win escalates (cap 5),
## solo loss eases (floor 1, never escalates), anything else holds.
fresh_board : Model, Bool, Str -> Model
fresh_board = |m, bank, note| {
    next_level = if !bank {
        m.level
    } else if m.outcome == "X" {
        if m.level < 5 { m.level + 1 } else { 5 }
    } else if m.outcome == "O" and m.solo {
        if m.level > 1 { m.level - 1 } else { 1 }
    } else {
        m.level
    }
    attempt = m.attempt + 1
    {
        ..init(0),
        local_only: m.local_only,
        note: note,
        hint_debt: m.hint_debt,
        level: next_level,
        wins_x: m.wins_x + (if bank and m.outcome == "X" { 1 } else { 0 }),
        wins_o: m.wins_o + (if bank and m.outcome == "O" { 1 } else { 0 }),
        draws: m.draws + (if bank and m.outcome == "draw" { 1 } else { 0 }),
        attempt: attempt,
        cursor: start_cursor(attempt),
    }
}

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

## Rotate only the selected row. Each destination reads from an immutable
## copy, so the piece wrapping round the edge never erases another.
drift : List(Str), U64, Bool -> List(Str)
drift = |board, row, right|
    List.map_with_index(board, |mark, i|
        if i / 5 == row {
            back = if right { 4 } else { 1 }
            at(board, 5 * row + (i + back) % 5)
        } else {
            mark
        })

four : List(Str), U64, U64, Str -> Bool
four = |board, i, step, mark|
    at(board, i + step) == mark and at(board, i + 2 * step) == mark and at(board, i + 3 * step) == mark

aligned : List(Str), U64, Str -> Bool
aligned = |board, i, mark|
    (i % 5 < 2 and four(board, i, 1, mark))
    or (i / 5 < 2 and four(board, i, 5, mark))
    or (i / 5 < 2 and i % 5 < 2 and four(board, i, 6, mark))
    or (i / 5 < 2 and i % 5 > 2 and four(board, i, 4, mark))

result : List(Str), U64 -> Str
result = |board, count| {
    lines = List.map_with_index(board, |mark, i|
        if mark != "." and aligned(board, i, mark) { mark } else { "." })
    xs = List.any(lines, |v| v == "X")
    os = List.any(lines, |v| v == "O")
    if xs and os {
        "draw"
    } else if xs {
        "X"
    } else if os {
        "O"
    } else if count == 25 {
        "draw"
    } else {
        "in_progress"
    }
}

## 0..24 drift. 25..49 use that side's single anchor. Both the UI and
## the checkpoint validator pass through exactly this transition.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    anchor = code >= 25
    mark = turn(m)
    allowed = if mark == "X" { m.anchor_x } else { m.anchor_o }
    if m.outcome != "in_progress" or code >= 50 or at(m.board, i) != "." or (anchor and !allowed) {
        m
    } else {
        match List.set(m.board, i, mark) {
            Err(_) => m
            Ok(filled) => {
                board = if anchor { filled } else { drift(filled, i / 5, east(m, i / 5)) }
                moves = List.append(m.moves, code)
                {
                    ..m,
                    cursor: i,
                    moves: moves,
                    board: board,
                    anchor_x: m.anchor_x and !(anchor and mark == "X"),
                    anchor_o: m.anchor_o and !(anchor and mark == "O"),
                    outcome: result(board, List.len(moves)),
                }
            }
        }
    }
}

## Open-window scoring, shared by the scoreboard, the threat warning and
## the CPU. Every legal four-cell window (28 of them) that the opponent
## has not spoiled scores for the buoys already in it: 1=1, 2=8, 3=30,
## 4=100. Derived from the board alone, so snapshots need no new fields.
other : Str -> Str
other = |mark| if mark == "X" { "O" } else { "X" }

window_ok : U64, U64 -> Bool
window_ok = |i, step|
    if step == 1 {
        i % 5 < 2
    } else if step == 5 {
        i / 5 < 2
    } else if step == 6 {
        i / 5 < 2 and i % 5 < 2
    } else {
        i / 5 < 2 and i % 5 > 2
    }

window_count : List(Str), U64, U64, Str -> U64
window_count = |board, i, step, mark|
    List.fold([0, 1, 2, 3], 0, |acc, k|
        if at(board, i + k * step) == mark { acc + 1 } else { acc })

window_points : U64 -> U64
window_points = |count|
    if count == 4 {
        100
    } else if count == 3 {
        30
    } else if count == 2 {
        8
    } else if count == 1 {
        1
    } else {
        0
    }

score_side : List(Str), Str -> U64
score_side = |board, mark|
    List.fold(List.map_with_index(board, |_v, i| i), 0, |acc, i|
        acc + List.fold([1, 5, 6, 4], 0, |a, step|
            if window_ok(i, step) and window_count(board, i, step, other(mark)) == 0 {
                a + window_points(window_count(board, i, step, mark))
            } else {
                a
            }))

## Three buoys in an unspoiled window: one good tide from four.
threat : List(Str), Str -> Bool
threat = |board, mark|
    List.any(List.map_with_index(board, |_v, i| i), |i|
        List.any([1, 5, 6, 4], |step|
            window_ok(i, step)
            and window_count(board, i, step, mark) == 3
            and window_count(board, i, step, other(mark)) == 0))

## Solo arcade mode: f (drift) / g (anchor) place for X and the CPU
## answers for O at once. Only legal on X's turn in an unpaired game, so
## mixing hotseat x/z moves can never make the CPU play the wrong colour.
## The CPU takes an immediate win, refuses moves that hand X a line or a
## winning reply, settles for a draw only over losing, and otherwise
## maximises its window score while suppressing X's (twice as hard from
## move 10, so the endgame sharpens). It hoards its anchor unless the
## anchor clearly pays. Its move enters `moves` like any human move, so
## snapshots and replays are unchanged.
cpu_score : Model, U64 -> U64
cpu_score = |m, code| {
    next = place(m, code)
    if List.len(next.moves) == List.len(m.moves) {
        0
    } else if next.outcome == "O" {
        100000
    } else if next.outcome == "draw" {
        5000
    } else if next.outcome == "X" {
        1
    } else {
        replies = List.map_with_index(List.repeat(0, 50), |_v, c| c)
        x_wins = List.any(replies, |c| place(next, c).outcome == "X")
        own = score_side(next.board, "O")
        if x_wins {
            100 + own
        } else {
            # own/opp are at most 28 windows * 30 here (a four would have
            # ended the game above). Level scales how hard the CPU
            # suppresses X (level 2 is the original 10/20), how much it
            # hoards its anchor, and the centre bonus; the 60000 base
            # keeps every level's score above a draw and below a win
            # without U64 underflow (opp * 50 <= 42000).
            level = cap_u64(m.level, 5)
            weight = (if List.len(next.moves) >= 10 { 10 } else { 5 }) * level
            anchor_cost = if code < 25 { 0 }
                else if level <= 1 { 400 }
                else if level == 2 { 200 }
                else if level == 3 { 100 }
                else if level == 4 { 50 }
                else { 0 }
            centre = if code % 25 == 12 and level > 1 { (level - 1) * 25 } else { 0 }
            60000 + own * 20 - score_side(next.board, "X") * weight - anchor_cost + centre
        }
    }
}

cpu_code : Model -> U64
cpu_code = |m|
    List.fold(
        List.map_with_index(List.repeat(0, 50), |_v, c| c),
        { code: 0.U64, score: 0.U64 },
        |best, code| {
            score = cpu_score(m, code)
            if score > best.score { { code: code, score: score } } else { best }
        },
    ).code

## Hint scoring for the side to move, mirroring the CPU's window
## evaluation: win now, else draw over losing, else maximise own
## windows while suppressing the rival's. Illegal codes score 0.
hint_score : Model, U64 -> U64
hint_score = |m, code| {
    next = place(m, code)
    side = turn(m)
    if List.len(next.moves) == List.len(m.moves) {
        0
    } else if next.outcome == side {
        100000
    } else if next.outcome == "draw" {
        5000
    } else if next.outcome != "in_progress" {
        1
    } else {
        anchor_cost = if code >= 25 { 200 } else { 0 }
        centre = if code % 25 == 12 { 25 } else { 0 }
        30000 + score_side(next.board, side) * 20 - score_side(next.board, other(side)) * 10 - anchor_cost + centre
    }
}

hint_code : Model -> U64
hint_code = |m|
    List.fold(
        List.map_with_index(List.repeat(0, 50), |_v, c| c),
        { code: 99.U64, score: 0.U64 },
        |best, code| {
            score = hint_score(m, code)
            if score > best.score { { code: code, score: score } } else { best }
        },
    ).code

## After a solo round the cursor jumps to the next empty water past the
## player's buoy, so repeated f presses keep playing instead of silently
## re-placing on an occupied cell.
first_empty_from : List(Str), U64 -> U64
first_empty_from = |board, start|
    List.fold(
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25],
        start,
        |acc, k|
            if acc != start or at(board, (start + k) % 25) != "." {
                acc
            } else {
                (start + k) % 25
            },
    )

solo_place : Model, U64 -> Model
solo_place = |m, code|
    if turn(m) != "X" {
        m
    } else {
        next = place(m, code)
        if List.len(next.moves) == List.len(m.moves) or next.outcome != "in_progress" {
            next
        } else {
            replied = place(next, cpu_code(next))
            if replied.outcome != "in_progress" {
                replied
            } else {
                { ..replied, cursor: first_empty_from(replied.board, code % 25) }
            }
        }
    }

## One command path for buttons, the auto text box and the terminal:
## case and spacing are ignored ("PLACE", " solo drift ", "Down" all
## work), brackets are stripped so a bracketed label still fires,
## words alias the keys, and a cell can be named directly -- c3 drifts
## there, c3! anchors, fc3 / gc3 are the solo forms. A bare space
## places, like Enter. Unknown or inapplicable text is a loud ERROR
## with zero game-state change (see update). The host tick token and
## pid 0 are preserved as silent no-ops.
canonical : Str -> Str
canonical = |ev|
    if ev == " " {
        "x"
    } else {
        bytes = List.map(
            List.keep_if(Str.to_utf8(ev), |b| b != 32 and b != 9 and b != 10 and b != 13 and b != 91 and b != 93),
            |b| if b >= 65 and b <= 90 { b + 32 } else { b },
        )
        match Str.from_utf8(bytes) {
            Ok(text) => text
            Err(_) => ev
        }
    }

alias : Str -> Str
alias = |cmd|
    if cmd == "up" or cmd == "north" or cmd == "arrowup" {
        "w"
    } else if cmd == "down" or cmd == "south" or cmd == "arrowdown" {
        "s"
    } else if cmd == "left" or cmd == "west" or cmd == "arrowleft" {
        "a"
    } else if cmd == "right" or cmd == "east" or cmd == "arrowright" {
        "d"
    } else if cmd == "place" or cmd == "drift" or cmd == "drop" or cmd == "enter" or cmd == "return" or cmd == "confirm" {
        "x"
    } else if cmd == "anchor" or cmd == "hold" {
        "z"
    } else if cmd == "solo" or cmd == "cpu" or cmd == "solodrift" or cmd == "solo-drift" {
        "f"
    } else if cmd == "soloanchor" or cmd == "solo-anchor" {
        "g"
    } else if cmd == "pair" or cmd == "join" or cmd == "seat" {
        "p"
    } else if cmd == "restart" or cmd == "newgame" or cmd == "new-game" {
        "reset"
    } else if cmd == "rematch" or cmd == "again" {
        "next"
    } else if cmd == "forfeit" or cmd == "resign" {
        "quit"
    } else if cmd == "takeback" {
        "undo"
    } else {
        cmd
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

col_value : U8 -> U64
col_value = |b|
    if b == 97 {
        0
    } else if b == 98 {
        1
    } else if b == 99 {
        2
    } else if b == 100 {
        3
    } else if b == 101 {
        4
    } else {
        99
    }

row_value : U8 -> U64
row_value = |b|
    if b == 49 {
        0
    } else if b == 50 {
        1
    } else if b == 51 {
        2
    } else if b == 52 {
        3
    } else if b == 53 {
        4
    } else {
        99
    }

## Cell named at a byte offset (a1 top-left .. e5), or 99 for "cursor".
cell_at : List(U8), U64 -> U64
cell_at = |bytes, offset| {
    col = col_value(byte_at(bytes, offset))
    row = row_value(byte_at(bytes, offset + 1))
    if col == 99 or row == 99 { 99 } else { row * 5 + col }
}

command : Str -> { key: Str, cell: U64 }
command = |ev| {
    cmd = canonical(ev)
    bytes = Str.to_utf8(cmd)
    first = byte_at(bytes, 0)
    if List.len(bytes) == 2 and cell_at(bytes, 0) != 99 {
        { key: "x", cell: cell_at(bytes, 0) }
    } else if List.len(bytes) == 3 and byte_at(bytes, 2) == 33 and cell_at(bytes, 0) != 99 {
        { key: "z", cell: cell_at(bytes, 0) }
    } else if List.len(bytes) == 3 and (first == 102 or first == 103) and cell_at(bytes, 1) != 99 {
        { key: if first == 102 { "f" } else { "g" }, cell: cell_at(bytes, 1) }
    } else {
        { key: alias(cmd), cell: 99 }
    }
}

## Local hotseat is the default. A pair is an explicit agreement before
## the first move. The world supplies the participant ID, never the key.
## Next/resetting a finished paired game is a rematch: the seats swap,
## so the player who had O opens as X next time. Resetting an empty
## paired lobby cancels the pairing; a live paired game cannot be
## reset (quit forfeits instead). Every junk or inapplicable command
## is a loud ERROR changing nothing but the note -- no placement, no
## CPU reply, no seat change. pid 0 and the host tick token stay
## silent no-ops.
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, note: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, note: "Difficulty: ${d}" }
                Err(_) => m_cap
            }
        } else {
            { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, ev| {
    cmd = command(ev)
    key = cmd.key
    target = if cmd.cell == 99 { m.cursor } else { cmd.cell }
    empty = List.len(m.moves) == 0
    finished = m.outcome != "in_progress"
    owner = if turn(m) == "X" { m.first } else { m.second }
    paired = m.first != 0
    waiting = paired and m.second == 0
    anchor_ready = if turn(m) == "X" { m.anchor_x } else { m.anchor_o }
    if pid == 0 or canonical(ev) == "tick" {
        m
    } else if key == "p" {
        if !empty {
            err(m, "Pairing is only before the first move.")
        } else if !paired {
            { ..m, first: pid, solo: Bool.False, note: "Paired: X seat taken - waiting for O to send p." }
        } else if waiting and m.first != pid {
            { ..m, second: pid, note: "Paired: both seats taken - X to move." }
        } else {
            err(m, "Both seats are already taken.")
        }
    } else if key == "reset" {
        if paired and pid != m.first and pid != m.second {
            err(m, "Only a seated player can reset a paired game.")
        } else if paired and finished {
            { ..fresh_board(m, Bool.True, "Reset. Result banked - fresh board, seats swapped."), first: m.second, second: m.first }
        } else if paired and empty {
            {
                ..init(0),
                local_only: m.local_only,
                note: "Reset. Pairing cancelled.",
                hint_debt: m.hint_debt,
                level: m.level,
                wins_x: m.wins_x,
                wins_o: m.wins_o,
                draws: m.draws,
                attempt: m.attempt,
                cursor: start_cursor(m.attempt),
            }
        } else if paired {
            err(m, "A live paired game cannot be reset - quit forfeits.")
        } else if empty {
            err(m, "Already a fresh board - place a buoy first.")
        } else if finished {
            fresh_board(m, Bool.True, "Reset. Result banked - fresh board.")
        } else {
            fresh_board(m, Bool.False, "Reset. Fresh board - hint debt stands.")
        }
    } else if key == "next" {
        if !finished {
            err(m, "Finish first - next banks the result (quit forfeits).")
        } else if paired and pid != m.first and pid != m.second {
            err(m, "Only a seated player can start the next paired game.")
        } else if paired {
            { ..fresh_board(m, Bool.True, "Next game - result banked, seats swapped."), first: m.second, second: m.first }
        } else {
            fresh_board(m, Bool.True, "Next game - result banked.")
        }
    } else if key == "quit" {
        quit_game(m, pid)
    } else if key == "hint" {
        give_hint(m, pid)
    } else if key == "undo" {
        undo_move(m, pid)
    } else if key == "w" or key == "a" or key == "s" or key == "d"
        or key == "x" or key == "z" or key == "f" or key == "g" {
        if finished {
            err(m, "Game over - next for a rematch, reset for a fresh board.")
        } else if waiting {
            err(m, "Waiting for O: a second player sends p to take the seat.")
        } else if paired and pid != owner {
            err(m, "Not your turn - only the ${turn(m)} seat can move.")
        } else if (key == "f" or key == "g") and paired {
            err(m, "Solo keys f/g do not work in a paired game - use x/z.")
        } else if (key == "f" or key == "g") and turn(m) != "X" {
            err(m, "Solo keys f/g only work on X's turn - the CPU has not moved.")
        } else if key == "a" {
            if m.cursor % 5 > 0 { { ..m, cursor: m.cursor - 1, note: "" } } else { err(m, "Cursor is at the west edge.") }
        } else if key == "d" {
            if m.cursor % 5 < 4 { { ..m, cursor: m.cursor + 1, note: "" } } else { err(m, "Cursor is at the east edge.") }
        } else if key == "w" {
            if m.cursor >= 5 { { ..m, cursor: m.cursor - 5, note: "" } } else { err(m, "Cursor is at the north edge.") }
        } else if key == "s" {
            if m.cursor < 20 { { ..m, cursor: m.cursor + 5, note: "" } } else { err(m, "Cursor is at the south edge.") }
        } else if at(m.board, target) != "." {
            err(m, "Cell ${cell_name(target)} is occupied by ${at(m.board, target)} - pick empty water.")
        } else if (key == "z" or key == "g") and !anchor_ready {
            err(m, "${turn(m)} anchor is already spent - x drifts instead.")
        } else if key == "x" {
            { ..place(m, target), note: "" }
        } else if key == "z" {
            { ..place(m, target + 25), note: "" }
        } else if key == "f" {
            { ..solo_place(m, target), solo: Bool.True, note: "" }
        } else {
            { ..solo_place(m, target + 25), solo: Bool.True, note: "" }
        }
    } else {
        err(m, "Not understood - w/a/s/d move, x drift, z anchor, f/g solo, p pair, hint, undo, quit, next, reset, or name a cell like c3.")
    }
}

## Quit forfeits: solo X forfeits to the CPU, hotseat the side to move
## forfeits, a paired seat forfeits its own colour. The result stands
## (no undo), grades F, scores 0, and is banked by next/reset.
quit_game : Model, U64 -> Model
quit_game = |m, pid|
    if m.outcome != "in_progress" {
        err(m, "Game over - next for a rematch, reset for a fresh board.")
    } else if m.first != 0 and m.second == 0 {
        err(m, "Waiting for O - reset cancels the pairing instead.")
    } else if List.len(m.moves) == 0 {
        err(m, "Nothing to forfeit yet - place a buoy first.")
    } else if m.first != 0 and pid != m.first and pid != m.second {
        err(m, "Only a seated player can quit a paired game.")
    } else {
        loser = if m.first != 0 {
            if pid == m.first { "X" } else { "O" }
        } else if m.solo {
            "X"
        } else {
            turn(m)
        }
        { ..m, outcome: other(loser), forfeited: Bool.True, note: "Quit: ${loser} forfeits - ${other(loser)} wins." }
    }

## Hint names a best move for the side to move. It never touches the
## board or turn, but it is capped per game and each use adds priced
## debt that survives reset/quit/next/restore; asking past the cap is
## a loud ERROR with zero change but the note.
give_hint : Model, U64 -> Model
give_hint = |m, pid| {
    owner = if turn(m) == "X" { m.first } else { m.second }
    if m.outcome != "in_progress" {
        err(m, "Game over - next for a rematch.")
    } else if m.first != 0 and m.second == 0 {
        err(m, "Waiting for O: a second player sends p to take the seat.")
    } else if m.first != 0 and pid != owner {
        err(m, "Not your turn - only the ${turn(m)} seat can ask for a hint.")
    } else if hints_left(m) == 0 {
        err(m, "Hints used up (${hint_allowance(m.level).to_str()} this game at level ${m.level.to_str()}) - play it out.")
    } else {
        code = hint_code(m)
        if code >= 50 {
            err(m, "No legal move to hint.")
        } else {
            used = m.hints_used + 1
            debt = cap_u64(m.hint_debt + 1, debt_cap)
            cell = cell_name(code % 25)
            kind = if code >= 25 { "anchor" } else { "drift" }
            form = if m.first == 0 and turn(m) == "X" {
                if code >= 25 { "g${cell}" } else { "f${cell}" }
            } else if code >= 25 {
                "${cell}!"
            } else {
                cell
            }
            {
                ..m,
                hints_used: used,
                hint_debt: debt,
                note: "Hint: play ${form} (${kind} at ${cell}) - hint ${used.to_str()}/${hint_allowance(m.level).to_str()}, debt ${debt.to_str()}/${debt_cap.to_str()}.",
            }
        }
    }
}

take_first : List(a), U64 -> List(a)
take_first = |items, count| take_from(items, count, 0, [])

take_from : List(a), U64, U64, List(a) -> List(a)
take_from = |items, count, index, acc|
    if index >= count {
        acc
    } else {
        match List.get(items, index) {
            Ok(item) => take_from(items, count, index + 1, List.append(acc, item))
            Err(_) => acc
        }
    }

## Undo replays the move list minus the taken-back plies: one ply in
## hotseat/paired, both plies against the CPU (one if X just ended the
## game). Seats, attempt, level, series and hints already spent are
## kept -- undo cannot refund a hint -- and each undo costs grade.
## In a paired game only the seat that made the last move can undo it;
## a forfeit cannot be undone.
undo_move : Model, U64 -> Model
undo_move = |m, pid| {
    count = List.len(m.moves)
    last_seat = if count == 0 or (count - 1) % 2 == 0 { m.first } else { m.second }
    if m.forfeited {
        err(m, "Forfeit stands - next or reset banks it.")
    } else if count == 0 {
        err(m, "Nothing to undo.")
    } else if m.first != 0 and pid != last_seat {
        err(m, "Only the seat that made the last move can undo it.")
    } else {
        drop = if m.solo and turn(m) == "X" and count >= 2 { 2 } else { 1 }
        base = {
            ..init(0),
            local_only: m.local_only,
            first: m.first,
            second: m.second,
            note: "Undone.",
            hint_debt: m.hint_debt,
            hints_used: m.hints_used,
            undos: m.undos + 1,
            level: m.level,
            wins_x: m.wins_x,
            wins_o: m.wins_o,
            draws: m.draws,
            attempt: m.attempt,
            solo: m.solo,
            cursor: start_cursor(m.attempt),
        }
        List.fold(take_first(m.moves, count - drop), base, place)
    }
}

summary : Model -> Str
summary = |m| {
    sx = score_side(m.board, "X").to_str()
    so = score_side(m.board, "O").to_str()
    if m.outcome == "in_progress" {
        "${turn(m)} to move"
    } else if m.outcome == "draw" {
        "Draw, ${sx}-${so} on points"
    } else if m.forfeited {
        "${m.outcome} wins by forfeit, ${sx}-${so} on points"
    } else {
        "${m.outcome} wins, ${sx}-${so} on points"
    }
}

cell_name : U64 -> Str
cell_name = |i| {
    col = match List.get(["a", "b", "c", "d", "e"], i % 5) {
        Ok(text) => text
        Err(_) => "?"
    }
    row = (i / 5 + 1).to_str()
    "${col}${row}"
}

## What just happened, derived from the move list (no stored notice, so
## old snapshots render the same feedback).
last_text : Model -> Str
last_text = |m| {
    count = List.len(m.moves)
    if count == 0 {
        "Last: none yet - X opens."
    } else {
        match List.get(m.moves, count - 1) {
            Err(_) => "Last: none yet."
            Ok(code) => {
                mark = if (count - 1) % 2 == 0 { "X" } else { "O" }
                kind = if code >= 25 { "anchored" } else { "drifted" }
                cell = cell_name(code % 25)
                "Last: ${mark} ${kind} at ${cell}."
            }
        }
    }
}

## Why the obvious press would do nothing, or what to watch for. Every
## silent no-op in update has a visible reason here before it is pressed.
hint_text : Model -> Str
hint_text = |m| {
    side = turn(m)
    rival = other(side)
    cursor_mark = at(m.board, m.cursor)
    cursor_cell = cell_name(m.cursor)
    anchor_ready = if side == "X" { m.anchor_x } else { m.anchor_o }
    if m.outcome != "in_progress" {
        "Game over - send next or reset to play again."
    } else if m.first != 0 and m.second == 0 {
        "Waiting for O: a second player sends p (pair) to take the seat."
    } else if threat(m.board, side) {
        "${side} threatens four - finish it, but mind the drift!"
    } else if threat(m.board, rival) {
        "${rival} threatens four - block it or break the line!"
    } else if cursor_mark != "." {
        "Cursor is on ${cursor_mark} at ${cursor_cell} - move to empty water first."
    } else if !anchor_ready {
        "${side} anchor is spent: x drifts, z will not place."
    } else if m.first == 0 and side == "X" {
        "x/z for hotseat, or f/g to place and let the CPU answer as O."
    } else if m.first == 0 {
        "O to move hotseat with x/z; f/g work again on X's turn."
    } else {
        "${side} to place: x drifts the row, z spends the anchor."
    }
}

## Declared controls, state-aware: every label is a verbatim lowercase
## command token that fires in exactly this state -- cursor keys only
## away from their edge, placement keys only on empty water (anchor
## keys only while that anchor lasts), f/g only for unpaired X, p only
## before the first move, hint only while hints remain, quit/undo only
## once a move exists, reset only where it is legal, next only at a
## result. The default-controls deck, text box and terminal all send
## these tokens through the same update path.
add_token : List(Str), Bool, Str -> List(Str)
add_token = |tokens, live, token| if live { List.append(tokens, token) } else { tokens }

buttons_line : Model -> Str
buttons_line = |m| {
    empty = List.len(m.moves) == 0
    anchor_ready = if turn(m) == "X" { m.anchor_x } else { m.anchor_o }
    cursor_empty = at(m.board, m.cursor) == "."
    tokens = if m.outcome != "in_progress" {
        add_token(add_token(["next"], !m.forfeited and !empty, "undo"), Bool.True, "reset")
    } else if m.first != 0 and m.second == 0 {
        ["p", "reset"]
    } else {
        t1 = add_token([], m.cursor >= 5, "w")
        t2 = add_token(t1, m.cursor % 5 > 0, "a")
        t3 = add_token(t2, m.cursor < 20, "s")
        t4 = add_token(t3, m.cursor % 5 < 4, "d")
        t5 = add_token(t4, cursor_empty, "x")
        t6 = add_token(t5, cursor_empty and anchor_ready, "z")
        t7 = add_token(t6, cursor_empty and m.first == 0 and turn(m) == "X", "f")
        t8 = add_token(t7, cursor_empty and m.first == 0 and turn(m) == "X" and m.anchor_x, "g")
        t9 = add_token(t8, empty and m.first == 0, "p")
        t10 = add_token(t9, hints_left(m) > 0, "hint")
        t11 = add_token(t10, !empty, "undo")
        t12 = add_token(t11, !empty, "quit")
        add_token(t12, (m.first == 0 and !empty) or (m.first != 0 and empty), "reset")
    }
    "Buttons: ${Str.join_with(tokens, " ")}"
}

danger_line : Model -> Str
danger_line = |m| {
    side = turn(m)
    rival = other(side)
    if m.outcome != "in_progress" {
        "DANGER: none (game over)"
    } else if threat(m.board, rival) and threat(m.board, side) {
        "DANGER: both ${side} and ${rival} threaten four - the drift decides!"
    } else if threat(m.board, rival) {
        "DANGER: ${rival} threatens four - block it or break the line!"
    } else if threat(m.board, side) {
        "DANGER: none for ${side} - ${side} threatens four, finish it but mind the drift!"
    } else {
        "DANGER: none - no side threatens four yet"
    }
}

view : Model -> Str
view = |m| {
    grid = List.fold([0, 1, 2, 3, 4], "", |acc, row| {
        arrow = if east(m, row) { ">>" } else { "<<" }
        line = List.fold([0, 1, 2, 3, 4], "", |text, col| {
            i = 5 * row + col
            mark = at(m.board, i)
            if m.cursor == i { "${text}[${mark}]" } else { "${text} ${mark} " }
        })
        "${acc}\n  ${arrow} ${line} ${arrow}"
    })
    ax = if m.anchor_x { "1" } else { "0" }
    ao = if m.anchor_o { "1" } else { "0" }
    mode = if m.first == 0 {
        if m.solo {
            "Solo vs CPU"
        } else if List.len(m.moves) == 0 {
            "Hotseat / p pair before play"
        } else {
            "Hotseat"
        }
    } else if m.second == 0 {
        "Waiting for O to press p"
    } else {
        "Paired"
    }
    played = List.len(m.moves).to_str()
    empties = (25 - List.len(m.moves)).to_str()
    tide_in = (2 - List.len(m.moves) % 2).to_str()
    sx = score_side(m.board, "X").to_str()
    so = score_side(m.board, "O").to_str()
    last = last_text(m)
    hint = hint_text(m)
    grade_line = if m.outcome == "in_progress" {
        "GRADE: projected ${grade_from_penalty(penalty_points(m))} (debt ${m.hint_debt.to_str()}, undos ${m.undos.to_str()})"
    } else {
        "GRADE: ${grade_label(m)} (debt ${m.hint_debt.to_str()}, undos ${m.undos.to_str()})"
    }
    note_line = if m.note == "" { "" } else { "\n${m.note}" }
    "TIDE LINES   ${summary(m)}\nGOAL: four buoys in a line after the drift wins; both colours at once is a draw.\n${mode} - move ${played}/25, ${empties} empty, tide reverses in ${tide_in}, level ${m.level.to_str()}, game ${(m.attempt + 1).to_str()}${grid}\nAnchors  X:${ax}  O:${ao}   Score  X:${sx}  O:${so} (open windows: two=8, three=30, four=100)\n${danger_line(m)}\nSCORE: ${score_points(m).to_str()} pts - series X ${live_wins(m, "X").to_str()}-${live_wins(m, "O").to_str()} O, draws ${live_draws(m).to_str()}, hint debt ${m.hint_debt.to_str()}/${debt_cap.to_str()}, hints left ${hints_left(m).to_str()}\n${grade_line}\n${last} ${hint}${note_line}\n${buttons_line(m)}\nWASD/arrows move - x place/drift - z anchor - f/g solo vs CPU - p pair - hint undo quit next reset\nText: up/down/left/right, place, anchor, solo, pair, hint, undo, quit, next, restart - or name a cell: c3 drift, c3! anchor, fc3 solo, gc3 solo-anchor"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    }

encode : RocJson -> Str
encode = |doc| match RocJson.encode(doc) {
    Ok(s) => s
    Err(_) => ""
}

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
id_raw_records = |m| encode(RocJson.Object([
    { key: "board", value: RocJson.String(List.fold(m.board, "", |s, mark| Str.concat(s, mark))) },
    { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
    { key: "score_x", value: RocJson.Number(score_side(m.board, "X").to_str()) },
    { key: "score_o", value: RocJson.Number(score_side(m.board, "O").to_str()) },
    { key: "anchor_x", value: RocJson.Number(if m.anchor_x { "1" } else { "0" }) },
    { key: "anchor_o", value: RocJson.Number(if m.anchor_o { "1" } else { "0" }) },
    { key: "cursor", value: RocJson.String(cell_name(m.cursor)) },
    { key: "level", value: RocJson.Number(m.level.to_str()) },
    { key: "attempt", value: RocJson.Number(m.attempt.to_str()) },
    { key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) },
    { key: "hints_used", value: RocJson.Number(m.hints_used.to_str()) },
    { key: "hints_left", value: RocJson.Number(hints_left(m).to_str()) },
    { key: "undos", value: RocJson.Number(m.undos.to_str()) },
    { key: "wins_x", value: RocJson.Number(live_wins(m, "X").to_str()) },
    { key: "wins_o", value: RocJson.Number(live_wins(m, "O").to_str()) },
    { key: "draws", value: RocJson.Number(live_draws(m).to_str()) },
    { key: "solo", value: RocJson.Number(if m.solo { "1" } else { "0" }) },
    { key: "forfeited", value: RocJson.Number(if m.forfeited { "1" } else { "0" }) },
    { key: "grade", value: RocJson.String(grade_label(m)) },
    { key: "score", value: RocJson.Number(score_points(m).to_str()) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tide-lines") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
        { key: "outcome", value: RocJson.String(m.outcome) },
        { key: "summary", value: RocJson.String(summary(m)) },
    ]) },
]))

## Save the legal moves, not the derived board, anchors or outcome. Store
## seat IDs as strings to preserve all 64 bits in JavaScript hosts.
## Arcade fields are additive only and emitted solely when non-default,
## so a fresh/default snapshot is byte-identical to the legacy v1 form
## and legacy snapshots restore unchanged (level 2, attempt 0, no debt).
## A forfeit stores only the loser; the winner is derived on restore.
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
id_raw_snapshot = |m| {
    base = [
        { key: "v", value: RocJson.Number("1") },
        { key: "first", value: RocJson.String(m.first.to_str()) },
        { key: "second", value: RocJson.String(m.second.to_str()) },
        { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
        { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
    ]
    e1 = if m.hint_debt > 0 { List.append(base, { key: "debt", value: RocJson.String(m.hint_debt.to_str()) }) } else { base }
    e2 = if m.hints_used > 0 { List.append(e1, { key: "hints", value: RocJson.String(m.hints_used.to_str()) }) } else { e1 }
    e3 = if m.undos > 0 { List.append(e2, { key: "undos", value: RocJson.String(m.undos.to_str()) }) } else { e2 }
    e4 = if m.level != 2 { List.append(e3, { key: "level", value: RocJson.String(m.level.to_str()) }) } else { e3 }
    e5 = if m.wins_x > 0 { List.append(e4, { key: "wins_x", value: RocJson.String(m.wins_x.to_str()) }) } else { e4 }
    e6 = if m.wins_o > 0 { List.append(e5, { key: "wins_o", value: RocJson.String(m.wins_o.to_str()) }) } else { e5 }
    e7 = if m.draws > 0 { List.append(e6, { key: "draws", value: RocJson.String(m.draws.to_str()) }) } else { e6 }
    e8 = if m.attempt > 0 { List.append(e7, { key: "attempt", value: RocJson.String(m.attempt.to_str()) }) } else { e7 }
    e9 = if m.solo { List.append(e8, { key: "solo", value: RocJson.String("1") }) } else { e8 }
    e10 = if m.forfeited { List.append(e9, { key: "forfeit", value: RocJson.String(other(m.outcome)) }) } else { e9 }
    e11 = if m.note != "" { List.append(e10, { key: "note", value: RocJson.String(m.note) }) } else { e10 }
    saved = if m.local_only {
        List.append(e11, { key: "local_only", value: RocJson.Number("1") })
    } else { e11 }
    encode(RocJson.Object(saved))
}

number : RocJson -> U64
number = |value| match RocJson.as_string(value) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

text_field : RocJson, Str -> Str
text_field = |doc, key| match RocJson.as_string(RocJson.get_or_null(doc, key)) {
    Ok(s) => s
    Err(_) => ""
}

## Notes the game itself can generate, by prefix, and only in states
## that can generate them. Anything else is forged and restarts.
valid_note : Str, Model, U64, U64 -> Bool
valid_note = |note, replay, first, _second|
    note == ""
        or (List.len(Str.to_utf8(note)) <= 160
            and (Str.starts_with(note, "ERROR:")
                or (Str.starts_with(note, "Hint:") and replay.hints_used > 0)
                or (Str.starts_with(note, "Quit:") and replay.forfeited)
                or (Str.starts_with(note, "Undone.") and replay.undos > 0)
                or ((Str.starts_with(note, "Reset.") or Str.starts_with(note, "Next")) and List.len(replay.moves) == 0)
                or (Str.starts_with(note, "Paired:") and first != 0 and List.len(replay.moves) == 0)))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s|
    if List.len(Str.to_utf8(s)) > 768 {
        init(0)
    } else {
        match RocJson.decode(s) {
            Err(_) => init(0)
            Ok(doc) => match RocJson.as_array(RocJson.get_or_null(doc, "moves")) {
                Err(_) => init(0)
                Ok(items) => {
                    a = number(RocJson.get_or_null(doc, "first"))
                    b = number(RocJson.get_or_null(doc, "second"))
                    c = number(RocJson.get_or_null(doc, "cursor"))
                    debt = number(RocJson.get_or_null(doc, "debt"))
                    hints = number(RocJson.get_or_null(doc, "hints"))
                    undos = number(RocJson.get_or_null(doc, "undos"))
                    level_raw = number(RocJson.get_or_null(doc, "level"))
                    level = if level_raw == 0 { 2 } else { level_raw }
                    wins_x = number(RocJson.get_or_null(doc, "wins_x"))
                    wins_o = number(RocJson.get_or_null(doc, "wins_o"))
                    draws = number(RocJson.get_or_null(doc, "draws"))
                    attempt = number(RocJson.get_or_null(doc, "attempt"))
                    local_only = match RocJson.as_number(RocJson.get_or_null(doc, "local_only")) {
                        Ok(text) => text == "1"
                        Err(_) => Bool.False
                    }
                    solo_raw = number(RocJson.get_or_null(doc, "solo"))
                    loser = text_field(doc, "forfeit")
                    note = text_field(doc, "note")
                    seats_ok = if a == 0 { b == 0 } else { a != b and (b != 0 or List.len(items) == 0) }
                    # Bounds-check every forged value before any arithmetic
                    # on it: debt/hints/undos/level/series/attempt are all
                    # capped, spent hints must be paid for in debt, and a
                    # forfeit is only possible from a live, started game
                    # with a loser the mode could actually produce.
                    bounds_ok = debt <= debt_cap and hints <= hint_allowance(level) and debt >= hints
                        and undos <= 999 and level >= 1 and level <= 5
                        and wins_x <= 9999 and wins_o <= 9999 and draws <= 9999
                        and attempt <= 9999 and solo_raw <= 1
                    base = {
                        ..init(0),
                        local_only: local_only,
                        note: note,
                        hint_debt: debt,
                        hints_used: hints,
                        undos: undos,
                        level: level,
                        wins_x: wins_x,
                        wins_o: wins_o,
                        draws: draws,
                        attempt: attempt,
                        solo: solo_raw == 1,
                    }
                    replay = List.fold(List.map(items, number), base, place)
                    forfeited = loser != ""
                    candidate0 = { ..replay, cursor: c, first: a, second: b }
                    candidate = if forfeited {
                        { ..candidate0, outcome: other(loser), forfeited: Bool.True }
                    } else {
                        candidate0
                    }
                    solo_ok = solo_raw == 0
                        # Solo persists after undo, even with no stones.
                        # A manual x/z may follow that undo or a CPU pair
                        # and leave O to move. A lone opening x/z cannot
                        # have switched solo on without an earlier undo.
                        or (a == 0 and (List.len(items) >= 2 or undos > 0))
                    forfeit_ok = !forfeited
                        or ((loser == "X" or loser == "O")
                            and replay.outcome == "in_progress"
                            and List.len(items) > 0
                            and !(a != 0 and b == 0)
                            and (a != 0 or solo_raw == 1 or loser == turn(replay))
                            and (solo_raw == 0 or loser == "X"))
                    if c >= 25 or !seats_ok or List.len(items) > 25 or !bounds_ok
                        or !solo_ok or !forfeit_ok or !valid_note(note, candidate, a, b) {
                        init(0)
                    } else if snapshot(candidate) == s {
                        candidate
                    } else {
                        init(0)
                    }
                }
            }
        }
    }

# Oracles: a hand-played horizontal finish, direction reversal every two
# turns, and the invariant that drift permutes a row without losing buoys.
run_keys : List(Str) -> Model
run_keys = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

victory = run_keys(["x", "s", "x", "w", "d", "d", "x", "s", "x", "w", "x", "s", "x", "w", "d", "d", "x"])

expect victory.outcome == "X" and List.len(victory.moves) == 7
expect Str.contains(records(victory), "\"board\":\"XXXX.")
expect {
    late = update(victory, 1, "x")
    fresh = update(victory, 1, "reset")
    Str.starts_with(late.note, "ERROR:") and late.board == victory.board and late.moves == victory.moves
    and List.len(fresh.moves) == 0 and fresh.attempt == 1 and fresh.cursor == 7
    and fresh.wins_x == 1 and fresh.level == 3 and !east(fresh, 0)
}
expect restore(snapshot(victory)) == victory
expect {
    pair = run_keys(["x", "s", "x"])
    at(pair.board, 1) == "X" and at(pair.board, 9) == "O" and !east(pair, 0)
}
expect List.all([0, 1, 2, 3, 4], |row| drift(drift(victory.board, row, Bool.True), row, Bool.False) == victory.board)
expect {
    used = run_keys(["z", "s", "x", "d"])
    refused = update(used, 1, "z")
    !used.anchor_x and used.anchor_o and Str.starts_with(refused.note, "ERROR:")
    and refused.moves == used.moves and refused.board == used.board
    and restore(snapshot(used)) == used
}

# Oracle: only the current seat can place, steer or complete a live match.
expect {
    lobby = update(init(0), 17, "p")
    paired = update(lobby, 19, "p")
    moved = update(paired, 17, "x")
    Str.starts_with(update(lobby, 17, "x").note, "ERROR:") and update(lobby, 17, "x").moves == lobby.moves
    and Str.starts_with(update(lobby, 17, "p").note, "ERROR:") and update(lobby, 17, "p").second == 0
    and Str.starts_with(update(paired, 19, "d").note, "ERROR:") and update(paired, 19, "d").cursor == paired.cursor
    and Str.starts_with(update(moved, 17, "x").note, "ERROR:") and update(moved, 17, "x").moves == moved.moves
    and Str.starts_with(update(moved, 17, "reset").note, "ERROR:") and update(moved, 17, "reset").moves == moved.moves
    and Str.starts_with(update(moved, 23, "x").note, "ERROR:") and update(moved, 23, "x").moves == moved.moves
    and Str.starts_with(update(moved, 19, "f").note, "ERROR:") and update(moved, 19, "f").moves == moved.moves
    and update(moved, 0, "x") == moved and update(moved, 19, "tick") == moved
    and restore(snapshot(moved)) == moved
    and List.len(update(moved, 19, "x").moves) == 2
}

# Oracle: only canonical legal transcripts are checkpoints.
expect restore("garbage") == init(0)
expect restore(snapshot({ ..victory, cursor: 25 })) == init(0)
expect restore(snapshot({ ..victory, moves: [25, 0] })) == init(0)
expect restore(snapshot({ ..victory, moves: [0, 1, 2, 3, 4, 5, 6], first: 3, second: 3 })) == init(0)

# Solo CPU oracles: f answers with an O move, the CPU takes an immediate
# win, and a solo game replays canonically.
solo_tide : Model
solo_tide = run_keys(["f", "s", "f"])
expect List.len(solo_tide.moves) == 4 and restore(snapshot(solo_tide)) == solo_tide
expect {
    o_threat = { ..init(0), board: List.concat(["O", "O", "O", ".", "."], List.repeat(".", 20)), moves: [0] }
    place(o_threat, cpu_code(o_threat)).outcome == "O"
}
expect Str.contains(view(init(0)), "solo vs CPU")

# Solo games played to completion through the text path: the gc3 line
# beats the CPU, the fc4 line loses to it, and mashing f alone (cursor
# auto-advances to empty water) also reaches a result instead of
# stalling on an occupied cell.
solo_win = run_keys(["gc3", "fc2", "fe2", "fb4", "fa5", "fc4", "fe5"])
expect solo_win.outcome == "X" and List.len(solo_win.moves) == 13 and restore(snapshot(solo_win)) == solo_win
expect {
    late = update(solo_win, 1, "f")
    rematch = update(solo_win, 1, "rematch")
    Str.starts_with(late.note, "ERROR:") and late.moves == solo_win.moves and late.board == solo_win.board
    and List.len(rematch.moves) == 0 and rematch.attempt == 1 and rematch.cursor == 7
    and rematch.wins_x == 1 and rematch.level == 3 and !rematch.solo
}
solo_lose = run_keys(["fc4", "fe5", "gc4", "fe1"])
expect solo_lose.outcome == "O" and List.len(solo_lose.moves) == 8 and restore(snapshot(solo_lose)) == solo_lose
expect {
    mashed = run_keys(["f", "f", "f", "f", "f"])
    eased = update(mashed, 1, "reset")
    mashed.outcome == "O" and List.len(mashed.moves) == 10
    and List.len(eased.moves) == 0 and eased.attempt == 1 and eased.wins_o == 1 and eased.level == 1
}

# The CPU blocks an immediate X four instead of chasing its own score,
# and f/g on O's turn are loud ERRORs rather than the CPU playing X.
expect {
    threat_board = { ..init(0), board: List.concat(["X", "X", "X", ".", "."], List.repeat(".", 20)), moves: [0] }
    blocked = place(threat_board, cpu_code(threat_board))
    cpu_code(threat_board) == 28
    and !List.any(List.map_with_index(List.repeat(0, 50), |_v, c| c), |c| place(blocked, c).outcome == "X")
    and Str.contains(view(threat_board), "X threatens four")
}
expect {
    o_turn = run_keys(["x"])
    Str.starts_with(update(o_turn, 1, "f").note, "ERROR:")
    and Str.starts_with(update(o_turn, 1, "g").note, "ERROR:")
    and update(o_turn, 1, "f").moves == o_turn.moves
    and update(o_turn, 1, "banana").board == o_turn.board
}

# Text commands share the button path: case, spacing, words, arrows and
# named cells all land on the same transitions as the single keys.
expect run_keys(["Down", "Right", " PLACE "]) == run_keys(["s", "d", "x"])
expect run_keys(["S", "arrowright", "enter"]) == run_keys(["s", "d", "x"])
expect run_keys(["c3"]).moves == [12] and run_keys(["C3!"]).moves == [37]
expect {
    anchored = run_keys(["c3!", "c3"])
    List.len(anchored.moves) == 1 and !anchored.anchor_x and anchored.anchor_o
    and Str.starts_with(anchored.note, "ERROR:")
}
expect run_keys(["solo"]) == run_keys(["f"]) and run_keys(["pair"]) == run_keys(["p"])

# Scoreboard, tide countdown, button row and ERROR feedback are visible.
expect score_side(run_keys(["x"]).board, "X") == 4 and score_side(init(0).board, "O") == 0
expect Str.contains(view(init(0)), "Buttons: s d x z f g p hint\n")
expect Str.contains(view(init(0)), "Score  X:0  O:0") and Str.contains(view(init(0)), "tide reverses in 2")
expect Str.contains(view(run_keys(["z"])), "Cursor is on X at a1")
expect Str.contains(view({ ..init(0), anchor_x: Bool.False }), "X anchor is spent")
expect Str.contains(view(solo_lose), "O wins") and Str.contains(view(solo_lose), "next or reset")
expect Str.contains(records(solo_win), "\"score_x\":") and Str.contains(records(solo_win), "\"cursor\":")

# A finished paired game rematches with seats swapped; a stranger cannot
# reset it, and an empty paired lobby can still be cancelled by a seat.
expect {
    finished_pair = { ..victory, first: 17, second: 19 }
    lobby = update(update(init(0), 17, "p"), 19, "p")
    rematch = update(finished_pair, 19, "reset")
    cancelled = update(lobby, 17, "reset")
    rematch.first == 19 and rematch.second == 17 and List.len(rematch.moves) == 0
    and rematch.attempt == 1 and rematch.wins_x == 1 and rematch.level == 3
    and Str.starts_with(update(finished_pair, 23, "reset").note, "ERROR:")
    and update(finished_pair, 23, "reset").moves == finished_pair.moves
    and cancelled.first == 0 and cancelled.second == 0 and cancelled.attempt == 0
    and List.len(cancelled.moves) == 0
}

# A full board with no four either way is a draw.
expect {
    full = List.map(Str.to_utf8("XOOXXOXXOOOOOXOOOXXXXXOXX"), |b| if b == 88 { "X" } else { "O" })
    List.len(full) == 25 and result(full, 25) == "draw"
}

# Arcade lines: GOAL/DANGER/SCORE/GRADE are always visible, a win
# grades by priced penalty, a draw C, a loss F.
expect Str.contains(view(init(0)), "GOAL: four buoys")
    and Str.contains(view(init(0)), "DANGER: none")
    and Str.contains(view(init(0)), "SCORE: 125 pts")
    and Str.contains(view(init(0)), "GRADE: projected S")
    and Str.contains(view(init(0)), "hint debt 0/9, hints left 2")
expect grade_label(solo_win) == "S" and score_points(solo_win) == 125
    and grade_label(solo_lose) == "F" and score_points(solo_lose) == 0
    and Str.contains(view(solo_lose), "GRADE: F")
    and Str.contains(records(solo_win), "\"grade\":\"S\"")
    and Str.contains(records(solo_win), "\"wins_x\":1")
expect {
    drawn = { ..init(0), outcome: "draw", moves: [0] }
    next = update(drawn, 1, "next")
    grade_label(drawn) == "C" and score_points(drawn) == 25
    and next.level == 2 and next.draws == 1 and next.attempt == 1 and List.len(next.moves) == 0
}

# Buttons are verbatim and state-aware in every key state, and every
# label shown at the start actually fires.
expect List.all(["s", "d", "x", "z", "f", "g", "p", "hint"], |token| update(init(0), 1, token) != init(0))
expect Str.contains(view(run_keys(["x"])), "Buttons: s d x z hint undo quit reset\n")
    and Str.contains(view(update(init(0), 17, "p")), "Buttons: p reset\n")
    and Str.contains(view(solo_win), "Buttons: next undo reset\n")
expect {
    paired = update(update(init(0), 17, "p"), 19, "p")
    moved = update(paired, 17, "x")
    quit = update(run_keys(["f"]), 1, "quit")
    Str.contains(view(paired), "Buttons: s d x z hint reset\n")
    and Str.contains(view(moved), "Buttons: s d x z hint undo quit\n")
    and Str.contains(view(quit), "Buttons: next reset\n")
    and quit.outcome == "O" and quit.forfeited and grade_label(quit) == "F"
}
expect run_keys(["[s]", "[d]", "[x]"]) == run_keys(["s", "d", "x"])

# Junk and inapplicable input: loud ERROR, zero game-state change, and
# junk never triggers a CPU reply.
expect {
    solo = run_keys(["f"])
    junk = update(solo, 1, "banana")
    Str.starts_with(junk.note, "ERROR:") and Str.contains(view(junk), "ERROR:")
    and junk.board == solo.board and junk.moves == solo.moves and junk.cursor == solo.cursor
    and junk.hint_debt == solo.hint_debt and junk.outcome == solo.outcome
    and List.len(solo.moves) == 2
}
expect Str.starts_with(update(init(0), 1, "").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "w").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "a").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "reset").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "quit").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "next").note, "ERROR:")
    and Str.starts_with(update(init(0), 1, "undo").note, "ERROR:")
    and update(init(0), 1, "tick") == init(0)

# Hints are capped per game and priced: debt survives reset, quit,
# next and restore, so resetting cannot refund a hint.
expect {
    hinted = update(init(0), 1, "hint")
    twice = update(hinted, 1, "hint")
    refused = update(twice, 1, "hint")
    hinted.hint_debt == 1 and hinted.hints_used == 1 and List.len(hinted.moves) == 0
    and Str.starts_with(hinted.note, "Hint: play ")
    and twice.hint_debt == 2 and twice.hints_used == 2
    and Str.starts_with(refused.note, "ERROR:") and refused.hint_debt == 2
    and restore(snapshot(hinted)) == hinted
    and Str.starts_with(update({ ..init(0), level: 4 }, 1, "hint").note, "ERROR:")
}
expect {
    played = update(update(init(0), 1, "hint"), 1, "f")
    reset = update(played, 1, "reset")
    quit = update(played, 1, "quit")
    next = update(quit, 1, "next")
    reset.hint_debt == 1 and reset.hints_used == 0 and reset.attempt == 1 and reset.cursor == 7
    and !east(reset, 0) and List.len(reset.moves) == 0
    and restore(snapshot(reset)) == reset
    and quit.outcome == "O" and quit.forfeited and quit.hint_debt == 1
    and Str.starts_with(update(quit, 1, "undo").note, "ERROR:")
    and restore(snapshot(quit)) == quit
    and next.hint_debt == 1 and next.wins_o == 1 and next.level == 1 and next.attempt == 1
}

# Undo takes back both solo plies, costs grade, and never refunds a
# hint; a solo loss eases the level on next (never escalates).
expect {
    undone = update(run_keys(["f"]), 1, "undo")
    hinted_undo = update(update(update(init(0), 1, "hint"), 1, "f"), 1, "undo")
    hotseat_undo = update(run_keys(["x", "s", "x"]), 1, "undo")
    eased = update(solo_lose, 1, "next")
    List.len(undone.moves) == 0 and undone.undos == 1 and undone.solo
    and List.len(hinted_undo.moves) == 0 and hinted_undo.hint_debt == 1
    and hinted_undo.hints_used == 1 and hinted_undo.undos == 1
    and List.len(hotseat_undo.moves) == 1 and hotseat_undo.undos == 1
    and eased.level == 1 and eased.wins_o == 1 and eased.attempt == 1
}

# Paired hint/undo/quit honour the seats: hint only on your turn, undo
# only by the last mover, quit only by a seat (and it forfeits).
expect {
    paired = update(update(init(0), 17, "p"), 19, "p")
    moved = update(paired, 17, "x")
    Str.starts_with(update(moved, 17, "hint").note, "ERROR:")
    and update(moved, 19, "hint").hint_debt == 1
    and Str.starts_with(update(moved, 19, "undo").note, "ERROR:")
    and List.len(update(moved, 17, "undo").moves) == 0
    and Str.starts_with(update(moved, 23, "quit").note, "ERROR:")
    and update(moved, 19, "quit").outcome == "X"
    and update(moved, 19, "quit").forfeited
}

# Legacy snapshots restore unchanged and the fresh snapshot is
# byte-identical to the legacy v1 form; forged arcade values are
# bounds-checked and restart instead of overflowing.
expect snapshot(init(0)) == "{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"0\",\"moves\":[]}"
expect {
    legacy = restore("{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"1\",\"moves\":[\"0\"]}")
    legacy.moves == [0] and legacy.cursor == 1 and at(legacy.board, 1) == "X"
    and legacy.level == 2 and legacy.hint_debt == 0 and legacy.attempt == 0
}
expect restore(snapshot({ ..init(0), hint_debt: 99 })) == init(0)
    and restore(snapshot({ ..init(0), level: 99 })) == init(0)
    and restore(snapshot({ ..init(0), attempt: 10000 })) == init(0)
    and restore(snapshot({ ..init(0), hints_used: 3 })) == init(0)
    and restore(snapshot({ ..init(0), note: "Forged text" })) == init(0)
    and restore(snapshot({ ..init(0), outcome: "O", forfeited: Bool.True })) == init(0)

expect {
    saved = "{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"13\",\"moves\":[],\"debt\":\"1\",\"undos\":\"1\",\"attempt\":\"1\",\"solo\":\"1\"}"
    snapshot(restore(saved)) == saved
    and restore("{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"13\",\"moves\":[],\"solo\":\"1\"}") == init(0)
}

expect {
    undone = run_keys(["f", "undo"])
    manual = update(undone, 1, "x")
    quit = update(manual, 1, "quit")
    paired = update(undone, 1, "p")
    manual.solo and turn(manual) == "O" and restore(snapshot(manual)) == manual
    and quit.forfeited and quit.outcome == "O" and restore(snapshot(quit)) == quit
    and !paired.solo and paired.first == 1 and restore(snapshot(paired)) == paired
    and restore(snapshot({ ..manual, undos: 0 })) == init(0)
}

# Oracle: the reserved launch starts at seed zero with no live inputs.
# Ordinary saves stay compatible and participant commands survive restore.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "x")
    lobby = update(local_start, 1, "p")
    rematch = update({ ..victory, local_only: Bool.True }, 1, "next")
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and restore(snapshot(played)) == played
    and wants(played) == wants(local_start)
    and wants(update(played, 1, "reset")) == wants(local_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and List.len(played.moves) == 1
    and update(played, 1, "undo").local_only
    and update(lobby, 1, "restart").local_only
    and rematch.local_only and rematch.attempt == 1
    and restore(snapshot(rematch)) == rematch
}

# Oracle: OptionalCap refusal suppresses players in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":true}")
    Str.contains(wants(active), "players")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "players")
        and Str.contains(wants(granted), "players")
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
