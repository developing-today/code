import lib.RocNum
import primitives.Cohort
# Eight Queens: place 8 queens on an 8x8 board so none attacks another.
# Arcade controls: WASD/arrows move the [] cursor, X/Space toggles a
# queen there, H jumps the cursor to a safe square (hint, costs
# points), `undo` removes the last queen placed, `restart`/`reset`
# clears the board. Attacked squares are shaded x and a DANGER line
# calls out attacking pairs (or an attacked cursor) before you commit.
# Typing two digits "rc" still toggles directly. Solving shows a win
# banner with a grade; `next` then banks the round score and starts
# the next round on a fresh board -- each round raises the base score
# but also the per-move and per-hint costs, so later rounds reward
# cleaner solves. Solved boards are remembered in `found`, so the
# save counts how many of the 92 solutions the player has found
# across sessions. The last view line declares the button row the
# host deck builds; every label is a command update accepts verbatim.
Model : {
    queens : List(U64),
    found : List(Str),
    cursor : U64,
    moves : U64,
    hints : U64,
    round : U64,
    banked : U64,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: view,
    }
}

## Result.with_default does not exist in the pinned Roc nightly;
## this is the local equivalent.
with_default : Try(a, e), a -> a
with_default = |result, fallback| match result {
    Ok(value) => value
    Err(_) => fallback
}

init : U64 -> Model
init = |_seed| { queens: [], found: [], cursor: 27, moves: 0, hints: 0, round: 1, banked: 0, difficulty: "normal" }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

row_of : U64 -> U64
row_of = |pos| pos / 8

col_of : U64 -> U64
col_of = |pos| pos % 8

attacks : U64, U64 -> Bool
attacks = |a, b|
    row_of(a) == row_of(b)
    or col_of(a) == col_of(b)
    or RocNum.abs_diff(row_of(a), row_of(b)) == RocNum.abs_diff(col_of(a), col_of(b))

conflicts : List(U64) -> U64
conflicts = |queens|
    List.fold(
        List.map_with_index(queens, |q, i|
            List.fold(List.drop_first(queens, i + 1), 0, |n, other| if attacks(q, other) { n + 1 } else { n })),
        0,
        |a, b| a + b,
    )

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

solved : Model -> Bool
solved = |m| List.len(m.queens) == 8 and conflicts(m.queens) == 0

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

## Canonical key: the column of the queen in each row, in row order.
solution_key : List(U64) -> Str
solution_key = |queens|
    List.fold(range_list(8), "", |s, r| {
        col = List.fold(queens, 9, |found, pos| if row_of(pos) == r { col_of(pos) } else { found })
        "${s}${col.to_str()}"
    })

digit : U8 -> U64
digit = |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }

move_of : Str -> U64
move_of = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        99
    } else {
        r = digit(List.get(bytes, 0) |> with_default(0))
        c = digit(List.get(bytes, 1) |> with_default(0))
        if r > 7 or c > 7 { 99 } else { r * 8 + c }
    }
}

## Place or remove a queen by board position (0-63).
place_pos : Model, U64 -> Model
place_pos = |m, pos| {
    if pos > 63 {
        m
    } else if List.contains(m.queens, pos) {
        { ..m, queens: List.keep_if(m.queens, |q| q != pos) }
    } else if List.len(m.queens) >= 8 {
        m
    } else {
        placed = { ..m, queens: List.append(m.queens, pos) }
        if solved(placed) {
            key = solution_key(placed.queens)
            if List.contains(placed.found, key) { placed } else { { ..placed, found: List.append(placed.found, key) } }
        } else {
            placed
        }
    }
}

# Toggle with move counting (restore replays via place_pos so a
# restored board's move count is its queen count, not inflated).
place_counted : Model, U64 -> Model
place_counted = |m, pos| {
    placed = place_pos(m, pos)
    if placed.queens == m.queens { m } else { { ..placed, moves: m.moves + 1 } }
}

