import lib.RocJson
import lib.RocText
import primitives.Cohort

# Mancala (Kalah) against a CPU rival playing O (send "duo" or "v"
# before the first move for two-player hotseat). Mancala is perfect
# information - there is no hidden state - and the CPU searches only
# the visible board, deterministically, so it cannot peek. The view
# always shows GOAL/DANGER/SCORE/GRADE lines and declares a Buttons
# row whose labels are the commands verbatim: [Pit 1]-[Pit 6] for the
# mover's non-empty pits, [Hint] while hints remain, [Duo]/[CPU] before
# move 1, [Reset] while resets remain, and [Help]; a finished game
# offers [Next] instead of pits. Commands are case-insensitive,
# bracketed labels and word aliases (pit 3, move 3, restart, rematch,
# hotseat, solo) are canonicalised before dispatch, and junk, unknown
# or extra-word input (including "undo" - there is no undo) is refused
# with a loud ERROR that changes nothing but the notice. Anti-farming:
# Hint is capped at 3 per round, searches shallower than the CPU, and
# lowers the grade; Reset is capped at 3 per round, lowers the grade,
# and replaying a finished round voids that round's series point until
# it is re-earned; Next opens only after a finish. Next escalates the
# CPU minimax (3, 5, then 6 plies), easing one ply after a CPU loss.
# The init seed picks one of three symmetric starting layouts (seed 0
# is the classic 4-per-pit board), preserved across Reset and Next.
#
# The board is fourteen counts: X's six pits (0-5), X's store (6), O's six
# pits (7-12) and O's store (13), with four seeds in every pit at the start.
# The mover sends one of their pits as a digit "1"-"6", counted in sowing
# order, or clicks it on the rendered board. The pit's seeds
# are sown one per pit counter-clockwise, skipping the opponent's store. A
# last seed in the mover's own store earns another turn; a last seed in one
# of the mover's empty pits captures it and the pit opposite, if that pit
# holds seeds. When one side's pits are all empty, each side banks what is
# left on its own side and the bigger store wins.

