import lib.RocJson
import graph.RunGraph
import sim.SimSnapshot
import lib.RocText

# Connect Four: 7x6 2P & Deterministic Alpha-Beta AI Opponent.
#
# Default init(0) opens in 2P mode (ai="off") preserving the exact 6x7 board
# rows, column digits 0..6, pointer click release, reset, records, and legacy
# 42-char restore.
#
# Upgraded features:
# - Deterministic Minimax / Alpha-Beta AI ("ai off|easy|medium|hard", "ai-move", "hint")
#   with pure-integer evaluation (4-in-a-row, center weighting, open 3/2 threats).
# - Full move history (moves), winning 4-cell line (win_line), and "undo" (marks adjusted).
# - id.run/v1 metadata, RunGraph proposals, auto_saved persistence, v2 JSON snapshot
#   (< 512 B) with legacy 42-char board restore support.
# - Arcade-quarter surface: view ends with a button row
#   "[0][1][2][3][4][5][6] [hint] [undo] [reset]" (plus " [next]" after a
#   win/draw), a live deterministic "score=" (see live_score) in view+records,
#   a "danger=<col>" threat warning when the opponent of the side to move has
#   an immediate winning column, and a "next" command that starts a fresh
#   game (keeping ai+seed) once the game is over. Snapshot/restore are
#   unchanged; records only gain additive "score"/"danger_col" fields.

Model : {
    board : Str,
    plays : U64,
    winner : Str,
    moves : List(U64),
    win_line : List(U64),
    ai : Str,
    hint_col : I64,
    seed : U64,
    adjusted : Bool,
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

empty_board : Str
empty_board = "------------------------------------------"

init : U64 -> Model
init = |seed| {
    board: empty_board,
    plays: 0,
    winner: "",
    moves: [],
    win_line: [],
    ai: "off",
    hint_col: -1,
    seed: seed,
    adjusted: Bool.False,
}

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        { ..init(model.seed), ai: model.ai }
    } else if trimmed == "next" or trimmed == "NEXT" {
        do_next(model)
    } else if trimmed == "ai off" {
        { ..model, ai: "off", hint_col: -1 }
    } else if trimmed == "ai easy" {
        { ..model, ai: "easy", hint_col: -1 }
    } else if trimmed == "ai medium" {
        { ..model, ai: "medium", hint_col: -1 }
    } else if trimmed == "ai hard" {
        { ..model, ai: "hard", hint_col: -1 }
    } else if trimmed == "ai-move" {
        do_ai_turn(model, if model.ai == "off" { "medium" } else { model.ai })
    } else if trimmed == "hint" {
        compute_hint(model)
    } else if trimmed == "undo" {
        do_undo(model)
    } else {
        match parse_json_cmd(trimmed) {
            SetAi(level) => { ..model, ai: level, hint_col: -1 }
            AiMove => do_ai_turn(model, if model.ai == "off" { "medium" } else { model.ai })
            Hint => compute_hint(model)
            Undo => do_undo(model)
            Next => do_next(model)
            NotCmd => {
                column = move_of(trimmed)
                if model.winner != "" or model.plays >= 42 or column > 6 {
                    model
                } else {
                    after_human = drop_piece(model, column)
                    if after_human.plays == model.plays {
                        model
                    } else if after_human.ai != "off" and after_human.winner == "" and after_human.plays < 42 and after_human.plays % 2 == 1 {
                        do_ai_turn(after_human, after_human.ai)
                    } else {
                        after_human
                    }
                }
            }
        }
    }
}

parse_json_cmd : Str -> [SetAi(Str), AiMove, Hint, Undo, Next, NotCmd]
parse_json_cmd = |text|
    match RocJson.decode(text) {
        Err(_) => NotCmd
        Ok(doc) => {
            kind = RocJson.get_string_or(doc, "kind", "")
            if kind == "SetAi" {
                lvl = RocJson.get_string_or(doc, "level", "")
                if lvl == "off" or lvl == "easy" or lvl == "medium" or lvl == "hard" {
                    SetAi(lvl)
                } else {
                    NotCmd
                }
            } else if kind == "AiMove" {
                AiMove
            } else if kind == "Hint" {
                Hint
            } else if kind == "Undo" {
                Undo
            } else if kind == "Next" {
                Next
            } else {
                NotCmd
            }
        }
    }

