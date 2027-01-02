import lib.RocNum
import lib.RocJson
import graph.RunGraph
import sim.SimSnapshot
import lib.RocText
import primitives.Cohort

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
# - Arcade-quarter surface: view ends with state-aware verbatim button rows
#   ("Buttons: [0] ... [hint] [undo]" / "Buttons: [quit] [help]" in play;
#   only tokens that work right now are shown - no dead [next] mid-round,
#   no [ai hard] after play starts, no full columns). Every label works
#   exactly as typed, bare or bracketed ("hint" and "[hint]"), in any case,
#   from the button deck, the text box, or the terminal. The view also
#   carries GOAL, DANGER, SCORE, and GRADE lines (S-F; a loss is F) and a
#   Notice line: junk is a loud "ERROR: ..." with zero game-state change.
#   DANGER warns that an immediate winning drop exists but never names the
#   column - that exact answer is what the capped, priced hint is for.
# - Match play: rounds are tallied (first to 3 round wins takes the match).
#   A result banks exactly once, when the round ends. "next" after a
#   win/draw advances the round and seed and escalates the AI a level after
#   an X win / eases it after an AI win. "reset" only re-setups a fresh
#   board: it cannot abandon a losing round or unbank/replay a banked
#   result (both are loud ERRORs); "quit" forfeits in play, banking the
#   loss. The AI level is locked once play starts, so a nearly-won game
#   cannot be relabelled "hard" for score/leaderboard farming, and
#   "ai-move" only moves for the AI on its own turn. Hints and undos are
#   capped at 3 per round and each adds 25 to a persistent debt (quit adds
#   50); debt and the caps survive reset and restore, mark the round
#   adjusted (leaderboard-ineligible), and clear only when a finished
#   round advances via "next". Snapshots keep the v2 shape with additive
#   fields only (debt/forfeits/hint_col/chk, omitted when default, so the
#   default snapshot is byte-identical); legacy 42-char boards and older
#   v2 saves still restore but as adjusted, and tampered checksums,
#   impossible tallies, and unreachable boards restore a new game.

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
    notice : Str,
    hints_used : U64,
    undos_used : U64,
    round : U64,
    x_wins : U64,
    o_wins : U64,
    draws : U64,
    banked : Bool,
    debt : U64,
    forfeits : U64,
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
    notice: "Round 1: X to move. Type a column 0-6, pick an AI level, or type help.",
    hints_used: 0,
    undos_used: 0,
    round: 1,
    x_wins: 0,
    o_wins: 0,
    draws: 0,
    banked: Bool.False,
    debt: 0,
    forfeits: 0,
    difficulty: "normal",
}

# Every rejection and every successful action lands here, so the view's
# Notice line always explains the last input instead of failing silently.
reject_with : Model, Str -> Model
reject_with = |model, msg| { ..model, notice: "ERROR: ${msg}" }

# Non-error explanations (help, status, re-asking a shown hint): notice
# only, no game-state change, and no ERROR prefix.
info_with : Model, Str -> Model
info_with = |model, msg| { ..model, notice: msg }

help_text : Str
help_text = "Commands: 0-6 or col N drops; ai off|easy|medium|hard (fresh board only); ai-move (AI turn only); hint/undo (max 3/round, +25 debt each, debt survives reset/restore); quit forfeits (+50 debt, loss banked); reset only re-setups a fresh board; next after win/draw/quit = rematch (AI escalates after X win, eases after loss). Buttons shown are exactly the commands that work now; labels work bare or bracketed, any case. Junk is an ERROR and changes nothing."

hint_cap : U64
hint_cap = 3

undo_cap : U64
undo_cap = 3

assist_cost : U64
assist_cost = 25

# ASCII-lowercase, strip one surrounding bracket pair, and collapse
# whitespace runs, so "  [AI   Hard] ", "ai hard", and "AI HARD" are the
# same command. Button labels therefore work exactly as typed.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    trimmed = RocText.trim(raw)
    bytes = Str.to_utf8(trimmed)
    inner =
        if List.len(bytes) >= 2 and cell_at(bytes, 0) == 91 and cell_at(bytes, RocNum.sub_floor(List.len(bytes), 1)) == 93 {
            List.drop_first(List.drop_last(bytes, 1), 1)
        } else {
            bytes
        }
    lowered = List.map(inner, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    collapsed = List.fold(lowered, { out: [], gap: Bool.True }, |acc, b|
        if b == 32 or b == 9 or b == 10 or b == 13 {
            { out: acc.out, gap: Bool.True }
        } else if acc.gap and !List.is_empty(acc.out) {
            { out: List.append(List.append(acc.out, 32), b), gap: Bool.False }
        } else {
            { out: List.append(acc.out, b), gap: Bool.False }
        })
    bytes_to_str(collapsed.out, "")
}

ascii_lower_str : Str -> Str
ascii_lower_str = |raw| bytes_to_str(List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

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
id_cohort_base_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    cmd = normalize_cmd(ev)
    if trimmed == "" {
        reject_with(model, "Empty input: type a column 0-6 or a command like hint, undo, quit, next, help.")
    } else if Str.starts_with(trimmed, "{") {
        match parse_json_cmd(trimmed) {
            SetAi(level) => set_ai_level(model, level)
            AiMove => command_ai_move(model)
            Hint => compute_hint(model)
            Undo => do_undo(model)
            Next => do_next(model)
            ResetCmd => do_reset(model)
            QuitCmd => do_quit(model)
            HelpCmd => info_with(model, help_text)
            InvalidCmd(why) => reject_with(model, why)
            NotCmd => {
                # Pointer events: a press or a drag (is_click false) is part
                # of a gesture, not an error, so it stays silent. A real
                # click off the board, or malformed JSON, explains itself.
                column = click_column(trimmed)
                if column <= 6 {
                    try_human_column(model, column)
                } else if is_pointer_event(trimmed) {
                    if is_click_event(trimmed) {
                        reject_with(model, "That click missed the board: click a column 0-6 in rows 0-5, or type the column digit.")
                    } else {
                        model
                    }
                } else {
                    reject_with(model, "Unrecognised JSON command. Type help for commands.")
                }
            }
        }
    } else if cmd == "reset" {
        do_reset(model)
    } else if cmd == "next" {
        do_next(model)
    } else if cmd == "quit" {
        do_quit(model)
    } else if cmd == "help" {
        info_with(model, help_text)
    } else if cmd == "ai off" {
        set_ai_level(model, "off")
    } else if cmd == "ai easy" {
        set_ai_level(model, "easy")
    } else if cmd == "ai medium" {
        set_ai_level(model, "medium")
    } else if cmd == "ai hard" {
        set_ai_level(model, "hard")
    } else if cmd == "ai" {
        info_with(model, "AI is ${model.ai}. Set it before play starts with ai off, ai easy, ai medium, or ai hard; ai-move moves for the AI on its turn.")
    } else if cmd == "ai-move" {
        command_ai_move(model)
    } else if cmd == "hint" {
        compute_hint(model)
    } else if cmd == "undo" {
        do_undo(model)
    } else {
        column = column_word(cmd)
        if column <= 6 {
            try_human_column(model, column)
        } else if column == 7 {
            reject_with(model, "Columns are 0-6: '${cmd}' is off the board. Pick a column from 0 to 6.")
        } else if Str.starts_with(cmd, "ai ") {
            reject_with(model, "Unknown AI level in '${cmd}': use ai off, ai easy, ai medium, or ai hard (before play starts).")
        } else if Str.starts_with(cmd, "col") or Str.starts_with(cmd, "drop") or Str.starts_with(cmd, "play") {
            reject_with(model, "Usage: col N, drop N, or just N, where N is a column 0-6.")
        } else {
            reject_with(model, "Unknown command '${cmd}'. Type help for commands.")
        }
    }
}

# "3", "col 3", "column 3", "drop 3", "play 3" -> 3; a digit 7-9 (bare or
# after col/drop/play) -> 7 (off-board sentinel); anything else -> 255.
column_word : Str -> U64
column_word = |cmd| {
    digit = parse_column(cmd)
    if digit <= 6 {
        digit
    } else if cmd == "7" or cmd == "8" or cmd == "9" {
        7
    } else {
        parts = Str.split_on(cmd, " ")
        if List.len(parts) == 2 {
            head = match List.first(parts) {
                Ok(text) => text
                Err(_) => ""
            }
            tail = match List.last(parts) {
                Ok(text) => text
                Err(_) => ""
            }
            tail_digit = parse_column(tail)
            if head == "col" or head == "column" or head == "drop" or head == "play" {
                if tail_digit <= 6 {
                    tail_digit
                } else if tail == "7" or tail == "8" or tail == "9" {
                    7
                } else {
                    255
                }
            } else {
                255
            }
        } else {
            255
        }
    }
}