# First square no placed queen attacks (and no queen sits on).
hint_pos : Model -> U64
hint_pos = |m|
    List.fold(range_list(64), 64, |found, pos|
        if found < 64 {
            found
        } else if List.contains(m.queens, pos) or List.any(m.queens, |q| attacks(q, pos)) {
            64
        } else {
            pos
        })

# Round scoring: round 1 is the original 1000 - 10/move - 50/hint
# (floor 100). Each later round adds 200 to the base but charges
# 5 more per move and 25 more per hint.
round_base : Model -> U64
round_base = |m| 1000 + (m.round - 1) * 200

# What this round would pay if solved right now (shown as the
# at-stake score during play, banked by `next` after a solve).
round_score : Model -> U64
round_score = |m| {
    deductions = m.moves * (10 + (m.round - 1) * 5) + m.hints * (50 + (m.round - 1) * 25)
    base = round_base(m)
    raw = if deductions + 100 >= base { 100 } else { base - deductions }
    Cohort.difficulty_score_bonus(raw, m.difficulty)
}

score : Model -> U64
score = |m| if solved(m) { round_score(m) } else { 0 }

# Win grade: S is a flawless eight-move, no-hint solve; A/B/C grade
# how much of the round base survived the deductions.
grade : Model -> Str
grade = |m|
    if m.moves == 8 and m.hints == 0 {
        "S"
    } else if score(m) + 150 >= round_base(m) {
        "A"
    } else if score(m) + 350 >= round_base(m) {
        "B"
    } else {
        "C"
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
id_cohort_base_update = |m, _pid, raw| {
    if raw == "reset" or raw == "restart" {
        # Restart the current round; banked score, round, and the
        # found-solutions collection all survive.
        { queens: [], found: m.found, cursor: 27, moves: 0, hints: 0, round: m.round, banked: m.banked, difficulty: m.difficulty }
    } else if raw == "next" {
        # Only a solved board advances: bank its score and deal a
        # fresh, pricier round. Before a solve this is a no-op.
        if solved(m) {
            { queens: [], found: m.found, cursor: 27, moves: 0, hints: 0, round: m.round + 1, banked: m.banked + score(m), difficulty: m.difficulty }
        } else {
            m
        }
    } else if raw == "undo" {
        if List.is_empty(m.queens) { m } else { { ..m, queens: List.drop_last(m.queens, 1), moves: m.moves + 1 } }
    } else if raw == "w" or raw == "up" {
        { ..m, cursor: if m.cursor >= 8 { m.cursor - 8 } else { m.cursor } }
    } else if raw == "s" or raw == "down" {
        { ..m, cursor: if m.cursor < 56 { m.cursor + 8 } else { m.cursor } }
    } else if raw == "a" or raw == "left" {
        { ..m, cursor: if col_of(m.cursor) > 0 { m.cursor - 1 } else { m.cursor } }
    } else if raw == "d" or raw == "right" {
        { ..m, cursor: if col_of(m.cursor) < 7 { m.cursor + 1 } else { m.cursor } }
    } else if raw == "x" or raw == "space" or raw == "enter" or raw == "flip" {
        place_counted(m, m.cursor)
    } else if raw == "h" or raw == "hint" {
        hint = hint_pos(m)
        if hint >= 64 { m } else { { ..m, cursor: hint, hints: m.hints + 1 } }
    } else {
        place_counted(m, move_of(raw))
    }
}

## A two-digit decimal position from a snapshot chunk.
chunk_pos : Str -> U64
chunk_pos = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        999
    } else {
        hi = digit(List.get(bytes, 0) |> with_default(0))
        lo = digit(List.get(bytes, 1) |> with_default(0))
        if hi > 9 or lo > 9 { 999 } else { hi * 10 + lo }
    }
}