drop_piece : Model, U64 -> Model
drop_piece = |model, column|
    if model.winner != "" or model.plays >= 42 or column > 6 {
        model
    } else {
        cells = Str.to_utf8(model.board)
        index = drop_index(cells, column)
        if index > 41 {
            model
        } else {
            mark = if model.plays % 2 == 0 { x_mark } else { o_mark }
            match List.set(cells, index, mark) {
                Ok(updated) => {
                    win = win_info_of(updated)
                    next_board = bytes_to_str(updated, empty_board)
                    {
                        ..model,
                        board: next_board,
                        plays: model.plays + 1,
                        winner: win.winner,
                        win_line: win.line,
                        moves: List.append(model.moves, column),
                        hint_col: -1,
                    }
                }
                Err(_) => model
            }
        }
    }

do_undo : Model -> Model
do_undo = |model|
    if List.is_empty(model.moves) {
        model
    } else {
        pop_count = if model.ai != "off" and model.plays % 2 == 0 and List.len(model.moves) >= 2 { 2 } else { 1 }
        remaining = List.drop_last(model.moves, pop_count)
        rebuilt = replay_moves(remaining, { ..init(model.seed), ai: model.ai, adjusted: Bool.True })
        rebuilt
    }

# "next" advances to a fresh game only once this one is over (win or draw),
# keeping the AI level and seed; mid-game it is a no-op (use "reset" to
# abandon a game in progress).
do_next : Model -> Model
do_next = |model|
    if game_over(model) {
        { ..init(model.seed), ai: model.ai }
    } else {
        model
    }

replay_moves : List(U64), Model -> Model
replay_moves = |moves, start_m|
    List.fold(moves, start_m, |acc, col| drop_piece(acc, col))

compute_hint : Model -> Model
compute_hint = |model|
    if model.winner != "" or model.plays >= 42 {
        { ..model, hint_col: -1 }
    } else {
        cells = Str.to_utf8(model.board)
        mark = if model.plays % 2 == 0 { x_mark } else { o_mark }
        col = choose_best_column(cells, mark, "medium", model.seed, model.plays)
        { ..model, hint_col: col.to_i64_wrap() }
    }

do_ai_turn : Model, Str -> Model
do_ai_turn = |model, level|
    if model.winner != "" or model.plays >= 42 {
        model
    } else {
        cells = Str.to_utf8(model.board)
        mark = if model.plays % 2 == 0 { x_mark } else { o_mark }
        col = choose_best_column(cells, mark, level, model.seed, model.plays)
        if col <= 6 { drop_piece(model, col) } else { model }
    }

# --- Deterministic Minimax / Alpha-Beta AI ---------------------------------

col_order : List(U64)
col_order = [3, 2, 4, 1, 5, 0, 6]

opp_mark : U8 -> U8
opp_mark = |m| if m == x_mark { o_mark } else { x_mark }

choose_best_column : List(U8), U8, Str, U64, U64 -> U64
choose_best_column = |cells, ai_mark, level, seed, plays| {
    depth = if level == "easy" { 1 } else if level == "hard" { 4 } else { 3 }
    enemy = opp_mark(ai_mark)
    # 1. Immediate winning move check
    win_col = find_immediate_win(cells, ai_mark)
    if win_col <= 6 {
        win_col
    } else {
        # 2. Immediate opponent win block check (for medium & hard)
        block_col = if level != "easy" { find_immediate_win(cells, enemy) } else { 255 }
        if block_col <= 6 {
            block_col
        } else {
            # 3. Alpha-beta search over center-first column order
            res = List.fold(col_order, { best_col: 255, best_score: -10000000, alpha: -10000000 }, |acc, col| {
                idx = drop_index(cells, col)
                if idx > 41 {
                    acc
                } else {
                    next_cells = List.set(cells, idx, ai_mark) ?? cells
                    raw_sc =
                        if depth <= 1 {
                            evaluate_board(next_cells, ai_mark) + ((SimSnapshot.mix_seed(seed + plays, col) % 7).to_i64_wrap() - 3)
                        } else {
                            0 - negamax(next_cells, depth - 1, -10000000, 0 - acc.alpha, enemy)
                        }
                    if acc.best_col == 255 or raw_sc > acc.best_score {
                        next_alpha = if raw_sc > acc.alpha { raw_sc } else { acc.alpha }
                        { best_col: col, best_score: raw_sc, alpha: next_alpha }
                    } else {
                        acc
                    }
                }
            })
            res.best_col
        }
    }
}