is_pointer_event : Str -> Bool
is_pointer_event = |text| match RocJson.decode(text) {
    Ok(doc) => RocJson.get_string_or(doc, "type", "") == "pointer"
    Err(_) => Bool.False
}

is_click_event : Str -> Bool
is_click_event = |text| match RocJson.decode(text) {
    Ok(doc) =>
        RocJson.get_string_or(doc, "type", "") == "pointer"
        and RocJson.get_string_or(doc, "event", "") == "release"
        and RocJson.get_string_or(doc, "button", "") == "primary"
        and RocJson.get_bool_or(doc, "is_click", Bool.False)
    Err(_) => Bool.False
}

# A human column drop, with an explanation for every way it can be refused.
# In AI mode the human is X; typing a column on the AI's turn is refused
# rather than letting the human play the AI's pieces (or vice versa).
try_human_column : Model, U64 -> Model
try_human_column = |model, column|
    if model.winner != "" {
        reject_with(model, "Round over: ${model.winner} already won. Type next for round ${(model.round + 1).to_str()}.")
    } else if model.plays >= 42 {
        reject_with(model, "Round over: the board is full and drawn. Type next for round ${(model.round + 1).to_str()}.")
    } else if column > 6 {
        reject_with(model, "Columns are 0-6: column ${column.to_str()} is off the board.")
    } else if model.ai != "off" and model.plays % 2 == 1 {
        reject_with(model, "It is the AI's turn (O, ${model.ai}): type ai-move to let it play, or undo/quit.")
    } else if drop_index(Str.to_utf8(model.board), column) > 41 {
        reject_with(model, "Column ${column.to_str()} is full: pick another column 0-6.")
    } else {
        after_human = drop_piece(model, column)
        if after_human.ai != "off" and after_human.winner == "" and after_human.plays < 42 and after_human.plays % 2 == 1 {
            do_ai_turn(after_human, after_human.ai)
        } else {
            after_human
        }
    }

# The AI level is part of the round setup: it can only change on a fresh
# board. Changing it mid-round (or after the win) would relabel the round
# for score and leaderboard purposes, so it is refused with directions.
set_ai_level : Model, Str -> Model
set_ai_level = |model, level|
    if model.plays > 0 {
        reject_with(model, "AI level is locked at ${model.ai} once play starts (score and leaderboard use the level the round was played at). Finish or quit the round and type next, then set the level on the fresh board.")
    } else if level == model.ai {
        info_with(model, "AI is already ${level}. X moves first: type a column 0-6.")
    } else if level == "off" {
        { ..model, ai: "off", hint_col: -1, notice: "AI off: two-player game, X and O alternate. X to move: type a column 0-6." }
    } else {
        { ..model, ai: level, hint_col: -1, notice: "AI set to ${level}: you are X and move first; the AI (O) replies after each of your drops. Type a column 0-6." }
    }

# "ai-move" is only for the AI, on the AI's turn. It is not a free best-move
# button for the human side and does not conjure an opponent in 2P mode.
command_ai_move : Model -> Model
command_ai_move = |model|
    if model.ai == "off" {
        reject_with(model, "No AI in this game (ai off, two-player): set ai easy, ai medium, or ai hard on a fresh board, or just drop a piece for the side to move.")
    } else if game_over(model) {
        reject_with(model, "Round over: type next for the next round.")
    } else if model.plays % 2 == 0 {
        reject_with(model, "It is your turn (X): drop a piece in a column 0-6; the AI (${model.ai}) replies as O.")
    } else {
        do_ai_turn(model, model.ai)
    }

# Reset only re-setups a fresh board, preserving AI level, seed, round,
# tally, hint/undo caps, adjusted, and debt. Mid-round it cannot abandon a
# losing position (quit forfeits, banking the loss), and after a banked
# finish it cannot unbank and replay the round for score/tally farming
# (next advances). Both refusals are loud ERRORs with zero state change.
do_reset : Model -> Model
do_reset = |model|
    if game_over(model) {
        reject_with(model, "Reset cannot unbank a finished round (match X ${model.x_wins.to_str()}-${model.o_wins.to_str()} O, debt=${model.debt.to_str()}): type next for the next round.")
    } else if model.plays > 0 {
        reject_with(model, "Reset cannot abandon round ${model.round.to_str()} in play: play it out, or quit to forfeit (+50 debt, loss banked). Reset only re-setups a fresh board.")
    } else {
        {
            ..init(model.seed),
            ai: model.ai,
            round: model.round,
            x_wins: model.x_wins,
            o_wins: model.o_wins,
            draws: model.draws,
            hints_used: model.hints_used,
            undos_used: model.undos_used,
            adjusted: model.adjusted,
            debt: model.debt,
            forfeits: model.forfeits,
            notice: "Reset round ${model.round.to_str()}: fresh board, AI ${model.ai}, match X ${model.x_wins.to_str()}-${model.o_wins.to_str()} O (draws ${model.draws.to_str()}), debt=${model.debt.to_str()} kept. X to move: type a column 0-6.",
        }
    }

# Quit is the explicit forfeit: the loss banks for the other side, debt
# grows by 50, the round is adjusted and grade F (for X), and undo cannot
# take a forfeit back. Debt survives quit/restore; only next (after the
# banked loss, easing the AI) starts a clean round.
do_quit : Model -> Model
do_quit = |model|
    if game_over(model) {
        reject_with(model, "Round already over: type next for the next round.")
    } else if model.plays == 0 {
        reject_with(model, "Nothing to quit yet: no moves played. Drop a piece, set the AI level, or reset the fresh board.")
    } else {
        quitter = if model.ai != "off" { "X" } else if model.plays % 2 == 0 { "X" } else { "O" }
        victor = if quitter == "X" { "O" } else { "X" }
        forfeited = {
            ..model,
            winner: victor,
            win_line: [],
            hint_col: -1,
            adjusted: Bool.True,
            debt: model.debt + 50,
            forfeits: model.forfeits + 1,
        }
        banked_m = bank_result(forfeited)
        { ..banked_m, notice: "${quitter} quits and forfeits round ${model.round.to_str()}: ${victor} banks the win, ${match_text(banked_m)}, debt=${banked_m.debt.to_str()}. Type next for the next round." }
    }

parse_json_cmd : Str -> [SetAi(Str), AiMove, Hint, Undo, Next, ResetCmd, QuitCmd, HelpCmd, InvalidCmd(Str), NotCmd]
parse_json_cmd = |text|
    match RocJson.decode(text) {
        Err(_) => InvalidCmd("That was not valid JSON or a known command. Type help for commands.")
        Ok(doc) => {
            kind = ascii_lower_str(RocJson.get_string_or(doc, "kind", ""))
            if kind == "setai" {
                lvl = ascii_lower_str(RocJson.get_string_or(doc, "level", ""))
                if lvl == "off" or lvl == "easy" or lvl == "medium" or lvl == "hard" {
                    SetAi(lvl)
                } else {
                    InvalidCmd("Unknown AI level '${lvl}': use off, easy, medium, or hard.")
                }
            } else if kind == "aimove" {
                AiMove
            } else if kind == "hint" {
                Hint
            } else if kind == "undo" {
                Undo
            } else if kind == "next" {
                Next
            } else if kind == "reset" {
                ResetCmd
            } else if kind == "quit" {
                QuitCmd
            } else if kind == "help" {
                HelpCmd
            } else if kind == "" {
                NotCmd
            } else {
                InvalidCmd("Unknown JSON command kind '${kind}'. Type help for commands.")
            }
        }
    }

# Saturating subtraction for U64 tallies/penalties (never underflows).

match_text : Model -> Str
match_text = |model| "match X ${model.x_wins.to_str()}-${model.o_wins.to_str()} O (draws ${model.draws.to_str()})"