board_lines : Model -> Str
board_lines = |m|
    List.fold(range_list(64), "", |s, pos| {
        mark = if List.contains(m.queens, pos) {
                "Q"
            } else if List.any(m.queens, |q| attacks(q, pos)) {
                "x"
            } else {
                "."
            }
        cell = if pos == m.cursor { "[${mark}]" } else { " ${mark} " }
        if col_of(pos) == 7 { "${s}${cell}\n" } else { "${s}${cell}" }
    })

# Queens-placed progress bar, e.g. [QQQ-----] for 3 of 8.
progress_bar : Model -> Str
progress_bar = |m|
    List.fold(range_list(8), "[", |s, i| if i < List.len(m.queens) { "${s}Q" } else { "${s}-" })

# The warning line: live attacking pairs first, then an attacked
# cursor square, then the all-clear.
danger_line : Model -> Str
danger_line = |m| {
    pairs = conflicts(m.queens)
    if pairs > 0 {
        "DANGER: ${pairs.to_str()} attacking pair(s) - move or undo a queen"
    } else if !List.contains(m.queens, m.cursor) and List.any(m.queens, |q| attacks(q, m.cursor)) {
        "DANGER: cursor square is attacked (x) - placing here creates a conflict"
    } else if List.is_empty(m.queens) {
        "Safe: no queens placed yet"
    } else {
        "Safe so far: no queen attacks another"
    }
}

view : Model -> Str
view = |m| {
    placed = List.len(m.queens)
    header = "EIGHT QUEENS  Round ${m.round.to_str()}  Banked ${m.banked.to_str()} pts"
    goal = "Goal: place 8 queens so none attacks another  Queens ${progress_bar(m)}] ${placed.to_str()}/8  Solutions found ${List.len(m.found).to_str()}/92"
    status =
        if solved(m) {
            "*** Solved! ***  Grade ${grade(m)}  Round score ${score(m).to_str()} pts - send next to bank it and start round ${(m.round + 1).to_str()}"
        } else {
            "Moves ${m.moves.to_str()}  Hints ${m.hints.to_str()}  Score at stake ${round_score(m).to_str()} pts (x = attacked)"
        }
    help = "WASD/arrows move []  X/Space place/remove  H hint  rc toggles a square  undo, restart, next (after a solve)"
    buttons = "[w] [a] [s] [d] [x] [h] [undo] [restart] [next]"
    "${header}\n${goal}\n${board_lines(m)}${danger_line(m)}\n${status}\n${help}\n${buttons}"
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    outcome = if solved(m) { "solved" } else { "in_progress" }
    summary = "Eight Queens round ${m.round.to_str()}, ${List.len(m.queens).to_str()} placed, ${conflicts(m.queens).to_str()} conflicts, ${List.len(m.found).to_str()} solutions found, ${m.banked.to_str()} banked"
    result = "{\"app_id\":\"eight-queens\",\"result_kind\":\"completion\",\"players\":[\"solver\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"queens\":${List.len(m.queens).to_str()},\"conflicts\":${conflicts(m.queens).to_str()},\"found\":${List.len(m.found).to_str()},\"moves\":${m.moves.to_str()},\"hints\":${m.hints.to_str()},\"score\":${score(m).to_str()},\"round\":${m.round.to_str()},\"banked\":${m.banked.to_str()},\"app_result\":${result}}"
}

# Snapshot format: the legacy "Q1<placed>:<found>" bytes are kept
# exactly -- a round-1, nothing-banked game snapshots identically to
# before, and every legacy save restores as round 1 / banked 0. Only
# once `next` has banked a score does an optional ";<round>.<banked>"
# suffix appear, so round progress survives a save too.
snapshot : Model -> Str
snapshot = |m| {
    placed = List.fold(m.queens, "", |s, pos| "${s}${enc(pos)}")
    found = List.fold(m.found, "", |s, key| "${s}.${key}")
    base = "Q1${placed}:${found}"
    core = if m.round == 1 and m.banked == 0 { base } else { "${base};${m.round.to_str()}.${m.banked.to_str()}" }
    if m.difficulty != "normal" { "${core}|diff:${m.difficulty}" } else { core }
}