find_immediate_win : List(U8), U8 -> U64
find_immediate_win = |cells, mark|
    List.fold(col_order, 255, |found, col|
        if found <= 6 {
            found
        } else {
            idx = drop_index(cells, col)
            if idx > 41 {
                255
            } else {
                next_cells = List.set(cells, idx, mark) ?? cells
                if has_four_for(next_cells, mark) { col } else { 255 }
            }
        })

negamax : List(U8), U64, I64, I64, U8 -> I64
negamax = |cells, depth, alpha, beta, cur_mark| {
    prev_mark = opp_mark(cur_mark)
    if has_four_for(cells, prev_mark) {
        -100000 - (depth.to_i64_wrap() * 100)
    } else if depth == 0 or is_board_full(cells) {
        evaluate_board(cells, cur_mark)
    } else {
        done = List.fold_until(col_order, { best: -10000000, a: alpha }, |acc, col| {
            idx = drop_index(cells, col)
            if idx > 41 {
                Continue(acc)
            } else {
                next_cells = List.set(cells, idx, cur_mark) ?? cells
                sc = 0 - negamax(next_cells, depth - 1, 0 - beta, 0 - acc.a, prev_mark)
                nb = if sc > acc.best { sc } else { acc.best }
                na = if nb > acc.a { nb } else { acc.a }
                if na >= beta {
                    Break({ best: nb, a: na })
                } else {
                    Continue({ best: nb, a: na })
                }
            }
        })
        if done.best == -10000000 { 0 } else { done.best }
    }
}

is_board_full : List(U8) -> Bool
is_board_full = |cells| List.all([0, 1, 2, 3, 4, 5, 6], |c| cell_at(cells, c) != empty_cell)

evaluate_board : List(U8), U8 -> I64
evaluate_board = |cells, mark| {
    enemy = opp_mark(mark)
    # Center column (col 3) bonus: +3 per friendly, -3 per enemy
    center_sc = List.fold([3, 10, 17, 24, 31, 38], 0, |acc, idx| {
        c = cell_at(cells, idx)
        if c == mark { acc + 3 } else if c == enemy { acc - 3 } else { acc }
    })
    # Evaluate all 69 four-cell windows (horizontal, vertical, diagonals)
    h_sc = eval_windows(cells, mark, enemy, h_starts, 1)
    v_sc = eval_windows(cells, mark, enemy, v_starts, 7)
    dr_sc = eval_windows(cells, mark, enemy, dr_starts, 8)
    dl_sc = eval_windows(cells, mark, enemy, dl_starts, 6)
    center_sc + h_sc + v_sc + dr_sc + dl_sc
}

eval_windows : List(U8), U8, U8, List(U64), U64 -> I64
eval_windows = |cells, mark, enemy, starts, step|
    List.fold(starts, 0, |acc, start| acc + score_window(cells, start, step, mark, enemy))

score_window : List(U8), U64, U64, U8, U8 -> I64
score_window = |cells, start, step, mark, enemy| {
    c0 = cell_at(cells, start)
    c1 = cell_at(cells, start + step)
    c2 = cell_at(cells, start + 2 * step)
    c3 = cell_at(cells, start + 3 * step)
    mine = count_eq4(c0, c1, c2, c3, mark)
    theirs = count_eq4(c0, c1, c2, c3, enemy)
    empties = 4 - mine - theirs
    if mine == 4 {
        100000
    } else if theirs == 4 {
        -100000
    } else if mine == 3 and empties == 1 {
        50
    } else if mine == 2 and empties == 2 {
        8
    } else if theirs == 3 and empties == 1 {
        -80
    } else if theirs == 2 and empties == 2 {
        -6
    } else {
        0
    }
}

