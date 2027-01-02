# Crown Crossing. Each pawn advances one rank on every legal move,
# so even without captures there are at most 8 * 3 steps.
# Solo arcade: you are A (moving up), the CPU plays B and replies
# immediately. Three levels: the CPU first grabs crowns/captures,
# then blocks your crown, then looks one reply ahead. Win a court
# to unlock Next; Reset keeps the level you are on. Hints cost
# score and are capped at three per court, so the hint oracle
# cannot be farmed once the score floors at zero.
import lib.RocText
import primitives.Cohort

Model : {
    board : List(Str),
    cursor : U64,
    moves : List(U64),
    outcome : Str,
    note : Str,
    level : U64,
    notice : U64,
    notice_arg : U64,
    hints : U64,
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
}

init : U64 -> Model
init = |_seed| {
    board: [
        "B", "B", "B", "B",
        ".", ".", ".", ".",
        ".", ".", ".", ".",
        "A", "A", "A", "A",
    ],
    cursor: 12,
    moves: [],
    outcome: "in_progress",
    note: "Reach the far rank or block all",
    level: 1,
    notice: 0,
    notice_arg: 0,
    hints: 0,
    difficulty: "normal",
}

fresh : U64 -> Model
fresh = |level| { ..init(0), level: level }

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

pawns : List(Str), Str -> U64
pawns = |board, side| List.len(List.keep_if(board, |mark| mark == side))

# Every note the game can show, by code. Snapshot C2 stores the code
# and argument, so feedback survives a save/restore round trip.
# 0 goal, 1 crowned, 2 blocked win, 3 capture, 4 no pawn under [],
# 5/6/7 walk/take-left/take-right unavailable, 8 court edge,
# 9 unknown command, 10 help, 11 hint (arg = move code), 12 level
# banner (arg = level), 13 Next locked, 14 level usage, 15 match
# over, 17 bad square, 18 A captured, 19 both sides captured,
# 20 hints exhausted, 21 hint repeated (arg = move code, no
# extra charge). Code 16 is unused and never restored.
square_name : U64 -> Str
square_name = |i| {
    file = if i % 4 == 0 { "a" } else if i % 4 == 1 { "b" } else if i % 4 == 2 { "c" } else { "d" }
    rank = 4 - i / 4
    "${file}${rank.to_str()}"
}

note_for : U64, U64, U64 -> Str
note_for = |code, arg, level|
    if code == 1 and arg == 0 and level >= 3 { "A crowned! Champion of the court" }
    else if code == 1 and arg == 0 { "A crowned! Press Next for the next court" }
    else if code == 1 { "B crowned - Reset for a rematch" }
    else if code == 2 and arg == 0 and level >= 3 { "A wins - B is blocked! Champion" }
    else if code == 2 and arg == 0 { "A wins - B is blocked! Press Next" }
    else if code == 2 { "B wins - A is blocked. Reset for a rematch" }
    else if code == 3 and arg == 0 { "A captured a rival pawn" }
    else if code == 3 { "B captured a rival pawn" }
    else if code == 4 { "No A pawn under [] - move WASD to one" }
    else if code == 5 { "Walk blocked - the square ahead is not empty" }
    else if code == 6 { "No rival to take on the left" }
    else if code == 7 { "No rival to take on the right" }
    else if code == 8 { "Edge of the court" }
    else if code == 9 { "Unknown command - try help" }
    else if code == 10 { "WASD select, Walk/Take L/Take R move, Hint (-15, max 3), Next/Reset, level 1-3" }
    else if code == 11 or code == 21 {
        action = if arg / 16 == 0 { "Walk" } else if arg / 16 == 1 { "Take L" } else { "Take R" }
        if code == 11 { "Hint: pawn ${square_name(arg % 16)} - ${action}" }
        else { "Already hinted: pawn ${square_name(arg % 16)} - ${action} (no extra charge)" }
    }
    else if code == 12 and arg == 2 { "Level 2 - the CPU blocks your crown" }
    else if code == 12 and arg == 3 { "Level 3 - the CPU looks a reply ahead" }
    else if code == 12 { "Level 1 - the CPU grabs crowns and captures" }
    else if code == 13 and arg == 2 { "Champion! Reset to defend level 3" }
    else if code == 13 and arg == 1 { "B took this court - Reset for a rematch" }
    else if code == 13 { "Win this court to unlock Next" }
    else if code == 14 { "Usage: level 1, level 2 or level 3" }
    else if code == 15 { "Match over - Next or Reset" }
    else if code == 17 { "Select a square like b1 (files a-d, ranks 1-4)" }
    else if code == 18 { "A captured; B replied" }
    else if code == 19 { "Both sides captured a pawn" }
    else if code == 20 { "No hints left this court (3 used) - Reset restores hints" }
    else { "Reach the far rank or block all" }

with_notice : Model, U64, U64 -> Model
with_notice = |m, code, arg| { ..m, notice: code, notice_arg: arg, note: note_for(code, arg, m.level) }