## A decimal number from a snapshot suffix; junk (or an absurdly
## long digit run) yields a sentinel the snapshot check rejects.
parse_num : Str -> U64
parse_num = |text|
    if text == "" {
        999999999
    } else {
        List.fold(Str.to_utf8(text), 0, |acc, b| {
            d = digit(b)
            if acc >= 999999999 or d > 9 { 999999999 } else { acc * 10 + d }
        })
    }

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

restore : Str -> Model
restore = |raw_text| {
    diff_split = Str.split_on(raw_text, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    text = List.get(diff_split, 0) ?? raw_text
    if !diff_ok or !Str.starts_with(text, "Q1") {
        init(0)
    } else {
        parts = Str.split_on(text, ":")
        if List.len(parts) != 2 {
            init(0)
        } else {
            head = List.get(parts, 0) |> with_default("")
            tail = List.get(parts, 1) |> with_default("")
            # Optional ";<round>.<banked>" suffix; absent in every
            # legacy save, which restores as round 1 / banked 0.
            tail_parts = Str.split_on(tail, ";")
            found_text = List.get(tail_parts, 0) |> with_default("")
            suffix = List.get(tail_parts, 1) |> with_default("")
            suffix_parts = Str.split_on(suffix, ".")
            parsed_round = if suffix == "" { 1 } else { parse_num(List.get(suffix_parts, 0) |> with_default("")) }
            # Round 0 would underflow the scoring maths; reject it
            # via the sentinel so the snapshot check fails closed.
            round = if parsed_round == 0 { 999999999 } else { parsed_round }
            banked = if suffix == "" { 0 } else { parse_num(List.get(suffix_parts, 1) |> with_default("")) }
            placed_text = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 2))
            queen_positions = List.map(chunks(placed_text), chunk_pos)
            found_keys = if found_text == "" { [] } else { List.drop_first(Str.split_on(found_text, "."), 1) }
            rebuilt = List.fold(queen_positions, { queens: [], found: found_keys, cursor: 27, moves: 0, hints: 0, round: round, banked: banked, difficulty: difficulty }, |acc, pos| place_pos(acc, pos))
            if snapshot(rebuilt) == raw_text { { ..rebuilt, moves: List.len(rebuilt.queens) } } else { init(0) }
        }
    }
}

## Split a string of digit pairs into two-character moves.
chunks : Str -> List(Str)
chunks = |text| {
    bytes = Str.to_utf8(text)
    List.fold(range_list(List.len(bytes) / 2), [], |acc, i| {
        pair = List.sublist(bytes, { start: 2 * i, len: 2 })
        List.append(acc, Str.from_utf8_lossy(pair))
    })
}

solution_moves = ["00", "14", "27", "35", "42", "56", "61", "73"]

expect conflicts([0, 9]) == 1 and conflicts([0, 1]) == 1 and conflicts([0, 10]) == 0
expect {
    won = play(init(0), solution_moves)
    solved(won) and List.len(won.found) == 1 and restore(snapshot(won)) == won
}
expect {
    again = play(play(init(0), solution_moves), ["reset"])
    replayed = play(again, solution_moves)
    solved(replayed) and List.len(replayed.found) == 1
}
expect play(init(0), ["00", "00"]).queens == []
expect play(init(0), ["00", "14", "undo"]).queens == [0]
expect play(init(0), ["88", "0", "xyz", "9a"]) == init(0)
expect {
    full = play(init(0), ["00", "11", "22", "33", "44", "55", "66", "77"])
    List.len(full.queens) == 8 and !solved(full) and update(full, 1, "01") == full
}
expect restore("Q1:") == init(0) and restore("nonsense") == init(0)
expect Str.contains(view(play(init(0), solution_moves)), "Solved!")
expect Str.contains(records(play(init(0), solution_moves)), "\"found\":1")
expect Str.contains(records(play(init(0), solution_moves)), "\"score\":920")