# Bank a finished round into the match tally exactly once. Undoing the
# finishing move un-banks it (see do_undo), so a result can never be
# counted twice by undo/replay or next (reset cannot unbank).
bank_result : Model -> Model
bank_result = |model|
    if model.banked or !game_over(model) {
        model
    } else if model.winner == "X" {
        banked_m = { ..model, x_wins: model.x_wins + 1, banked: Bool.True }
        { ..banked_m, notice: "X wins round ${model.round.to_str()} in ${model.plays.to_str()} plays! ${match_text(banked_m)}. Type next for the next round." }
    } else if model.winner == "O" {
        banked_m = { ..model, o_wins: model.o_wins + 1, banked: Bool.True }
        { ..banked_m, notice: "O wins round ${model.round.to_str()} in ${model.plays.to_str()} plays! ${match_text(banked_m)}. Type next for the next round." }
    } else {
        banked_m = { ..model, draws: model.draws + 1, banked: Bool.True }
        { ..banked_m, notice: "Draw in round ${model.round.to_str()}: full board, no four in a row. ${match_text(banked_m)}. Type next for the next round." }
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
                    mover = if model.plays % 2 == 0 { "X" } else { "O" }
                    mover_label = if mover == "O" and model.ai != "off" { "AI (O, ${model.ai})" } else { mover }
                    next_turn = if model.plays % 2 == 0 { "O" } else { "X" }
                    moved = {
                        ..model,
                        board: next_board,
                        plays: model.plays + 1,
                        winner: win.winner,
                        win_line: win.line,
                        moves: List.append(model.moves, column),
                        hint_col: -1,
                        notice: "${mover_label} drops in column ${column.to_str()}. ${next_turn} to move.",
                    }
                    bank_result(moved)
                }
                Err(_) => model
            }
        }
    }

# Undo is capped and priced (see undo_cap/assist_cost) and marks the round
# adjusted, so brute-forcing a win by rewinding cannot farm score or the
# leaderboard. Undoing a banked finish un-banks that result first.
do_undo : Model -> Model
do_undo = |model|
    if model.forfeits > 0 and game_over(model) {
        reject_with(model, "A forfeit is final: undo cannot unbank it. Type next for the next round (debt=${model.debt.to_str()} stays on this round's score/grade).")
    } else if List.is_empty(model.moves) {
        reject_with(model, "Nothing to undo: no moves have been played this round.")
    } else if model.undos_used >= undo_cap {
        reject_with(model, "Undo limit reached (${undo_cap.to_str()} per round): play it out, or quit to forfeit.")
    } else {
        pop_count = if model.ai != "off" and model.plays % 2 == 0 and List.len(model.moves) >= 2 { 2 } else { 1 }
        remaining = List.drop_last(model.moves, pop_count)
        base = {
            ..init(model.seed),
            ai: model.ai,
            adjusted: Bool.True,
            hints_used: model.hints_used,
            undos_used: model.undos_used + 1,
            debt: model.debt + assist_cost,
            forfeits: model.forfeits,
            round: model.round,
            x_wins: if model.banked and model.winner == "X" { RocNum.sub_floor(model.x_wins, 1) } else { model.x_wins },
            o_wins: if model.banked and model.winner == "O" { RocNum.sub_floor(model.o_wins, 1) } else { model.o_wins },
            draws: if model.banked and model.winner == "" and model.plays >= 42 { RocNum.sub_floor(model.draws, 1) } else { model.draws },
        }
        rebuilt = replay_moves(remaining, base)
        turn = if rebuilt.plays % 2 == 0 { "X" } else { "O" }
        { ..rebuilt, notice: "Undid ${pop_count.to_str()} move(s) (${rebuilt.undos_used.to_str()}/${undo_cap.to_str()} undos, +${assist_cost.to_str()} debt, debt=${rebuilt.debt.to_str()}, leaderboard off for this round). ${turn} to move." }
    }

escalated_ai : Str -> Str
escalated_ai = |level|
    if level == "easy" {
        "medium"
    } else if level == "medium" {
        "hard"
    } else {
        level
    }

eased_ai : Str -> Str
eased_ai = |level|
    if level == "hard" {
        "medium"
    } else if level == "medium" {
        "easy"
    } else {
        level
    }

# "next" is the rematch button: only once the round is over. The tally is
# already banked, so next only advances the round, rolls the seed (the AI
# tie-breaks change), and escalates/eases the AI. Reaching 3 round wins
# takes the match; the following next starts a fresh match.
do_next : Model -> Model
do_next = |model|
    if !game_over(model) {
        reject_with(model, "Round ${model.round.to_str()} is still in play: next starts a new round only after a win, draw, or quit. Quit forfeits this round.")
    } else {
        next_ai =
            if model.ai == "off" {
                "off"
            } else if model.winner == "X" {
                escalated_ai(model.ai)
            } else if model.winner == "O" {
                eased_ai(model.ai)
            } else {
                model.ai
            }
        match_done = model.x_wins >= 3 or model.o_wins >= 3
        match_winner = if model.x_wins >= 3 { "X" } else { "O" }
        fresh_round = if match_done { 1 } else { model.round + 1 }
        fresh_seed = if model.seed >= 9223372036854775807 { 0 } else { model.seed + 1 }
        ai_note =
            if model.ai == "off" {
                "two-player"
            } else if next_ai == model.ai {
                "AI stays ${next_ai}"
            } else {
                "AI ${model.ai} -> ${next_ai}"
            }
        {
            ..init(fresh_seed),
            ai: next_ai,
            round: fresh_round,
            x_wins: if match_done { 0 } else { model.x_wins },
            o_wins: if match_done { 0 } else { model.o_wins },
            draws: if match_done { 0 } else { model.draws },
            notice: if match_done {
                "${match_winner} takes the match ${model.x_wins.to_str()}-${model.o_wins.to_str()}! New match, round 1, ${ai_note}. X to move: type a column 0-6."
            } else {
                "Round ${fresh_round.to_str()}: ${ai_note}, ${match_text(model)}. First to 3 round wins takes the match. X to move: type a column 0-6."
            },
        }
    }

replay_moves : List(U64), Model -> Model
replay_moves = |moves, start_m|
    List.fold(moves, start_m, |acc, col| drop_piece(acc, col))

# Hints are capped and priced like undos, and mark the round adjusted:
# a hint-assisted win is not leaderboard material. Re-asking for the hint
# already on screen is free (it reveals nothing new).
compute_hint : Model -> Model
compute_hint = |model|
    if game_over(model) {
        reject_with(model, "Round over: no hint needed. Type next for the next round.")
    } else if model.ai != "off" and model.plays % 2 == 1 {
        reject_with(model, "It is the AI's turn (O, ${model.ai}): type ai-move to let it play; hints are for your move.")
    } else if model.hint_col >= 0 {
        info_with(model, "Hint already shown for this position: drop in column ${model.hint_col.to_str()} (no extra charge).")
    } else if model.hints_used >= hint_cap {
        reject_with(model, "Hint limit reached (${hint_cap.to_str()} per round): trust your read, or undo/quit.")
    } else {
        cells = Str.to_utf8(model.board)
        mark = if model.plays % 2 == 0 { x_mark } else { o_mark }
        col = choose_best_column(cells, mark, "medium", model.seed, model.plays)
        if col > 6 {
            reject_with(model, "No legal column to hint: the board has no room.")
        } else {
            {
                ..model,
                hint_col: col.to_i64_wrap(),
                hints_used: model.hints_used + 1,
                adjusted: Bool.True,
                debt: model.debt + assist_cost,
                notice: "Hint ${(model.hints_used + 1).to_str()}/${hint_cap.to_str()} (+${assist_cost.to_str()} debt, debt=${(model.debt + assist_cost).to_str()}, leaderboard off for this round): drop in column ${col.to_str()}.",
            }
        }
    }