# Straight, screen-left capture, screen-right capture. Return the
# sentinel 16 when a file wraps, a pawn is pinned or a target is wrong.
target : List(Str), Str, U64, U64 -> U64
target = |board, side, i, action| {
    a = side == "A"
    if i >= 16 or at(board, i) != side or action > 2 {
        16
    } else if (a and i < 4) or (!a and i >= 12) {
        16
    } else if (action == 1 and i % 4 == 0) or (action == 2 and i % 4 == 3) {
        16
    } else {
        step = if a { i - 4 } else { i + 4 }
        dst = if action == 0 { step } else if action == 1 { step - 1 } else { step + 1 }
        expected = if action == 0 { "." } else if a { "B" } else { "A" }
        if at(board, dst) == expected { dst } else { 16 }
    }
}

mobile : List(Str), Str -> Bool
mobile = |board, side| {
    choices = List.map_with_index(board, |mark, i|
        mark == side and List.any([0, 1, 2], |action| target(board, side, i, action) < 16))
    List.any(choices, |ok| ok)
}

# Low four bits give the source. Each action has its own bank of 16.
commit : Model, U64 -> Model
commit = |m, code| {
    side = turn(m)
    src = code % 16
    action = code / 16
    dst = target(m.board, side, src, action)
    if m.outcome != "in_progress" or dst >= 16 {
        m
    } else {
        board = List.map_with_index(m.board, |pawn, i|
            if i == src { "." } else if i == dst { side } else { pawn })
        rival = if side == "A" { "B" } else { "A" }
        crowned = if side == "A" { dst < 4 } else { dst >= 12 }
        trapped = !mobile(board, rival)
        outcome = if crowned or trapped { side } else { "in_progress" }
        base = { ..m, board: board, cursor: dst, moves: List.append(m.moves, code), outcome: outcome }
        side_num = if side == "A" { 0 } else { 1 }
        if crowned { with_notice(base, 1, side_num) }
        else if trapped { with_notice(base, 2, side_num) }
        else if action > 0 { with_notice(base, 3, side_num) }
        else { with_notice(base, 0, 0) }
    }
}

# Can A win on the very next move from this board?
a_threat : List(Str) -> Bool
a_threat = |board| {
    template = { ..init(0), board: board }
    choices = List.map_with_index(board, |_mark, src|
        List.any([0, 1, 2], |action| commit(template, src + action * 16).outcome == "A"))
    List.any(choices, |ok| ok)
}

progress : List(Str), U64 -> U64
progress = |board, scale|
    List.fold_with_index(board, 0, |acc, mark, i|
        if mark == "A" { acc + (3 - i / 4) * scale } else { acc })

# Value of A's best reply from this board, for the level-3 CPU.
a_best : List(Str) -> U64
a_best = |board| {
    template = { ..init(0), board: board }
    List.fold(List.map_with_index(board, |_pawn, i| i), 0, |best, src|
        List.fold([0, 1, 2], best, |acc, action| {
            dst = target(board, "A", src, action)
            if dst >= 16 {
                acc
            } else {
                after = commit(template, src + action * 16)
                won = if after.outcome == "A" { 1000 } else { 0 }
                took = if action > 0 { 40 } else { 0 }
                near = if dst < 8 { 20 } else { 0 }
                value = won + took + (12 - dst) + near + progress(after.board, 3)
                if value > acc { value } else { acc }
            }
        }))
}

# CPU (side B) choice over every legal code. Level 1 prefers a
# crown, then a capture, then advancing. Level 2 also avoids
# letting A crown next and builds its own crown threat. Level 3
# subtracts the value of A's best reply. Offsets keep scores
# positive so U64 subtraction never underflows.
cpu_code : Model -> U64
cpu_code = |m|
    List.fold(List.map_with_index(m.board, |_pawn, i| i), { code: 48, score: 0 }, |best, src|
        List.fold([0, 1, 2], best, |acc, action| {
            dst = target(m.board, "B", src, action)
            if dst >= 16 {
                acc
            } else {
                code = src + action * 16
                after = commit(m, code)
                won = if after.outcome == "B" { 1 } else { 0 }
                took = if action > 0 { 40 } else { 0 }
                candidate_score = if m.level == 1 {
                    won * 100 + took + dst
                } else if m.level == 2 {
                    exposed = if after.outcome == "in_progress" and a_threat(after.board) { 90 } else { 0 }
                    threat = if dst >= 8 { 10 } else { 0 }
                    500 + won * 200 + took + dst * 2 + threat - exposed
                } else {
                    reply = if after.outcome == "in_progress" { a_best(after.board) } else { 0 }
                    2000 + won * 1000 + took + dst * 2 - reply
                }
                if candidate_score > acc.score { { code: code, score: candidate_score } } else { acc }
            }
        })).code

# The CPU reply to a position where B is to play. The player's
# cursor is preserved, and a capture by each side is reported
# as one combined notice instead of hiding A's capture.
cpu_reply : Model -> Model
cpu_reply = |after| {
    replied = { ..commit(after, cpu_code(after)), cursor: after.cursor }
    if replied.outcome != "in_progress" {
        replied
    } else if after.notice == 3 and replied.notice == 3 {
        with_notice(replied, 19, 0)
    } else if after.notice == 3 {
        with_notice(replied, 18, 0)
    } else {
        replied
    }
}

