import lib.RocJson
import lib.RocText
import primitives.Cohort

# Arcade tic-tac-toe: a first-to-3 match of rounds, in a series of
# matches whose record survives rematches.
#
# Each round is ordinary tic-tac-toe on a 9-character board. The round
# starter alternates (X starts round 1, O round 2, and so on); within a
# round the turn mark is the starter on even ply counts and the other mark
# on odd ones, so `update` is a pure function of (model, event) and any
# host replays it identically. Players send the cell they want (a digit
# 0-8 as a string), click it (a pointer click on row 0 of the view,
# #18751), send "n"/"enter"/"space" for the next round once a round is
# over, toggle the solo CPU opponent with "c" before the match starts
# (or between matches), or send "reset"/"restart" for a fresh match
# (keeping the cpu/duo setup and the series record; resetting an
# unfinished match you trail concedes a series point to the leader, so
# reset cannot dodge a loss). Commands are case-insensitive with
# whole-word aliases, so the state-aware declared button row
# ("Buttons: [0] .. [Hint] [Auto] [Cpu] [Reset]", listing only commands
# valid right now) and the text/terminal commands are the same commands.
# "hint" names the best cell for the side to move without playing it and
# "auto" plays it; both are assists, charged against that side's points
# (hint 25, auto 50, at most 100 points of assists per side per match,
# going into debt below zero), so neither can be farmed for free. There
# is no undo. Occupied cells and unknown text commands answer with a
# NOTICE instead of silence and never consume a turn; pointer
# presses/drags/off-board clicks and the empty host tick stay silent
# (they are part of a click gesture / host loop, not commands). In CPU
# mode the human is X and the CPU is O; the CPU replies inside the same
# update (and opens the round itself when O starts), choosing
# deterministically: win, block, center, corners, edges — except on its
# blunder window, when (round + plays) % modulus == 0 at decision time
# and it plays the first empty cell instead. Difficulty escalates with
# the match: LEVEL 1 in rounds 1-2 (blunder modulus 4), LEVEL 2 from
# round 3 (modulus 6), LEVEL 3 at match point (either side on 2 round
# wins: no blunder at all) — and with the series: each series match X
# leads by widens the modulus (sharper CPU in the rematch), each match
# O leads by narrows it (the CPU eases so a lost series can be retried,
# blundering even at match point when far behind). The view warns
# "CPU: wobbly" when the next CPU move would blunder, else "CPU: sharp",
# and shows GOAL/POINTS (100 per round win, 25 per draw, per side, minus
# assist penalties), a GRADE per side once a champion is crowned
# (S for a clean sweep, down to F), the series record, and a DANGER line
# when the opponent can win next move or is at match point.
#
# The first side to win 3 rounds is champion; draws score for neither.
# Snapshots with no assist/series state and single-digit round/draws are
# the legacy "T2" form (board, three score digits, round digit, starter,
# mode D/C) and round-trip byte-identically; anything else uses the
# additive "T3" form (two-digit draws/round, plus assist-penalty units
# and the series record), so penalties and the series cannot be refunded
# by snapshot/restore and long draw-heavy matches survive. A bare legacy
# 9-character board still restores as round 1 of a duo match. Impossible
# or forged states (wrong starter parity, a winner who did not make the
# last move, a champion with a round still in progress, ...) restore to
# a fresh match instead of being trusted.

Model : {
    board : Str,
    plays : U64,
    winner : Str,
    x_wins : U64,
    o_wins : U64,
    draws : U64,
    round : U64,
    starter : Str,
    mode : Str,
    champion : Str,
    note : Str,
    penalty_x : U64,
    penalty_o : U64,
    series_x : U64,
    series_o : U64,
    difficulty : Str,
    ## Package-owned receipt for the most recent restore/update. These
    ## fields are deliberately absent from T2/T3 snapshots: they report
    ## whether the signed-turn host may trust this transition, not game
    ## progress that should survive a restore.
    restore_valid : Bool,
    last_turn_accepted : Bool,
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

## Field order: board, plays, winner, x_wins, o_wins, draws, round,
## starter, mode, champion, note, penalty_x, penalty_o, series_x,
## series_o. `note` is transient feedback (hint / refused command); it
## is never snapshotted, so restore clears it.
build : Str, U64, Str, U64, U64, U64, U64, Str, Str, Str, Str, U64, U64, U64, U64 -> Model
build = |board, plays, winner, x_wins, o_wins, draws, round, starter, mode, champion, note, penalty_x, penalty_o, series_x, series_o| { difficulty: "normal",
    board: board,
    plays: plays,
    winner: winner,
    x_wins: x_wins,
    o_wins: o_wins,
    draws: draws,
    round: round,
    starter: starter,
    mode: mode,
    champion: champion,
    note: note,
    penalty_x: penalty_x,
    penalty_o: penalty_o,
    series_x: series_x,
    series_o: series_o,
    restore_valid: Bool.True,
    last_turn_accepted: Bool.False,
}

init : U64 -> Model
init = |_seed| build("---------", 0, "", 0, 0, 0, 1, "X", "duo", "", "", 0, 0, 0, 0)

## A fresh match keeping the cpu/duo setup and the series record, with
## assist penalties cleared. Resetting an unfinished match while one
## side trails in round wins concedes a series point to the leader
## (capped at 9), so reset cannot dodge a loss; a tied reset is free,
## and starting the next match after a champion concedes nothing (the
## champion's series point was already banked at crowning time).
new_match : Model -> Model
new_match = |model| {
    conceding = model.champion == "" and model.x_wins != model.o_wins
    leader = if model.x_wins > model.o_wins "X" else "O"
    series_x = if conceding and leader == "X" cap9(model.series_x + 1) else model.series_x
    series_o = if conceding and leader == "O" cap9(model.series_o + 1) else model.series_o
    note = if conceding "NOTICE: Reset concedes the match to ${leader} (series point banked)" else ""
    build("---------", 0, "", 0, 0, 0, 1, "X", model.mode, "", note, 0, 0, series_x, series_o)
}

## Assist points charged to `side` ("X" or "O") so far this match.
penalty_of : Model, Str -> U64
penalty_of = |model, side| if side == "X" model.penalty_x else model.penalty_o

## Charge `amount` assist points to `side`, leaving every other field
## unchanged.
charge_assist : Model, Str, U64 -> Model
charge_assist = |model, side, amount|
    if side == "X" {
        { ..model, penalty_x: model.penalty_x + amount }
    } else {
        { ..model, penalty_o: model.penalty_o + amount }
    }

## Cap a series record at the single snapshot digit.
cap9 : U64 -> U64
cap9 = |n| if n > 9 9 else n

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b a else b

## The signed-game host uses this package-owned receipt to distinguish a
## single accepted duo move from hints, controls, CPU turns, and no-ops.
## Ordinary UI commands still use the same update interface and behavior.
update : Model, U64, Str -> Model
update = |model, pid, ev| {
    trimmed = RocText.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..model, difficulty: d, note: "Difficulty: ${d}", last_turn_accepted: Bool.False }
            Err(_) => { ..model, last_turn_accepted: Bool.False }
        }
    } else {
        updated = update_game(model, pid, trimmed)
        accepted = move_of(trimmed) <= 8 and model.mode == "duo" and updated.mode == "duo" and updated.board != model.board and updated.plays == model.plays + 1
        { ..updated, difficulty: model.difficulty, restore_valid: model.restore_valid, last_turn_accepted: accepted }
    }
}