count_eq4 : U8, U8, U8, U8, U8 -> U64
count_eq4 = |a, b, c, d, target|
    (if a == target { 1 } else { 0 })
    + (if b == target { 1 } else { 0 })
    + (if c == target { 1 } else { 0 })
    + (if d == target { 1 } else { 0 })

h_starts : List(U64)
h_starts = [0, 1, 2, 3, 7, 8, 9, 10, 14, 15, 16, 17, 21, 22, 23, 24, 28, 29, 30, 31, 35, 36, 37, 38]

v_starts : List(U64)
v_starts = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]

dr_starts : List(U64)
dr_starts = [0, 1, 2, 3, 7, 8, 9, 10, 14, 15, 16, 17]

dl_starts : List(U64)
dl_starts = [3, 4, 5, 6, 10, 11, 12, 13, 17, 18, 19, 20]

has_four_for : List(U8), U8 -> Bool
has_four_for = |cells, mark|
    List.any(h_starts, |s| line_for_mark(cells, s, 1, mark))
    or List.any(v_starts, |s| line_for_mark(cells, s, 7, mark))
    or List.any(dr_starts, |s| line_for_mark(cells, s, 8, mark))
    or List.any(dl_starts, |s| line_for_mark(cells, s, 6, mark))

line_for_mark : List(U8), U64, U64, U8 -> Bool
line_for_mark = |cells, start, step, mark|
    cell_at(cells, start) == mark
    and cell_at(cells, start + step) == mark
    and cell_at(cells, start + 2 * step) == mark
    and cell_at(cells, start + 3 * step) == mark

# --- View, Records, Wants, Snapshot ----------------------------------------

game_over : Model -> Bool
game_over = |model| model.winner != "" or model.plays >= 42

# Column in which the opponent of the side to move would win immediately
# (255 = no such threat, or the game is already over). Reuses the AI's
# find_immediate_win so the warning matches what the AI would block.
danger_col : Model -> U64
danger_col = |model|
    if game_over(model) {
        255
    } else {
        opponent = if model.plays % 2 == 0 { o_mark } else { x_mark }
        find_immediate_win(Str.to_utf8(model.board), opponent)
    }

# Live score, deterministic (pure function of board/plays/winner/ai; no RNG
# or clock), ordered so provisional < draw < any win:
# - Win: level bonus + speed bonus (42 - plays) * 10. The bonus is 300/200/
#   100 when X beats hard/medium/easy AI (the same formula the RunGraph
#   leaderboard entry uses), and a flat 100 for any other win (2P, or O).
#   So the slowest possible win still scores 100.
# - Draw: 50.
# - In progress: threat-based provisional score from X's perspective, the
#   AI's evaluate_board clamped to 0..49 (0 on an empty or X-losing board;
#   e.g. X taking the center column scores 3, an open X three-in-a-row
#   saturates the 49 cap).
live_score : Model -> U64
live_score = |model|
    if model.winner != "" {
        level_bonus =
            if model.winner == "X" and model.ai == "hard" {
                300
            } else if model.winner == "X" and model.ai == "medium" {
                200
            } else if model.winner == "X" and model.ai == "easy" {
                100
            } else {
                100
            }
        speed_bonus = if model.plays < 42 { (42 - model.plays) * 10 } else { 0 }
        level_bonus + speed_bonus
    } else if model.plays >= 42 {
        50
    } else {
        raw = evaluate_board(Str.to_utf8(model.board), x_mark)
        if raw <= 0 {
            0
        } else if raw >= 49 {
            49
        } else {
            raw.to_u64_wrap()
        }
    }

view : Model -> Str
view = |model| {
    state = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.plays >= 42 {
        "draw"
    } else {
        turn = if model.plays % 2 == 0 { "X" } else { "O" }
        "next=${turn}"
    }
    rows = rows_text(Str.to_utf8(model.board))
    ai_tag = if model.ai == "off" { "" } else { " ai=${model.ai}" }
    hint_tag = if model.hint_col >= 0 { " hint=${model.hint_col.to_str()}" } else { "" }
    danger = danger_col(model)
    danger_tag = if danger <= 6 { " danger=${danger.to_str()}" } else { "" }
    next_tag = if game_over(model) { " [next]" } else { "" }
    buttons = "[0][1][2][3][4][5][6] [hint] [undo] [reset]${next_tag}"
    "${rows}plays=${model.plays.to_str()} ${state}${ai_tag}${hint_tag} score=${live_score(model).to_str()}${danger_tag}\n${buttons}"
}