# One player move plus the CPU reply. `commit` stays pure so
# snapshot replay (which records both sides' moves) is unchanged.
solo : Model, U64 -> Model
solo = |m, code| {
    after = commit(m, code)
    if after.outcome != "in_progress" or turn(after) != "B" {
        after
    } else {
        cpu_reply(after)
    }
}

# A restored transcript that stops after A's move (an old save,
# or a hand-forged one) is not a solo position: B is to play and
# pressing Walk used to hand the CPU a free move. Complete the
# turn with the CPU reply instead of trusting the parity.
complete_turn : Model -> Model
complete_turn = |m|
    if m.outcome == "in_progress" and turn(m) == "B" { cpu_reply(m) } else { m }

# Does B threaten to crown (kind 0) or capture (kind 1) next?
b_threat : List(Str), U64 -> Bool
b_threat = |board, kind| {
    choices = List.map_with_index(board, |mark, i|
        mark == "B" and List.any([0, 1, 2], |action| {
            dst = target(board, "B", i, action)
            wanted = if kind == 0 { dst >= 12 } else { action > 0 }
            dst < 16 and wanted
        }))
    List.any(choices, |ok| ok)
}

# Advice for A: a crown, then a capture, then blocking B's
# crown, then advancing, judged after the CPU reply so the hint
# does not walk into a capture or a CPU win. Costs 15 score
# points per use, at most three uses per court. The 1000 offset
# keeps scores positive under the CPU-win penalty.
best_code : Model -> U64
best_code = |m|
    List.fold(List.map_with_index(m.board, |_pawn, i| i), { code: 48, score: 0 }, |best, src|
        List.fold([0, 1, 2], best, |acc, action| {
            dst = target(m.board, "A", src, action)
            if dst >= 16 {
                acc
            } else {
                code = src + action * 16
                after = commit(m, code)
                replied = solo(m, code)
                won = if after.outcome == "A" { 1000 } else { 0 }
                took = if action > 0 { 40 } else { 0 }
                blocked = if b_threat(m.board, 0) and !b_threat(after.board, 0) { 30 } else { 0 }
                lost = if replied.outcome == "B" { 500 } else { 0 }
                candidate_score = 1000 + won + took + blocked + (12 - dst)
                    + progress(replied.board, 2) + pawns(replied.board, "A") * 15
                    + (4 - pawns(replied.board, "B")) * 10 - lost
                if candidate_score > acc.score { { code: code, score: candidate_score } } else { acc }
            }
        })).code

# Performance points before the level bonus: advancement, captures
# and surviving pawns, plus 100 for a win, minus 2 per recorded
# move (both sides) and 15 per hint.
base_score : Model -> U64
base_score = |m| {
    win_bonus = if m.outcome == "A" { 100 } else { 0 }
    earned = progress(m.board, 10) + (4 - pawns(m.board, "B")) * 25
        + pawns(m.board, "A") * 5 + win_bonus
    penalty = List.len(m.moves) * 2 + m.hints * 15
    if earned > penalty { earned - penalty } else { 0 }
}

# The level bonus is paid only for winning the court: jumping
# straight to level 3 used to bank 100 unearned points before a
# single move was played.
score : Model -> U64
score = |m| base_score(m) + (if m.outcome == "A" { (m.level - 1) * 50 } else { 0 })

grade : Model -> Str
grade = |m| {
    perf = base_score(m)
    if m.outcome == "A" {
        if perf >= 175 { "S" } else if perf >= 140 { "A" } else if perf >= 110 { "B" } else { "C" }
    } else if m.outcome == "B" {
        if perf >= 50 { "C" } else if perf >= 25 { "D" } else { "F" }
    } else {
        "-"
    }
}

# Text box, Quake terminal and the button deck all land here: trim,
# lowercase, drop button brackets and collapse inner spaces, so
# "[Take L]", "take  left" and "z" are the same command.
normalize : Str -> Str
normalize = |key| {
    lowered = RocText.lowercase(RocText.trim(key))
    spaced = Str.join_with(Str.split_on(Str.join_with(Str.split_on(lowered, "_"), " "), "-"), " ")
    unbracketed = RocText.drop_suffix(RocText.drop_prefix(spaced, "["), "]")
    parts = List.keep_if(Str.split_on(RocText.trim(unbracketed), " "), |tok| tok != "")
    RocText.drop_suffix(RocText.drop_suffix(Str.join_with(parts, " "), "."), "!")
}

part : List(Str), U64 -> Str
part = |parts, i| match List.get(parts, i) {
    Ok(tok) => tok
    Err(_) => ""
}