update_game : Model, U64, Str -> Model
update_game = |model, _pid, trimmed| {
    word = lower_ascii(trimmed)
    if is_reset(word) {
        # Fresh match, keeping the cpu/duo setup and the series record
        # (conceding a series point if trailing; see new_match).
        new_match(model)
    } else if is_hint(word) {
        hint_command(model)
    } else if is_next_round(word) {
        if model.champion != "" {
            # Next after a champion starts the next match (same setup,
            # series kept, CPU sharper/easier per the series), so the
            # [Next] button is never dead and the rematch is not flat.
            new_match(model)
        } else if round_over(model) {
            next_round(model)
        } else if model.mode == "cpu" and turn_mark(model) == "O" {
            # Unstick a restored CPU-turn snapshot: let the CPU move.
            cpu_move(model)
        } else {
            { ..model, note: "NOTICE: Next: finish this round first (Hint for a move, -25 pts)" }
        }
    } else if is_mode_word(word) {
        if model.champion != "" or (model.round == 1 and model.plays == 0 and model.x_wins == 0 and model.o_wins == 0 and model.draws == 0) {
            set_mode(model, word)
        } else if model.mode == "cpu" and turn_mark(model) == "O" and !round_over(model) {
            cpu_move(model)
        } else {
            { ..model, note: "NOTICE: Cpu/Duo can only change before the match starts or between matches (no mid-game relabelling)" }
        }
    } else if is_undo(word) {
        { ..model, note: "NOTICE: no undo in tic-tac-toe: moves stand (Hint -25 / Auto -50 help before you move)" }
    } else {
        auto = is_auto(word)
        cell = if auto hint_cell(model) else move_of(trimmed)
        if auto and model.champion != "" {
            { ..model, note: "NOTICE: Auto: match over, Next or Reset for a new match (no charge)" }
        } else if auto and round_over(model) {
            { ..model, note: "NOTICE: Auto: round over, Next for the next round (no charge)" }
        } else if auto and model.mode == "cpu" and turn_mark(model) == "O" {
            # Auto on the CPU's turn (restored snapshot) just lets the
            # CPU move; it is not an assist and is not charged.
            cpu_move(model)
        } else if auto and penalty_of(model, turn_mark(model)) + 50 > 100 {
            { ..model, note: "NOTICE: Auto refused: ${turn_mark(model)} has used the 100-point assist cap this match" }
        } else if cell > 8 {
            # Pointer JSON that is not a board click (press, drag, slow
            # release, off-board) is gesture noise: stay silent, as is
            # the empty host tick. Any other unrecognised text gets a
            # NOTICE, never silence, and never consumes a turn.
            if trimmed == "" or Str.starts_with(trimmed, "{") {
                model
            } else if trimmed == "9" {
                { ..model, note: "NOTICE: there is no cell 9: cells are 0-8" }
            } else {
                { ..model, note: "NOTICE: Unknown command: use 0-8, Hint, Auto, Next, Cpu/Duo, or Reset" }
            }
        } else if model.champion != "" {
            { ..model, note: "NOTICE: Match over: Next or Reset for a new match" }
        } else if round_over(model) {
            { ..model, note: "NOTICE: Round over: Next for the next round" }
        } else if model.mode == "cpu" and turn_mark(model) != "X" {
            # The human is X; a digit on the CPU's turn is not a move.
            # (Only reachable from a restored snapshot: in live play the
            # CPU always replies inside the update that hands it the turn.
            # Next/Cpu/Auto let the CPU move from such a snapshot.)
            { ..model, note: "NOTICE: CPU to move: press Next or Cpu" }
        } else {
            charged = if auto charge_assist(model, turn_mark(model), 50) else model
            after = apply_move(charged, cell)
            if after.board == model.board {
                # A tap on an occupied cell is gesture noise; a typed
                # digit gets feedback. (Auto always names an empty
                # cell, so it never lands here and is never charged
                # for a refused move.)
                if Str.starts_with(trimmed, "{") model else { ..model, note: "NOTICE: Cell ${cell.to_str()} is occupied: pick an empty cell (Hint helps, -25 pts)" }
            } else {
                replied = if model.mode == "cpu" and !round_over(after) and turn_mark(after) == "O" cpu_move(after) else after
                if auto { ..replied, note: "Auto played ${cell.to_str()} for ${turn_mark(model)} (-50 pts)" } else replied
            }
        }
    }
}

## Hint is a costed, capped assist: 25 points to the side to move (debt
## below zero), at most 100 points of assists per side per match.
## Guidance when no move exists (round/match over) is free and names no
## cell; on the CPU's turn there is nothing to hint the human.
hint_command : Model -> Model
hint_command = |model|
    if model.champion != "" or round_over(model) {
        { ..model, note: hint_text(model) }
    } else if model.mode == "cpu" and turn_mark(model) == "O" {
        { ..model, note: "NOTICE: CPU to move: press Next or Cpu (no hint charged)" }
    } else if penalty_of(model, turn_mark(model)) + 25 > 100 {
        { ..model, note: "NOTICE: Hint refused: ${turn_mark(model)} has used the 100-point assist cap this match" }
    } else {
        { ..charge_assist(model, turn_mark(model), 25), note: "${hint_text(model)} (-25 pts)" }
    }

## Commands are case-insensitive: fold ASCII capitals before matching,
## so "Hint", "HINT", and "hInT" are the same command everywhere.
lower_ascii : Str -> Str
lower_ascii = |ev| bytes_to_str(List.map(Str.to_utf8(ev), |b| if b >= 65 and b <= 90 b + 32 else b), ev)

## Every alias folds to the same command, so the declared buttons, the
## text box, and the terminal all speak one language. (The terminal
## maps an empty line to "enter"; the game itself ignores "" so a host
## tick can never advance a round.) All matchers take the lowercased
## command word.
is_reset : Str -> Bool
is_reset = |ev| ev == "reset" or ev == "restart" or ev == "rematch" or ev == "new" or ev == "new game" or ev == "r"

is_next_round : Str -> Bool
is_next_round = |ev| ev == "n" or ev == "next" or ev == "enter" or ev == "space" or ev == "continue" or ev == "go"

is_hint : Str -> Bool
is_hint = |ev| ev == "h" or ev == "hint" or ev == "help" or ev == "tip" or ev == "?"

is_auto : Str -> Bool
is_auto = |ev| ev == "b" or ev == "auto" or ev == "ai" or ev == "bot"

is_mode_word : Str -> Bool
is_mode_word = |ev| ev == "c" or ev == "cpu" or ev == "solo" or ev == "duo" or ev == "versus" or ev == "2p"

is_undo : Str -> Bool
is_undo = |ev| ev == "undo" or ev == "u" or ev == "back"

## Place the turn mark on `cell`, scoring the round exactly once if this
## move ends it (a winning line, or the ninth play for a draw) and
## crowning the champion when a score reaches 3. Illegal moves — off the
## board, occupied, or after the round has ended — return the model
## unchanged, so a round can never be scored twice.
apply_move : Model, U64 -> Model
apply_move = |model, cell| {
    cells = Str.to_utf8(model.board)
    if round_over(model) or cell > 8 or cell_at(cells, cell) != empty_cell {
        model
    } else {
        mark = if turn_mark(model) == "X" x_mark else o_mark
        match List.set(cells, cell, mark) {
            Ok(updated) => {
                next_plays = model.plays + 1
                next_winner = winner_of(updated)
                next_x_wins = if next_winner == "X" model.x_wins + 1 else model.x_wins
                next_o_wins = if next_winner == "O" model.o_wins + 1 else model.o_wins
                next_draws = if next_winner == "" and next_plays >= 9 model.draws + 1 else model.draws
                next_champion = if next_x_wins >= 3 "X" else if next_o_wins >= 3 "O" else model.champion
                # Bank the series point at crowning time, exactly once
                # (a crowned match is round-over, so no later move can
                # re-crown), capped at the single snapshot digit.
                next_series_x = if next_champion == "X" and model.champion == "" cap9(model.series_x + 1) else model.series_x
                next_series_o = if next_champion == "O" and model.champion == "" cap9(model.series_o + 1) else model.series_o
                build(bytes_to_str(updated, "---------"), next_plays, next_winner, next_x_wins, next_o_wins, next_draws, model.round, model.starter, model.mode, next_champion, "", model.penalty_x, model.penalty_o, next_series_x, next_series_o)
            }
            Err(_) => model
        }
    }
}

## Clear the board for the next round, flip the starter, and — in CPU
## mode when O starts — let the CPU make its opening move immediately.
next_round : Model -> Model
next_round = |model| {
    flipped = other_mark(model.starter)
    base = build("---------", 0, "", model.x_wins, model.o_wins, model.draws, model.round + 1, flipped, model.mode, "", "", model.penalty_x, model.penalty_o, model.series_x, model.series_o)
    if model.mode == "cpu" and flipped == "O" cpu_move(base) else base
}

## "c" toggles; the words "cpu"/"solo" and "duo"/"versus"/"2p" set that
## mode outright. `word` is already lowercased by update.
set_mode : Model, Str -> Model
set_mode = |model, word| {
    new_mode = if word == "cpu" or word == "solo" {
        "cpu"
    } else if word == "duo" or word == "versus" or word == "2p" {
        "duo"
    } else if model.mode == "cpu" {
        "duo"
    } else {
        "cpu"
    }
    build(model.board, model.plays, model.winner, model.x_wins, model.o_wins, model.draws, model.round, model.starter, new_mode, model.champion, "", model.penalty_x, model.penalty_o, model.series_x, model.series_o)
}

## The CPU (O) moves now: deterministically, win first, then block X's
## winning move, then center, corners, edges — unless this decision lands
## on the blunder window, when it plays the first empty cell instead.
cpu_move : Model -> Model
cpu_move = |model| {
    cell = cpu_cell(model)
    if cell <= 8 apply_move(model, cell) else model
}

cpu_cell : Model -> U64
cpu_cell = |model| {
    cells = Str.to_utf8(model.board)
    if cpu_blunder_at(model, model.plays) {
        first_empty(cells, 0)
    } else {
        winning = find_winning(cells, o_mark, 0)
        blocking = find_winning(cells, x_mark, 0)
        preferred = first_empty_priority(cells, 0)
        if winning <= 8 winning else if blocking <= 8 blocking else preferred
    }
}

## Match escalation: LEVEL 1 rounds 1-2 blunder on modulus 4, LEVEL 2
## from round 3 on modulus 6, LEVEL 3 at match point never blunders.
## Series escalation on top: each match X leads the series by (up to 2)
## widens the modulus by 2, so the rematch CPU is sharper after a win;
## each match O leads by narrows it, so after a loss the CPU eases and
## even blunders at match point, making the retry winnable. A tied
## series is exactly the original moduli.
level_of : Model -> U64
level_of = |model|
    if model.x_wins >= 2 or model.o_wins >= 2 3 else if model.round >= 3 2 else 1