wants : Model -> Str
wants = |_model| "{}"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model|
    if model.winner != "" {
        model.winner
    } else if model.plays >= 42 {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.winner != "" {
        "${model.winner} wins in ${model.plays.to_str()} plays"
    } else if model.plays >= 42 {
        "Draw after 42 plays"
    } else {
        "In progress (${model.plays.to_str()} plays)"
    }

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    b_hash = SimSnapshot.fnv1a64(Str.to_utf8(model.board))
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([b_hash, model.plays, model.seed, if model.adjusted { 1 } else { 0 }]))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "connect-four-s${model.seed.to_str()}-p${model.plays.to_str()}"
    if model.winner == "X" and model.ai != "off" and !model.adjusted {
        # Same value the view/records report as score= (see live_score).
        sc = live_score(model)
        match RunGraph.plan_leaderboard_entry({
            app_id: "connect-four",
            run_id: run_id,
            player_id: "X",
            cohort: "ai-${model.ai}",
            score: sc,
            metric: "match_win",
            provenance: "self_reported",
            next_tick_assisted: Bool.False,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "connect-four",
            build_sha256: "connect-four-v2",
            seed: model.seed,
            cohort: if model.ai == "off" { "2p" } else { "ai-${model.ai}" },
            offline: Bool.True,
            started_at: model.plays,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |model| {
    o_player = if model.ai == "off" { "O" } else { "AI-${model.ai}" }
    milestone = model.winner != "" or model.plays >= 42
    danger = danger_col(model)
    danger_text = if danger <= 6 { danger.to_str() } else { "-1" }
    encode_or_crash(
        RocJson.Object([
            { key: "board", value: RocJson.String(model.board) },
            { key: "plays", value: RocJson.Number(model.plays.to_str()) },
            { key: "winner", value: RocJson.String(model.winner) },
            { key: "moves", value: RocJson.Array(List.map(model.moves, |c| RocJson.Number(c.to_str()))) },
            { key: "win_line", value: RocJson.Array(List.map(model.win_line, |i| RocJson.Number(i.to_str()))) },
            { key: "ai", value: RocJson.String(model.ai) },
            { key: "hint_col", value: RocJson.Number(model.hint_col.to_str()) },
            { key: "score", value: RocJson.Number(live_score(model).to_str()) },
            { key: "danger_col", value: RocJson.Number(danger_text) },
            { key: "adjusted", value: RocJson.Bool(model.adjusted) },
            { key: "run_schema", value: RocJson.String("id.run/v1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "persistence_hint", value: RocJson.String("auto_saved") },
            { key: "autosave_milestone", value: RocJson.Bool(milestone) },
            { key: "state_hash", value: RocJson.String(state_hash_hex(model)) },
            { key: "graph_proposal", value: RocJson.String(graph_proposal_json(model)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("connect-four") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String(o_player)]) },
                    { key: "outcome", value: RocJson.String(result_outcome(model)) },
                    { key: "leaderboard_eligible", value: RocJson.Bool(!model.adjusted) },
                    { key: "summary", value: RocJson.String(result_summary(model)) },
                ]),
            },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("2") },
        { key: "board", value: RocJson.String(model.board) },
        { key: "moves", value: RocJson.Array(List.map(model.moves, |c| RocJson.Number(c.to_str()))) },
        { key: "ai", value: RocJson.String(model.ai) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "adjusted", value: RocJson.Bool(model.adjusted) },
    ]),
)

restore : Str -> Model
restore = |raw|
    if Str.count_utf8_bytes(raw) > 2048 {
        init(0)
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => restore_v2(doc)
            Err(_) => restore_legacy_board(raw)
        }
    }