Model : {
    difficulty : Str,
    pits : List(U64),
    turn : Str,
    plays : U64,
    winner : Str,
    mode : Str,
    round : U64,
    wins_x : U64,
    wins_o : U64,
    notice : Str,
    hint_pit : U64,
    hint_plays : U64,
    hints_used : U64,
    resets : U64,
    variant : U64,
    ease : U64,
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

## Symmetric seed layouts: both rows identical, 24 seeds a side, so the
## variation is fair. Variant 0 is the classic board.
start_pits_for : U64 -> List(U64)
start_pits_for = |variant|
    if variant == 1 {
        [3, 4, 5, 3, 4, 5, 0, 3, 4, 5, 3, 4, 5, 0]
    } else if variant == 2 {
        [5, 4, 3, 5, 4, 3, 0, 5, 4, 3, 5, 4, 3, 0]
    } else {
        start_pits
    }

init : U64 -> Model
init = |seed| { difficulty: "normal", pits: start_pits_for(seed % 3), turn: "X", plays: 0, winner: "", mode: "cpu", round: 1, wins_x: 0, wins_o: 0, notice: "", hint_pit: 0, hint_plays: 0, hints_used: 0, resets: 0, variant: seed % 3, ease: 0 }

## A fresh board for `round`, preserving the setup: mode (cpu/duo), the
## series wins and the seed layout. Reset passes the current round with
## the reset count carried (and incremented by the caller); Next passes
## round + 1 with resets replenished and the easing for the new round.
fresh : Model, U64, U64, U64 -> Model
fresh = |m, round, resets, ease| { difficulty: "normal", pits: start_pits_for(m.variant), turn: "X", plays: 0, winner: "", mode: m.mode, round: round, wins_x: m.wins_x, wins_o: m.wins_o, notice: "", hint_pit: 0, hint_plays: 0, hints_used: 0, resets: resets, variant: m.variant, ease: ease }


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
            ..model, pits: next.pits, turn: next.turn, plays: if model.plays >= 9999 { 9999 } else { model.plays + 1 }, winner: next.winner,
            wins_x: cap99(model.wins_x + (if next.winner == "X" { 1 } else { 0 })),
            wins_o: cap99(model.wins_o + (if next.winner == "O" { 1 } else { 0 })),
            notice: "", hint_pit: 0, hint_plays: 0,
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

## Escalation by round, easing one ply for the round after the CPU
## wins (ease is 0 or 1), so a losing player gets a shallower rival
## instead of a compounding wall. Depth never drops below 2.
cpu_depth : Model -> U64
cpu_depth = |m| {
    base = if m.round == 1 { 3 } else if m.round == 2 { 5 } else { 6 }
    if base > m.ease + 1 { base - m.ease } else { 2 }
}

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

## Input dispatch. Pointer JSON is handled as clicks (a press, drag or
## off-pit release is not a command and stays silent); everything else is
## canonicalised first (trimmed, unbracketed, lower-cased, single-spaced)
## so "Hint", "[hint]" and "  HINT " are one command and replay alike.
## Unknown commands, extra words, empty/opponent pits and out-of-range
## pits are refused with a loud ERROR and consume no turn.
id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, ev| {
    trimmed = RocText.trim(ev)
    if byte_at(Str.to_utf8(trimmed), 0) == 123 {
        index = click_pit(trimmed)
        if index == 255 {
            model
        } else if model.winner != "" {
            with_notice(model, 5)
        } else if model.mode == "cpu" and model.turn == "O" {
            # A restored cpu position with O to move: let the CPU move
            # rather than dead-ending; the click itself is not X's move.
            cpu_turn(model)
        } else if index < side_base(model.turn) or index > side_base(model.turn) + 5 or pit(model.pits, index) == 0 {
            with_notice(model, 3)
        } else {
            cpu_turn(apply_move(model, index))
        }
    } else {
        cmd = canon_command(ev)
        if cmd == "" {
            model
        } else if cmd == "help" or cmd == "h" or cmd == "?" {
            with_notice(model, 9)
        } else if model.mode == "cpu" and model.winner == "" and model.turn == "O" and cmd != "reset" and cmd != "restart" {
            # Restored cpu/O-to-move position: the CPU moves first, then
            # the command is read as X's.
            update(cpu_turn(model), pid, ev)
        } else if cmd == "reset" or cmd == "restart" {
            if model.resets >= 3 {
                with_notice(model, 10)
            } else {
                # Replaying a finished round voids its series point, so
                # the same round cannot be farmed for wins; a mid-game
                # reset spends one of the round's three resets.
                voided = {
                    ..model,
                    wins_x: if model.winner == "X" and model.wins_x > 0 { model.wins_x - 1 } else { model.wins_x },
                    wins_o: if model.winner == "O" and model.wins_o > 0 { model.wins_o - 1 } else { model.wins_o },
                }
                fresh(voided, model.round, model.resets + 1, model.ease)
            }
        } else if cmd == "next" or cmd == "rematch" or cmd == "continue" {
            if model.winner != "" {
                fresh(model, if model.round >= 99 { 99 } else { model.round + 1 }, 0, if model.mode == "cpu" and model.winner == "O" { 1 } else { 0 })
            } else {
                with_notice(model, 8)
            }
        } else if cmd == "hint" {
            hint_model(model)
        } else if cmd == "v" or cmd == "toggle" {
            if model.plays == 0 {
                { ..model, mode: if model.mode == "cpu" { "duo" } else { "cpu" }, notice: "", hint_pit: 0, hint_plays: 0 }
            } else {
                with_notice(model, 7)
            }
        } else if cmd == "duo" or cmd == "hotseat" or cmd == "2p" {
            if model.plays == 0 {
                { ..model, mode: "duo", notice: "", hint_pit: 0, hint_plays: 0 }
            } else {
                with_notice(model, 7)
            }
        } else if cmd == "cpu" or cmd == "solo" or cmd == "1p" {
            if model.plays == 0 {
                { ..model, mode: "cpu", notice: "", hint_pit: 0, hint_plays: 0 }
            } else {
                with_notice(model, 7)
            }
        } else {
            pit_no = pit_command(cmd)
            if pit_no >= 1 and pit_no <= 6 {
                if model.winner != "" {
                    with_notice(model, 5)
                } else if pit(model.pits, side_base(model.turn) + pit_no - 1) == 0 {
                    with_notice(model, 3)
                } else {
                    cpu_turn(apply_move(model, side_base(model.turn) + pit_no - 1))
                }
            } else if pit_no == 9 {
                with_notice(model, 4)
            } else if Str.contains(cmd, " ") {
                with_notice(model, 2)
            } else {
                with_notice(model, 1)
            }
        }
    }
}

## Canonical command form: trimmed, one pair of surrounding brackets
## stripped (button labels arrive as "[Pit 3]"), lower-cased, and runs
## of spaces/tabs collapsed to one space.
canon_command : Str -> Str
canon_command = |ev| {
    trimmed = RocText.trim(ev)
    bytes = Str.to_utf8(trimmed)
    inner = if List.len(bytes) >= 2 and byte_at(bytes, 0) == 91 and byte_at(bytes, List.len(bytes) - 1) == 93 {
        RocText.text_of(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 }))
    } else {
        trimmed
    }
    lowered = List.fold(Str.to_utf8(RocText.trim(inner)), "", |acc, b| "${acc}${RocText.text_of([if b >= 65 and b <= 90 { b + 32 } else { b }])}")
    collapsed = List.fold(Str.to_utf8(lowered), { text: "", gap: Bool.False }, |state, b|
        if b == 32 or b == 9 {
            if state.text == "" { state } else { { text: state.text, gap: Bool.True } }
        } else if state.gap {
            { text: "${state.text} ${RocText.text_of([b])}", gap: Bool.False }
        } else {
            { text: "${state.text}${RocText.text_of([b])}", gap: Bool.False }
        })
    collapsed.text
}

## The pit a canonical command names: 1-6 for "3", "pit 3", "pit3" and
## "move 3"; 9 for a pit-like command out of range ("0", "7", "pit 9");
## 0 when the command names no pit at all.
pit_command : Str -> U64
pit_command = |cmd| {
    bytes = Str.to_utf8(cmd)
    cmd_len = List.len(bytes)
    digit = digit_at(bytes, cmd_len - 1)
    named = (cmd_len == 4 and byte_at(bytes, 0) == 112 and byte_at(bytes, 1) == 105 and byte_at(bytes, 2) == 116)
        or (cmd_len == 5 and byte_at(bytes, 0) == 112 and byte_at(bytes, 1) == 105 and byte_at(bytes, 2) == 116 and byte_at(bytes, 3) == 32)
        or (cmd_len == 6 and byte_at(bytes, 0) == 109 and byte_at(bytes, 1) == 111 and byte_at(bytes, 2) == 118 and byte_at(bytes, 3) == 101 and byte_at(bytes, 4) == 32)
    if cmd_len == 1 and digit <= 9 {
        if digit >= 1 and digit <= 6 { digit } else { 9 }
    } else if named {
        if digit >= 1 and digit <= 6 { digit } else { 9 }
    } else {
        0
    }
}