blunder_modulus : Model -> U64
blunder_modulus = |model| {
    base = if level_of(model) >= 3 0 else if level_of(model) == 2 6 else 4
    if model.series_x > model.series_o {
        if base == 0 0 else base + 2 * min_u64(model.series_x - model.series_o, 2)
    } else if model.series_o > model.series_x {
        lead = min_u64(model.series_o - model.series_x, 2)
        if level_of(model) >= 3 {
            if lead >= 2 4 else 6
        } else if level_of(model) == 2 {
            if lead >= 2 3 else 4
        } else if lead >= 2 {
            2
        } else {
            3
        }
    } else {
        base
    }
}

cpu_blunder_at : Model, U64 -> Bool
cpu_blunder_at = |model, decision_plays| {
    modulus = blunder_modulus(model)
    modulus != 0 and (model.round + decision_plays) % modulus == 0
}

## Would the CPU's next move blunder? If it is O's turn the decision is
## now; otherwise the human move first raises the ply count by one.
cpu_next_blunder : Model -> Bool
cpu_next_blunder = |model| {
    decision_plays = if turn_mark(model) == "O" model.plays else model.plays + 1
    cpu_blunder_at(model, decision_plays)
}

## Arcade points per side: 100 per round win, 25 per draw, minus that
## side's assist penalties (which can take the total negative: debt).
points_of : U64, U64 -> U64
points_of = |wins, draws| wins * 100 + draws * 25

points_text : U64, U64, U64 -> Str
points_text = |wins, draws, penalty| {
    base = points_of(wins, draws)
    if penalty <= base (base - penalty).to_str() else "-${(penalty - base).to_str()}"
}

## Match grade per side once a champion is crowned ("-" before): S for
## a clean sweep with no assists, A/B/C for assisted or closer wins,
## C/D/F for losing narrowly, clearly, or without a round.
grade_of : Model, Str -> Str
grade_of = |model, side| {
    wins = if side == "X" model.x_wins else model.o_wins
    opp_wins = if side == "X" model.o_wins else model.x_wins
    penalty = penalty_of(model, side)
    if model.champion == side {
        if penalty == 0 and opp_wins == 0 "S" else if penalty <= 25 and opp_wins <= 1 "A" else if penalty <= 50 "B" else "C"
    } else if model.champion != "" {
        if wins >= 2 "C" else if wins == 1 "D" else "F"
    } else {
        "-"
    }
}

## The best cell for the side to move: win, block, center, corners,
## edges (the CPU's own sharp priority). 255 when no move exists.
hint_cell : Model -> U64
hint_cell = |model| {
    cells = Str.to_utf8(model.board)
    if round_over(model) or model.champion != "" {
        255
    } else {
        winning = find_winning(cells, byte_of_mark(turn_mark(model)), 0)
        blocking = find_winning(cells, byte_of_mark(other_mark(turn_mark(model))), 0)
        if winning <= 8 winning else if blocking <= 8 blocking else first_empty_priority(cells, 0)
    }
}

hint_text : Model -> Str
hint_text = |model| {
    cell = hint_cell(model)
    if model.champion != "" {
        "HINT: press Next or Reset for a new match"
    } else if round_over(model) {
        "HINT: press Next for round ${(model.round + 1).to_str()}"
    } else if cell > 8 {
        "HINT: no move available"
    } else {
        cells = Str.to_utf8(model.board)
        winning = find_winning(cells, byte_of_mark(turn_mark(model)), 0)
        blocking = find_winning(cells, byte_of_mark(other_mark(turn_mark(model))), 0)
        reason = if winning == cell {
            "winning move"
        } else if blocking == cell {
            "blocks ${other_mark(turn_mark(model))}"
        } else if cell == 4 {
            "take the center"
        } else if cell == 0 or cell == 2 or cell == 6 or cell == 8 {
            "take a corner"
        } else {
            "take an edge"
        }
        "HINT: ${turn_mark(model)} play ${cell.to_str()} (${reason})"
    }
}

view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    state = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.plays >= 9 {
        "draw"
    } else {
        "next=${turn_mark(model)}"
    }
    line1 = "${model.board}  plays=${model.plays.to_str()} ${state}"
    row0 = grid_row(cells, model.winner, 0)
    row1 = grid_row(cells, model.winner, 3)
    row2 = grid_row(cells, model.winner, 6)
    match_line = "MATCH X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O  draws ${model.draws.to_str()}  round ${model.round.to_str()}  first to 3  mode ${model.mode}  series X ${model.series_x.to_str()} - ${model.series_o.to_str()} O"
    cpu_label = if cpu_next_blunder(model) "wobbly" else "sharp"
    match_point = if model.champion != "" {
        ""
    } else if model.x_wins >= 2 and model.o_wins >= 2 {
        "  MATCH POINT both"
    } else if model.x_wins >= 2 {
        "  MATCH POINT X"
    } else if model.o_wins >= 2 {
        "  MATCH POINT O"
    } else {
        ""
    }
    goal_line = "GOAL first to 3  POINTS X ${points_text(model.x_wins, model.draws, model.penalty_x)} - ${points_text(model.o_wins, model.draws, model.penalty_o)} O  GRADE X ${grade_of(model, "X")} O ${grade_of(model, "O")}  LEVEL ${level_of(model).to_str()}${match_point}"
    threat = find_winning(cells, byte_of_mark(other_mark(turn_mark(model))), 0)
    threat2 = if threat <= 8 find_winning(cells, byte_of_mark(other_mark(turn_mark(model))), threat + 1) else 255
    winning_now = find_winning(cells, byte_of_mark(turn_mark(model)), 0)
    opp_wins = if turn_mark(model) == "X" model.o_wins else model.x_wins
    # DANGER/WINNING telegraphs are warnings, not the paid hint: no
    # always-on free hint line (that made Hint/Auto farming pointless
    # to charge for). A fork (two winning threats) and match point
    # against the side to move both warn explicitly.
    alert_line = if round_over(model) or model.champion != "" {
        ""
    } else if winning_now <= 8 {
        "WINNING MOVE: ${turn_mark(model)} play ${winning_now.to_str()}\n"
    } else if threat2 <= 8 {
        "DANGER: ${other_mark(turn_mark(model))} can win at ${threat.to_str()} or ${threat2.to_str()} (fork) - one block may not save you\n"
    } else if threat <= 8 {
        "DANGER: ${other_mark(turn_mark(model))} can win at ${threat.to_str()} - block there\n"
    } else if opp_wins >= 2 {
        "DANGER: ${other_mark(turn_mark(model))} is at match point - lose this round, lose the match\n"
    } else {
        ""
    }
    note_line = if model.note == "" "" else "${model.note}\n"
    buttons = buttons_line(model)
    status = if model.champion != "" {
        "Champion ${model.champion}! reset for a new match (Next also works)  grade X ${grade_of(model, "X")} O ${grade_of(model, "O")}"
    } else if model.winner != "" {
        "Round to ${model.winner} — N for next round"
    } else if model.plays >= 9 {
        "Round drawn — N for next round"
    } else if model.mode == "cpu" and turn_mark(model) == "O" {
        "CPU to move: Next lets it play  CPU: ${cpu_label}"
    } else if model.mode == "cpu" {
        "0-8 or click to move  Hint (-25 pts) / Auto (-50 pts)  CPU: ${cpu_label}"
    } else {
        "0-8 or click to move  Hint (-25 pts) / Auto (-50 pts)"
    }
    "${line1}\n${row0}\n${row1}\n${row2}\n${match_line}\n${goal_line}\n${alert_line}${note_line}${status}\n${buttons}"
}

## The declared button row for the default-controls deck: verbatim
## "Buttons: [...] [...]" listing exactly the commands valid in this
## state, each of which works when typed as-is (empty cells only while
## a move is wanted, Hint/Auto only while that side can still afford
## the assist cap, Next only when it advances something, Cpu/Duo only
## when the mode may change, Reset always).
buttons_line : Model -> Str
buttons_line = |model| {
    cells = Str.to_utf8(model.board)
    cpu_turn = model.mode == "cpu" and turn_mark(model) == "O" and !round_over(model) and model.champion == ""
    move_wanted = !round_over(model) and model.champion == "" and !cpu_turn
    cell_btns = if move_wanted {
        "${cell_button(cells, 0)}${cell_button(cells, 1)}${cell_button(cells, 2)}${cell_button(cells, 3)}${cell_button(cells, 4)}${cell_button(cells, 5)}${cell_button(cells, 6)}${cell_button(cells, 7)}${cell_button(cells, 8)}"
    } else {
        ""
    }
    hint_btn = if move_wanted and penalty_of(model, turn_mark(model)) + 25 <= 100 "[Hint] " else ""
    auto_btn = if move_wanted and penalty_of(model, turn_mark(model)) + 50 <= 100 "[Auto] " else ""
    next_btn = if round_over(model) or model.champion != "" or cpu_turn "[Next] " else ""
    fresh = model.round == 1 and model.plays == 0 and model.x_wins == 0 and model.o_wins == 0 and model.draws == 0
    mode_btn = if fresh or model.champion != "" {
        if model.mode == "cpu" "[Duo] " else "[Cpu] "
    } else {
        ""
    }
    "Buttons: ${cell_btns}${hint_btn}${auto_btn}${next_btn}${mode_btn}[Reset]"
}

cell_button : List(U8), U64 -> Str
cell_button = |cells, index| if cell_at(cells, index) == empty_cell "[${index.to_str()}] " else ""