restore_legacy_board : Str -> Model
restore_legacy_board = |board| {
    cells = Str.to_utf8(board)
    known = List.len(cells) == 42 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    xs = List.len(List.keep_if(cells, |c| c == x_mark))
    os = List.len(List.keep_if(cells, |c| c == o_mark))
    if !known or !settled(cells) or !(xs == os or xs == os + 1) {
        init(0)
    } else {
        win = win_info_of(cells)
        restored_board = bytes_to_str(cells, empty_board)
        {
            ..init(0),
            board: restored_board,
            plays: xs + os,
            winner: win.winner,
            win_line: win.line,
        }
    }
}

restore_v2 : RocJson -> Model
restore_v2 = |doc|
    if u64_field(doc, "v") != 2 {
        init(0)
    } else {
        raw_ai = RocJson.get_string_or(doc, "ai", "")
        ai = if raw_ai == "easy" or raw_ai == "medium" or raw_ai == "hard" { raw_ai } else { "off" }
        seed = u64_field_or(doc, "seed", 0)
        adj = RocJson.get_bool_or(doc, "adjusted", Bool.False)
        board_str = RocJson.get_string_or(doc, "board", "")
        base_board = restore_legacy_board(board_str)
        if base_board.board != board_str {
            init(0)
        } else {
            raw_moves = RocJson.get_array_or(doc, "moves", [])
            moves = List.fold(List.take_first(raw_moves, 42), [], |acc, item|
                match RocJson.as_number(item) {
                    Ok(s) =>
                        match U64.from_str(s) {
                            Ok(n) => if n <= 6 { List.append(acc, n) } else { acc }
                            Err(_) => acc
                        }
                    Err(_) => acc
                })
            # If move log is present, verify replay matches board verbatim
            if !List.is_empty(moves) {
                replayed = replay_moves(moves, { ..init(seed), ai: ai, adjusted: adj })
                if replayed.board == board_str { replayed } else { init(0) }
            } else {
                { ..base_board, ai: ai, seed: seed, adjusted: adj }
            }
        }
    }

# --- Helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "connect-four attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

parse_column = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(digit) => if digit >= 48 and digit <= 54 { digit.to_u64() - 48 } else { 255 }
            Err(_) => 255
        }
    } else {
        255
    }
}

move_of : Str -> U64
move_of = |ev| {
    digit = parse_column(ev)
    if digit <= 6 { digit } else { click_column(ev) }
}

click_column : Str -> U64
click_column = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y <= 5 and x <= 6 { x } else { 255 }
    }
    Err(_) => 255
}

u64_field : RocJson, Str -> U64
u64_field = |value, key| u64_field_or(value, key, 255)

u64_field_or : RocJson, Str, U64 -> U64
u64_field_or = |value, key, fallback|
    match RocJson.as_number(RocJson.get_or_null(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }
        Err(_) => fallback
    }

cell_at : List(U8), U64 -> U8
cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

mark_name = |cell| if cell == x_mark { "X" } else { "O" }

drop_index : List(U8), U64 -> U64
drop_index = |cells, column|
    List.fold(
        [5, 4, 3, 2, 1, 0],
        255,
        |found, row| {
            index = row * 7 + column
            if found != 255 {
                found
            } else if cell_at(cells, index) == empty_cell {
                index
            } else {
                255
            }
        },
    )

line_of_four : List(U8), U64, U64 -> Bool
line_of_four = |cells, index, step| {
    cell = cell_at(cells, index)
    cell != empty_cell
    and cell == cell_at(cells, index + step)
    and cell == cell_at(cells, index + 2 * step)
    and cell == cell_at(cells, index + 3 * step)
}

win_info_at : List(U8), U64 -> { winner : Str, line : List(U64) }
win_info_at = |cells, index| {
    row = index / 7
    col = index % 7
    if col <= 3 and line_of_four(cells, index, 1) {
        { winner: mark_name(cell_at(cells, index)), line: [index, index + 1, index + 2, index + 3] }
    } else if row <= 2 and line_of_four(cells, index, 7) {
        { winner: mark_name(cell_at(cells, index)), line: [index, index + 7, index + 14, index + 21] }
    } else if row <= 2 and col <= 3 and line_of_four(cells, index, 8) {
        { winner: mark_name(cell_at(cells, index)), line: [index, index + 8, index + 16, index + 24] }
    } else if row <= 2 and col >= 3 and line_of_four(cells, index, 6) {
        { winner: mark_name(cell_at(cells, index)), line: [index, index + 6, index + 12, index + 18] }
    } else {
        { winner: "", line: [] }
    }
}