# Square like "b1" (file a-d, rank 1 at A's home row) or sentinel 16.
parse_square : Str -> U64
parse_square = |cmd| {
    bytes = Str.to_utf8(cmd)
    if List.len(bytes) != 2 {
        16
    } else {
        file = match List.get(bytes, 0) {
            Ok(b) => b
            Err(_) => 0
        }
        rank = match List.get(bytes, 1) {
            Ok(b) => b
            Err(_) => 0
        }
        if file >= 97 and file <= 100 and rank >= 49 and rank <= 52 {
            (4 - (rank - 48).to_u64()) * 4 + (file - 97).to_u64()
        } else {
            16
        }
    }
}

is_walk : Str -> Bool
is_walk = |cmd| List.any(["x", "walk", "forward", "step", "move", "straight", "confirm", "enter"], |o| o == cmd)

is_take_l : Str -> Bool
is_take_l = |cmd| List.any(["z", "take l", "take left", "capture l", "capture left", "take-left"], |o| o == cmd)

is_take_r : Str -> Bool
is_take_r = |cmd| List.any(["f", "take r", "take right", "capture r", "capture right", "take-right"], |o| o == cmd)

# Cursor direction: 0 up, 1 left, 2 down, 3 right, 4 not a direction.
direction : Str -> U64
direction = |cmd|
    if List.any(["w", "up", "north", "arrowup", "arrow up"], |o| o == cmd) { 0 }
    else if List.any(["a", "left", "west", "arrowleft", "arrow left"], |o| o == cmd) { 1 }
    else if List.any(["s", "down", "south", "arrowdown", "arrow down"], |o| o == cmd) { 2 }
    else if List.any(["d", "right", "east", "arrowright", "arrow right"], |o| o == cmd) { 3 }
    else { 4 }

# Moving the cursor clears stale feedback, but keeps the last
# move's note (a capture report stays until you act again).
select_cursor : Model, U64 -> Model
select_cursor = |m, cursor| {
    base = if m.notice >= 4 { with_notice(m, 0, 0) } else { m }
    { ..base, cursor: cursor }
}

move_cursor : Model, U64 -> Model
move_cursor = |m, dir|
    if dir == 0 and m.cursor >= 4 { select_cursor(m, m.cursor - 4) }
    else if dir == 1 and m.cursor % 4 > 0 { select_cursor(m, m.cursor - 1) }
    else if dir == 2 and m.cursor < 12 { select_cursor(m, m.cursor + 4) }
    else if dir == 3 and m.cursor % 4 < 3 { select_cursor(m, m.cursor + 1) }
    else { with_notice(m, 8, 0) }

attempt : Model, U64 -> Model
attempt = |m, action|
    if at(m.board, m.cursor) != "A" {
        with_notice(m, 4, 0)
    } else if target(m.board, "A", m.cursor, action) >= 16 {
        with_notice(m, 5 + action, 0)
    } else {
        solo(m, m.cursor + action * 16)
    }

hint_cmd : Model -> Model
hint_cmd = |m|
    if m.notice == 11 or m.notice == 21 {
        # Repeating the same hint (a double-tapped button) must
        # not charge 15 points again for identical advice.
        with_notice(m, 21, m.notice_arg)
    } else if m.hints >= 3 {
        with_notice(m, 20, 0)
    } else {
        code = best_code(m)
        if code >= 48 {
            with_notice(m, 4, 0)
        } else {
            base = with_notice(m, 11, code)
            { ..base, cursor: code % 16, hints: m.hints + 1 }
        }
    }

next_cmd : Model -> Model
next_cmd = |m|
    if m.outcome == "A" and m.level < 3 {
        with_notice(fresh(m.level + 1), 12, m.level + 1)
    } else if m.outcome == "A" {
        with_notice(m, 13, 2)
    } else if m.outcome == "B" {
        with_notice(m, 13, 1)
    } else {
        with_notice(m, 13, 0)
    }