## One rendered board row, e.g. "X | O | -". Winning-line cells are
## lowercased (x/o) once the round has a winner.
grid_row : List(U8), Str, U64 -> Str
grid_row = |cells, winner, start|
    "${cell_display(cells, winner, start)} | ${cell_display(cells, winner, start + 1)} | ${cell_display(cells, winner, start + 2)}"

cell_display : List(U8), Str, U64 -> Str
cell_display = |cells, winner, index| {
    cell = cell_at(cells, index)
    if cell == empty_cell {
        "-"
    } else if winner != "" and winning_cell(cells, winner, index) {
        if cell == x_mark "x" else "o"
    } else if cell == x_mark {
        "X"
    } else {
        "O"
    }
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model|
    if model.champion != "" {
        model.champion
    } else if model.winner != "" {
        model.winner
    } else if model.plays >= 9 {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.champion != "" {
        "Champion ${model.champion} wins the match ${model.x_wins.to_str()}-${model.o_wins.to_str()} (draws ${model.draws.to_str()}, round ${model.round.to_str()}, grade X ${grade_of(model, "X")} O ${grade_of(model, "O")}, series X ${model.series_x.to_str()} - ${model.series_o.to_str()} O)"
    } else if model.winner != "" {
        "${model.winner} takes round ${model.round.to_str()}; match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}"
    } else if model.plays >= 9 {
        "Round ${model.round.to_str()} drawn; match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}"
    } else {
        "Round ${model.round.to_str()} in progress (${model.plays.to_str()} plays); match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}, mode ${model.mode}"
    }

## Hint cell for records: always 9 (none). The best cell is a paid
## assist in-game, so records must not publish it for free.
hint_cell_or_none : Model -> U64
hint_cell_or_none = |_model| 9

## 1 when the opponent of the side to move can win on the next move.
danger_flag : Model -> U64
danger_flag = |model|
    if round_over(model) or model.champion != "" {
        0
    } else if find_winning(Str.to_utf8(model.board), byte_of_mark(other_mark(turn_mark(model))), 0) <= 8 {
        1
    } else {
        0
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "x_wins", value: RocJson.Number(model.x_wins.to_str()) },
        { key: "o_wins", value: RocJson.Number(model.o_wins.to_str()) },
        { key: "draws", value: RocJson.Number(model.draws.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "champion", value: RocJson.String(model.champion) },
        { key: "points_x", value: RocJson.Number(points_text(model.x_wins, model.draws, model.penalty_x)) },
        { key: "points_o", value: RocJson.Number(points_text(model.o_wins, model.draws, model.penalty_o)) },
        { key: "penalty_x", value: RocJson.Number(model.penalty_x.to_str()) },
        { key: "penalty_o", value: RocJson.Number(model.penalty_o.to_str()) },
        { key: "series_x", value: RocJson.Number(model.series_x.to_str()) },
        { key: "series_o", value: RocJson.Number(model.series_o.to_str()) },
        { key: "grade_x", value: RocJson.String(grade_of(model, "X")) },
        { key: "grade_o", value: RocJson.String(grade_of(model, "O")) },
        { key: "level", value: RocJson.Number(level_of(model).to_str()) },
        { key: "hint_cell", value: RocJson.Number(hint_cell_or_none(model).to_str()) },
        { key: "danger", value: RocJson.Number(danger_flag(model).to_str()) },
        {
            key: "signed_turn",
            value: RocJson.Object([
                { key: "version", value: RocJson.Number("1") },
                { key: "snapshot_valid", value: RocJson.Bool(model.restore_valid) },
                { key: "next_mark", value: RocJson.String(turn_mark(model)) },
                { key: "accepted", value: RocJson.Bool(model.last_turn_accepted) },
            ]),
        },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("tic-tac-toe") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "score", value: RocJson.Number(Cohort.difficulty_score_bonus(model.x_wins, model.difficulty).to_str()) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## Legacy form, emitted whenever it can represent the state (no assist
## penalties, no series record, single-digit draws/round), so legacy
## snapshots round-trip byte-identically: "T2" + board(9) + x_wins +
## o_wins + draws + round (one digit each) + starter (X/O) + mode
## (D duo / C cpu). Otherwise the additive "T3" form: board + x_wins +
## o_wins (one digit each) + draws + round (two digits each, so a long
## draw-heavy match survives) + starter + mode + "P" + penalty units
## (penalty / 25, one digit each side) + series_x + series_o.
snapshot : Model -> Str
snapshot = |model| {
    mode_char = if model.mode == "cpu" "C" else "D"
    core = if model.penalty_x == 0 and model.penalty_o == 0 and model.series_x == 0 and model.series_o == 0 and model.draws <= 9 and model.round <= 9 {
        "T2${model.board}${model.x_wins.to_str()}${model.o_wins.to_str()}${model.draws.to_str()}${model.round.to_str()}${model.starter}${mode_char}"
    } else {
        "T3${model.board}${model.x_wins.to_str()}${model.o_wins.to_str()}${pad2(model.draws)}${pad2(model.round)}${model.starter}${mode_char}P${(model.penalty_x / 25).to_str()}${(model.penalty_o / 25).to_str()}${model.series_x.to_str()}${model.series_o.to_str()}"
    }
    if model.difficulty != "normal" { "${core}|diff:${model.difficulty}" } else { core }
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 "0${n.to_str()}" else n.to_str()

## A snapshot restores only if it describes a reachable match state:
## exact length and prefix, a legal board whose mark counts fit the
## starter, at most one side holding a line, the winner (if any) having
## made the last move with a line that move could have completed,
## starter parity matching the round (odd rounds X starts, even O),
## scores within the first-to-3 cap (never both 3), a score of 3 only
## with the deciding round just won by that side (no champion with a
## round still in progress), scores plus draws accounting for every
## finished round (round - 1 while a round is in progress, round once
## it is over), assist penalties within the 100-point cap, and a series
## record that includes a crowned champion's banked point. The champion
## is derived from a score of 3, and the restored model must snapshot
## back to the exact input text (which also rejects non-canonical T3
## encodings of legacy-representable states). A bare legacy 9-character
## board restores as round 1 of a duo match, scoring its winner or
## draw. Anything else — malformed, impossible, or forged — is a fresh
## match.
restore : Str -> Model
restore = |raw_text| {
    diff_split = Str.split_on(raw_text, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    text = List.get(diff_split, 0) ?? raw_text
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if !diff_ok {
        invalid_restore
    } else if len == 9 {
        { ..restore_legacy(bytes), difficulty: difficulty }
    } else if len == 17 {
        { ..restore_t2(text, bytes), difficulty: difficulty }
    } else if len == 24 {
        { ..restore_t3(text, bytes), difficulty: difficulty }
    } else {
        invalid_restore
    }
}

invalid_restore : Model
invalid_restore = { ..init(0), restore_valid: Bool.False }

restore_legacy : List(U8) -> Model
restore_legacy = |cells|
    if !board_ok(cells, "X") or !winner_reachable(cells, "X") {
        invalid_restore
    } else {
        win = winner_of(cells)
        marks = count_mark(cells, x_mark) + count_mark(cells, o_mark)
        x_wins = if win == "X" 1 else 0
        o_wins = if win == "O" 1 else 0
        draws = if win == "" and marks >= 9 1 else 0
        build(bytes_to_str(cells, "---------"), marks, win, x_wins, o_wins, draws, 1, "X", "duo", "", "", 0, 0, 0, 0)
    }

restore_t2 : Str, List(U8) -> Model
restore_t2 = |text, bytes| {
    prefix_ok = cell_at(bytes, 0) == 84 and cell_at(bytes, 1) == 50
    if prefix_ok {
        restore_match(text, bytes, digit_at(bytes, 13), digit_at(bytes, 14), cell_at(bytes, 15), cell_at(bytes, 16), 0, 0, 0, 0)
    } else {
        invalid_restore
    }
}

restore_t3 : Str, List(U8) -> Model
restore_t3 = |text, bytes| {
    prefix_ok = cell_at(bytes, 0) == 84 and cell_at(bytes, 1) == 51 and cell_at(bytes, 19) == 80
    penalty_x = digit_at(bytes, 20) * 25
    penalty_o = digit_at(bytes, 21) * 25
    if prefix_ok {
        restore_match(text, bytes, two_digit_at(bytes, 13), two_digit_at(bytes, 15), cell_at(bytes, 17), cell_at(bytes, 18), penalty_x, penalty_o, digit_at(bytes, 22), digit_at(bytes, 23))
    } else {
        invalid_restore
    }
}

## Shared T2/T3 validation; the board is at positions 2-10 and the
## round-win digits at 11-12 in both forms.
restore_match : Str, List(U8), U64, U64, U8, U8, U64, U64, U64, U64 -> Model
restore_match = |text, bytes, draws, round, starter_byte, mode_byte, penalty_x, penalty_o, series_x, series_o| {
    cells = snapshot_board_cells(bytes)
    x_wins = digit_at(bytes, 11)
    o_wins = digit_at(bytes, 12)
    starter = if starter_byte == x_mark "X" else if starter_byte == o_mark "O" else ""
    mode = if mode_byte == 68 "duo" else if mode_byte == 67 "cpu" else ""
    win = winner_of(cells)
    marks = count_mark(cells, x_mark) + count_mark(cells, o_mark)
    over = win != "" or marks >= 9
    finished_rounds = x_wins + o_wins + draws
    # In progress: finished == round - 1. Over: finished == round.
    # Written without subtraction so a round of 0 cannot underflow.
    equation_ok = if over finished_rounds == round else finished_rounds + 1 == round
    shape_ok = starter != "" and mode != ""
    digits_ok = x_wins <= 3 and o_wins <= 3 and draws <= 99 and round >= 1 and round <= 99
    starter_ok = if round % 2 == 1 starter == "X" else starter == "O"
    champion_ok = if x_wins == 3 {
        win == "X" and series_x >= 1
    } else if o_wins == 3 {
        win == "O" and series_o >= 1
    } else {
        Bool.True
    }
    # A legacy T2 champion predates the series record, so its banked
    # point is unknown and series 0 is accepted there (the canonical
    # snapshot check keeps T3 champions honest: they carry the record).
    legacy_champion_ok = List.len(bytes) == 17 and ((x_wins == 3 and win == "X") or (o_wins == 3 and win == "O"))
    assists_ok = penalty_x <= 100 and penalty_o <= 100 and series_x <= 9 and series_o <= 9
    match_ok = !(x_wins == 3 and o_wins == 3) and equation_ok and starter_ok and (champion_ok or legacy_champion_ok) and assists_ok
    if shape_ok and digits_ok and match_ok and board_ok(cells, starter) and winner_reachable(cells, starter) {
        champion = if x_wins == 3 "X" else if o_wins == 3 "O" else ""
        restored = build(bytes_to_str(cells, "---------"), marks, win, x_wins, o_wins, draws, round, starter, mode, champion, "", penalty_x, penalty_o, series_x, series_o)
        if snapshot(restored) == text restored else invalid_restore
    } else {
        invalid_restore
    }
}

## The nine board bytes of a snapshot (positions 2-10 in both forms).
snapshot_board_cells : List(U8) -> List(U8)
snapshot_board_cells = |bytes|
    [cell_at(bytes, 2), cell_at(bytes, 3), cell_at(bytes, 4), cell_at(bytes, 5), cell_at(bytes, 6), cell_at(bytes, 7), cell_at(bytes, 8), cell_at(bytes, 9), cell_at(bytes, 10)]

## A single decimal digit at `index`; 255 when the byte is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index| {
    byte = cell_at(bytes, index)
    if byte >= 48 and byte <= 57 byte.to_u64() - 48 else 255
}

## A two-digit decimal number at `index`; over 99 when either byte is
## not a digit, so the range checks reject it.
two_digit_at : List(U8), U64 -> U64
two_digit_at = |bytes, index| digit_at(bytes, index) * 10 + digit_at(bytes, index + 1)

## A board that could occur in a round started by `starter`: nine cells
## of X/O/-, mark counts matching the starter moving first (starter has
## ceil(plays/2) marks, the other floor(plays/2)), and at most one side
## holding a winning line.
board_ok : List(U8), Str -> Bool
board_ok = |cells, starter| {
    shape_ok = List.len(cells) == 9 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    lines_ok = !(side_has_line(cells, x_mark) and side_has_line(cells, o_mark))
    shape_ok and lines_ok and counts_consistent(cells, starter)
}

counts_consistent : List(U8), Str -> Bool
counts_consistent = |cells, starter| {
    starter_count = count_mark(cells, byte_of_mark(starter))
    other_count = count_mark(cells, byte_of_mark(other_mark(starter)))
    plays = starter_count + other_count
    if plays % 2 == 0 starter_count == other_count else starter_count == other_count + 1
}

count_mark : List(U8), U8 -> U64
count_mark = |cells, mark| List.len(List.keep_if(cells, |cell| cell == mark))

## The winner, if any, made the last move, and removing one of their
## marks breaks every line they hold — so the line was completed by
## that last move, not earlier with play continuing past it. Boards
## with no winner are trivially reachable on this check.
winner_reachable : List(U8), Str -> Bool
winner_reachable = |cells, starter| {
    win = winner_of(cells)
    marks = count_mark(cells, x_mark) + count_mark(cells, o_mark)
    last_mover = if marks % 2 == 1 starter else other_mark(starter)
    win == "" or (win == last_mover and line_breakable(cells, byte_of_mark(win), 0))
}

line_breakable : List(U8), U8, U64 -> Bool
line_breakable = |cells, mark, index|
    if index > 8 {
        Bool.False
    } else if cell_at(cells, index) != mark {
        line_breakable(cells, mark, index + 1)
    } else {
        match List.set(cells, index, empty_cell) {
            Ok(updated) => !side_has_line(updated, mark) or line_breakable(cells, mark, index + 1)
            Err(_) => line_breakable(cells, mark, index + 1)
        }
    }

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "tic-tac-toe attempted to encode an invalid or oversized JSON value"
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

other_mark : Str -> Str
other_mark = |mark| if mark == "X" "O" else "X"

byte_of_mark : Str -> U8
byte_of_mark = |mark| if mark == "X" x_mark else o_mark

## The mark to move: the starter on even ply counts, the other mark on
## odd ones.
turn_mark : Model -> Str
turn_mark = |model| if model.plays % 2 == 0 model.starter else other_mark(model.starter)

round_over : Model -> Bool
round_over = |model| model.winner != "" or model.plays >= 9

## A cell digit "0".."8" as a cell index; 255 means "not a move".
parse_cell = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(digit) => if digit >= 48 and digit <= 56 digit.to_u64() - 48 else 255
            Err(_) => 255
        }
    } else {
        255
    }
}

## The cell an input names: a digit "0".."8", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    digit = parse_cell(ev)
    if digit <= 8 digit else click_cell(ev)
}