# Arcade controls: cursor starts centre, WASD clamps at edges,
# X toggles at the cursor, attacked squares shade as x.
expect play(init(0), ["w"]).cursor == 19 and play(init(0), ["a", "a", "a", "a"]).cursor == 24
expect play(init(0), ["x"]).queens == [27] and play(init(0), ["x", "x"]).queens == []
expect Str.contains(view(play(init(0), ["00"])), "x")
expect play(init(0), ["h"]).cursor == 0 and play(init(0), ["h"]).hints == 1
expect play(init(0), ["00", "h"]).cursor == 10
# Full playthrough by cursor alone reaches the same solve.
expect {
    by_cursor = play(init(0), ["w", "w", "w", "a", "a", "a", "x"])
    by_cursor.queens == [0] and restore(snapshot(by_cursor)) != init(0)
}

# Second pass: `next` banks a solve and escalates the round, the win
# banner grades the solve, and goal/DANGER/button lines are declared.
expect play(init(0), ["next"]) == init(0)
expect {
    banked_once = play(play(init(0), solution_moves), ["next"])
    banked_once.queens == [] and banked_once.round == 2 and banked_once.banked == 920
    and List.len(banked_once.found) == 1 and restore(snapshot(banked_once)) == banked_once
}
expect {
    # Round 2 pays 1200 - 8*15 = 1080, so two flawless solves bank 2000.
    twice = play(play(play(init(0), solution_moves), ["next"]), solution_moves)
    score(twice) == 1080 and play(twice, ["next"]).banked == 2000 and play(twice, ["next"]).round == 3
}
expect {
    # Undoing the winning queen un-solves, so `next` is a no-op again.
    undone = play(play(init(0), solution_moves), ["undo"])
    List.len(undone.queens) == 7 and !solved(undone) and play(undone, ["next"]).banked == 0
}
expect {
    # Restart clears the board but keeps round, banked, and found.
    restarted = play(play(play(init(0), solution_moves), ["next", "00"]), ["restart"])
    restarted.queens == [] and restarted.round == 2 and restarted.banked == 920 and List.len(restarted.found) == 1
}
expect Str.contains(view(play(init(0), solution_moves)), "*** Solved! ***")
    and Str.contains(view(play(init(0), solution_moves)), "Grade S")
    and Str.contains(view(play(init(0), ["h"])), "Goal:")
    and Str.contains(view(init(0)), "[w] [a] [s] [d] [x] [h] [undo] [restart] [next]")
expect Str.contains(view(play(init(0), ["00", "11"])), "DANGER: 1 attacking pair(s)")
    and Str.contains(view(play(init(0), ["00"])), "DANGER: cursor square is attacked")
    and Str.contains(view(play(init(0), ["01"])), "Safe so far")
# A hint-assisted solve still grades A (1000 - 80 - 50 = 870).
expect Str.contains(view(play(play(init(0), ["h"]), solution_moves)), "Grade A")
# Legacy snapshots restore byte-identically as round 1 / banked 0,
# and a banked game's suffix round-trips through restore.
expect restore("Q10012232934464959:.04752613") == play(init(0), solution_moves)
    and snapshot(play(init(0), solution_moves)) == "Q10012232934464959:.04752613"
expect snapshot(play(play(init(0), solution_moves), ["next"])) == "Q1:.04752613;2.920"
    and restore("Q1:;2") == init(0) and restore("Q1:;1.0") == init(0) and restore("Q1:;0.5") == init(0)