## Notices are a closed set, numbered so snapshots can carry the code
## in one digit and restore the exact text.
notice_text : U64 -> Str
notice_text = |code|
    if code == 1 {
        "ERROR: unknown command - nothing moved. Try a pit button, Hint, Help, or Reset."
    } else if code == 2 {
        "ERROR: one command at a time - extra words refused, nothing moved."
    } else if code == 3 {
        "ERROR: that pit cannot be sown now (empty or not yours); nothing moved."
    } else if code == 4 {
        "ERROR: pits are numbered 1 to 6; nothing moved."
    } else if code == 5 {
        "ERROR: the game is over - Next for a harder round, Reset to replay it."
    } else if code == 6 {
        "ERROR: hint limit reached for this round (3); nothing moved."
    } else if code == 7 {
        "ERROR: cpu/duo can only change before the first move; nothing moved."
    } else if code == 8 {
        "ERROR: Next opens after the game ends; finish this round or Reset."
    } else if code == 9 {
        "Help: sow Pit 1-6 (or click your pit). Last seed in your store = extra turn; last seed in your empty pit captures the opposite pit. Hint shows a shallow-searched move (max 3 per round, lowers the grade). Reset replays this round and setup (max 3 per round, lowers the grade, voids a finished round's series point); there is no undo. Next after a finish raises the CPU depth (eased one ply after a CPU win). duo/cpu (or v) before move 1 switches the opponent."
    } else if code == 10 {
        "ERROR: reset limit reached for this round (3); nothing moved - finish the round, then Next."
    } else {
        ""
    }

notice_code : Str -> U64
notice_code = |text|
    if text == notice_text(1) { 1 }
    else if text == notice_text(2) { 2 }
    else if text == notice_text(3) { 3 }
    else if text == notice_text(4) { 4 }
    else if text == notice_text(5) { 5 }
    else if text == notice_text(6) { 6 }
    else if text == notice_text(7) { 7 }
    else if text == notice_text(8) { 8 }
    else if text == notice_text(9) { 9 }
    else if text == notice_text(10) { 10 }
    else { 0 }

with_notice : Model, U64 -> Model
with_notice = |model, code| { ..model, notice: notice_text(code) }

## The searched best pit (1-6) for the side to move, two plies deep -
## deliberately shallower than the CPU (3-6 plies), so a hint is a
## nudge, not an oracle line. X minimises and O maximises the same
## evaluation the CPU uses, over the visible board only.
best_hint : Model -> U64
best_hint = |model| {
    base = side_base(model.turn)
    picked = List.fold([0, 1, 2, 3, 4, 5], { pit_no: 0, score: if model.turn == "O" { 0 } else { 999999999 } }, |best, k| {
        index = base + k
        if pit(model.pits, index) == 0 {
            best
        } else {
            after = move_board(model.pits, model.turn, index)
            v = search_value(after.pits, after.turn, 1)
            better = if model.turn == "O" { v > best.score } else { v < best.score }
            if better { { pit_no: k + 1, score: v } } else { best }
        }
    })
    picked.pit_no
}

## Hint is capped at 3 per round and counted against the grade, so it
## cannot be spammed for free; re-asking in the same position repeats
## the same hint without charging again.
hint_model : Model -> Model
hint_model = |model|
    if model.winner != "" {
        with_notice(model, 5)
    } else if model.hint_pit != 0 and model.hint_plays == model.plays {
        { ..model, notice: "" }
    } else if model.hints_used >= 3 {
        with_notice(model, 6)
    } else {
        { ..model, hint_pit: best_hint(model), hint_plays: model.plays, hints_used: model.hints_used + 1, notice: "" }
    }

## O's pits across the top, right to left in sowing order (pit 12 first),
## the two stores, then X's pits along the bottom, left to right, then the
## status line. Each pit is three characters wide, so pit column c covers
## surface cells 3c to 3c + 2 of its row. Below the board: GOAL, DANGER,
## SCORE and GRADE lines (always shown), any ERROR/hint, and the declared
## Buttons row. Every label in that row works verbatim when sent back
## as input, in that state, and no label that would fail is declared.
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
    status = "plays=${model.plays.to_str()} ${state} ${model.mode} round=${model.round.to_str()} wins=${model.wins_x.to_str()}-${model.wins_o.to_str()} hints=${model.hints_used.to_str()}/3"
    notice_seg = if model.notice == "" { "" } else { "\n${model.notice}" }
    shown_hint = hint_line(model)
    hint_seg = if shown_hint == "" { "" } else { "\n${shown_hint}" }
    "${top}\n${stores}\n${bottom}\n${status}\n${goal_line(model)}\n${danger_line(model)}\n${score_line(model)}\n${grade_line(model)}${notice_seg}${hint_seg}\n${buttons_line(model)}"
}

score_line : Model -> Str
score_line = |model|
    "SCORE: X ${pit(model.pits, 6).to_str()} - O ${pit(model.pits, 13).to_str()} (25+ wins; series wins ${model.wins_x.to_str()}-${model.wins_o.to_str()}, hints ${model.hints_used.to_str()}/3, resets ${model.resets.to_str()}/3)"

goal_line : Model -> Str
goal_line = |model| {
    eased = if model.ease > 0 { " (eased after a CPU win)" } else { "" }
    depth = if model.mode == "cpu" { ", CPU depth ${cpu_depth(model).to_str()}${eased}" } else { "" }
    "GOAL: bank 25+ seeds, more than your rival - store X ${pit(model.pits, 6).to_str()} - O ${pit(model.pits, 13).to_str()}, round ${model.round.to_str()}, series wins ${model.wins_x.to_str()}-${model.wins_o.to_str()}${depth}"
}