## A primary click on the rendered board plays the cell under it (#18751).
## `view` draws the nine cells as columns 0-8 of row 0, and pointer
## coordinates are surface cells, so column x of row 0 is cell x. The
## rendered grid rows 1-3 also map: cell columns sit at x = 0/4/8
## ("X | O | -"), so a tap on a grid cell plays it too. Only the
## click-classified primary `release` counts: the press before it, drags,
## long presses, other buttons, and clicks off the board are not moves.
click_cell : Str -> U64
click_cell = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        grid_base = if y == 1 0 else if y == 2 3 else if y == 3 6 else 255
        grid_col = if x == 0 0 else if x == 4 1 else if x == 8 2 else 255
        if !is_click {
            255
        } else if y == 0 and x <= 8 {
            x
        } else if grid_base <= 6 and grid_col <= 2 {
            grid_base + grid_col
        } else {
            255
        }
    }
    Err(_) => 255
}

cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

mark_name = |cell| if cell == x_mark "X" else "O"

has_line = |cells, a, b, c| {
    cell = cell_at(cells, a)
    cell != empty_cell and cell == cell_at(cells, b) and cell == cell_at(cells, c)
}

## All three cells hold `mark`.
line_is : List(U8), U8, U64, U64, U64 -> Bool
line_is = |cells, mark, a, b, c|
    cell_at(cells, a) == mark and cell_at(cells, b) == mark and cell_at(cells, c) == mark

side_has_line : List(U8), U8 -> Bool
side_has_line = |cells, mark| {
    rows = line_is(cells, mark, 0, 1, 2) or line_is(cells, mark, 3, 4, 5) or line_is(cells, mark, 6, 7, 8)
    cols = line_is(cells, mark, 0, 3, 6) or line_is(cells, mark, 1, 4, 7) or line_is(cells, mark, 2, 5, 8)
    diags = line_is(cells, mark, 0, 4, 8) or line_is(cells, mark, 2, 4, 6)
    rows or cols or diags
}

## Is `index` part of a completed line for `winner`?
winning_cell : List(U8), Str, U64 -> Bool
winning_cell = |cells, winner, index| {
    mark = byte_of_mark(winner)
    top = index <= 2 and line_is(cells, mark, 0, 1, 2)
    middle = index >= 3 and index <= 5 and line_is(cells, mark, 3, 4, 5)
    bottom = index >= 6 and line_is(cells, mark, 6, 7, 8)
    left = (index == 0 or index == 3 or index == 6) and line_is(cells, mark, 0, 3, 6)
    center_col = (index == 1 or index == 4 or index == 7) and line_is(cells, mark, 1, 4, 7)
    right = (index == 2 or index == 5 or index == 8) and line_is(cells, mark, 2, 5, 8)
    diag = (index == 0 or index == 4 or index == 8) and line_is(cells, mark, 0, 4, 8)
    anti = (index == 2 or index == 4 or index == 6) and line_is(cells, mark, 2, 4, 6)
    top or middle or bottom or left or center_col or right or diag or anti
}

winner_of = |cells|
    if has_line(cells, 0, 1, 2) mark_name(cell_at(cells, 0))
    else if has_line(cells, 3, 4, 5) mark_name(cell_at(cells, 3))
    else if has_line(cells, 6, 7, 8) mark_name(cell_at(cells, 6))
    else if has_line(cells, 0, 3, 6) mark_name(cell_at(cells, 0))
    else if has_line(cells, 1, 4, 7) mark_name(cell_at(cells, 1))
    else if has_line(cells, 2, 5, 8) mark_name(cell_at(cells, 2))
    else if has_line(cells, 0, 4, 8) mark_name(cell_at(cells, 0))
    else if has_line(cells, 2, 4, 6) mark_name(cell_at(cells, 2))
    else ""