win_info_of : List(U8) -> { winner : Str, line : List(U64) }
win_info_of = |cells|
    List.fold(
        List.map_with_index(cells, |_cell, index| index),
        { winner: "", line: [] },
        |found, index| if found.winner != "" { found } else { win_info_at(cells, index) },
    )

settled : List(U8) -> Bool
settled = |cells|
    List.all(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        |entry| entry.cell == empty_cell or entry.index >= 35 or cell_at(cells, entry.index + 7) != empty_cell,
    )

rows_text : List(U8) -> Str
rows_text = |cells| {
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 7 == 6 { List.append(with_cell, 10) } else { with_cell }
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect init(0).board == empty_board and List.len(Str.to_utf8(empty_board)) == 42
expect play(["3"]).board == "--------------------------------------X---"
expect play(["3", "3"]).board == "-------------------------------O------X---"
expect view(play(["3"])) == "-------\n-------\n-------\n-------\n-------\n---X---\nplays=1 next=O score=3\n[0][1][2][3][4][5][6] [hint] [undo] [reset]"

vertical : Model
vertical = play(["0", "1", "0", "1", "0", "1", "0"])

expect vertical.winner == "X" and vertical.plays == 7 and vertical.board == "--------------X------XO-----XO-----XO-----"
expect List.len(vertical.win_line) == 4
expect play(["0", "0", "1", "1", "2", "2", "3"]).winner == "X"
expect play(["0", "0", "1", "1", "2", "2", "3"]).board == "----------------------------OOO----XXXX---"

diagonal : Model
diagonal = play(["0", "1", "1", "2", "2", "3", "2", "3", "3", "6", "3"])

expect diagonal.winner == "X" and diagonal.plays == 11 and diagonal.board == "-----------------X-----XX----XXO---XOOO--O"
expect play(["0", "0", "1", "1", "2", "2"]).winner == ""
expect {
    wrapped = play(["0", "4", "4", "5", "5", "6", "6"])
    wrapped.winner == "" and wrapped.plays == 7
}

expect update(vertical, 1, "5") == vertical
expect {
    full = play(["0", "0", "0", "0", "0", "0"])
    full.board == "O------X------O------X------O------X------" and update(full, 1, "0") == full
}
expect update(init(0), 1, "7") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)
expect update(vertical, 1, "reset") == init(0)
expect update(vertical, 1, "  reset\n") == init(0)

# Snapshots round-trip (v2 JSON + legacy 42-char board restore)
expect restore(snapshot(diagonal)) == diagonal
expect restore(snapshot(play(["3", "3"]))).plays == 2
expect restore("--------------------------------------X---").plays == 1
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X-----------------------------------------") == init(0)
expect restore("-----------------------------------------O") == init(0)

expect Str.contains(records(vertical), "\"result_kind\":\"match\"")
expect Str.contains(records(vertical), "\"outcome\":\"X\"")
expect Str.contains(records(play(["3"])), "\"outcome\":\"in_progress\"")
expect Str.contains(records(vertical), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(vertical), "\"run_schema\":\"id.run/v1\"")

click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":0}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":0}"