## Danger for the side to move, from the real (fully visible) position:
## the rival near 25, a big store deficit, a capture/bank the rival can
## make next turn (found by simulating every rival move), or a nearly
## empty row while behind. Always shown; "none" when none of those hold.
danger_line : Model -> Str
danger_line = |model|
    if model.winner != "" {
        "DANGER: none - round finished."
    } else {
        own_base = side_base(model.turn)
        opp_base = if own_base == 0 { 7 } else { 0 }
        own_store = pit(model.pits, own_base + 6)
        opp_store = pit(model.pits, opp_base + 6)
        rival = other(model.turn)
        threat = List.fold([0, 1, 2, 3, 4, 5], 0, |best, k| {
            index = opp_base + k
            if pit(model.pits, index) == 0 {
                best
            } else {
                after = move_board(model.pits, rival, index)
                banked = pit(after.pits, opp_base + 6)
                gain = if banked > opp_store { banked - opp_store } else { 0 }
                if gain > best { gain } else { best }
            }
        })
        if opp_store >= 21 and opp_store > own_store {
            "DANGER: ${rival} store is ${opp_store.to_str()} - 25 wins; capture or force the sweep on your terms."
        } else if opp_store >= own_store + 6 {
            "DANGER: ${rival} leads the store ${opp_store.to_str()}-${own_store.to_str()}; a capture swing is needed."
        } else if threat >= 5 {
            "DANGER: ${rival} can bank about ${threat.to_str()} seeds next turn; empty or cover the threatened pit."
        } else if side_total(model.pits, own_base) <= 2 and opp_store > own_store {
            "DANGER: your row is nearly empty and ${rival} leads the store; the sweep is close."
        } else {
            "DANGER: none - store ${model.turn} ${own_store.to_str()} - ${rival} ${opp_store.to_str()}; watch for captures."
        }
    }

hint_line : Model -> Str
hint_line = |model|
    if model.winner != "" or model.hint_pit < 1 or model.hint_pit > 6 or pit(model.pits, side_base(model.turn) + model.hint_pit - 1) == 0 {
        ""
    } else {
        base = side_base(model.turn)
        after = move_board(model.pits, model.turn, base + model.hint_pit - 1)
        banked = pit(after.pits, base + 6)
        gain = if banked > pit(model.pits, base + 6) { banked - pit(model.pits, base + 6) } else { 0 }
        reason = if after.winner == model.turn {
            "wins the round"
        } else if after.turn == model.turn {
            "earns an extra turn"
        } else if gain >= 3 {
            "captures seeds into the store"
        } else {
            "best move found by search"
        }
        "Hint: sow Pit ${model.hint_pit.to_str()} for ${model.turn} - ${reason} (hints ${model.hints_used.to_str()}/3, grade cost)"
    }

## Grade, always shown: in progress it tracks the hint/reset debt;
## at the finish it is margin (less 2 per reset spent) and hints used.
## Losing to the CPU is a D however close it was, a draw a C.
grade_line : Model -> Str
grade_line = |model|
    if model.winner == "" {
        "GRADE: in progress - hints ${model.hints_used.to_str()}/3, resets ${model.resets.to_str()}/3 (both lower the final grade)."
    } else {
        xs = pit(model.pits, 6)
        os = pit(model.pits, 13)
        raw_margin = if xs > os { xs - os } else { os - xs }
        margin = if raw_margin > model.resets * 2 { raw_margin - model.resets * 2 } else { 0 }
        letter = if model.mode == "cpu" and model.winner == "O" {
            "D"
        } else if model.winner == "draw" {
            "C"
        } else if margin >= 12 and model.hints_used == 0 and model.resets == 0 {
            "S"
        } else if margin >= 8 and model.hints_used <= 1 {
            "A"
        } else if margin >= 4 {
            "B"
        } else {
            "C"
        }
        "GRADE: ${letter} (winner ${model.winner}, margin ${raw_margin.to_str()}, hints ${model.hints_used.to_str()}/3, resets ${model.resets.to_str()}/3) - Next raises the challenge, Reset replays round ${model.round.to_str()}."
    }

## Only labels that work in this state, verbatim: non-empty pits of the
## side to move, Hint while hints remain (or one is already showing),
## the opponent switch only before move 1, Reset only while resets
## remain, Next only once finished.
buttons_line : Model -> Str
buttons_line = |model|
    if model.winner != "" {
        if model.resets < 3 { "Buttons: [Next] [Reset] [Help]" } else { "Buttons: [Next] [Help]" }
    } else {
        base = side_base(model.turn)
        pit_buttons = List.fold([0, 1, 2, 3, 4, 5], "", |acc, k|
            if pit(model.pits, base + k) > 0 { "${acc} [Pit ${(k + 1).to_str()}]" } else { acc })
        hint_button = if model.hints_used < 3 or model.hint_pit != 0 { " [Hint]" } else { "" }
        mode_button = if model.plays == 0 {
            if model.mode == "cpu" { " [Duo]" } else { " [CPU]" }
        } else {
            ""
        }
        reset_button = if model.resets < 3 { " [Reset]" } else { "" }
        "Buttons:${pit_buttons}${hint_button}${mode_button}${reset_button} [Help]"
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
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "pits", value: RocJson.Array(List.map(model.pits, |n| RocJson.Number(n.to_str()))) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "wins_x", value: RocJson.Number(model.wins_x.to_str()) },
        { key: "wins_o", value: RocJson.Number(model.wins_o.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "resets", value: RocJson.Number(model.resets.to_str()) },
        { key: "variant", value: RocJson.Number(model.variant.to_str()) },
        { key: "ease", value: RocJson.Number(model.ease.to_str()) },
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
## over), the fourteen counts as two digits each, then the move count,
## the mode letter and the round/wins digits. That legacy prefix is
## byte-identical to earlier snapshots; additive suffixes follow: "h",
## hints used, hint pit, notice code mod 10 (one digit each), then
## round, wins_x and wins_o as two digits each, so values past 9 no
## longer wrap and the legacy digits cross-check them; then "r", resets
## spent, seed variant, ease flag (one digit each) and the full notice
## code as two digits, so the reset debt and layout survive a restore
## and cannot be shed by reloading. The winner follows from the
## stores, so it is not stored.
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
    counts = List.fold(model.pits, "", |acc, n| "${acc}${two_digits(n)}")
    mode = if model.mode == "cpu" { "c" } else { "d" }
    legacy = "${model.turn}${counts}${model.plays.to_str()}${mode}${(model.round % 10).to_str()}${(model.wins_x % 10).to_str()}${(model.wins_o % 10).to_str()}"
    "${legacy}h${model.hints_used.to_str()}${model.hint_pit.to_str()}${(notice_code(model.notice) % 10).to_str()}${two_digits(cap99(model.round))}${two_digits(cap99(model.wins_x))}${two_digits(cap99(model.wins_o))}r${model.resets.to_str()}${model.variant.to_str()}${model.ease.to_str()}${two_digits(notice_code(model.notice))}"
}