do_ai_turn : Model, Str -> Model
do_ai_turn = |model, level|
    if model.winner != "" or model.plays >= 42 {
        model
    } else {
        cells = Str.to_utf8(model.board)
        mark = if model.plays % 2 == 0 { x_mark } else { o_mark }
        col = choose_best_column(cells, mark, level, model.seed, model.plays)
        if col <= 6 {
            drop_piece(model, col)
        } else {
            reject_with(model, "The AI has no legal column: the board is full.")
        }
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
                    # Seed tie-breaks near-equal moves at every level (next
                    # rolls the seed), so medium/hard are not one memorisable
                    # line; jitter is far too small to override a win/block,
                    # which are checked exactly above. Modulo first so a
                    # huge restored seed cannot overflow.
                    jitter = (SimSnapshot.mix_seed(seed % 1000003 + plays * 7, col) % 5).to_i64_wrap() - 2
                    raw_sc =
                        if depth <= 1 {
                            evaluate_board(next_cells, ai_mark) + jitter
                        } else {
                            (0 - negamax(next_cells, depth - 1, -10000000, 0 - acc.alpha, enemy)) + jitter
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
# - X win: level bonus + speed bonus (42 - plays) * 10. The bonus is
#   300/200/100 when X beats hard/medium/easy AI (the same formula the
#   RunGraph leaderboard entry uses), and a flat 100 for a 2P X win.
#   So the slowest possible X win still scores 100 before debt.
# - O win (X loses, incl. quit/forfeit): consolation only, min(plays, 25),
#   always below a draw - losing never scores like winning.
# - Draw: 50.
# - In progress: threat-based provisional score from X's perspective, the
#   AI's evaluate_board clamped to 0..49 (0 on an empty or X-losing board;
#   e.g. X taking the center column scores 3, an open X three-in-a-row
#   saturates the 49 cap).
# - Minus debt (25 per hint/undo, 50 per quit; saturating at 0), so
#   assisted wins cannot outscore clean ones. Debt survives reset and
#   restore and clears only on next after a finished round. The AI level
#   in the formula is the level the round was actually played at: it locks
#   at first drop.
live_score : Model -> U64
live_score = |model| {
    base = if model.winner == "O" {
        if model.plays < 25 { model.plays } else { 25 }
    } else if model.winner == "X" {
        level_bonus =
            if model.ai == "hard" {
                300
            } else if model.ai == "medium" {
                200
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
    RocNum.sub_floor(base, model.debt)
}

# S-F grade for X (score/grade track X; in 2P, O winning grades X F).
# Pending while in play; a loss/forfeit is F, a draw E, an X win grades by
# score (S >= 550: clean and fast vs hard; A >= 400, B >= 300, C >= 200,
# D >= 100, else E - debt can drag a win down but never to F).
grade_text : Model -> Str
grade_text = |model|
    if model.winner == "O" {
        "F"
    } else if model.winner == "X" {
        sc = live_score(model)
        if model.forfeits > 0 {
            "E"
        } else if sc >= 550 {
            "S"
        } else if sc >= 400 {
            "A"
        } else if sc >= 300 {
            "B"
        } else if sc >= 200 {
            "C"
        } else if sc >= 100 {
            "D"
        } else {
            "E"
        }
    } else if model.plays >= 42 {
        "E"
    } else {
        "pending"
    }

# Append " [token]" to a Buttons row only when that exact command works
# in the current state, so the deck never advertises a dead button.
button_if : Str, Bool, Str -> Str
button_if = |acc, shown, token| if shown { "${acc} [${token}]" } else { acc }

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
    opponent_label =
        if model.ai != "off" and model.plays % 2 == 0 {
            "AI (O)"
        } else if model.plays % 2 == 0 {
            "O"
        } else {
            "X"
        }
    goal_line =
        if model.ai == "off" {
            "GOAL: connect four in a row (across, down, or diagonal); first to 3 round wins takes the match. Two-player: X and O alternate, X first."
        } else {
            "GOAL: connect four in a row (across, down, or diagonal) as X against the ${model.ai} AI (O); first to 3 round wins takes the match, and winning escalates the AI."
        }
    danger_line =
        if danger <= 6 {
            "DANGER: ${opponent_label} has an immediate winning drop - find it and block it, or win now! (the exact column is what hint is for)"
        } else if game_over(model) {
            "DANGER: round over - type next for the next round."
        } else {
            "DANGER: none - ${opponent_label} has no immediate winning column."
        }
    notice_line = if model.notice == "" { "Notice: type help for commands." } else { "Notice: ${model.notice}" }
    score_line = "SCORE: ${live_score(model).to_str()} (X score; debt=${model.debt.to_str()} - hint/undo +25, quit +50; debt survives reset/restore, clears on next)"
    grade_line =
        if grade_text(model) == "pending" {
            "GRADE: pending (S/A/B/C/D/E for an X win or draw by score, F for a loss)"
        } else {
            "GRADE: ${grade_text(model)}"
        }
    over = game_over(model)
    human_turn = model.ai == "off" or model.plays % 2 == 0
    cells = Str.to_utf8(model.board)
    col_open = |col| !over and human_turn and drop_index(cells, col) <= 41
    buttons_a0 = button_if("Buttons:", col_open(0), "0")
    buttons_a1 = button_if(buttons_a0, col_open(1), "1")
    buttons_a2 = button_if(buttons_a1, col_open(2), "2")
    buttons_a3 = button_if(buttons_a2, col_open(3), "3")
    buttons_a4 = button_if(buttons_a3, col_open(4), "4")
    buttons_a5 = button_if(buttons_a4, col_open(5), "5")
    buttons_a6 = button_if(buttons_a5, col_open(6), "6")
    buttons_a7 = button_if(buttons_a6, !over and human_turn and model.hint_col < 0 and model.hints_used < hint_cap, "hint")
    buttons_a8 = button_if(buttons_a7, !List.is_empty(model.moves) and model.undos_used < undo_cap and !(model.forfeits > 0 and over), "undo")
    buttons_a9 = button_if(buttons_a8, !over and model.ai != "off" and model.plays % 2 == 1, "ai-move")
    buttons_a = button_if(buttons_a9, over, "next")
    buttons_b0 = button_if("Buttons:", model.plays == 0 and model.ai != "easy", "ai easy")
    buttons_b1 = button_if(buttons_b0, model.plays == 0 and model.ai != "medium", "ai medium")
    buttons_b2 = button_if(buttons_b1, model.plays == 0 and model.ai != "hard", "ai hard")
    buttons_b3 = button_if(buttons_b2, model.plays == 0 and model.ai != "off", "ai off")
    buttons_b4 = button_if(buttons_b3, model.plays == 0 and !over, "reset")
    buttons_b5 = button_if(buttons_b4, model.plays > 0 and !over, "quit")
    buttons_b = button_if(buttons_b5, Bool.True, "help")
    "${rows}plays=${model.plays.to_str()} ${state}${ai_tag}${hint_tag} score=${live_score(model).to_str()} round=${model.round.to_str()} match=${model.x_wins.to_str()}-${model.o_wins.to_str()} draws=${model.draws.to_str()} hints=${model.hints_used.to_str()}/${hint_cap.to_str()} undos=${model.undos_used.to_str()}/${undo_cap.to_str()} debt=${model.debt.to_str()}\n${goal_line}\n${danger_line}\n${score_line}\n${grade_line}\n${notice_line}\n${buttons_a}\n${buttons_b}"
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
        "${model.winner} wins round ${model.round.to_str()} in ${model.plays.to_str()} plays (${match_text(model)})"
    } else if model.plays >= 42 {
        "Draw in round ${model.round.to_str()} after 42 plays (${match_text(model)})"
    } else {
        "Round ${model.round.to_str()} in progress (${model.plays.to_str()} plays, ${match_text(model)})"
    }

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    b_hash = SimSnapshot.fnv1a64(Str.to_utf8(model.board))
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([b_hash, model.plays, model.seed, if model.adjusted { 1 } else { 0 }, model.round, model.x_wins, model.o_wins, model.draws, model.hints_used, model.undos_used, model.debt, model.forfeits]))
}

leaderboard_ok : Model -> Bool
leaderboard_ok = |model| !model.adjusted and model.hints_used == 0 and model.undos_used == 0 and model.debt == 0 and model.forfeits == 0

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "connect-four-s${model.seed.to_str()}-r${model.round.to_str()}-p${model.plays.to_str()}"
    if model.winner == "X" and model.ai != "off" and leaderboard_ok(model) {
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
id_raw_records = |model| {
    o_player = if model.ai == "off" { "O" } else { "AI-${model.ai}" }
    milestone = model.winner != "" or model.plays >= 42
    danger = danger_col(model)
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
            { key: "danger", value: RocJson.Bool(danger <= 6) },
            { key: "grade", value: RocJson.String(grade_text(model)) },
            { key: "debt", value: RocJson.Number(model.debt.to_str()) },
            { key: "forfeits", value: RocJson.Number(model.forfeits.to_str()) },
            { key: "adjusted", value: RocJson.Bool(model.adjusted) },
            { key: "notice", value: RocJson.String(model.notice) },
            { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
            { key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) },
            { key: "round", value: RocJson.Number(model.round.to_str()) },
            { key: "x_wins", value: RocJson.Number(model.x_wins.to_str()) },
            { key: "o_wins", value: RocJson.Number(model.o_wins.to_str()) },
            { key: "draws", value: RocJson.Number(model.draws.to_str()) },
            { key: "banked", value: RocJson.Bool(model.banked) },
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
                    { key: "leaderboard_eligible", value: RocJson.Bool(leaderboard_ok(model)) },
                    { key: "summary", value: RocJson.String(result_summary(model)) },
                ]),
            },
        ]),
    )
}