## The first empty cell at or after `index`; 255 when the board is full.
first_empty : List(U8), U64 -> U64
first_empty = |cells, index|
    if index > 8 {
        255
    } else if cell_at(cells, index) == empty_cell {
        index
    } else {
        first_empty(cells, index + 1)
    }

## The first empty cell (scanning 0-8) where placing `mark` completes a
## line; 255 when there is none. Used for the CPU's winning move (mark O)
## and its block (mark X).
find_winning : List(U8), U8, U64 -> U64
find_winning = |cells, mark, index|
    if index > 8 {
        255
    } else if cell_at(cells, index) != empty_cell {
        find_winning(cells, mark, index + 1)
    } else {
        match List.set(cells, index, mark) {
            Ok(updated) => if side_has_line(updated, mark) index else find_winning(cells, mark, index + 1)
            Err(_) => find_winning(cells, mark, index + 1)
        }
    }

## The first empty cell in CPU preference order: center, corners, edges.
first_empty_priority : List(U8), U64 -> U64
first_empty_priority = |cells, index| {
    priority = [4, 0, 2, 6, 8, 1, 3, 5, 7]
    match List.get(priority, index) {
        Ok(cell) => if cell_at(cells, cell) == empty_cell cell else first_empty_priority(cells, index + 1)
        Err(_) => 255
    }
}

# --- expects ---------------------------------------------------------------

expect init(0).board == "---------" and init(0).round == 1 and init(0).starter == "X" and init(0).mode == "duo" and init(0).champion == ""
expect update(init(0), 1, "0").board == "X--------"
expect restore(snapshot(update(init(0), 1, "4"))).plays == 1

win_seq : Model
win_seq = List.fold(["0", "3", "1", "4", "2"], init(0), |m, mv| update(m, 1, mv))

expect win_seq.winner == "X" and win_seq.plays == 5 and win_seq.board == "XXXOO----" and win_seq.x_wins == 1 and win_seq.champion == ""
expect update(win_seq, 1, "5").plays == 5
expect update(win_seq, 1, "reset").board == "---------" and update(win_seq, 1, "reset").x_wins == 0 and update(win_seq, 1, "reset").series_x == 1 and Str.contains(view(update(win_seq, 1, "reset")), "concedes the match to X")
expect {
    fresh = init(0)
    malformed = restore("<<<malformed-not-json-snapshot>>>")
    !malformed.restore_valid and snapshot(malformed) == snapshot(fresh)
}
expect Str.contains(records(win_seq), "\"result_kind\":\"match\"")
expect Str.contains(records(win_seq), "\"outcome\":\"X\"")
expect view(win_seq) == "XXXOO----  plays=5 winner=X\nx | x | x\nO | O | -\n- | - | -\nMATCH X 1 - 0 O  draws 0  round 1  first to 3  mode duo  series X 0 - 0 O\nGOAL first to 3  POINTS X 100 - 0 O  GRADE X - O -  LEVEL 1\nRound to X — N for next round\nButtons: [Next] [Reset]"

# Next round: the starter flips to O, so O moves first.
round2_open : Model
round2_open = update(update(win_seq, 1, "n"), 1, "4")

expect {
    after_n = update(win_seq, 1, "n")
    after_n.board == "---------"
    and after_n.plays == 0
    and after_n.winner == ""
    and after_n.round == 2
    and after_n.starter == "O"
    and round2_open.board == "----O----"
    and update(win_seq, 1, "enter").round == 2
}

# A drawn round scores a draw, and "space" also starts the next round.
draw_seq : Model
draw_seq = List.fold(["0", "1", "2", "4", "3", "5", "7", "6", "8"], init(0), |m, mv| update(m, 1, mv))

expect draw_seq.winner == "" and draw_seq.plays == 9 and draw_seq.board == "XOXXOOOXX" and draw_seq.draws == 1 and update(draw_seq, 1, "space").starter == "O"

# Champion: X takes three rounds. Round 1 (X starts): 0,3,1,4,2 wins the
# top row. Round 2 (O starts): O3 X0 O4 X1 O6 X2 still wins the top row
# for X. Round 3 (X starts) repeats round 1 and reaches 3 wins.
champion_seq : Model
champion_seq = List.fold(["0", "3", "1", "4", "2", "n", "3", "0", "4", "1", "6", "2", "n", "0", "3", "1", "4", "2"], init(0), |m, mv| update(m, 1, mv))

expect champion_seq.champion == "X" and champion_seq.x_wins == 3 and champion_seq.o_wins == 0 and champion_seq.round == 3 and champion_seq.series_x == 1 and update(champion_seq, 1, "n").board == "---------" and update(champion_seq, 1, "n").series_x == 1 and update(champion_seq, 1, "Next").round == 1 and Str.contains(records(champion_seq), "\"champion\":\"X\"") and Str.contains(records(champion_seq), "\"score\":3") and Str.contains(view(champion_seq), "Champion X! reset for a new match")

# CPU mode: "c" toggles before the match (and back), the human takes the
# center, and the sharp CPU replies in the first corner. The toggle is
# refused once play has started.
expect {
    cpu = update(init(0), 1, "c")
    played = update(cpu, 1, "4")
    cpu.mode == "cpu"
    and update(cpu, 1, "C").mode == "duo"
    and played.board == "O---X----"
    and played.plays == 2
    and Str.contains(view(cpu), "CPU: sharp")
    and update(update(init(0), 1, "0"), 1, "c").mode == "duo"
}

# Blunder window: after the center exchange the next CPU decision is at
# round 1, plays 3, and (1 + 3) % 4 == 0, so the view warns "wobbly" and
# the CPU plays the first empty cell (1) instead of a preferred corner.
cpu_center : Model
cpu_center = update(update(init(0), 1, "c"), 1, "4")

expect Str.contains(view(cpu_center), "CPU: wobbly") and update(cpu_center, 1, "8").board == "OO--X---X" and update(cpu_center, 1, "8").plays == 4

# CPU block: restore a round-2 CPU position (O started, X to move, X
# already up 1-0), play X at 1 to threaten the top row, and the sharp
# CPU (decision at round 2, plays 4) blocks at 2.
expect {
    restored = restore("T2X---O---O1002OC")
    blocked = update(restored, 1, "1")
    cpu_next = update(restore("T2XXXOO----1001XC"), 1, "n")
    restored.mode == "cpu"
    and restored.starter == "O"
    and restored.plays == 3
    and blocked.board == "XXO-O---O"
    and blocked.plays == 5
    and cpu_next.round == 2
    and cpu_next.board == "----O----"
    and cpu_next.plays == 1
}

# Snapshot roundtrip mid-match, with the exact T2 text pinned. The
# signed-turn receipt is transient, so compare the durable snapshot after
# restore instead of the whole in-memory model.
expect snapshot(round2_open) == "T2----O----1002OD" and snapshot(restore(snapshot(round2_open))) == snapshot(round2_open)

# Legacy 9-character boards restore as round 1 of a duo match, scoring
# the winner or the draw.
expect {
    x_legacy = restore("XXXOO----")
    o_legacy = restore("OOOXX-X--")
    draw_legacy = restore("XOXXOOOXX")
    x_legacy.winner == "X"
    and x_legacy.x_wins == 1
    and x_legacy.round == 1
    and x_legacy.mode == "duo"
    and x_legacy.starter == "X"
    and x_legacy.champion == ""
    and o_legacy.winner == "O"
    and o_legacy.o_wins == 1
    and draw_legacy.draws == 1
    and draw_legacy.plays == 9
    and restore("---------") == init(0)
}

# Impossible boards and match states restore to a fresh match: both
# sides holding a line, mark counts no starter could produce, both
# scores at 3, and scores that do not account for the finished rounds.
expect {
    fresh_snapshot = snapshot(init(0))
    invalid_legacy_both_win = restore("XXXOOO---")
    invalid_legacy_parity = restore("XX-------")
    invalid_t2_board = restore("T2OOOXX----3306OD")
    invalid_t2_rounds = restore("T2---------1001XD")
    !invalid_legacy_both_win.restore_valid
    and snapshot(invalid_legacy_both_win) == fresh_snapshot
    and !invalid_legacy_parity.restore_valid
    and snapshot(invalid_legacy_parity) == fresh_snapshot
    and !invalid_t2_board.restore_valid
    and snapshot(invalid_t2_board) == fresh_snapshot
    and !invalid_t2_rounds.restore_valid
    and snapshot(invalid_t2_rounds) == fresh_snapshot
}