cap99 : U64 -> U64
cap99 = |n| if n > 99 { 99 } else { n }

## A snapshot is only taken back if play could leave it: fourteen counts
## holding all 48 seeds, at most 9999 plays, and either a side to move
## whose row and the other row both still hold seeds, or "-" with every
## seed banked. The "h"/"r" suffixes, when present, must be in range
## (hints/resets <= 3, variant <= 2, ease <= 1 and only for a cpu round
## past the first, series wins no more than the round), agree with the
## legacy digits, and name a hint pit the side to move could actually
## sow; a fresh board must match its seed variant. Snapshots from
## before the suffixes (and before the mode letter) still restore, with
## hints/resets/variant/ease/notice defaulted. Anything else restores
## a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    turn = match List.first(bytes) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }
    pits = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], |i| digit_at(bytes, 1 + 2 * i) * 10 + digit_at(bytes, 2 + 2 * i))
    total = List.len(bytes)
    r_form = total >= 50 and byte_at(bytes, total - 6) == 114 and byte_at(bytes, total - 16) == 104 and (byte_at(bytes, total - 20) == 99 or byte_at(bytes, total - 20) == 100)
    new_form = !r_form and total >= 44 and byte_at(bytes, total - 10) == 104 and (byte_at(bytes, total - 14) == 99 or byte_at(bytes, total - 14) == 100)
    extended = r_form or new_form
    old_suffix = !extended and total >= 34 and (byte_at(bytes, total - 4) == 99 or byte_at(bytes, total - 4) == 100)
    suffix = extended or old_suffix
    base_back = if r_form { 20 } else if new_form { 14 } else if old_suffix { 4 } else { 0 }
    plays_text = if suffix {
        RocText.text_of(List.sublist(bytes, { start: 29, len: total - 29 - base_back }))
    } else {
        RocText.text_of(List.drop_first(bytes, 29))
    }
    suffix_digit = |back| match List.get(bytes, total - back) { Ok(b) => if b >= 48 and b <= 57 { b.to_u64() - 48 } else { 99 } Err(_) => 99 }
    legacy_round = if suffix { suffix_digit(base_back - 1) } else { 1 }
    legacy_wins_x = if suffix { suffix_digit(base_back - 2) } else { 0 }
    legacy_wins_o = if suffix { suffix_digit(base_back - 3) } else { 0 }
    full_round = if extended { suffix_digit(base_back - 8) * 10 + suffix_digit(base_back - 9) } else { legacy_round }
    full_wins_x = if extended { suffix_digit(base_back - 10) * 10 + suffix_digit(base_back - 11) } else { legacy_wins_x }
    full_wins_o = if extended { suffix_digit(base_back - 12) * 10 + suffix_digit(base_back - 13) } else { legacy_wins_o }
    hints_value = if extended { suffix_digit(base_back - 5) } else { 0 }
    hint_value = if extended { suffix_digit(base_back - 6) } else { 0 }
    notice_ones = if extended { suffix_digit(base_back - 7) } else { 0 }
    notice_value = if r_form { suffix_digit(2) * 10 + suffix_digit(1) } else { notice_ones }
    resets_value = if r_form { suffix_digit(5) } else { 0 }
    variant_value = if r_form { suffix_digit(4) } else { 0 }
    ease_value = if r_form { suffix_digit(3) } else { 0 }
    mode_byte = if suffix { byte_at(bytes, total - base_back) } else { 255 }
    suffix_ok = if extended {
        hints_value <= 3 and hint_value <= 6 and notice_value <= 10 and notice_ones == notice_value % 10
        and resets_value <= 3 and variant_value <= 2 and ease_value <= 1
        and (ease_value == 0 or (mode_byte == 99 and full_round >= 2))
        and full_round >= 1 and full_round <= 99 and full_wins_x <= 99 and full_wins_o <= 99
        and full_wins_x + full_wins_o <= full_round
        and legacy_round == full_round % 10 and legacy_wins_x == full_wins_x % 10 and legacy_wins_o == full_wins_o % 10
    } else if old_suffix {
        legacy_round >= 1 and legacy_round <= 9 and legacy_wins_x <= 9 and legacy_wins_o <= 9
    } else {
        Bool.True
    }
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
        Ok(n) => n <= 9999
        Err(_) => Bool.False
    }
    variant_ok = !extended or plays != 0 or pits == start_pits_for(variant_value)
    hint_ok = hint_value == 0 or (hints_value >= 1 and (turn == "X" or turn == "O") and live and pit(pits, side_base(turn) + hint_value - 1) > 0)
    if !digits_ok or !seeds_ok or !turn_ok or !plays_ok or !suffix_ok or !hint_ok or !variant_ok {
        init(0)
    } else {
        base = {
            difficulty: "normal",
            pits: pits, turn: "X", plays: plays, winner: "",
            mode: if suffix and mode_byte == 99 { "cpu" } else { "duo" },
            round: full_round,
            wins_x: full_wins_x,
            wins_o: full_wins_o,
            notice: notice_text(notice_value),
            hint_pit: hint_value,
            hint_plays: if hint_value > 0 { plays } else { 0 },
            hints_used: hints_value,
            resets: resets_value,
            variant: variant_value,
            ease: ease_value,
        }
        if turn == "-" {
            { ..base, turn: "-", winner: final_winner(pits) }
        } else if base.mode == "cpu" and turn == "O" {
            # Play never leaves the CPU to move; a snapshot that says so
            # is normalised by letting the CPU move, not dead-ended.
            cpu_turn({ ..base, turn: turn, winner: "" })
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

## The byte at `index` of `bytes` as a U64; 255 when out of range.
byte_at : List(U8), U64 -> U64
byte_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b.to_u64()
        Err(_) => 255
    }

## A decimal digit at `index` of `bytes`; 99 when it is not a digit, which
## no valid count can match.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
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
expect view(init(0)) == " 04 04 04 04 04 04\nO store 00  X store 00\n 04 04 04 04 04 04\nplays=0 next=X cpu round=1 wins=0-0 hints=0/3\nGOAL: bank 25+ seeds, more than your rival - store X 0 - O 0, round 1, series wins 0-0, CPU depth 3\nDANGER: none - store X 0 - O 0; watch for captures.\nSCORE: X 0 - O 0 (25+ wins; series wins 0-0, hints 0/3, resets 0/3)\nGRADE: in progress - hints 0/3, resets 0/3 (both lower the final grade).\nButtons: [Pit 1] [Pit 2] [Pit 3] [Pit 4] [Pit 5] [Pit 6] [Hint] [Duo] [Reset] [Help]"

# Sowing goes one seed per pit; ending in your own store plays again,
# ending anywhere else passes the turn.
expect play("1").pits == [0, 5, 5, 5, 5, 4, 0, 4, 4, 4, 4, 4, 4, 0] and play("1").turn == "O"
expect play("3").pits == [4, 4, 0, 5, 5, 5, 1, 4, 4, 4, 4, 4, 4, 0] and play("3").turn == "X"
expect play("31").pits == [0, 5, 1, 6, 6, 5, 1, 4, 4, 4, 4, 4, 4, 0] and play("31").turn == "O"

# A last seed in your own empty pit takes it and the seeds opposite.
capture : Model
capture = play("651")

expect capture.pits == [0, 6, 5, 5, 5, 0, 7, 0, 5, 5, 4, 0, 5, 1] and capture.turn == "O" and capture.plays == 3
expect view(capture) == " 05 00 04 05 05 00\nO store 01  X store 07\n 00 06 05 05 05 00\nplays=3 next=O duo round=1 wins=0-0 hints=0/3\nGOAL: bank 25+ seeds, more than your rival - store X 7 - O 1, round 1, series wins 0-0\nDANGER: X leads the store 7-1; a capture swing is needed.\nSCORE: X 7 - O 1 (25+ wins; series wins 0-0, hints 0/3, resets 0/3)\nGRADE: in progress - hints 0/3, resets 0/3 (both lower the final grade).\nButtons: [Pit 2] [Pit 3] [Pit 4] [Pit 6] [Hint] [Reset] [Help]"

# Sowing skips the opponent's store.
expect {
    skipped = play("553256")
    skipped.pits == [6, 0, 1, 6, 0, 0, 5, 6, 6, 5, 5, 1, 6, 1] and skipped.turn == "O"
}

# Empty pits, off-board pits and anything that is not a command are
# refused with a visible notice; the board, turn and move count do not
# change. Malformed pointer JSON is not a command and stays silent.
expect update(play("1"), 1, "7").pits == play("1").pits and update(play("1"), 1, "7").plays == 1 and Str.contains(update(play("1"), 1, "7").notice, "pits are numbered 1 to 6")
expect update(capture, 1, "5").pits == capture.pits and update(capture, 1, "5").turn == "O" and Str.contains(update(capture, 1, "5").notice, "cannot be sown")
expect update(init(0), 1, "0").pits == start_pits and update(init(0), 1, "0").plays == 0 and update(init(0), 1, "0").notice != ""
expect update(init(0), 1, "7").pits == start_pits and Str.contains(view(update(init(0), 1, "7")), "ERROR:")
expect update(init(0), 1, "x").pits == start_pits and Str.contains(update(init(0), 1, "x").notice, "unknown command")
expect update(init(0), 1, "12").pits == start_pits and update(init(0), 1, "12").plays == 0 and update(init(0), 1, "12").notice != ""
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
expect update(x_wins, 1, "1").pits == x_wins.pits and Str.contains(update(x_wins, 1, "1").notice, "game is over")
expect update(x_wins, 1, "reset").round == 1 and update(x_wins, 1, "reset").pits == start_pits and update(x_wins, 1, "reset").wins_x == 0 and update(x_wins, 1, "reset").resets == 1 and update(x_wins, 1, "reset").mode == "duo"
expect update(x_wins, 1, "  reset\n").round == 1
expect update(x_wins, 1, "next").round == 2 and update(x_wins, 1, "next").wins_x == 1 and update(x_wins, 1, "next").mode == "duo" and update(x_wins, 1, "next").pits == start_pits

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect snapshot(capture) == "O00060505050007000505040005013d100h000010000r00000"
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
## before it, slow releases and the store line leave the game alone, and
## a release on the other side's pit is refused with a notice.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":7,\"y\":2}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":7,\"y\":2}"

expect update(play(""), 1, click_release("7", "2")) == play("3")
expect update(play("1"), 1, click_release("0", "0")) == play("16")
expect update(play("1"), 1, click_release("17", "0")) == play("11")
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("7", "0")).pits == start_pits and Str.contains(update(init(0), 1, click_release("7", "0")).notice, "cannot be sown")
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