expect update(init(0), 1, click_release("3", "0")) == play(["3"])
expect update(init(0), 1, click_release("3", "5")) == play(["3"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("3", "6")) == init(0)
expect update(init(0), 1, click_release("7", "0")) == init(0)

expect {
    checkpoint = play(["0", "1", "1", "2", "2"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        [click_release("3", "0"), "2", "3", "3", "6", click_release("3", "2")],
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == diagonal and records(finished) == records(diagonal)
}

# AI opponent automatically replies, blocks threats, takes immediate wins, and supports hint + undo
expect {
    vs_ai = update(update(init(5), 1, "ai hard"), 1, "3")
    vs_ai.plays == 2 and vs_ai.ai == "hard" and List.len(vs_ai.moves) == 2 and restore(snapshot(vs_ai)) == vs_ai
}

expect {
    # X threatens 4-in-a-row on col 0 (3 vertical X's); AI medium MUST block col 0!
    threat = play(["0", "1", "0", "2", "0"])
    blocked = update(threat, 1, "ai-move")
    List.last(blocked.moves) == Ok(0)
}

expect {
    hinted = update(play(["0", "1", "0", "2", "0"]), 1, "hint")
    hinted.hint_col == 0 and hinted.plays == 5
}

expect {
    m = play(["3", "4"])
    u = update(m, 1, "undo")
    u.plays == 1 and u.adjusted == Bool.True and Str.contains(records(u), "\"leaderboard_eligible\":false")
}

# Arcade-quarter surface: button row, "next", live score, danger warning.
# Button row is always present; [next] appears only after a win/draw.
expect Str.contains(view(init(0)), "[0][1][2][3][4][5][6] [hint] [undo] [reset]")
expect !Str.contains(view(init(0)), "[next]")
expect Str.contains(view(vertical), "winner=X")
    and Str.contains(view(vertical), "[0][1][2][3][4][5][6] [hint] [undo] [reset] [next]")

drawn : Model
drawn = restore("XXOOXXOOOXXOOXXXOOXXOOOXXOOXXXOOXXOOOXXOOX")

expect drawn.plays == 42 and drawn.winner == ""
expect Str.contains(view(drawn), "draw")
    and Str.contains(view(drawn), "[reset] [next]")
    and Str.contains(view(drawn), "score=50")

# "next" starts a fresh game after a win/draw, keeping ai+seed; mid-game
# it is a no-op. Text and JSON forms behave the same.
expect update(vertical, 1, "next") == init(0)
expect update(vertical, 1, "NEXT") == init(0)
expect update(vertical, 1, "{\"kind\":\"Next\"}") == init(0)
expect update(play(["3"]), 1, "next") == play(["3"])
expect update(init(0), 1, "next") == init(0)
expect {
    seeded_win = update(
        List.fold(["0", "1", "0", "1", "0", "1", "0"], init(7), |m, mv| update(m, 1, mv)),
        1,
        "ai hard",
    )
    fresh = update(seeded_win, 1, "next")
    seeded_win.winner == "X" and fresh == { ..init(7), ai: "hard" }
        and fresh.board == empty_board and fresh.plays == 0 and fresh.winner == ""
}
expect update(update(drawn, 1, "ai medium"), 1, "next") == { ..init(0), ai: "medium" }

# Live score (see live_score): 0 at start, threat-based provisional in
# progress, level+speed bonus on a win, 50 for a draw; mirrored in records.
expect Str.contains(view(init(0)), "score=0")
    and Str.contains(records(init(0)), "\"score\":0")
expect Str.contains(view(vertical), "score=450")
    and Str.contains(records(vertical), "\"score\":450")
expect Str.contains(view(update(vertical, 1, "ai hard")), "score=650")
expect Str.contains(view(update(vertical, 1, "ai medium")), "score=550")
expect Str.contains(records(drawn), "\"score\":50")
expect live_score(play(["3"])) == 3 and live_score(vertical) == 450 and live_score(drawn) == 50

# Danger warning: opponent of the side to move has an immediate winning
# column. X threatens column 0 here (O to move), and vice versa below.
expect Str.contains(view(play(["0", "1", "0", "2", "0"])), "next=O")
    and Str.contains(view(play(["0", "1", "0", "2", "0"])), "danger=0")
    and Str.contains(records(play(["0", "1", "0", "2", "0"])), "\"danger_col\":0")
    and Str.contains(view(play(["0", "1", "0", "2", "0"])), "score=49")
expect Str.contains(view(play(["1", "0", "2", "0", "6", "0"])), "next=X")
    and Str.contains(view(play(["1", "0", "2", "0", "6", "0"])), "danger=0")
expect !Str.contains(view(init(0)), "danger=")
    and !Str.contains(view(play(["3"])), "danger=")
    and Str.contains(records(init(0)), "\"danger_col\":-1")
# Blocking the threat clears the warning; no warning once the game is over.
expect !Str.contains(view(play(["0", "1", "0", "2", "0", "0"])), "danger=")
expect !Str.contains(view(vertical), "danger=")
    and !Str.contains(view(drawn), "danger=")