# The signed-turn record is an explicit package-owned oracle: malformed
# restore fallback is distinguishable from valid initial state, and only
# a single accepted duo cell move consumes a signed turn.
expect {
    fresh = init(0)
    malformed_legacy = restore("XX-------")
    valid_legacy = restore("X--------")
    moved = update(fresh, 1, "0")
    tapped = update(fresh, 1, click_release("4", "0"))
    hinted = update(fresh, 1, "Hint")
    autoed = update(fresh, 1, "Auto")
    reset = update(moved, 1, "Reset")
    difficulty_changed = update(moved, 1, "difficulty hard")
    invalid_difficulty = update(moved, 1, "difficulty impossible")
    recovered_after_invalid = update(malformed_legacy, 1, "0")
    Str.contains(records(fresh), "\"version\":1")
    and Str.contains(records(fresh), "\"snapshot_valid\":true")
    and Str.contains(records(fresh), "\"next_mark\":\"X\"")
    and Str.contains(records(moved), "\"accepted\":true")
    and Str.contains(records(moved), "\"next_mark\":\"O\"")
    and Str.contains(records(tapped), "\"accepted\":true")
    and Str.contains(records(malformed_legacy), "\"snapshot_valid\":false")
    and snapshot(malformed_legacy) == snapshot(fresh)
    and Str.contains(records(recovered_after_invalid), "\"snapshot_valid\":false")
    and Str.contains(records(valid_legacy), "\"snapshot_valid\":true")
    and snapshot(valid_legacy) == "T2X--------0001XD"
    and difficulty_changed.board == moved.board
    and difficulty_changed.plays == moved.plays
    and difficulty_changed.difficulty == "hard"
    and !difficulty_changed.last_turn_accepted
    and invalid_difficulty.difficulty == "normal"
    and !invalid_difficulty.last_turn_accepted
    and !hinted.last_turn_accepted
    and !autoed.last_turn_accepted
    and !reset.last_turn_accepted
}

## Pointer clicks (#18751): the click release on a board cell plays it, the
## press before it and any click off the board leave the game unchanged.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":0}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":0}"

expect update(init(0), 1, click_release("4", "0")).board == "----X----"
expect update(update(init(0), 1, click_release("4", "0")), 2, click_release("0", "0")).board == "O---X----"
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("1", "1")) == init(0)
expect update(init(0), 1, click_release("9", "0")) == init(0)
expect update(init(0), 1, "{not json") == init(0)

# Resume the turn-taking starter from a two-ply checkpoint and mix
# keyboard/pointer events. Replaying an occupied cell cannot spend a turn.
# Line 1 of the view keeps its exact legacy format for click row 0.
expect {
    first = update(init(0), 11, "0")
    checkpoint = update(first, 22, click_release("3", "0"))
    restored = restore(snapshot(checkpoint))
    rejected = update(restored, 11, click_release("3", "0"))
    third = update(rejected, 11, "1")
    fourth = update(third, 22, "4")
    finished = update(fourth, 11, click_release("2", "0"))
    Str.contains(view(restored), "X--O-----  plays=2 next=X\n")
    and rejected == restored
    and finished.board == "XXXOO----"
    and finished.plays == 5
    and records(finished) == records(win_seq)
}

# --- second-pass arcade expects -------------------------------------------

# Declared state-aware button row and goal/points/grade/level are in
# the view; the buttons send exactly the words update accepts. There
# is no free always-on hint line any more: the opening hint is a paid
# assist (-25 pts, into debt at zero points).
expect Str.contains(view(init(0)), "Buttons: [0] [1] [2] [3] [4] [5] [6] [7] [8] [Hint] [Auto] [Cpu] [Reset]") and Str.contains(view(init(0)), "GOAL first to 3  POINTS X 0 - 0 O  GRADE X - O -  LEVEL 1") and !Str.contains(view(init(0)), "HINT:") and Str.contains(view(update(init(0), 1, "Hint")), "HINT: X play 4 (take the center) (-25 pts)") and update(init(0), 1, "Hint").penalty_x == 25 and Str.contains(view(update(init(0), 1, "Hint")), "POINTS X -25")

# DANGER + hint: X threatens the top row, O to move must block at 2.
# Hint names the block without playing it; playing it blocks.
expect {
    danger = List.fold(["0", "3", "1"], init(0), |m, mv| update(m, 1, mv))
    hinted = update(danger, 1, "Hint")
    Str.contains(view(danger), "DANGER: X can win at 2 - block there")
    and hinted.board == danger.board
    and hinted.plays == 3
    and hinted.penalty_o == 25
    and Str.contains(view(hinted), "HINT: O play 2 (blocks X) (-25 pts)")
    and update(danger, 1, "2").board == "XXOO-----"
    and Str.contains(records(danger), "\"danger\":1")
    and Str.contains(records(danger), "\"hint_cell\":9")
}

# A winning move outranks the danger line.
expect Str.contains(view(List.fold(["0", "3", "1", "4"], init(0), |m, mv| update(m, 1, mv))), "WINNING MOVE: X play 2")

# Whole-word/capitalised aliases are the same commands as the keys,
# empty input is Enter, and restart keeps the cpu setup.
expect {
    cpu = update(init(0), 1, "Cpu")
    cpu.mode == "cpu"
    and update(cpu, 1, "duo").mode == "duo"
    and update(cpu, 1, "restart").mode == "cpu"
    and update(init(0), 1, "Reset") == init(0)
    and update(win_seq, 1, "Next").round == 2
    and update(win_seq, 1, "enter").round == 2
    and Str.contains(view(update(win_seq, 1, "hint")), "HINT: press Next for round 2")
}

# Refused commands give feedback instead of silence; pointer gesture
# noise (press, above) still leaves the model untouched.
expect {
    occupied = update(update(init(0), 1, "4"), 1, "4")
    unknown = update(init(0), 1, "frobnicate")
    occupied.plays == 1
    and Str.contains(view(occupied), "Cell 4 is occupied")
    and unknown.board == "---------"
    and Str.contains(view(unknown), "Unknown command")
    and Str.contains(view(update(win_seq, 1, "5")), "Round over: Next")
}

# Auto plays the hinted cell for the side to move at -50 pts to that
# side; in CPU mode the CPU still replies inside the same update.
expect update(init(0), 1, "Auto").board == "----X----" and update(init(0), 1, "Auto").penalty_x == 50 and update(update(init(0), 1, "Auto"), 1, "auto").board == "O---X----" and update(update(init(0), 1, "Auto"), 1, "auto").penalty_o == 50 and update(update(init(0), 1, "c"), 1, "auto").board == "O---X----" and update(update(init(0), 1, "c"), 1, "auto").plays == 2 and update(update(init(0), 1, "c"), 1, "auto").penalty_x == 50

# A restored CPU-turn snapshot is not a dead end: a digit explains, and
# Next/Auto let the CPU move (sharp corner reply to the center).
expect {
    stuck = restore("T2----X----0001XC")
    snapshot(stuck) == "T2----X----0001XC"
    and stuck.mode == "cpu"
    and stuck.plays == 1
    and Str.contains(view(update(stuck, 1, "5")), "CPU to move: press Next or Cpu")
    and update(stuck, 1, "Next").board == "O---X----"
    and update(stuck, 1, "Auto").board == "O---X----"
    and update(stuck, 1, "Auto").plays == 2
    and update(stuck, 1, "Auto").penalty_x == 0
    and Str.contains(view(stuck), "Buttons: [Next] [Reset]")
}

# Difficulty escalation: at LEVEL 2 (round 3) and LEVEL 3 (match point)
# the CPU no longer blunders into the first empty cell (2); it takes
# the winning/blocking cell 8. The old % 4 window would have blundered
# at this decision (round 3, plays 5).
expect {
    level2 = update(restore("T2O---O-XX-1103XC"), 1, "1")
    level3_state = restore("T2O---O-XX-2003XC")
    level3 = update(level3_state, 1, "1")
    level2.board == "OX--O-XXO"
    and level3.board == "OX--O-XXO"
    and Str.contains(view(level3_state), "LEVEL 3")
    and Str.contains(view(level3_state), "MATCH POINT X")
    and Str.contains(view(level3_state), "CPU: sharp")
}

# Grid clicks: taps on the rendered grid rows play that cell too.
expect update(init(0), 1, click_release("4", "2")).board == "----X----" and update(init(0), 1, click_release("8", "3")).board == "--------X" and update(init(0), 1, click_release("0", "1")).board == "X--------"

# Solo win to completion: X beats the CPU 3-0 (blunder windows in
# rounds 1-2, a fork at match point in round 3). Next/Reset then start
# a fresh match keeping cpu mode.
cpu_win_seq : Model
cpu_win_seq = List.fold(["c", "0", "3", "6", "n", "0", "7", "3", "6", "n", "0", "7", "6", "8"], init(0), |m, mv| update(m, 1, mv))

expect cpu_win_seq.champion == "X" and cpu_win_seq.x_wins == 3 and cpu_win_seq.o_wins == 0 and cpu_win_seq.round == 3 and cpu_win_seq.board == "X-OOO-XXX" and cpu_win_seq.mode == "cpu" and Str.contains(records(cpu_win_seq), "\"outcome\":\"X\"") and Str.contains(records(cpu_win_seq), "\"points_x\":300") and update(cpu_win_seq, 1, "Next").mode == "cpu" and update(cpu_win_seq, 1, "Next").round == 1 and update(cpu_win_seq, 1, "Reset").x_wins == 0

# Solo loss to completion: careless X loses 0-3 to the CPU.
cpu_lose_seq : Model
cpu_lose_seq = List.fold(["c", "0", "1", "3", "n", "0", "2", "n", "0", "1", "3"], init(0), |m, mv| update(m, 1, mv))

expect cpu_lose_seq.champion == "O" and cpu_lose_seq.o_wins == 3 and cpu_lose_seq.x_wins == 0 and cpu_lose_seq.board == "XXOXO-O--" and Str.contains(view(cpu_lose_seq), "Champion O!") and Str.contains(records(cpu_lose_seq), "\"outcome\":\"O\"") and Str.contains(records(cpu_lose_seq), "\"points_o\":300")