# Declared buttons work as sent, in every state: pit buttons name only
# the mover's non-empty pits, the opponent switch only before move 1,
# and a finished game offers Next/Reset/Help instead of pits.
expect update(init(0), 1, "[Pit 3]") == update(init(0), 1, "3")
expect update(init(0), 1, "pit 3") == update(init(0), 1, "3") and update(init(0), 1, "PIT3") == update(init(0), 1, "3") and update(init(0), 1, "Move 3") == update(init(0), 1, "3")
expect Str.contains(view(capture), "Buttons: [Pit 2]") and Str.contains(view(capture), "[Pit 1]") == Bool.False
expect update(capture, 1, "[Pit 2]").plays == 4 and update(capture, 1, "[Pit 2]").turn == "O"
expect Str.contains(view(x_wins), "Buttons: [Next] [Reset] [Help]")
expect update(x_wins, 1, "[Next]").round == 2 and update(x_wins, 1, "[Reset]").round == 1 and Str.contains(update(x_wins, 1, "[Help]").notice, "Help:")
expect update(init(0), 1, "[Duo]").mode == "duo" and Str.contains(view(update(init(0), 1, "[Duo]")), "[CPU]") and update(update(init(0), 1, "[Duo]"), 1, "[CPU]") == init(0)
expect update(init(0), 1, "[Hint]") == update(init(0), 1, "hint") and update(init(0), 1, "[Reset]").resets == 1 and update(init(0), 1, "[Reset]").pits == init(0).pits and Str.contains(update(init(0), 1, "[Help]").notice, "Pit 1-6")