# Tamper-evident checksum over every snapshot field that matters. It is
# not a secret (a forger who reads this code can recompute it), so restore
# also clamps/validates every field and treats checksum-less non-pristine
# saves as adjusted (leaderboard-ineligible): a hand-written "hard win"
# can be played from, but never banked as a clean leaderboard result.
snapshot_checksum : Model -> Str
snapshot_checksum = |model| {
    moves_text = List.fold(model.moves, "", |acc, col| "${acc}${col.to_str()},")
    adj_text = if model.adjusted { "1" } else { "0" }
    banked_text = if model.banked { "1" } else { "0" }
    canonical = "c4|${model.board}|${moves_text}|${model.ai}|${model.seed.to_str()}|${adj_text}|${model.notice}|${model.hints_used.to_str()}|${model.undos_used.to_str()}|${model.round.to_str()}|${model.x_wins.to_str()}|${model.o_wins.to_str()}|${model.draws.to_str()}|${banked_text}|${model.debt.to_str()}|${model.forfeits.to_str()}|${model.hint_col.to_str()}|${model.winner}|${model.plays.to_str()}"
    SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8(canonical)))
}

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
id_raw_snapshot = |model| {
    base_fields = [
        { key: "v", value: RocJson.Number("2") },
        { key: "board", value: RocJson.String(model.board) },
        { key: "moves", value: RocJson.Array(List.map(model.moves, |c| RocJson.Number(c.to_str()))) },
        { key: "ai", value: RocJson.String(model.ai) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "adjusted", value: RocJson.Bool(model.adjusted) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "x_wins", value: RocJson.Number(model.x_wins.to_str()) },
        { key: "o_wins", value: RocJson.Number(model.o_wins.to_str()) },
        { key: "draws", value: RocJson.Number(model.draws.to_str()) },
        { key: "banked", value: RocJson.Bool(model.banked) },
    ]
    # Additive fields are omitted at their defaults, so a pristine/default
    # snapshot encodes byte-identically to the pre-debt format.
    pristine = model.plays == 0 and List.is_empty(model.moves) and model.winner == ""
        and !model.adjusted and model.hints_used == 0 and model.undos_used == 0
        and model.round == 1 and model.x_wins == 0 and model.o_wins == 0
        and model.draws == 0 and !model.banked and model.debt == 0
        and model.forfeits == 0 and model.hint_col < 0
    fields1 = if model.debt > 0 { List.append(base_fields, { key: "debt", value: RocJson.Number(model.debt.to_str()) }) } else { base_fields }
    fields2 = if model.forfeits > 0 { List.append(fields1, { key: "forfeits", value: RocJson.Number(model.forfeits.to_str()) }) } else { fields1 }
    fields3 = if model.hint_col >= 0 { List.append(fields2, { key: "hint_col", value: RocJson.Number(model.hint_col.to_str()) }) } else { fields2 }
    fields = if pristine { fields3 } else { List.append(fields3, { key: "chk", value: RocJson.String(snapshot_checksum(model)) }) }
    encode_or_crash(RocJson.Object(fields))
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw|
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
    win = win_info_of(cells)
    # Unreachable boards are forged, not legacy: both sides holding four,
    # or a winner whose piece count says they did not move last.
    reachable = !(has_four_for(cells, x_mark) and has_four_for(cells, o_mark))
        and (win.winner != "X" or xs == os + 1)
        and (win.winner != "O" or xs == os)
    if !known or !settled(cells) or !(xs == os or xs == os + 1) or !reachable {
        init(0)
    } else {
        restored_board = bytes_to_str(cells, empty_board)
        plays_n = xs + os
        turn = if plays_n % 2 == 0 { "X" } else { "O" }
        restored = {
            ..init(0),
            board: restored_board,
            plays: plays_n,
            winner: win.winner,
            win_line: win.line,
            # A bare board carries no provenance: playable, never clean.
            adjusted: plays_n > 0,
            notice: if win.winner != "" or plays_n >= 42 {
                "Restored finished round: type next for the next round."
            } else {
                "Restored board: ${turn} to move. Type a column 0-6, or help."
            },
        }
        # A legacy terminal board banks its result once, like a live finish.
        bank_result(restored)
    }
}

# Additive snapshot fields restore with clamps and consistency checks;
# older v2 saves (and legacy boards) default them but restore adjusted.
# A banked tally is un-banked before replay so replaying the finishing
# move banks it exactly once again. Debt is raised to at least what the
# saved hints/undos/forfeits must have cost, so editing debt down (or
# hints up) cannot launder assists; a present-but-wrong chk, an impossible
# tally (match wins over 3, round ahead of results, banked mid-round), or
# a move log that does not replay exactly restores a new game.
clamp_u64 : U64, U64 -> U64
clamp_u64 = |n, limit| if n > limit { limit } else { n }