# Additional edge-case, alias, grading, and snapshot/restore tests.
expect play(init(0), ["up"]).cursor == play(init(0), ["w"]).cursor
    and play(init(0), ["down"]).cursor == play(init(0), ["s"]).cursor
    and play(init(0), ["left"]).cursor == play(init(0), ["a"]).cursor
    and play(init(0), ["right"]).cursor == play(init(0), ["d"]).cursor
expect play(init(0), ["s", "s", "s", "s", "s"]).cursor == 59
    and play(init(0), ["d", "d", "d", "d", "d"]).cursor == 31
expect play(init(0), ["w", "w", "w", "a", "a", "a", "w", "a"]).cursor == 0
expect play(init(0), ["space"]).queens == [27]
    and play(init(0), ["enter"]).queens == [27]
    and play(init(0), ["flip"]).queens == [27]
    and play(init(0), ["space", "flip"]).queens == []
expect play(init(0), ["hint"]) == play(init(0), ["h"])
expect {
    diag = play(init(0), ["00", "11", "22", "33", "44", "55", "66", "77"])
    update(diag, 1, "h") == diag and update(diag, 1, "hint").hints == 0
}
expect update(init(0), 1, "undo") == init(0) and update(init(0), 1, "undo").moves == 0
expect conflicts([0, 8]) == 1 and conflicts([0, 7]) == 1 and conflicts([7, 14]) == 1
    and conflicts([0, 17]) == 0 and conflicts([0, 1, 2]) == 3
expect place_pos(init(0), 64) == init(0) and place_pos(init(0), 99) == init(0)
expect solution_key(List.map(["73", "61", "56", "42", "35", "27", "14", "00"], move_of)) == "04752613"
expect {
    second_sol = ["07", "13", "20", "32", "45", "51", "66", "74"]
    two_found = play(play(play(init(0), solution_moves), ["next"]), second_sol)
    solved(two_found) and List.len(two_found.found) == 2 and restore(snapshot(two_found)) == two_found
}
expect {
    # 10 extra toggle moves + 8 placements = 18 moves -> score 820 (Grade B).
    b_game = play(play(init(0), List.repeat("00", 10)), solution_moves)
    solved(b_game) and score(b_game) == 820 and grade(b_game) == "B"
}
expect {
    # 10 hints + 8 moves -> score 420 (Grade C).
    c_game = play(play(init(0), List.repeat("h", 10)), solution_moves)
    solved(c_game) and score(c_game) == 420 and grade(c_game) == "C"
}
expect round_score({ ..init(0), moves: 200, hints: 20 }) == 100
expect {
    r2 = { ..init(0), round: 2, moves: 4, hints: 2 }
    # Base 1200 - 4*15 - 2*75 = 990.
    round_score(r2) == 990
}
expect Str.contains(view(init(0)), "[--------] 0/8")
    and Str.contains(view(play(init(0), ["00", "14"])), "[QQ------] 2/8")
    and Str.contains(view(play(init(0), solution_moves)), "[QQQQQQQQ] 8/8")
expect Str.contains(view(init(0)), "Safe: no queens placed yet")
expect layout(init(0), 80, 24) == view(init(0)) and wants(init(0)) == "{}"
expect Str.contains(records(play(init(0), ["00", "11"])), "\"outcome\":\"in_progress\"")
    and Str.contains(records(play(init(0), ["00", "11"])), "\"conflicts\":1")
    and Str.contains(records(play(init(0), ["00", "11"])), "\"score\":0")
expect restore("Q2:") == init(0)
    and restore("Q1::") == init(0)
    and restore("Q1ab:") == init(0)
    and restore("Q164:") == init(0)
    and restore("Q1:.04752613;2.920.extra") == init(0)
    and restore("Q1:.04752613;00.0") == init(0)
expect {
    mid_r2 = play(play(play(init(0), solution_moves), ["next"]), ["00", "14"])
    mid_r2.round == 2 and mid_r2.banked == 920 and restore(snapshot(mid_r2)) == mid_r2
}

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