# Canonicalisation: case and brackets never change the outcome, extra
# words and unknown commands are refused without consuming a turn, and
# word aliases work.
expect update(init(0), 1, "FOO") == update(init(0), 1, "foo") and update(init(0), 1, "[Foo]") == update(init(0), 1, "foo")
expect update(init(0), 1, "hint please").plays == 0 and Str.contains(update(init(0), 1, "hint please").notice, "extra words")
expect update(play("3"), 1, "reset now").plays == 1 and update(play("3"), 1, "reset now").mode == "duo"
expect update(init(0), 1, "ReSeT").resets == 1 and update(x_wins, 1, "NEXT").round == 2 and update(x_wins, 1, "rematch").round == 2
expect update(init(0), 1, "?") == update(init(0), 1, "help") and update(init(0), 1, "HINT") == update(init(0), 1, "hint")

# Hint: a searched, legal pit, counted once per position, capped at 3
# per round (and then no longer declared), cleared by moving.
hinted : Model
hinted = update(init(0), 1, "hint")

expect hinted.hints_used == 1 and hinted.hint_pit == 3 and Str.contains(view(hinted), "Hint: sow Pit")
expect update(hinted, 1, "hint") == hinted
expect update(hinted, 1, hinted.hint_pit.to_str()).hints_used == 1 and update(hinted, 1, hinted.hint_pit.to_str()).hint_pit == 0
expect {
    fresh_cpu = init(0)
    capped = { ..fresh_cpu, hints_used: 3 }
    refused = update(capped, 1, "hint")
    refused.hints_used == 3 and refused.plays == 0 and Str.contains(refused.notice, "hint limit")
    and Str.contains(view(capped), "[Hint]") == Bool.False
}
expect Str.contains(update(x_wins, 1, "hint").notice, "game is over")

# Goal is always shown; danger only when the position earns it; the
# grade lands with the result.
expect Str.contains(view(init(0)), "GOAL: bank 25+") and Str.contains(view(init(0)), "DANGER: none") and Str.contains(view(init(0)), "SCORE: X 0 - O 0") and Str.contains(view(init(0)), "GRADE: in progress")
expect Str.contains(view(capture), "DANGER: X leads the store 7-1")
expect Str.contains(view(x_wins), "GRADE: B (winner X, margin 4, hints 0/3, resets 0/3)") and Str.contains(view(x_wins), "SCORE: X 26 - O 22") and Str.contains(view(x_wins), "DANGER: none - round finished.")
expect Str.contains(view(o_wins), "GRADE: S (winner O, margin 22, hints 0/3, resets 0/3)")
expect Str.contains(view(drawn), "GRADE: C (winner draw, margin 0, hints 0/3, resets 0/3)")

# Reset preserves setup and round; Next is refused mid-game and
# escalates after a finish, preserving mode and series wins; the
# opponent switch locks after move 1.
expect update(capture, 1, "reset").mode == "duo" and update(capture, 1, "reset").round == 1 and update(capture, 1, "reset").pits == start_pits
expect {
    cpu_mid = update(update(init(0), 1, "3"), 1, "1")
    reset = update(cpu_mid, 1, "reset")
    early_next = update(cpu_mid, 1, "next")
    reset.mode == "cpu" and reset.round == 1 and reset.pits == start_pits
    and early_next.plays == cpu_mid.plays and Str.contains(early_next.notice, "Next opens")
}
expect {
    cpu_done = { ..x_wins, mode: "cpu" }
    next_round = update(cpu_done, 1, "next")
    next_round.round == 2 and next_round.mode == "cpu" and next_round.wins_x == 1
    and Str.contains(view(next_round), "CPU depth 5")
    and Str.contains(view(cpu_done), "Buttons: [Next] [Reset] [Help]")
}
expect update(play("3"), 1, "cpu").mode == "duo" and Str.contains(update(play("3"), 1, "cpu").notice, "can only change")
expect update(play("3"), 1, "v").mode == "duo" and update(play("3"), 1, "v").plays == 1

# Legacy snapshots restore byte-compatibly (with and without the mode
# suffix); the new suffix round-trips hint/notice and two-digit
# round/wins, and tampered suffixes restore a new game.
expect restore("O00060505050007000505040005013d100") == capture
expect restore("O00060505050007000505040005013") == capture
expect restore(snapshot(hinted)) == hinted
expect {
    refused = update(init(0), 1, "foo")
    restore(snapshot(refused)) == refused
}
expect {
    fresh_cpu = init(0)
    veteran = { ..fresh_cpu, round: 12, wins_x: 6, wins_o: 5 }
    restore(snapshot(veteran)) == veteran
}
expect restore("O00060505050007000505040005013d100h000010001") == init(0)
expect restore("O00060505050007000505040005013d100h116010000") == init(0)
expect {
    cpu_to_move = restore("O00060505050007000505040005013c100h000010000")
    cpu_to_move.mode == "cpu" and cpu_to_move.turn == "X" and cpu_to_move.plays >= 4 and cpu_to_move.winner == ""
}