# Duo loss to completion: O takes three rounds (middle row each time).
duo_o_seq : Model
duo_o_seq = List.fold(["0", "3", "1", "4", "8", "5", "n", "3", "0", "4", "1", "5", "n", "0", "3", "1", "4", "8", "5"], init(0), |m, mv| update(m, 1, mv))

expect duo_o_seq.champion == "O" and duo_o_seq.o_wins == 3 and duo_o_seq.x_wins == 0 and duo_o_seq.round == 3 and duo_o_seq.series_o == 1 and update(duo_o_seq, 1, "next").board == "---------" and update(duo_o_seq, 1, "next").series_o == 1

# --- third-pass arcade expects --------------------------------------------

# Button-only solo win to completion, using only commands the declared
# Buttons row offers ([Cpu], empty-cell digits, [Next]): clean sweep
# grades S/F, banks a series point, and the rematch CPU is sharper —
# after the same center opening that used to warn "wobbly", the next
# CPU decision is now sharp (series-widened blunder modulus).
button_win_seq : Model
button_win_seq = List.fold(["Cpu", "0", "3", "6", "Next", "0", "7", "3", "6", "Next", "0", "7", "6", "8"], init(0), |m, mv| update(m, 1, mv))

expect {
    rematch = update(update(button_win_seq, 1, "Next"), 1, "4")
    button_win_seq.champion == "X"
    and button_win_seq.series_x == 1
    and Str.contains(view(button_win_seq), "GRADE X S O F")
    and Str.contains(view(button_win_seq), "Buttons: [Next] [Duo] [Reset]")
    and Str.contains(records(button_win_seq), "\"grade_x\":\"S\"")
    and rematch.mode == "cpu"
    and rematch.series_x == 1
    and rematch.board == "O---X----"
    and Str.contains(view(rematch), "CPU: sharp")
    and Str.contains(view(rematch), "series X 1 - 0 O")
}

# Button-only solo loss to completion: grades F/S, banks O's series
# point, and Next starts the eased retry keeping cpu mode and series.
button_lose_seq : Model
button_lose_seq = List.fold(["Cpu", "0", "1", "3", "Next", "0", "2", "Next", "0", "1", "3"], init(0), |m, mv| update(m, 1, mv))

expect button_lose_seq.champion == "O" and button_lose_seq.series_o == 1 and Str.contains(view(button_lose_seq), "GRADE X F O S") and update(button_lose_seq, 1, "Next").mode == "cpu" and update(button_lose_seq, 1, "Next").series_o == 1 and update(button_lose_seq, 1, "Next").round == 1

# Series easing/sharpening at the same position (restored T3 snapshots
# of the center exchange): tied series blundered to cell 1 (above);
# X leading the series makes the CPU take the sharp corner 2, while O
# leading narrows the modulus so a later decision blunders to cell 1
# instead of blocking 7.
expect {
    sharper = update(restore("T3O---X----000001XCP0010"), 1, "8")
    eased = update(update(restore("T3O---X----000001XCP0001"), 1, "8"), 1, "6")
    sharper.board == "O-O-X---X"
    and sharper.series_x == 1
    and eased.board == "OOO-X-X-X"
    and eased.winner == "O"
    and snapshot(restore("T3O---X----000001XCP0001")) == "T3O---X----000001XCP0001"
}

# Assists are capped and costed, never free: four hints exhaust X's
# 100-point cap (debt at zero points), the fifth is refused with a
# NOTICE and no charge, Auto is likewise refused at the cap, and the
# penalty survives snapshot/restore (T3) so it cannot be refunded.
expect {
    hinted = List.fold(["Hint", "Hint", "Hint", "Hint"], init(0), |m, mv| update(m, 1, mv))
    refused = update(hinted, 1, "Hint")
    autoed = List.fold(["Auto", "Auto", "Auto", "Auto", "Auto"], init(0), |m, mv| update(m, 1, mv))
    hinted.penalty_x == 100
    and Str.contains(view(hinted), "POINTS X -100")
    and refused.penalty_x == 100
    and refused.plays == 0
    and Str.contains(view(refused), "NOTICE: Hint refused")
    and Str.contains(view(update(hinted, 1, "Auto")), "NOTICE: Auto refused")
    and snapshot(hinted) == "T3---------000001XDP4000"
    and restore(snapshot(hinted)).penalty_x == 100
    and autoed.plays == 4
    and autoed.penalty_x == 100
    and autoed.penalty_o == 100
    and Str.contains(view(autoed), "Buttons: [1] [3] [5] [7] [8] [Reset]")
}

# An assisted sweep grades A instead of S and scores 275, not 300.
expect {
    assisted = List.fold(["Cpu", "Hint", "0", "3", "6", "Next", "0", "7", "3", "6", "Next", "0", "7", "6", "8"], init(0), |m, mv| update(m, 1, mv))
    assisted.champion == "X"
    and assisted.penalty_x == 25
    and Str.contains(view(assisted), "GRADE X A O F")
    and Str.contains(records(assisted), "\"points_x\":275")
}

# Case-insensitive commands and aliases; every invalid input answers
# with a NOTICE and consumes no turn or assist charge.
expect {
    mixed = update(update(init(0), 1, "cPu"), 1, "aUtO")
    mixed.mode == "cpu"
    and mixed.board == "O---X----"
    and Str.contains(view(update(init(0), 1, "hInT")), "HINT: X play 4")
    and update(win_seq, 1, "NeXt").round == 2
    and update(init(0), 1, "ReSeT") == init(0)
    and Str.contains(view(update(init(0), 1, "9")), "NOTICE: there is no cell 9")
    and update(init(0), 1, "9").plays == 0
    and Str.contains(view(update(init(0), 1, "undo")), "NOTICE: no undo")
    and Str.contains(view(update(win_seq, 1, "Auto")), "NOTICE: Auto: round over")
    and update(win_seq, 1, "Auto").penalty_x == 0
    and Str.contains(view(update(champion_seq, 1, "Auto")), "NOTICE: Auto: match over")
}

# State-aware buttons: occupied cells and invalid commands are not
# offered; mode may change between matches but not mid-game.
expect {
    after_center = update(init(0), 1, "4")
    Str.contains(view(after_center), "Buttons: [0] [1] [2] [3] [5] [6] [7] [8] [Hint] [Auto] [Reset]")
    and update(champion_seq, 1, "Cpu").mode == "cpu"
    and update(champion_seq, 1, "Cpu").champion == "X"
    and update(update(champion_seq, 1, "Cpu"), 1, "Next").series_x == 1
    and Str.contains(view(update(after_center, 1, "Cpu")), "NOTICE: Cpu/Duo can only change")
    and update(after_center, 1, "Cpu").mode == "duo"
}

# Reset cannot dodge a loss: trailing O's lead concedes O a series
# point; a tied reset (above) stays free and keeps the setup.
expect {
    o_leads = List.fold(["0", "3", "1", "4", "8", "5"], init(0), |m, mv| update(m, 1, mv))
    conceded = update(o_leads, 1, "Reset")
    o_leads.winner == "O"
    and conceded.series_o == 1
    and conceded.o_wins == 0
    and Str.contains(view(conceded), "concedes the match to O")
}

# DANGER covers forks and match point, not just a single threat.
expect {
    fork = List.fold(["0", "4", "8", "2", "6"], init(0), |m, mv| update(m, 1, mv))
    match_point = restore("T2---------0203XD")
    Str.contains(view(fork), "DANGER: X can win at 3 or 7 (fork)")
    and match_point.o_wins == 2
    and Str.contains(view(match_point), "DANGER: O is at match point")
    and Str.contains(view(match_point), "MATCH POINT O")
}

# Snapshot forgery is rejected to a fresh match: wrong starter parity,
# a winner who did not make the last move, a champion with a round
# still in progress, an over-cap assist penalty, and a non-canonical
# T3 encoding of a legacy state. Legacy T2 snapshots (including a
# legacy champion) still round-trip byte-identically, and a long
# draw-heavy match (10 draws, round 11) survives via T3.
expect {
    fresh_snapshot = snapshot(init(0))
    wrong_round = restore("T2---------1002XD")
    unreachable_winner = restore("T2XXXOO-O--1001XD")
    impossible_score = restore("T2---------3004OD")
    over_cap_penalty = restore("T3---------000001XDP9000")
    noncanonical_t3 = restore("T3---------000001XDP0000")
    long_draws = restore("T3---------001011XDP0000")
    !wrong_round.restore_valid and snapshot(wrong_round) == fresh_snapshot
    and !unreachable_winner.restore_valid and snapshot(unreachable_winner) == fresh_snapshot
    and !impossible_score.restore_valid and snapshot(impossible_score) == fresh_snapshot
    and !over_cap_penalty.restore_valid and snapshot(over_cap_penalty) == fresh_snapshot
    and !noncanonical_t3.restore_valid and snapshot(noncanonical_t3) == fresh_snapshot
    and snapshot(restore("T2----O----1002OD")) == "T2----O----1002OD"
    and snapshot(restore("T2XXXOO----3003XD")) == "T2XXXOO----3003XD"
    and long_draws.round == 11
    and long_draws.draws == 10
    and snapshot(long_draws) == "T3---------001011XDP0000"
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields and scales emitted score (hard > normal > easy).
expect {
    m_norm = { ..init(0), x_wins: 3 }
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score\":3")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_hard), "\"score\":5")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_easy), "\"score\":2")
}