restore_v2 : RocJson -> Model
restore_v2 = |doc|
    if u64_field(doc, "v") != 2 {
        init(0)
    } else {
        raw_ai = ascii_lower_str(RocJson.get_string_or(doc, "ai", ""))
        ai = if raw_ai == "easy" or raw_ai == "medium" or raw_ai == "hard" { raw_ai } else { "off" }
        seed = u64_field_or(doc, "seed", 0)
        adj_saved = RocJson.get_bool_or(doc, "adjusted", Bool.False)
        saved_notice_raw = RocJson.get_string_or(doc, "notice", "")
        saved_notice = if Str.count_utf8_bytes(saved_notice_raw) > 1024 { "" } else { saved_notice_raw }
        saved_hints = clamp_u64(u64_field_or(doc, "hints_used", 0), hint_cap)
        saved_undos = clamp_u64(u64_field_or(doc, "undos_used", 0), undo_cap)
        saved_round_raw = clamp_u64(u64_field_or(doc, "round", 1), 1000)
        saved_round = if saved_round_raw == 0 { 1 } else { saved_round_raw }
        saved_x_wins = clamp_u64(u64_field_or(doc, "x_wins", 0), 1000)
        saved_o_wins = clamp_u64(u64_field_or(doc, "o_wins", 0), 1000)
        saved_draws = clamp_u64(u64_field_or(doc, "draws", 0), 100)
        saved_banked = RocJson.get_bool_or(doc, "banked", Bool.False)
        saved_forfeits = clamp_u64(u64_field_or(doc, "forfeits", 0), 100)
        min_debt = assist_cost * (saved_hints + saved_undos) + 50 * saved_forfeits
        saved_debt_raw = clamp_u64(u64_field_or(doc, "debt", 0), 10000)
        saved_debt = if saved_debt_raw < min_debt { min_debt } else { saved_debt_raw }
        saved_hint_raw = u64_field_or(doc, "hint_col", 255)
        saved_chk = RocJson.get_string_or(doc, "chk", "")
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
            moves_ok = List.len(raw_moves) <= 42 and List.len(moves) == List.len(raw_moves)
                and (List.is_empty(moves) or List.len(moves) == base_board.plays)
            forfeit_winner =
                if saved_forfeits > 0 and base_board.winner == "" and base_board.plays < 42 {
                    if ai != "off" or base_board.plays % 2 == 0 { "O" } else { "X" }
                } else {
                    base_board.winner
                }
            over = forfeit_winner != "" or base_board.plays >= 42
            saved_hint = if !over and saved_hint_raw <= 6 { saved_hint_raw.to_i64_wrap() } else { -1 }
            total = saved_x_wins + saved_o_wins + saved_draws
            tally_ok = saved_x_wins <= 3 and saved_o_wins <= 3
                and !(saved_x_wins == 3 and saved_o_wins == 3)
                and saved_round <= total + 1
                and total <= saved_round
                and (!saved_banked or over)
                and (!over or saved_banked or total == 0)
                and (saved_x_wins < 3 or (saved_banked and forfeit_winner == "X"))
                and (saved_o_wins < 3 or (saved_banked and forfeit_winner == "O"))
                and (!saved_banked or forfeit_winner != "X" or saved_x_wins >= 1)
                and (!saved_banked or forfeit_winner != "O" or saved_o_wins >= 1)
            adj = adj_saved or saved_hints > 0 or saved_undos > 0 or saved_debt > 0
                or saved_forfeits > 0
                or (saved_chk == "" and (base_board.plays > 0 or total > 0 or saved_round > 1))
            candidate =
                if !moves_ok or !tally_ok {
                    { model: init(0), ok: Bool.False }
                } else if !List.is_empty(moves) {
                    replay_base = {
                        ..init(seed),
                        ai: ai,
                        adjusted: adj,
                        hints_used: saved_hints,
                        undos_used: saved_undos,
                        debt: saved_debt,
                        forfeits: saved_forfeits,
                        round: saved_round,
                        x_wins: if saved_banked and base_board.winner == "X" { RocNum.sub_floor(saved_x_wins, 1) } else { saved_x_wins },
                        o_wins: if saved_banked and base_board.winner == "O" { RocNum.sub_floor(saved_o_wins, 1) } else { saved_o_wins },
                        draws: if saved_banked and base_board.winner == "" and base_board.plays >= 42 { RocNum.sub_floor(saved_draws, 1) } else { saved_draws },
                    }
                    replayed = replay_moves(moves, replay_base)
                    if replayed.board == board_str and replayed.moves == moves and replayed.plays == base_board.plays {
                        restored_m = {
                            ..replayed,
                            winner: forfeit_winner,
                            win_line: if saved_forfeits > 0 and base_board.winner == "" { [] } else { replayed.win_line },
                            hint_col: saved_hint,
                            banked: saved_banked,
                            notice: if saved_notice == "" { replayed.notice } else { saved_notice },
                        }
                        { model: restored_m, ok: Bool.True }
                    } else {
                        { model: init(0), ok: Bool.False }
                    }
                } else if saved_x_wins == 0 and saved_o_wins == 0 and saved_draws == 0 and !saved_banked {
                    # Older save with no tally fields: keep the legacy
                    # board's own banked result (if any).
                    restored_m = {
                        ..base_board,
                        ai: ai,
                        seed: seed,
                        adjusted: adj,
                        hints_used: saved_hints,
                        undos_used: saved_undos,
                        debt: saved_debt,
                        forfeits: saved_forfeits,
                        hint_col: saved_hint,
                        winner: forfeit_winner,
                        round: saved_round,
                        notice: if saved_notice == "" { base_board.notice } else { saved_notice },
                    }
                    { model: restored_m, ok: Bool.True }
                } else {
                    restored_m = {
                        ..base_board,
                        ai: ai,
                        seed: seed,
                        adjusted: adj,
                        hints_used: saved_hints,
                        undos_used: saved_undos,
                        debt: saved_debt,
                        forfeits: saved_forfeits,
                        hint_col: saved_hint,
                        winner: forfeit_winner,
                        win_line: if saved_forfeits > 0 and base_board.winner == "" { [] } else { base_board.win_line },
                        round: saved_round,
                        x_wins: saved_x_wins,
                        o_wins: saved_o_wins,
                        draws: saved_draws,
                        banked: saved_banked,
                        notice: if saved_notice == "" { base_board.notice } else { saved_notice },
                    }
                    { model: restored_m, ok: Bool.True }
                }
            if !candidate.ok {
                init(0)
            } else if saved_chk != "" and saved_chk != snapshot_checksum(candidate.model) {
                init(0)
            } else {
                candidate.model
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
expect view(play(["3"])) == "-------\n-------\n-------\n-------\n-------\n---X---\nplays=1 next=O score=3 round=1 match=0-0 draws=0 hints=0/3 undos=0/3 debt=0\nGOAL: connect four in a row (across, down, or diagonal); first to 3 round wins takes the match. Two-player: X and O alternate, X first.\nDANGER: none - X has no immediate winning column.\nSCORE: 3 (X score; debt=0 - hint/undo +25, quit +50; debt survives reset/restore, clears on next)\nGRADE: pending (S/A/B/C/D/E for an X win or draw by score, F for a loss)\nNotice: X drops in column 3. O to move.\nButtons: [0] [1] [2] [3] [4] [5] [6] [hint] [undo]\nButtons: [quit] [help]"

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

# Rejections explain themselves in the notice and leave the board alone.
expect update(vertical, 1, "5").board == vertical.board
    and Str.contains(update(vertical, 1, "5").notice, "Round over")
expect {
    full = play(["0", "0", "0", "0", "0", "0"])
    refused = update(full, 1, "0")
    full.board == "O------X------O------X------O------X------"
        and refused.board == full.board and refused.plays == 6
        and Str.contains(refused.notice, "Column 0 is full")
}
expect update(init(0), 1, "7").board == empty_board
    and Str.contains(update(init(0), 1, "7").notice, "Columns are 0-6")
expect update(init(0), 1, "x").board == empty_board
    and Str.contains(update(init(0), 1, "x").notice, "Unknown command 'x'")
expect update(init(0), 1, "{not json").board == empty_board
    and Str.contains(update(init(0), 1, "{not json").notice, "not valid JSON")
expect update(init(0), 1, "").board == empty_board
    and Str.contains(update(init(0), 1, "  ").notice, "Empty input")
expect update(init(0), 1, "ai banana").ai == "off"
    and Str.contains(update(init(0), 1, "ai banana").notice, "Unknown AI level")
expect Str.contains(update(init(0), 1, "help").notice, "Commands:")
    and Str.contains(update(init(0), 1, "[HELP]").notice, "Commands:")

# Reset only re-setups a fresh board (preserving AI/seed/round/tally/debt);
# it cannot unbank a finished round or abandon one in play - loud ERROR,
# zero state change, so a banked win cannot be replayed for tally/score.
expect {
    reset_m = update(vertical, 1, "reset")
    vertical.x_wins == 1 and vertical.banked == Bool.True
        and reset_m.board == vertical.board and reset_m.plays == vertical.plays
        and reset_m.x_wins == 1 and Str.contains(reset_m.notice, "ERROR: Reset cannot unbank")
}
expect {
    mid = play(["3", "4"])
    refused = update(mid, 1, "reset")
    refused.board == mid.board and refused.plays == 2
        and Str.contains(refused.notice, "ERROR: Reset cannot abandon")
        and Str.contains(refused.notice, "quit to forfeit")
}
expect {
    setup = update(init(7), 1, "ai hard")
    reset_m = update(setup, 1, "reset")
    reset_m.board == empty_board and reset_m.ai == "hard" and reset_m.seed == 7
        and Str.contains(reset_m.notice, "Reset round 1")
}
expect update(vertical, 1, "  reset\n") == update(vertical, 1, "reset")
expect update(vertical, 1, "[RESET]") == update(vertical, 1, "reset")

# Snapshots round-trip (v2 JSON + legacy 42-char board restore)
expect restore(snapshot(diagonal)) == diagonal
expect restore(snapshot(play(["3", "3"]))).plays == 2
expect restore("--------------------------------------X---").plays == 1
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X-----------------------------------------") == init(0)
expect restore("-----------------------------------------O") == init(0)
# Older v2 saves (no notice/tally fields) and legacy boards still restore;
# a legacy finish banks its result exactly once.
expect {
    old_v2 = restore("{\"v\":2,\"board\":\"---------------------X------XO-----XOO----\",\"moves\":[0,1,0,1,0,2],\"ai\":\"hard\",\"seed\":9,\"adjusted\":false}")
    old_v2.plays == 6 and old_v2.ai == "hard" and old_v2.seed == 9 and old_v2.round == 1
}
expect {
    legacy_win = restore("--------------X------XO-----XO-----XO-----")
    legacy_win.winner == "X" and legacy_win.x_wins == 1 and legacy_win.banked == Bool.True
        and restore(snapshot(legacy_win)) == legacy_win
}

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
expect update(init(0), 1, click_release("3", "6")).board == empty_board
    and Str.contains(update(init(0), 1, click_release("3", "6")).notice, "missed the board")
expect update(init(0), 1, click_release("7", "0")).board == empty_board
    and Str.contains(update(init(0), 1, click_release("7", "0")).notice, "missed the board")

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
    threat = restore("{\"v\":2,\"board\":\"---------------------X------X------XOO----\",\"moves\":[0,1,0,2,0],\"ai\":\"medium\",\"seed\":0,\"adjusted\":false}")
    blocked = update(threat, 1, "ai-move")
    threat.plays == 5 and List.last(blocked.moves) == Ok(0)
}
# ai-move is not a free best-move button: refused in 2P and on X's turn.
expect Str.contains(update(play(["0", "1", "0", "2", "0"]), 1, "ai-move").notice, "No AI in this game")
    and update(play(["0", "1", "0", "2", "0"]), 1, "ai-move").plays == 5
expect {
    vs_ai_turn = update(init(5), 1, "ai hard")
    refused = update(vs_ai_turn, 1, "ai-move")
    refused.plays == 0 and Str.contains(refused.notice, "your turn (X)")
}

expect {
    hinted = update(play(["0", "1", "0", "2", "0"]), 1, "hint")
    hinted.hint_col == 0 and hinted.plays == 5 and hinted.hints_used == 1
        and hinted.adjusted == Bool.True and live_score(hinted) == 24
        and Str.contains(records(hinted), "\"leaderboard_eligible\":false")
}
# Re-asking for the shown hint is free; hints cap at 3 per round.
expect {
    hinted = update(play(["0", "1", "0", "2", "0"]), 1, "[HINT]")
    again = update(hinted, 1, "hint")
    hinted.hints_used == 1 and again.hints_used == 1
        and Str.contains(again.notice, "no extra charge")
}
expect {
    capped = List.fold(["hint", "3", "hint", "4", "hint", "5", "hint"], init(0), |m, mv| update(m, 1, mv))
    capped.hints_used == 3 and Str.contains(capped.notice, "Hint limit reached")
}

expect {
    m = play(["3", "4"])
    u = update(m, 1, "undo")
    u.plays == 1 and u.adjusted == Bool.True and u.undos_used == 1
        and Str.contains(records(u), "\"leaderboard_eligible\":false")
}
expect Str.contains(update(init(0), 1, "undo").notice, "Nothing to undo")
expect {
    capped = List.fold(["3", "undo", "3", "undo", "3", "undo", "3", "undo"], init(0), |m, mv| update(m, 1, mv))
    capped.undos_used == 3 and capped.plays == 1
        and Str.contains(capped.notice, "Undo limit reached")
}
# Undoing a banked finish un-banks it; re-winning banks it once, not twice.
expect {
    undone_win = update(vertical, 1, "UNDO")
    rewon = update(undone_win, 1, "0")
    undone_win.winner == "" and undone_win.x_wins == 0 and undone_win.undos_used == 1
        and rewon.winner == "X" and rewon.x_wins == 1 and live_score(rewon) == 425
}

# Arcade-quarter surface: declared Buttons rows (every label works bare,
# bracketed, and in any case), GOAL/DANGER/Notice lines, "next", live
# score, danger warning.
expect Str.contains(view(init(0)), "Buttons: [0] [1] [2] [3] [4] [5] [6] [hint]\nButtons: [ai easy] [ai medium] [ai hard] [reset] [help]")
    and !Str.contains(view(init(0)), "[next]") and !Str.contains(view(init(0)), "[quit]")
    and !Str.contains(view(init(0)), "[ai-move]") and !Str.contains(view(init(0)), "[ai off]")
    and !Str.contains(view(init(0)), "[undo]")
    and Str.contains(view(init(0)), "GOAL: connect four")
    and Str.contains(view(init(0)), "DANGER: none")
    and Str.contains(view(init(0)), "SCORE: 0")
    and Str.contains(view(init(0)), "GRADE: pending")
    and Str.contains(view(init(0)), "Notice: Round 1")
# In play: no dead ai/reset/next buttons; terminal: only next/undo/help.
expect Str.contains(view(play(["3"])), "Buttons: [quit] [help]")
    and !Str.contains(view(play(["3"])), "[ai easy]")
    and !Str.contains(view(play(["3"])), "[reset]")
    and !Str.contains(view(play(["3"])), "[next]")
expect Str.contains(view(vertical), "winner=X")
    and Str.contains(view(vertical), "Buttons: [undo] [next]\nButtons: [help]")
    and !Str.contains(view(vertical), "[hint]")
    and !Str.contains(view(vertical), "[quit]")
    and Str.contains(view(vertical), "GRADE: A")
# A full column drops off the button row.
expect {
    full = play(["0", "0", "0", "0", "0", "0"])
    !Str.contains(view(full), "[0]") and Str.contains(view(full), "[1]")
}
# Every advertised label, typed exactly as shown, does something explicable.
expect update(init(0), 1, "[3]") == play(["3"])
    and update(init(0), 1, "col 3") == play(["3"])
    and update(init(0), 1, "DROP 3") == play(["3"])
expect update(init(0), 1, "[ai hard]").ai == "hard"
    and update(init(0), 1, "AI HARD").ai == "hard"
    and update(update(init(0), 1, "ai hard"), 1, "[ai off]").ai == "off"

drawn : Model
drawn = restore("XXOOXXOOOXXOOXXXOOXXOOOXXOOXXXOOXXOOOXXOOX")

expect drawn.plays == 42 and drawn.winner == "" and drawn.draws == 1 and drawn.banked == Bool.True
expect Str.contains(view(drawn), "draw")
    and Str.contains(view(drawn), "[next]")
    and !Str.contains(view(drawn), "[reset]")
    and Str.contains(view(drawn), "score=50")
    and Str.contains(view(drawn), "GRADE: E")

# "next" is the rematch: after a win/draw it advances round+seed, keeps
# the banked tally, and escalates/eases the AI. Mid-round it explains
# itself. Text, bracketed, and JSON forms behave the same.
expect {
    fresh = update(vertical, 1, "next")
    fresh.board == empty_board and fresh.plays == 0 and fresh.winner == ""
        and fresh.round == 2 and fresh.seed == 1 and fresh.x_wins == 1
        and Str.contains(fresh.notice, "Round 2")
}
expect update(vertical, 1, "NEXT") == update(vertical, 1, "next")
expect update(vertical, 1, "[next]") == update(vertical, 1, "next")
expect update(vertical, 1, "{\"kind\":\"Next\"}") == update(vertical, 1, "next")
expect update(play(["3"]), 1, "next").board == play(["3"]).board
    and Str.contains(update(play(["3"]), 1, "next").notice, "still in play")
expect update(init(0), 1, "next").board == empty_board
    and Str.contains(update(init(0), 1, "next").notice, "still in play")
expect {
    fresh = update(drawn, 1, "next")
    fresh.round == 2 and fresh.draws == 1 and fresh.ai == "off" and fresh.board == empty_board
}
# The AI level locks at the first drop: no relabelling a won round "hard".
expect update(vertical, 1, "ai hard").ai == "off"
    and Str.contains(update(vertical, 1, "ai hard").notice, "locked")
expect update(play(["3"]), 1, "ai easy").ai == "off"
    and Str.contains(update(play(["3"]), 1, "ai easy").notice, "locked")

# Live score (see live_score): 0 at start, threat-based provisional in
# progress, level+speed bonus on a win, 50 for a draw; mirrored in records.
expect Str.contains(view(init(0)), "score=0")
    and Str.contains(records(init(0)), "\"score\":0")
expect Str.contains(view(vertical), "score=450")
    and Str.contains(records(vertical), "\"score\":450")
expect Str.contains(records(drawn), "\"score\":50")
expect live_score(play(["3"])) == 3 and live_score(vertical) == 450 and live_score(drawn) == 50

# Win AND lose played to completion, including against the AI, with
# escalation on the rematch. (Crafted v2 saves set up the AI rounds at a
# locked level, exactly as a real round would reach them.)
o_vertical : Model
o_vertical = play(["1", "0", "2", "0", "1", "0", "2", "0"])

expect o_vertical.winner == "O" and o_vertical.plays == 8 and o_vertical.o_wins == 1
    and Str.contains(view(o_vertical), "winner=O")
    and Str.contains(o_vertical.notice, "O wins round 1")
expect {
    # X to move with three stacked in column 0 vs hard AI: X wins, 650.
    setup = restore("{\"v\":2,\"board\":\"---------------------X------XO-----XOO----\",\"moves\":[0,1,0,1,0,2],\"ai\":\"hard\",\"seed\":0,\"adjusted\":false}")
    won = update(setup, 1, "0")
    fresh = update(won, 1, "next")
    won.winner == "X" and won.x_wins == 1 and live_score(won) == 650
        and Str.contains(records(won), "\"leaderboard_eligible\":false") and grade_text(won) == "S"
        and fresh.round == 2 and fresh.ai == "hard" and fresh.x_wins == 1
}
expect {
    # Same finish vs easy AI scores less, and next escalates easy -> medium.
    setup = restore("{\"v\":2,\"board\":\"---------------------X------XO-----XOO----\",\"moves\":[0,1,0,1,0,2],\"ai\":\"easy\",\"seed\":0,\"adjusted\":false}")
    won = update(setup, 1, "0")
    fresh = update(won, 1, "next")
    won.winner == "X" and live_score(won) == 450
        and fresh.ai == "medium" and Str.contains(fresh.notice, "AI easy -> medium")
}
expect {
    # O (hard AI) threatens column 0; X plays elsewhere and the AI wins.
    # The rematch eases hard -> medium.
    setup = restore("{\"v\":2,\"board\":\"---------------------O------OX-----OXX----\",\"moves\":[1,0,2,0,1,0],\"ai\":\"hard\",\"seed\":0,\"adjusted\":false}")
    lost = update(setup, 1, "6")
    fresh = update(lost, 1, "next")
    lost.winner == "O" and lost.o_wins == 1 and lost.plays == 8
        and Str.contains(lost.notice, "O wins round 1")
        and fresh.ai == "medium" and fresh.round == 2 and fresh.o_wins == 1
        and Str.contains(fresh.notice, "AI hard -> medium")
}
# First to 3 round wins takes the match; the next next starts a new match.
expect {
    match_point = { ..vertical, x_wins: 3 }
    fresh = update(match_point, 1, "next")
    fresh.round == 1 and fresh.x_wins == 0 and fresh.o_wins == 0
        and Str.contains(fresh.notice, "X takes the match")
}

# Danger warning: opponent of the side to move has an immediate winning
# column. X threatens column 0 here (O to move), and vice versa below.
expect Str.contains(view(play(["0", "1", "0", "2", "0"])), "next=O")
    and Str.contains(records(play(["0", "1", "0", "2", "0"])), "\"danger\":true")
    and Str.contains(view(play(["0", "1", "0", "2", "0"])), "score=49")
expect Str.contains(view(play(["1", "0", "2", "0", "6", "0"])), "next=X")
    and Str.contains(view(play(["1", "0", "2", "0", "6", "0"])), "DANGER: O has an immediate winning drop")
expect Str.contains(records(init(0)), "\"danger\":false")
    and Str.contains(view(init(0)), "DANGER: none")
# The warning never names the blocking column (that is the paid hint);
# blocking the threat clears it, and there is none once the game is over.
expect Str.contains(view(play(["0", "1", "0", "2", "0"])), "DANGER: X has an immediate winning drop")
    and !Str.contains(view(play(["0", "1", "0", "2", "0"])), "danger=")
    and !Str.contains(records(play(["0", "1", "0", "2", "0"])), "danger_col")
expect Str.contains(view(play(["0", "1", "0", "2", "0", "0"])), "DANGER: none")
expect Str.contains(view(vertical), "DANGER: round over")
    and Str.contains(view(drawn), "DANGER: round over")

# Records/snapshot carry the match state additively; snapshot stays small.
expect Str.contains(records(vertical), "\"round\":1")
    and Str.contains(records(vertical), "\"x_wins\":1")
    and Str.contains(records(vertical), "\"notice\":\"X wins round 1")
expect Str.count_utf8_bytes(snapshot(diagonal)) < 512
    and restore(snapshot(vertical)) == vertical

# --- second-pass expects: junk, debt, quit, forge, grade ------------------

# Junk is a loud ERROR with zero game-state change; removed aliases
# (r/easy/u/...) no longer execute as commands.
expect {
    mid = play(["3", "4"])
    junk = List.fold(["r", "easy", "hint!", "[[3]]", "col 9", "ai-move junk", "{\"kind\":\"banana\"}"], mid, |m, mv| update(m, 1, mv))
    junk.board == mid.board and junk.plays == mid.plays and junk.debt == mid.debt
        and junk.x_wins == mid.x_wins and Str.contains(junk.notice, "ERROR:")
}
expect Str.contains(update(play(["3"]), 1, "r").notice, "ERROR: Unknown command 'r'")
    and update(play(["3"]), 1, "r").plays == 1

# Debt survives reset (fresh board) and restore; caps do not refill.
expect {
    hinted = update(init(0), 1, "hint")
    reset_m = update(hinted, 1, "reset")
    hinted.hints_used == 1 and hinted.debt == 25 and hinted.adjusted == Bool.True
        and reset_m.plays == 0 and reset_m.hints_used == 1 and reset_m.debt == 25
        and reset_m.adjusted == Bool.True and restore(snapshot(hinted)) == hinted
        and restore(snapshot(reset_m)) == reset_m
}

# Quit forfeits: loss banks, +50 debt, grade F vs AI, undo/reset cannot
# take it back, next eases the AI and only then clears the debt.
expect {
    vs_ai = update(update(init(5), 1, "ai medium"), 1, "3")
    quit_m = update(vs_ai, 1, "[quit]")
    fresh = update(quit_m, 1, "next")
    quit_m.winner == "O" and quit_m.o_wins == 1 and quit_m.debt == 50
        and quit_m.forfeits == 1 and grade_text(quit_m) == "F" and live_score(quit_m) == 0
        and Str.contains(update(quit_m, 1, "undo").notice, "ERROR: A forfeit is final")
        and Str.contains(update(quit_m, 1, "reset").notice, "ERROR: Reset cannot unbank")
        and !Str.contains(view(quit_m), "[undo]") and Str.contains(view(quit_m), "[next]")
        and fresh.round == 2 and fresh.ai == "easy" and fresh.debt == 0 and fresh.o_wins == 1
        and restore(snapshot(quit_m)) == quit_m
}
expect Str.contains(update(init(0), 1, "quit").notice, "ERROR: Nothing to quit")
    and update(init(0), 1, "quit").plays == 0

# Win and lose to completion grade/score: X win A/450, O win F/8 (losing
# never scores like winning), draw E/50 (above).
expect grade_text(vertical) == "A" and live_score(vertical) == 450
    and grade_text(o_vertical) == "F" and live_score(o_vertical) == 8
    and Str.contains(view(o_vertical), "GRADE: F")
    and Str.contains(records(o_vertical), "\"grade\":\"F\"")

# Default snapshot is byte-identical to the pre-debt v2 encoding.
expect snapshot(init(0)) == "{\"v\":2,\"board\":\"------------------------------------------\",\"moves\":[],\"ai\":\"off\",\"seed\":0,\"adjusted\":false,\"notice\":\"Round 1: X to move. Type a column 0-6, pick an AI level, or type help.\",\"hints_used\":0,\"undos_used\":0,\"round\":1,\"x_wins\":0,\"o_wins\":0,\"draws\":0,\"banked\":false}"

# Forged snapshots: a hand-written hard win restores adjusted and
# leaderboard-ineligible; a wrong checksum, an impossible tally, a move
# log that does not replay, and a both-sides-four board restore init(0);
# inflated hints clamp to the cap and raise debt to match.
expect {
    forged = restore("{\"v\":2,\"board\":\"--------------X------XO-----XO-----XO-----\",\"moves\":[0,1,0,1,0,1,0],\"ai\":\"hard\",\"seed\":0,\"adjusted\":false,\"hints_used\":0,\"undos_used\":0,\"round\":1,\"x_wins\":1,\"o_wins\":0,\"draws\":0,\"banked\":true}")
    forged.winner == "X" and forged.adjusted == Bool.True
        and Str.contains(records(forged), "\"leaderboard_eligible\":false")
}
expect restore("{\"v\":2,\"board\":\"--------------X------XO-----XO-----XO-----\",\"moves\":[0,1,0,1,0,1,0],\"ai\":\"hard\",\"seed\":0,\"adjusted\":false,\"round\":1,\"x_wins\":1,\"o_wins\":0,\"draws\":0,\"banked\":true,\"chk\":\"0000000000000000\"}") == init(0)
expect restore("{\"v\":2,\"board\":\"--------------------------------------X---\",\"moves\":[3],\"ai\":\"off\",\"seed\":0,\"adjusted\":false,\"round\":1,\"x_wins\":99,\"o_wins\":0,\"draws\":0,\"banked\":false}") == init(0)
expect restore("{\"v\":2,\"board\":\"--------------------------------------X---\",\"moves\":[4],\"ai\":\"off\",\"seed\":0,\"adjusted\":false}") == init(0)
expect restore("{\"v\":2,\"board\":\"--------------------------------------X---\",\"moves\":[3,3],\"ai\":\"off\",\"seed\":0,\"adjusted\":false}") == init(0)
expect restore("------------------O------O--XXX-O--XXXXOOO") == init(0)
expect {
    inflated = restore("{\"v\":2,\"board\":\"--------------------------------------X---\",\"moves\":[3],\"ai\":\"off\",\"seed\":0,\"adjusted\":false,\"hints_used\":99,\"undos_used\":0}")
    inflated.plays == 1 and inflated.hints_used == 3 and inflated.debt == 75
        and inflated.adjusted == Bool.True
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