# Solo CPU played to completion both ways: a winning line banks 35-13
# and grades S; a losing line is swept 7-41 and grades D. Next then
# escalates to round 2 with the series win kept; Reset replays round 1.
expect {
    won = List.fold(Str.to_utf8("36232121"), init(0), |m, b| update(m, 1, RocText.text_of([b])))
    won.winner == "X" and won.pits == [0, 0, 0, 0, 0, 0, 35, 0, 0, 0, 0, 0, 0, 13]
    and won.plays == 15 and won.wins_x == 1 and Str.contains(view(won), "GRADE: S")
    and update(won, 1, "next").round == 2 and update(won, 1, "next").wins_x == 1
    and update(won, 1, "reset").round == 1 and update(won, 1, "reset").mode == "cpu"
}
expect {
    lost = List.fold(Str.to_utf8("5343536456"), init(0), |m, b| update(m, 1, RocText.text_of([b])))
    lost.winner == "O" and lost.pits == [0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 41]
    and lost.plays == 24 and lost.wins_o == 1 and Str.contains(view(lost), "GRADE: D")
    and update(lost, 1, "[Next]").round == 2 and update(lost, 1, "[Next]").wins_o == 1
    and Str.contains(view(update(lost, 1, "[Next]")), "CPU depth 4 (eased after a CPU win)")
    and update(lost, 1, "reset").round == 1 and update(lost, 1, "reset").wins_o == 0 and update(lost, 1, "reset").resets == 1
}

# Seed variation: three symmetric layouts, seed 0 classic, preserved
# across Reset/Next and through snapshots; the CPU is deterministic
# over the visible board (perfect information, nothing to peek at).
expect init(1).pits == [3, 4, 5, 3, 4, 5, 0, 3, 4, 5, 3, 4, 5, 0] and init(2).pits == [5, 4, 3, 5, 4, 3, 0, 5, 4, 3, 5, 4, 3, 0] and init(3) == init(0)
expect update(init(1), 1, "reset").pits == init(1).pits and update(init(1), 1, "reset").variant == 1 and restore(snapshot(init(1))) == init(1) and restore(snapshot(init(2))) == init(2)
expect update({ ..x_wins, variant: 1 }, 1, "next").pits == init(1).pits and update({ ..x_wins, variant: 1 }, 1, "next").variant == 1
expect update(init(1), 1, "3") == update(init(1), 1, "3") and Str.contains(records(init(1)), "\"variant\":1")

# Junk is a loud ERROR and changes nothing but the notice - including
# "undo" (there is no undo to farm) and an early Next.
expect List.all(["undo", "foo", "hint please", "pit 9", "next", "duo now"], |cmd| {
    refused = update(capture, 1, cmd)
    refused.pits == capture.pits and refused.plays == capture.plays and refused.turn == capture.turn
    and refused.winner == capture.winner and refused.hints_used == capture.hints_used and refused.resets == capture.resets
    and Str.contains(refused.notice, "ERROR:")
})

# Reset cap and debt: three resets per round, then [Reset] leaves the
# Buttons row and a typed reset is an ERROR; Next replenishes resets,
# and resets spent lower the final grade.
expect {
    spent = List.fold(["reset", "reset", "reset"], capture, |m, cmd| update(m, 1, cmd))
    refused = update(spent, 1, "reset")
    spent.resets == 3 and spent.pits == start_pits and spent.mode == "duo"
    and refused.resets == 3 and refused.pits == spent.pits and Str.contains(refused.notice, "ERROR: reset limit")
    and Str.contains(view(spent), "[Reset]") == Bool.False
    and restore(snapshot(refused)) == refused
}
expect {
    exhausted = { ..x_wins, resets: 3 }
    Str.contains(view(exhausted), "Buttons: [Next] [Help]")
    and update(exhausted, 1, "reset").wins_x == 1 and Str.contains(update(exhausted, 1, "reset").notice, "ERROR:")
    and update(exhausted, 1, "next").resets == 0 and update(exhausted, 1, "next").round == 2
}
expect Str.contains(view({ ..x_wins, resets: 2 }), "GRADE: C (winner X, margin 4, hints 0/3, resets 2/3)")
expect Str.contains(view({ ..o_wins, resets: 1 }), "GRADE: A (winner O, margin 22, hints 0/3, resets 1/3)")

# Buttons stay verbatim and state-aware when hint and reset are spent:
# only the mover's non-empty pits and Help remain, and both work.
expect {
    spent = { ..capture, hints_used: 3, resets: 3 }
    Str.contains(view(spent), "Buttons: [Pit 2] [Pit 3] [Pit 4] [Pit 6] [Help]")
    and update(spent, 1, "[Pit 2]").plays == 4 and Str.contains(update(spent, 1, "[Help]").notice, "Help:")
}

# The hint is a shallow nudge (pit 3, the extra turn), not the deeper
# oracle line, and its debt shows in SCORE/GRADE.
expect Str.contains(view(hinted), "Hint: sow Pit 3 for X - earns an extra turn") and Str.contains(view(hinted), "SCORE: X 0 - O 0 (25+ wins; series wins 0-0, hints 1/3, resets 0/3)")

# Easing survives a snapshot; tampered r-suffixes (resets/variant/ease
# out of range, notice cross-check, plays past the bound, series wins
# past the round) restore a new game, legacy forms above still restore.
expect {
    lost = List.fold(Str.to_utf8("5343536456"), init(0), |m, b| update(m, 1, RocText.text_of([b])))
    eased = update(lost, 1, "next")
    eased.ease == 1 and eased.resets == 0 and restore(snapshot(eased)) == eased
}
expect restore("O00060505050007000505040005013d100h000010000r90000") == init(0)
expect restore("O00060505050007000505040005013d100h000010000r09000") == init(0)
expect restore("O00060505050007000505040005013d100h000010000r00100") == init(0)
expect restore("O00060505050007000505040005013d100h000010000r00001") == init(0)
expect restore("O000605050500070005050400050110000d100h000010000r00000") == init(0)
expect {
    fresh_cpu = init(0)
    restore(snapshot({ ..fresh_cpu, round: 2, wins_x: 2, wins_o: 1 })) == init(0)
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