level_cmd : Model, List(Str), Str -> Model
level_cmd = |m, parts, cmd| {
    wanted = if cmd == "easy" { 1 }
        else if cmd == "normal" { 2 }
        else if cmd == "hard" { 3 }
        else if cmd == "level1" or cmd == "lvl1" { 1 }
        else if cmd == "level2" or cmd == "lvl2" { 2 }
        else if cmd == "level3" or cmd == "lvl3" { 3 }
        else if part(parts, 1) == "1" { 1 }
        else if part(parts, 1) == "2" { 2 }
        else if part(parts, 1) == "3" { 3 }
        else { 0 }
    if wanted == 0 {
        with_notice(m, 14, 0)
    } else {
        with_notice(fresh(wanted), 12, wanted)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, key| {
    cmd = normalize(key)
    parts = List.keep_if(Str.split_on(cmd, " "), |tok| tok != "")
    if pid != 1 or cmd == "tick" {
        # Only player 1 drives A; system ticks and any other
        # seat must not move A's pawns or spend hints.
        m
    } else if cmd == "" {
        with_notice(m, 9, 0)
    } else if List.any(["reset", "restart", "rematch"], |o| o == cmd) {
        # Restart preserves the level setup, and says so above
        # level 1 instead of silently dropping back a court.
        if m.level > 1 { with_notice(fresh(m.level), 12, m.level) } else { fresh(1) }
    } else if List.any(["help", "?", "commands"], |o| o == cmd) {
        with_notice(m, 10, 0)
    } else if List.any(["easy", "normal", "hard", "level1", "level2", "level3", "lvl1", "lvl2", "lvl3"], |o| o == cmd)
        or part(parts, 0) == "level" or part(parts, 0) == "lvl" {
        level_cmd(m, parts, cmd)
    } else if List.any(["next", "continue"], |o| o == cmd) {
        next_cmd(m)
    } else if m.outcome != "in_progress" {
        known = direction(cmd) < 4 or is_walk(cmd) or is_take_l(cmd) or is_take_r(cmd)
            or cmd == "hint" or parse_square(cmd) < 16 or part(parts, 0) == "select"
        if known { with_notice(m, 15, 0) } else { with_notice(m, 9, 0) }
    } else if direction(cmd) < 4 {
        move_cursor(m, direction(cmd))
    } else if is_walk(cmd) {
        attempt(m, 0)
    } else if is_take_l(cmd) {
        attempt(m, 1)
    } else if is_take_r(cmd) {
        attempt(m, 2)
    } else if List.any(["hint", "advice", "suggest"], |o| o == cmd) {
        hint_cmd(m)
    } else if part(parts, 0) == "select" or part(parts, 0) == "go" {
        square = parse_square(part(parts, 1))
        if square < 16 { select_cursor(m, square) } else { with_notice(m, 17, 0) }
    } else if parse_square(cmd) < 16 {
        select_cursor(m, parse_square(cmd))
    } else {
        with_notice(m, 9, 0)
    }
}

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${turn(m)} to play" }
    else { "${m.outcome} wins" }

legal_hint : Model -> Str
legal_hint = |m| {
    side = turn(m)
    if m.outcome == "A" and m.level < 3 {
        "Next or Reset to play again"
    } else if m.outcome != "in_progress" {
        "Reset or pick a level to play again"
    } else if at(m.board, m.cursor) != side {
        "Move [] to a ${side} pawn"
    } else {
        x = if target(m.board, side, m.cursor, 0) < 16 { "x walk " } else { "" }
        z = if target(m.board, side, m.cursor, 1) < 16 { "z take L " } else { "" }
        f = if target(m.board, side, m.cursor, 2) < 16 { "f take R" } else { "" }
        if x == "" and z == "" and f == "" { "Blocked / choose another pawn" }
        else { "${x}${z}${f}" }
    }
}

# Can B win on the very next move, by crowning or by blocking?
b_wins_next : List(Str) -> Bool
b_wins_next = |board| {
    template = { ..init(0), board: board, moves: [0] }
    choices = List.map_with_index(board, |_mark, src|
        List.any([0, 1, 2], |action| commit(template, src + action * 16).outcome == "B"))
    List.any(choices, |ok| ok)
}

danger : Model -> Str
danger = |m|
    if m.outcome == "A" { "Court won - Next or Reset" }
    else if m.outcome == "B" { "Court lost - Reset for a rematch" }
    else if b_threat(m.board, 0) { "Danger: B crowns next unless blocked or taken" }
    else if a_threat(m.board) { "Winning move available - crown A or block B now" }
    else if b_wins_next(m.board) { "Danger: B can block A and win next" }
    else if b_threat(m.board, 1) { "Danger: B can capture a pawn" }
    else { "Goal: crown A on the top rank or block B" }

# Declared button rows are state-aware: Next is offered only
# when it actually advances, level buttons only between courts
# (so a stray tap cannot reset a live court), and every label
# works verbatim typed, brackets and all.
buttons : Model -> Str
buttons = |m|
    if m.outcome == "A" and m.level < 3 {
        "Buttons: [Next] [Reset] [Help]\nButtons: [Level 1] [Level 2] [Level 3]"
    } else if m.outcome != "in_progress" {
        "Buttons: [Reset] [Help]\nButtons: [Level 1] [Level 2] [Level 3]"
    } else {
        "Buttons: [Up] [Left] [Down] [Right]\nButtons: [Walk] [Take L] [Take R] [Hint] [Help] [Reset]"
    }

axis : List(U64)
axis = [0, 1, 2, 3]

view : Model -> Str
view = |m| {
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 4 + col
            pawn = at(m.board, i)
            if m.cursor == i { "${s}[${pawn}]" } else { "${s} ${pawn} " }
        })
        "${acc}\n${cells}"
    })
    a = pawns(m.board, "A")
    b = pawns(m.board, "B")
    level = m.level
    points = score(m)
    hints = m.hints
    "CROWN CROSSING vs CPU  ${status(m)}\nLevel ${level.to_str()}/3  Score ${points.to_str()}  Grade ${grade(m)}  Hints ${hints.to_str()}/3\nA up ${a.to_str()}   B down ${b.to_str()}   Moves ${List.len(m.moves).to_str()}${grid}\n${m.note}\n${danger(m)}\nWASD/arrows select []   L/R screen sides\n${buttons(m)}\n${legal_hint(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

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
id_raw_records = |m| {
    a = pawns(m.board, "A")
    b = pawns(m.board, "B")
    level = m.level
    points = score(m)
    hints = m.hints
    hints_left = if m.hints >= 3 { 0 } else { 3 - m.hints }
    "{\"turns\":${List.len(m.moves).to_str()},\"a_pawns\":${a.to_str()},\"b_pawns\":${b.to_str()},\"level\":${level.to_str()},\"score\":${points.to_str()},\"grade\":\"${grade(m)}\",\"hints\":${hints.to_str()},\"hints_left\":${hints_left.to_str()},\"app_result\":{\"app_id\":\"crown-crossing\",\"result_kind\":\"match\",\"players\":[\"A\",\"CPU\"],\"outcome\":\"${m.outcome}\",\"score\":${points.to_str()},\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. Plain level-1 play keeps the legacy
# C1 form (cursor + move transcript) byte for byte. Anything C1
# cannot express - a higher level, hint charges, or feedback that
# replaying the moves would not reproduce - uses C2, which adds
# level, notice code/argument and hint count to the header.
# Replaying a canonical transcript also validates moves that depend
# on earlier turns and rejects trailing data. Restore also checks
# that the stored notice is one the position could actually show
# (no forged crown banner mid-court, no hint pointing at an
# illegal move), and completes a transcript that stops on B's
# turn with the CPU reply (see complete_turn).
moves_text : Model -> Str
moves_text = |m| List.fold(m.moves, "", |s, n| "${s}${RocText.zero_pad(n, 2)}")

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
    replay = List.fold(m.moves, init(0), commit)
    plain = m.level == 1 and m.hints == 0 and m.notice == replay.notice
        and m.notice_arg == replay.notice_arg and m.note == replay.note
    if plain {
        "C1${RocText.zero_pad(m.cursor, 2)}${moves_text(m)}"
    } else {
        "C2${RocText.zero_pad(m.level, 2)}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.notice, 2)}${RocText.zero_pad(m.notice_arg, 2)}${RocText.zero_pad(m.hints, 2)}${moves_text(m)}"
    }
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

# Is this feedback notice reachable in this position? Mirrors
# the update paths: terminal courts show only the result, help,
# unknown/usage, match-over, or the Next verdict; a live court
# never shows a crown/block result or match-over, a level banner
# only on a fresh court, and a hint only for a legal move by the
# pawn under the cursor with a hint actually spent.
notice_ok : Model -> Bool
notice_ok = |m| {
    n = m.notice
    arg = m.notice_arg
    hint_ok = (n == 11 or n == 21) and arg < 48 and m.cursor == arg % 16
        and m.hints >= 1 and target(m.board, "A", arg % 16, arg / 16) < 16
    plain = arg == 0 and (n == 0 or n == 4 or n == 5 or n == 6 or n == 7 or n == 8
        or n == 9 or n == 10 or n == 14 or n == 17)
    if m.outcome == "A" {
        ((n == 1 or n == 2) and arg == 0)
            or (arg == 0 and (n == 9 or n == 10 or n == 14 or n == 15))
            or (n == 13 and arg == 2 and m.level == 3)
    } else if m.outcome == "B" {
        ((n == 1 or n == 2) and arg == 1)
            or (arg == 0 and (n == 9 or n == 10 or n == 14 or n == 15))
            or (n == 13 and arg == 1)
    } else {
        turn(m) == "A" and (plain or hint_ok
            or (n == 3 and arg == 1)
            or (arg == 0 and (n == 18 or n == 19) and List.len(m.moves) >= 2)
            or (n == 12 and arg == m.level and List.len(m.moves) == 0 and m.hints == 0)
            or (n == 13 and arg == 0)
            or (n == 20 and arg == 0 and m.hints >= 3))
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if Str.starts_with(text, "C2") {
        if size < 12 or size > 60 or size % 2 != 0 {
            init(0)
        } else {
            level = number(bytes, 2)
            cursor = number(bytes, 4)
            notice = number(bytes, 6)
            notice_arg = number(bytes, 8)
            hints = number(bytes, 10)
            actions = List.map_with_index(List.repeat("", (size - 12) / 2), |_slot, i| number(bytes, 12 + i * 2))
            replay = List.fold(actions, fresh(level), commit)
            base = { ..replay, cursor: cursor, notice: notice, notice_arg: notice_arg, hints: hints }
            candidate = { ..base, note: note_for(notice, notice_arg, level) }
            completed = complete_turn(candidate)
            if level < 1 or level > 3 or cursor >= 16 or notice > 21 or notice_arg > 47
                or hints > 99 or snapshot(candidate) != text or !notice_ok(completed) {
                init(0)
            } else {
                completed
            }
        }
    } else if size < 4 or size > 52 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        # The encoded cursor is the player's, which after a CPU win
        # differs from the replay cursor; rejecting that mismatch
        # used to discard most lost courts on restore.
        completed = complete_turn(candidate)
        if cursor >= 16 or snapshot(candidate) != text or !notice_ok(completed) {
            init(0)
        } else {
            completed
        }
    }
}

play_from : Model, Str -> Model
play_from = |start, keys| List.fold(Str.to_utf8(keys), start, |m, byte| update(m, 1, RocText.text_of([byte])))

play : Str -> Model
play = |keys| play_from(init(0), keys)

play_cmds : List(Str) -> Model
play_cmds = |cmds| List.fold(cmds, init(0), |m, cmd| update(m, 1, cmd))

# Greedy line against the CPU: the CPU captures three pawns and
# blocks the last one, so the match ends instead of stalling.
finish = play("xxssdxsdzx")

expect finish.outcome == "B" and Str.contains(records(finish), "\"outcome\":\"B\"")
expect {
    over = update(finish, 1, "x")
    over.board == finish.board and over.moves == finish.moves
        and Str.contains(over.note, "Match over") and update(finish, 1, "reset") == init(0)
}
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("C19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

expect finish.cursor == 5 and pawns(finish.board, "B") == 3 and pawns(finish.board, "A") == 1
expect finish.moves == [12, 3, 8, 17, 13, 36, 30, 7, 9, 32]
expect score(finish) == 10 and grade(finish) == "F"
# The CPU replies inside the same keypress.
expect List.len(play("x").moves) == 2 and turn(play("x")) == "A"
expect {
    # Illegal takes explain themselves instead of failing silently.
    bad = play("zf")
    bad.board == init(0).board and bad.moves == []
        and Str.contains(bad.note, "No rival to take on the right")
        and restore(snapshot(bad)) == bad
}
expect play("xwwx").outcome == "in_progress"
expect {
    faced = play("xwwxs")
    refused = update(faced, 1, "x")
    refused.board == faced.board and refused.moves == faced.moves
        and Str.contains(refused.note, "No A pawn") and restore(snapshot(faced)) == faced
}
expect {
    before = play("xxs")
    refused_z = update(before, 1, "z")
    refused_x = update(before, 1, "x")
    refused_z.board == before.board and refused_x.moves == before.moves
        and Str.contains(refused_z.note, "No A pawn")
        and target(before.board, "A", 13, 0) == 9
}
expect !mobile([".", ".", ".", ".", "B", ".", ".", ".", "A", ".", ".", ".", ".", ".", ".", "."], "B")
expect restore("C11244") == init(0)
# Legacy C1 saves still restore, byte-identical for plain play.
expect snapshot(play("x")) == "C1081203" and restore("C1081203") == play("x")

# A full win at level 1, graded, then Next unlocks level 2 and
# Reset keeps that level instead of dropping the setup.
win = play("xsdxsdfxx")
expect win.outcome == "A" and win.moves == [12, 3, 13, 7, 46, 2, 11, 22, 7]
expect score(win) == 162 and grade(win) == "A" and restore(snapshot(win)) == win
expect Str.contains(records(win), "\"grade\":\"A\"") and Str.contains(view(win), "Grade A")
expect {
    level2 = update(win, 1, "Next")
    level2.level == 2 and level2.board == init(0).board
        and Str.contains(level2.note, "Level 2")
        and update(level2, 1, "reset").level == 2
        and restore(snapshot(level2)) == level2
}
# The same line still wins at level 2; level 3 needs a longer one.
expect play_from(update(init(0), 1, "level 2"), "xsdxsdfxx").outcome == "A"
expect {
    hard_win = play_from(update(init(0), 1, "hard"), "ddxasxasfdfx")
    hard_win.outcome == "A" and hard_win.level == 3 and grade(hard_win) == "S" and score(hard_win) == 287
        and restore(snapshot(hard_win)) == hard_win
        and Str.contains(update(hard_win, 1, "next").note, "Champion")
}
# A CPU crown used to make the snapshot unrestorable (the player
# cursor is not the replay cursor); it round-trips now.
expect {
    lost = play("xsdxx")
    lost.outcome == "B" and lost.cursor == 5 and grade(lost) == "D"
        and restore(snapshot(lost)) == lost
        and Str.contains(update(lost, 1, "next").note, "rematch")
}
expect Str.contains(update(init(0), 1, "next").note, "Win this court")
expect Str.contains(play("xsdxsdf").note, "A captured")

# Declared button row works verbatim, brackets and all, and the
# same words work from a text box with case/spacing slop.
expect Str.contains(view(init(0)), "Buttons: [Up] [Left] [Down] [Right]")
expect Str.contains(view(init(0)), "Buttons: [Walk] [Take L] [Take R] [Hint] [Help] [Reset]")
expect Str.contains(view(init(0)), "Hints 0/3") and !Str.contains(view(init(0)), "[Next]")
expect Str.contains(view(win), "Buttons: [Next] [Reset] [Help]") and !Str.contains(view(win), "[Walk]")
expect Str.contains(view(finish), "Buttons: [Reset] [Help]") and !Str.contains(view(finish), "[Next]")
expect play_cmds(["Right", "Right", "Right", "Walk"]) == play("dddx")
expect update(init(0), 1, "[Take L]") == update(init(0), 1, "z")
expect update(init(0), 1, "  WALK ") == play("x")
expect update(init(0), 1, "capture left") == update(init(0), 1, "z")
expect update(init(0), 1, "north") == update(init(0), 1, "w")
expect update(init(0), 1, "b1").cursor == 13 and update(init(0), 1, "select d4").cursor == 3
expect {
    unknown = update(init(0), 1, "florp")
    unknown.board == init(0).board and Str.contains(unknown.note, "Unknown command")
        and Str.contains(update(init(0), 1, "help").note, "WASD")
        and Str.contains(update(init(0), 1, "level 9").note, "Usage: level")
        and Str.contains(update(init(0), 1, "a").note, "Edge of the court")
}

# Hint moves the cursor to the suggested pawn and charges score.
expect {
    hinted = update(init(0), 1, "hint")
    hinted.cursor == 12 and hinted.hints == 1 and score(hinted) == 5
        and Str.contains(hinted.note, "Hint: pawn a1 - Walk")
        and restore(snapshot(hinted)) == hinted
        and update(play("x"), 1, "Hint").cursor == 13
        and Str.contains(update(play("x"), 1, "Hint").note, "pawn b1")
}
# Repeating a hint is free, and three hints exhaust the court:
# the oracle cannot be farmed past the score floor.
expect {
    hinted = update(init(0), 1, "hint")
    repeated = update(update(hinted, 1, "hint"), 1, "[Hint]")
    repeated.hints == 1 and Str.contains(repeated.note, "no extra charge")
        and restore(snapshot(repeated)) == repeated
}
expect {
    spent = play_cmds(["hint", "x", "hint", "x", "hint", "d", "hint"])
    spent.hints == 3 and spent.outcome == "in_progress"
        and Str.contains(spent.note, "No hints left")
        and restore(snapshot(spent)) == spent
        and Str.contains(records(spent), "\"hints_left\":0")
}
# Danger warnings name the CPU threat before it lands.
expect {
    crowning = { ..init(0), board: ["B", ".", ".", ".", ".", ".", ".", ".", ".", "B", ".", ".", "A", ".", ".", "."] }
    capturing = { ..init(0), board: ["B", ".", ".", ".", ".", "B", ".", ".", ".", ".", "A", ".", ".", ".", ".", "A"] }
    blocking = { ..init(0), board: [".", ".", ".", "B", "B", ".", ".", ".", ".", ".", ".", ".", "A", ".", ".", "."] }
    winning = { ..init(0), board: [".", ".", ".", "B", "A", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", "."] }
    Str.contains(danger(crowning), "crowns next") and Str.contains(danger(capturing), "capture a pawn")
        and Str.contains(danger(blocking), "block A and win")
        and Str.contains(danger(winning), "Winning move available")
}

# Button labels alone play a whole court to a win and to a loss,
# brackets and all, exactly as declared in the view.
expect play_cmds(["Walk", "Down", "Right", "Walk", "Down", "Right", "Take R", "Walk", "Walk"]) == win
expect {
    button_lost = play_cmds(["[Walk]", "[Down]", "[Right]", "[Walk]", "[Walk]"])
    button_lost.outcome == "B" and button_lost == play("xsdxx")
        and update(button_lost, 1, "[Level 3]").level == 3
        and update(win, 1, "[Next]").level == 2
}

# Only player 1 drives A, empty input explains itself, aliases
# canonicalise, jumping levels banks no unearned bonus, and
# Reset above level 1 announces the preserved setup.
expect update(init(0), 2, "x") == init(0) and update(init(0), 2, "hint") == init(0)
expect {
    empty = update(init(0), 1, "")
    empty.board == init(0).board and Str.contains(empty.note, "Unknown command")
        and update(init(0), 1, "take_left") == update(init(0), 1, "z")
        and update(init(0), 1, "capture-right") == update(init(0), 1, "f")
        and update(init(0), 1, "walk!") == play("x")
        and Str.contains(update(init(0), 1, "help").note, "level 1-3")
}
expect {
    hard = update(init(0), 1, "level-3")
    hard.level == 3 and score(hard) == 20 and grade(hard) == "-"
        and update(init(0), 1, "lvl2").level == 2
        and Str.contains(update(hard, 1, "reset").note, "Level 3")
        and update(hard, 1, "reset").board == init(0).board
        and restore(snapshot(update(hard, 1, "reset"))) == update(hard, 1, "reset")
}

# Snapshot hardening: a transcript stopping on B's turn is
# completed by the CPU reply, a CPU-capture C1 save restores
# byte-identical, and forged notices are rejected outright.
expect restore("C10812") == play("x")
expect snapshot(play("xx")) == "C10412030817" and restore("C10412030817") == play("xx")
expect restore("C20112010000") == init(0) and restore("C20112160000") == init(0)
expect restore("C20115114701") == init(0) and restore("C20112030000") == init(0)

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
