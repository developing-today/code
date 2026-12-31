import primitives.Primitives
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import primitives.OptionalCap

## Reactive Excel-but-Python spreadsheet engine in pure Roc.
##
## Features:
## - Cell grid (`A1`..`Z99`) with formula dependency graph and Kahn topological DAG
##   evaluation in deterministic sorted order.
## - Fixed-point scaled integer arithmetic (`1_000_000` scale = 6 decimal places)
##   for 100% deterministic wasm32 & x64musl evaluation.
## - Python-expression formulas: numbers, strings, cell refs (`A1`), ranges (`A1:A5`),
##   arithmetic (`+`, `-`, `*`, `/`, `%`, unary `-`, parentheses), and functions
##   (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `ROUND`, `ABS`, `LEN`, `UPPER`, `LOWER`).
## - Direct and indirect cycle detection (`#CYCLE!`), isolated cell error handling
##   (`#ERR: ZeroDivisionError`, `#ERR: SyntaxError`), and ambient Python sandbox
##   refusal (`#ERR: sandbox_forbidden`).
## - Semantic UI JSON v1 (`Ui.render_json`), `RocJson.encode` records, total
##   `snapshot`/`restore`, and escape-free `roc-stdio` line protocol.
## - Arcade challenge mode (`PLAY`): a 7-round escalating formula-puzzle
##   campaign over the sheet's own functions (tries/lives, score +
##   streak, one paid hint per round whose capped debt survives
##   RESTART/QUIT/PLAY AGAIN/restore, per-attempt question numbers,
##   tier rises on a win and eases on a loss, GOAL/DANGER/SCORE/GRADE
##   lines, state-aware `Buttons:` row whose labels work typed
##   verbatim, junk -> ERROR zero-change). The sheet is frozen and
##   preserved during a campaign so it cannot be a formula oracle.
##   All-zero challenge state is omitted from snapshots/records, so
##   legacy/debt-free snapshots restore byte-identically.

CellVal : [Num(I64), Text(Str), Cycle, ErrVal(Str), Empty]

CellEntry : {
    id : Str,
    expr : Str,
    val : CellVal,
    deps : List(Str),
}

# Arcade challenge state. `phase`: 0 = off, 1 = playing a round,
# 2 = round solved (NEXT advances), 3 = campaign won, 4 = campaign lost,
# 5 = round failed (RETRY/NEXT retries the same round with fresh tries).
# `debt` is unpaid hint cost repaid from the next award; `hint_round`
# is the round whose one hint is used (0 = none this round). Phase 0
# may still carry `debt`/`attempt`/`tier` between campaigns: hint debt
# survives RESTART/QUIT/PLAY AGAIN/restore (capped), `attempt` deals
# fresh question numbers on every replay, and `tier` rises on a win
# and eases on a loss. All-zero phase 0 is omitted from snapshots.
Challenge : {
    phase : U64,
    round_no : U64,
    tries : U64,
    lives : U64,
    score : U64,
    streak : U64,
    hints : U64,
    solved : U64,
    debt : U64,
    hint_round : U64,
    attempt : U64,
    tier : U64,
}

Model : {
    cells : List(CellEntry),
    eval_order : List(Str),
    steps : U64,
    last_reply : Str,
    stdio_lines : List(Str),
    challenge : Challenge,
}

Token : [
    TNum(I64),
    TStr(Str),
    TIdent(Str),
    TPlus,
    TMinus,
    TStar,
    TSlash,
    TPercent,
    TLParen,
    TRParen,
    TComma,
    TColon,
    TInvalid,
]

ArgVal : [ASingle(CellVal), ARange(List(CellVal))]

ParseOutcome : Try({ val : CellVal, next : U64 }, [ParseErr(Str)])

App := {}.{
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
        view: stdio_view,
    }
}

fp_scale : I64
fp_scale = 1_000_000

init : U64 -> Model
init = |_seed| {
    seeded = [
        { id: "A1", expr: "10" },
        { id: "A2", expr: "20" },
        { id: "A3", expr: "30" },
        { id: "B1", expr: "=sum(A1:A3)" },
        { id: "B2", expr: "=round(B1 * 1.5, 2)" },
    ]
    evaled = evaluate_sheet(seeded)
    reply = "READY sheets cells=5 B1=${val_to_str(lookup_val(evaled.cells, "B1"))} B2=${val_to_str(lookup_val(evaled.cells, "B2"))}"
    {
        cells: evaled.cells,
        eval_order: evaled.order,
        steps: 0,
        last_reply: reply,
        stdio_lines: [reply],
        challenge: challenge_off,
    }
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- Command Dispatch (WASM + stdio) ---------------------------------------
#
# One command language for every surface: the declared `Buttons:` row in
# the view, the host text box, the Quake terminal, stdio lines, and JSON
# events all land here. Verbs are case-insensitive and aliases are
# canonicalised (START/CHALLENGE -> PLAY, GUESS/SUBMIT -> ANSWER,
# CLUE -> HINT, CONTINUE -> NEXT, RESET -> RESTART, EXIT/LEAVE -> QUIT,
# SCORE/PROGRESS -> STATUS, DELETE/REMOVE -> UNSET, SHOW -> GET,
# PUT -> SET), so every button label typed verbatim works and every
# refusal answers with a notice plus the state-aware Buttons row --
# nothing is silently swallowed.

reply_lines : Model, List(Str) -> Model
reply_lines = |model, lines| {
    ..model,
    steps: model.steps + 1,
    last_reply: Str.join_with(lines, " | "),
    stdio_lines: lines,
}

# Refusals are zero-change: cells/challenge/steps untouched, only the
# reply surface shows the ERROR plus the state-aware Buttons row.
notice : Model, Str -> Model
notice = |model, msg| {
    lines = [msg, challenge_buttons(model.challenge)]
    { ..model, last_reply: Str.join_with(lines, " | "), stdio_lines: lines }
}

unknown_notice : Model -> Model
unknown_notice = |model|
    notice(model, "ERROR: unknown_command. Type HELP for commands, PLAY for the challenge, or SET <CELL> <EXPR> for the sheet. Nothing changed.")

extra_args_notice : Model, Str -> Model
extra_args_notice = |model, verb|
    notice(model, "ERROR: ${verb} takes no arguments. Type ${verb} on its own. Nothing changed.")

canonical_verb : Str -> Str
canonical_verb = |verb| {
    if verb == "CHALLENGE" or verb == "START" or verb == "BEGIN" {
        "PLAY"
    } else if verb == "GUESS" or verb == "SUBMIT" {
        "ANSWER"
    } else if verb == "CLUE" {
        "HINT"
    } else if verb == "CONTINUE" or verb == "NEXT ROUND" {
        "NEXT"
    } else if verb == "RETRY ROUND" {
        "RETRY"
    } else if verb == "RESET" {
        "RESTART"
    } else if verb == "EXIT" or verb == "LEAVE" {
        "QUIT"
    } else if verb == "COMMANDS" or verb == "?" {
        "HELP"
    } else if verb == "SCORE" or verb == "PROGRESS" {
        "STATUS"
    } else if verb == "DELETE" or verb == "REMOVE" {
        "UNSET"
    } else if verb == "SHOW" {
        "GET"
    } else if verb == "PUT" {
        "SET"
    } else {
        verb
    }
}

# JSON commands may arrive as "play_again", "Play-Again", or " play ";
# normalise to the same canonical form a typed button label produces.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    mapped = RocText.text_of(List.map(Str.to_utf8(raw), |b| if b == 45 or b == 95 { 32.U8 } else { upper_byte(b) }))
    cleaned = trim_spaces_str(mapped)
    split1 = split_first_word(cleaned)
    if split1.rest == "" {
        split1.first
    } else {
        split2 = split_first_word(split1.rest)
        if split2.rest == "" {
            "${split1.first} ${split2.first}"
        } else {
            cleaned
        }
    }
}

is_no_arg_verb : Str -> Bool
is_no_arg_verb = |verb|
    List.any(["PLAY", "PLAY AGAIN", "HINT", "NEXT", "RETRY", "RESTART", "STATUS", "HELP", "QUIT", "LIST", "EVAL", "CLEAR"], |v| v == verb)

# While a round is live (or waiting on NEXT/RETRY) the sheet is frozen:
# it cannot be used as a formula oracle for the current or next round,
# and the player's setup is preserved untouched until QUIT / win / lose.
sheet_frozen : Model -> Bool
sheet_frozen = |model|
    model.challenge.phase == 1 or model.challenge.phase == 2 or model.challenge.phase == 5

frozen_notice : Model -> Model
frozen_notice = |model|
    notice(model, "ERROR: sheet_frozen during the challenge -- your spreadsheet setup is preserved and cannot be used as a formula oracle. ANSWER, HINT, STATUS, RESTART, or QUIT (exit challenge to edit the sheet). Nothing changed.")

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        notice(model, "ERROR: empty_command. Type HELP for commands or PLAY for the challenge. Nothing changed.")
    } else if Str.starts_with(clean, "{") {
        match RocJson.decode(clean) {
            Ok(doc) => apply_json_event(model, doc)
            Err(_) => apply_line_cmd(model, clean)
        }
    } else {
        apply_line_cmd(model, clean)
    }
}

apply_json_event : Model, RocJson -> Model
apply_json_event = |model, doc| {
    cmd0 = RocJson.get_string_or(doc, "cmd", "")
    cmd1 = if cmd0 != "" { cmd0 } else { RocJson.get_string_or(doc, "action", "") }
    cmd_raw = if cmd1 != "" { cmd1 } else { RocJson.get_string_or(doc, "command", "") }
    cmd = canonical_verb(normalize_cmd(cmd_raw))
    if cmd == "SET" {
        apply_set(model, RocJson.get_string_or(doc, "cell", ""), json_text_or_number(doc, "expr"))
    } else if cmd == "UNSET" {
        apply_unset(model, RocJson.get_string_or(doc, "cell", ""))
    } else if cmd == "GET" {
        apply_get(model, RocJson.get_string_or(doc, "cell", ""))
    } else if cmd == "CLEAR" {
        apply_clear(model)
    } else if cmd == "EVAL" {
        apply_eval(model)
    } else if cmd == "LIST" {
        apply_list(model)
    } else if cmd == "PLAY" {
        challenge_play(model)
    } else if cmd == "PLAY AGAIN" {
        challenge_play_again(model)
    } else if cmd == "ANSWER" {
        challenge_answer(model, json_answer_text(doc))
    } else if cmd == "HINT" {
        challenge_hint(model)
    } else if cmd == "NEXT" {
        challenge_next(model)
    } else if cmd == "RETRY" {
        challenge_retry(model)
    } else if cmd == "RESTART" {
        challenge_restart(model)
    } else if cmd == "STATUS" {
        challenge_status(model)
    } else if cmd == "HELP" {
        apply_help(model)
    } else if cmd == "QUIT" {
        quit_or_bye(model)
    } else if cmd == "" {
        match RocJson.get(doc, "cells") {
            Ok(cells_val) => match RocJson.as_object(cells_val) {
                Ok(fields) => apply_bulk_cells(model, fields)
                Err(_) => notice(model, "ERROR: cells must be an object like {\"cells\":{\"A1\":\"10\"}}. Nothing changed.")
            }
            Err(_) => notice(model, "ERROR: missing_command. Send {\"cmd\":\"PLAY\"}, {\"cmd\":\"SET\",\"cell\":\"A1\",\"expr\":\"10\"}, or {\"cells\":{...}}. Nothing changed.")
        }
    } else {
        unknown_notice(model)
    }
}

apply_bulk_cells : Model, List({ key : Str, value : RocJson }) -> Model
apply_bulk_cells = |model, fields| {
    if sheet_frozen(model) {
        frozen_notice(model)
    } else {
        invalid = List.fold(fields, 0, |acc, f| {
            expr_ok = match f.value {
                String(_) => Bool.True
                Number(_) => Bool.True
                _ => Bool.False
            }
            if normalize_cell_id(f.key) == "" or !expr_ok { acc + 1 } else { acc }
        })
        if invalid > 0 {
            noun = if invalid == 1 { "entry" } else { "entries" }
            notice(model, "ERROR: invalid_cell in bulk cells (${U64.to_str(invalid)} bad ${noun}; cells are A1..Z99 with text/number values). Nothing changed.")
        } else {
            raw_pairs = List.fold(fields, [], |acc, f| {
                expr_s = match f.value {
                    String(s) => s
                    Number(n) => n
                    _ => ""
                }
                upsert_raw_pair(acc, normalize_cell_id(f.key), expr_s)
            })
            evaled = evaluate_sheet(raw_pairs)
            reply = "EVAL_OK count=${U64.to_str(List.len(evaled.cells))}"
            {
                cells: evaled.cells,
                eval_order: evaled.order,
                steps: model.steps + 1,
                challenge: model.challenge,
                last_reply: reply,
                stdio_lines: [reply],
            }
        }
    }
}

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, line| {
    split0 = split_first_word(line)
    verb0 = canonical_verb(upper_ascii(split0.first))
    split1 = split_first_word(split0.rest)
    second = upper_ascii(split1.first)
    # Multi-word button labels typed verbatim: "Play Again", "Next Round".
    phrase = if verb0 == "PLAY" and second == "AGAIN" and split1.rest == "" {
        "PLAY AGAIN"
    } else if verb0 == "NEXT" and second == "ROUND" and split1.rest == "" {
        "NEXT"
    } else if verb0 == "RETRY" and second == "ROUND" and split1.rest == "" {
        "RETRY"
    } else {
        verb0
    }
    consumed = phrase != verb0 or (second == "ROUND" and split1.rest == "" and (verb0 == "NEXT" or verb0 == "RETRY"))
    rest = if consumed { "" } else { split0.rest }
    if is_no_arg_verb(phrase) and rest != "" {
        extra_args_notice(model, phrase)
    } else {
        match phrase {
            "" => notice(model, "ERROR: empty_command. Type HELP for commands or PLAY for the challenge. Nothing changed.")
            "SET" => {
                arg = split_first_word(rest)
                apply_set(model, arg.first, arg.rest)
            }
            "UNSET" => {
                arg = split_first_word(rest)
                if arg.rest != "" {
                    extra_args_notice(model, "UNSET <CELL>")
                } else {
                    apply_unset(model, arg.first)
                }
            }
            "GET" => {
                arg = split_first_word(rest)
                if arg.rest != "" {
                    extra_args_notice(model, "GET <CELL>")
                } else {
                    apply_get(model, arg.first)
                }
            }
            "CLEAR" => apply_clear(model)
            "LIST" => apply_list(model)
            "EVAL" => apply_eval(model)
            "PLAY" => challenge_play(model)
            "PLAY AGAIN" => challenge_play_again(model)
            "ANSWER" => challenge_answer(model, rest)
            "HINT" => challenge_hint(model)
            "NEXT" => challenge_next(model)
            "RETRY" => challenge_retry(model)
            "RESTART" => challenge_restart(model)
            "STATUS" => challenge_status(model)
            "QUIT" => quit_or_bye(model)
            "HELP" => apply_help(model)
            _ => {
                if is_bare_answer(line) {
                    challenge_answer(model, line)
                } else {
                    unknown_notice(model)
                }
            }
        }
    }
}

quit_or_bye : Model -> Model
quit_or_bye = |model| {
    if model.challenge.phase != 0 {
        challenge_quit(model)
    } else {
        { ..model, steps: model.steps + 1, last_reply: "BYE", stdio_lines: ["BYE"] }
    }
}

apply_help : Model -> Model
apply_help = |model| {
    lines = if model.challenge.phase == 0 {
        [
            "COMMANDS: SET <CELL> <EXPR> | UNSET <CELL> | GET <CELL> | LIST | EVAL | CLEAR | PLAY | HELP | QUIT",
            challenge_goal,
            "PLAY starts the challenge (your sheet is frozen and preserved during it); aliases START, GUESS, CLUE, CONTINUE, RESET, EXIT, SCORE all work, any case.",
            challenge_buttons(model.challenge),
        ]
    } else {
        [
            "CHALLENGE COMMANDS: ANSWER <number> (or just type the number) | HINT (30 points, one per round) | NEXT / RETRY | STATUS | RESTART | QUIT (exit challenge)",
            challenge_goal,
            "Sheet is frozen during the challenge so it cannot be a formula oracle; GET/LIST still show your preserved setup. Aliases GUESS, CLUE, CONTINUE, RESET, EXIT, SCORE all work, any case.",
            challenge_buttons(model.challenge),
        ]
    }
    reply_lines(model, lines)
}

apply_set : Model, Str, Str -> Model
apply_set = |model, raw_cell, expr| {
    cell_id = normalize_cell_id(raw_cell)
    if sheet_frozen(model) {
        frozen_notice(model)
    } else if cell_id == "" {
        notice(model, "ERROR: invalid_cell \"${raw_cell}\" (cells are A1..Z99, e.g. SET B2 =SUM(A1:A3)). Nothing changed.")
    } else if trim_spaces_str(expr) == "" {
        notice(model, "ERROR: SET ${cell_id} needs a value or formula (e.g. SET ${cell_id} 10 or SET ${cell_id} =SUM(A1:A3)); UNSET ${cell_id} removes it. Nothing changed.")
    } else {
        existing = List.map(model.cells, |c| { id: c.id, expr: c.expr })
        updated_raw = upsert_raw_pair(existing, cell_id, expr)
        evaled = evaluate_sheet(updated_raw)
        val_str = val_to_str(lookup_val(evaled.cells, cell_id))
        reply = "SET_OK ${cell_id}=${val_str}"
        {
            cells: evaled.cells,
            eval_order: evaled.order,
            steps: model.steps + 1,
            challenge: model.challenge,
            last_reply: reply,
            stdio_lines: [reply],
        }
    }
}

apply_unset : Model, Str -> Model
apply_unset = |model, raw_cell| {
    cell_id = normalize_cell_id(raw_cell)
    if sheet_frozen(model) {
        frozen_notice(model)
    } else if cell_id == "" {
        notice(model, "ERROR: invalid_cell \"${raw_cell}\" (cells are A1..Z99, e.g. UNSET A1). Nothing changed.")
    } else {
        saved = List.keep_if(model.cells, |c| c.id != cell_id)
        if List.len(saved) == List.len(model.cells) {
            msg = "UNSET_OK ${cell_id} (already empty)"
            { ..model, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
        } else {
            evaled = evaluate_sheet(List.map(saved, |c| { id: c.id, expr: c.expr }))
            msg = "UNSET_OK ${cell_id}"
            {
                cells: evaled.cells,
                eval_order: evaled.order,
                steps: model.steps + 1,
                challenge: model.challenge,
                last_reply: msg,
                stdio_lines: [msg],
            }
        }
    }
}

apply_get : Model, Str -> Model
apply_get = |model, raw_cell| {
    cell_id = normalize_cell_id(raw_cell)
    if cell_id == "" {
        notice(model, "ERROR: invalid_cell \"${raw_cell}\" (cells are A1..Z99, e.g. GET B1). Nothing changed.")
    } else {
        val_str = val_to_str(lookup_val(model.cells, cell_id))
        reply = if val_str == "" { "VAL ${cell_id}= (empty)" } else { "VAL ${cell_id}=${val_str}" }
        { ..model, steps: model.steps + 1, last_reply: reply, stdio_lines: [reply] }
    }
}

apply_clear : Model -> Model
apply_clear = |model| {
    if sheet_frozen(model) {
        frozen_notice(model)
    } else {
        reply = "CLEARED cells=${U64.to_str(List.len(model.cells))}"
        {
            cells: [],
            eval_order: [],
            steps: model.steps + 1,
            challenge: model.challenge,
            last_reply: reply,
            stdio_lines: [reply],
        }
    }
}

apply_list : Model -> Model
apply_list = |model| {
    if List.is_empty(model.cells) {
        reply_lines(model, ["EMPTY (no cells -- SET A1 10 to add one)", challenge_buttons(model.challenge)])
    } else {
        lines = List.map(model.cells, |c| "${c.id}=${val_to_str(c.val)} (${c.expr})")
        summary = Str.join_with(List.map(model.cells, |c| "${c.id}=${val_to_str(c.val)}"), " ")
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            challenge: model.challenge,
            last_reply: "LIST ${summary}",
            stdio_lines: lines,
        }
    }
}

apply_eval : Model -> Model
apply_eval = |model| {
    raw_pairs = List.map(model.cells, |c| { id: c.id, expr: c.expr })
    evaled = evaluate_sheet(raw_pairs)
    order_s = Str.join_with(evaled.order, ",")
    reply = "EVAL_OK count=${U64.to_str(List.len(evaled.cells))} order=${order_s}"
    {
        cells: evaled.cells,
        eval_order: evaled.order,
        steps: model.steps + 1,
        challenge: model.challenge,
        last_reply: reply,
        stdio_lines: [reply],
    }
}

# --- Arcade Challenge Mode -------------------------------------------------
#
# A 7-round escalating formula-puzzle campaign over the sheet's own domain:
# each round shows a mini sheet and a formula, and the player answers with
# the exact value the formula would display. 3 tries per round, 3 lives
# (failing a round costs a life and RETRY/NEXT retries it), score + streak,
# one paid HINT per round, win/lose banners with a grade either way.
# The view and every challenge reply declare a state-aware `Buttons:` row
# whose labels work typed verbatim in the text box / Quake terminal.
# The spreadsheet is frozen (setup preserved, no formula oracle) while a
# round is live; QUIT exits the challenge instead of the app. While the
# challenge is off, records and snapshots omit it entirely, so legacy
# snapshots restore with the challenge off and stay byte-identical.

challenge_goal : Str
challenge_goal = "GOAL: solve all 7 formula rounds before you lose 3 lives -- exact value wins the round, HINT costs 30 points (one per round, debt survives RESTART/QUIT), a win raises the tier, a loss eases it."

# State-aware: only buttons that do something right now are declared.
challenge_buttons : Challenge -> Str
challenge_buttons = |ch| {
    if ch.phase == 1 {
        if ch.hint_round == ch.round_no {
            "Buttons: [Answer] [Status] [Help] [Restart] [Quit]"
        } else {
            "Buttons: [Answer] [Hint] [Status] [Help] [Restart] [Quit]"
        }
    } else if ch.phase == 2 {
        "Buttons: [Next] [Status] [Help] [Restart] [Quit]"
    } else if ch.phase == 5 {
        "Buttons: [Retry] [Status] [Help] [Restart] [Quit]"
    } else if ch.phase == 3 or ch.phase == 4 {
        "Buttons: [Play Again] [Restart] [Status] [Help] [Quit]"
    } else {
        "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]"
    }
}

challenge_off : Challenge
challenge_off = { phase: 0, round_no: 0, tries: 0, lives: 0, score: 0, streak: 0, hints: 0, solved: 0, debt: 0, hint_round: 0, attempt: 0, tier: 0 }

challenge_total_rounds : U64
challenge_total_rounds = 7

challenge_hint_cost : U64
challenge_hint_cost = 30

challenge_theme : U64 -> Str
challenge_theme = |round_no| match round_no {
    1 => "SUM basics"
    2 => "MIN/MAX with precedence"
    3 => "ROUND with decimals"
    4 => "sparse ranges (blanks)"
    5 => "text LEN and ABS"
    6 => "composite average and spread"
    _ => "multi-cell dependency chain"
}

# Round values deliberately differ from the seeded sheet (A1=10, A2=20,
# A3=30, B1=60) so the grid on screen never shows a live answer.
# Numbers are dealt per attempt (and scaled by tier), so quit/restart/
# replay never deals the identical campaign twice; attempt 0 tier 0
# is the original campaign byte-for-byte.
challenge_variant : Challenge -> U64
challenge_variant = |ch| (ch.attempt % 4) + ch.tier

challenge_word : U64 -> Str
challenge_word = |v| match v % 4 {
    1 => "formula"
    2 => "grid"
    3 => "cells"
    _ => "sheets"
}

challenge_question : Challenge -> Str
challenge_question = |ch| {
    v = challenge_variant(ch)
    match ch.round_no {
        1 => "A1=${U64.to_str(12 + 3 * v)}, A2=${U64.to_str(25 + 2 * v)}, A3=${U64.to_str(31 + 4 * v)}. What value does =SUM(A1:A3) show?"
        2 => "A1=${U64.to_str(8 + v)}, A2=${U64.to_str(14 + 2 * v)}, A3=${U64.to_str(20 + 3 * v)}. What value does =MIN(A1:A3) + MAX(A1:A3) * 2 show? (Multiplication binds tighter than addition.)"
        3 => "A1=${format_fp(33_300_000 + v.to_i64_wrap() * 2_200_000)}. What value does =ROUND(A1 * 1.5, 2) show?"
        4 => "A1=${U64.to_str(2 + v)}, B1=${U64.to_str(3 + 2 * v)}, A3=${U64.to_str(8 + 3 * v)}, and every other cell in A1:B3 is blank. What value does =SUM(A1:B3) + COUNT(A1:B3) * 10 show?"
        5 => "A1 holds the text \"${challenge_word(v)}\". What value does =LEN(A1) * 7 + ABS(-${U64.to_str(5 + v)}) show?"
        6 => "A1=${U64.to_str(12 + 2 * v)}, A2=${U64.to_str(18 + 2 * v)}, A3=${U64.to_str(30 + 2 * v)}, A4=${U64.to_str(48 + 2 * v)}. What value does =SUM(A1:A4) / COUNT(A1:A4) + MAX(A1:A4) - MIN(A1:A4) show?"
        _ => "A1=${U64.to_str(3 + v)}, B1 is =A1 * A1, C1 is =B1 + A1, D1 is =C1 * B1 - A1. What value does D1 show?"
    }
}

# Method only -- a hint never states an intermediate result or the answer.
challenge_hint_text : U64 -> Str
challenge_hint_text = |round_no| match round_no {
    1 => "SUM adds every cell in the range, endpoints included."
    2 => "Work out the MAX term first (multiplication binds tighter), then add MIN."
    3 => "Multiplying by 1.5 means the value plus half of itself; ROUND to 2 decimals changes nothing here."
    4 => "SUM ignores blanks and COUNT counts only filled cells; count the filled cells in A1:B3 carefully."
    5 => "LEN counts letters in the text; ABS drops the minus sign."
    6 => "SUM/COUNT is the average; then add the spread between MAX and MIN."
    _ => "Follow the chain one cell at a time: B1 first, then C1, then D1 uses both."
}

# Exact answers in the sheet's fixed-point scale (fp_scale = 1_000_000),
# derived from the same dealt numbers the question shows.
challenge_answer_fp : Challenge -> I64
challenge_answer_fp = |ch| {
    v = challenge_variant(ch).to_i64_wrap()
    match ch.round_no {
        1 => (68 + 9 * v) * fp_scale
        2 => (48 + 7 * v) * fp_scale
        3 => 49_950_000 + v * 3_300_000
        4 => (43 + 6 * v) * fp_scale
        5 => (Str.count_utf8_bytes(challenge_word(challenge_variant(ch))).to_i64_wrap() * 7 + 5 + v) * fp_scale
        6 => (63 + 2 * v) * fp_scale
        _ => {
            a = 3 + v
            b = a * a
            c = b + a
            (c * b - a) * fp_scale
        }
    }
}

# Higher tiers pay more per round (and deal larger numbers above).
challenge_base_points : U64, U64 -> U64
challenge_base_points = |round_no, tier| 50 + 50 * round_no + 25 * tier

challenge_tries_for : U64 -> U64
challenge_tries_for = |tier| if tier >= 3 { 2 } else { 3 }

# Highest score honestly reachable after solving this many rounds
# (perfect tries + full streak, no hints). Bounds snapshot forgery.
challenge_max_score : U64, U64 -> U64
challenge_max_score = |solved, tier| tier * 25 * solved + (match solved {
    0 => 0
    1 => 150
    2 => 360
    3 => 630
    4 => 960
    5 => 1350
    6 => 1800
    _ => 2310
    })

challenge_grade : U64 -> Str
challenge_grade = |score| {
    if score >= 2100 {
        "S"
    } else if score >= 1800 {
        "A"
    } else if score >= 1400 {
        "B"
    } else if score >= 1000 {
        "C"
    } else {
        "D"
    }
}

# Outstanding hint debt caps the grade at B: hints are never free.
challenge_grade_capped : U64, U64 -> Str
challenge_grade_capped = |score, debt| {
    g = challenge_grade(score)
    if debt > 0 and (g == "S" or g == "A") { "B" } else { g }
}

challenge_score_line : Challenge -> Str
challenge_score_line = |ch|
    "SCORE: ${U64.to_str(ch.score)} (hint debt ${U64.to_str(ch.debt)}, streak ${U64.to_str(ch.streak)}, tier ${U64.to_str(ch.tier)}, attempt ${U64.to_str(ch.attempt)}) GRADE: ${challenge_grade_capped(ch.score, ch.debt)} (S>=2100 A>=1800 B>=1400 C>=1000, debt caps at B)"

challenge_danger_line : Challenge -> Str
challenge_danger_line = |ch| {
    if ch.phase == 1 and ch.tries == 1 {
        "DANGER: last try on this round -- a wrong answer costs a life!"
    } else if ch.phase != 0 and ch.phase != 3 and ch.lives == 1 {
        "DANGER: last life -- failing this round ends the campaign!"
    } else if ch.debt > 0 {
        "DANGER: hint debt of ${U64.to_str(ch.debt)} is repaid from your next award and survives RESTART/QUIT!"
    } else if ch.phase == 1 {
        "DANGER: wrong answers burn tries; 3 failed rounds lose the campaign."
    } else {
        "DANGER: none right now."
    }
}

challenge_status_line : Challenge -> Str
challenge_status_line = |ch| {
    danger_try = if ch.phase == 1 and ch.tries == 1 { " DANGER: last try!" } else { "" }
    danger_life = if ch.phase != 0 and ch.phase != 3 and ch.lives == 1 { " DANGER: last life!" } else { "" }
    danger_debt = if ch.debt > 0 { " DANGER: hint debt of ${U64.to_str(ch.debt)} is repaid from your next award!" } else { "" }
    hint_state = if ch.phase == 1 and ch.hint_round == ch.round_no { " hint=used" } else if ch.phase == 1 { " hint=available" } else { "" }
    "CHALLENGE round ${U64.to_str(ch.round_no)}/${U64.to_str(challenge_total_rounds)} (${challenge_theme(ch.round_no)}, base ${U64.to_str(challenge_base_points(ch.round_no, ch.tier))} points) score=${U64.to_str(ch.score)} debt=${U64.to_str(ch.debt)} lives=${U64.to_str(ch.lives)} tries=${U64.to_str(ch.tries)} streak=${U64.to_str(ch.streak)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)}${hint_state}${danger_try}${danger_life}${danger_debt}"
}

challenge_prompt_lines : Challenge -> List(Str)
challenge_prompt_lines = |ch| [
    challenge_status_line(ch),
    challenge_goal,
    challenge_score_line(ch),
    challenge_danger_line(ch),
    challenge_question(ch),
    "Answer with ANSWER <number> or just the number.",
    challenge_buttons(ch),
]

challenge_reply : Model, Challenge, List(Str) -> Model
challenge_reply = |model, ch, lines| {
    ..model,
    steps: model.steps + 1,
    last_reply: Str.join_with(lines, " | "),
    stdio_lines: lines,
    challenge: ch,
}

challenge_notice : Model, Str -> Model
challenge_notice = |model, msg| notice(model, msg)

# Hint debt cannot be laundered: abandoning a campaign (RESTART/QUIT
# mid-play) carries the larger of unpaid debt and hint cost already
# spent (score resets, so a paid hint would otherwise refund), capped
# at 90. Finishing (win/lose) carries only the unpaid remainder.
challenge_carry_debt : Challenge -> U64
challenge_carry_debt = |ch| {
    spent = (if ch.hints > 3 { 3 } else { ch.hints }) * challenge_hint_cost
    owed = if ch.debt > spent { ch.debt } else { spent }
    if ch.phase == 3 or ch.phase == 4 {
        if ch.debt > 90 { 90 } else { ch.debt }
    } else if owed > 90 {
        90
    } else {
        owed
    }
}

# Win escalates the next campaign's tier, loss eases it, abandoning
# keeps it -- quitting cannot dodge a harder tier or farm an easier one.
challenge_next_tier : Challenge -> U64
challenge_next_tier = |ch| {
    if ch.phase == 3 {
        if ch.tier >= 3 { 3 } else { ch.tier + 1 }
    } else if ch.phase == 4 {
        if ch.tier == 0 { 0 } else { ch.tier - 1 }
    } else {
        ch.tier
    }
}

challenge_next_attempt : U64 -> U64
challenge_next_attempt = |attempt| (attempt + 1) % 10000

# Fresh campaign inheriting carried debt/attempt/tier from `prev`.
# From phase 0, prev.attempt/tier already name the next campaign;
# from a finished/abandoned campaign they advance here.
challenge_fresh_from : Challenge -> Challenge
challenge_fresh_from = |prev| {
    if prev.phase == 0 {
        { phase: 1, round_no: 1, tries: challenge_tries_for(prev.tier), lives: 3, score: 0, streak: 0, hints: 0, solved: 0, debt: prev.debt, hint_round: 0, attempt: prev.attempt, tier: prev.tier }
    } else {
        tier = challenge_next_tier(prev)
        { phase: 1, round_no: 1, tries: challenge_tries_for(tier), lives: 3, score: 0, streak: 0, hints: 0, solved: 0, debt: challenge_carry_debt(prev), hint_round: 0, attempt: challenge_next_attempt(prev.attempt), tier: tier }
    }
}

challenge_start_with : Model, List(Str) -> Model
challenge_start_with = |model, intro| {
    ch = challenge_fresh_from(model.challenge)
    carry_note = if ch.debt > 0 {
        ["Hint debt of ${U64.to_str(ch.debt)} carried into this campaign -- repaid from your next award, grade capped at B while owed."]
    } else {
        []
    }
    lines = List.concat(List.concat(intro, carry_note), challenge_prompt_lines(ch))
    challenge_reply(model, ch, lines)
}

challenge_start : Model -> Model
challenge_start = |model|
    challenge_start_with(model, [
        "*** SHEETS CHALLENGE ***",
        "7 rounds of formula puzzles, each harder than the last. Your spreadsheet is frozen and preserved during the campaign; QUIT exits the challenge.",
    ])

# PLAY never silently wipes a live campaign: RESTART is the explicit,
# setup-preserving reset, and PLAY AGAIN is for after a win/lose.
challenge_play : Model -> Model
challenge_play = |model| {
    phase = model.challenge.phase
    if phase == 1 or phase == 2 or phase == 5 {
        reply_lines(model, [
            "CHALLENGE: already running (round ${U64.to_str(model.challenge.round_no)}/${U64.to_str(challenge_total_rounds)}, score=${U64.to_str(model.challenge.score)}). PLAY does not reset it -- RESTART resets the campaign (sheet setup preserved), QUIT exits it. Nothing changed.",
            challenge_status_line(model.challenge),
            challenge_buttons(model.challenge),
        ])
    } else {
        challenge_start(model)
    }
}

challenge_play_again : Model -> Model
challenge_play_again = |model| {
    phase = model.challenge.phase
    if phase == 1 or phase == 2 or phase == 5 {
        reply_lines(model, [
            "CHALLENGE: campaign still running. Finish it, RESTART it (sheet setup preserved), or QUIT it first. Nothing changed.",
            challenge_status_line(model.challenge),
            challenge_buttons(model.challenge),
        ])
    } else {
        challenge_start(model)
    }
}

challenge_restart : Model -> Model
challenge_restart = |model| {
    if model.challenge.phase == 0 {
        challenge_notice(model, "ERROR: no challenge running to restart. Type PLAY to start; your sheet and any carried hint debt are unchanged.")
    } else {
        challenge_start_with(model, [
            "*** SHEETS CHALLENGE RESTART ***",
            "Campaign reset to round 1; spreadsheet setup preserved (${U64.to_str(List.len(model.cells))} cells, frozen again during the campaign).",
        ])
    }
}

challenge_quit : Model -> Model
challenge_quit = |model| {
    ch = model.challenge
    carry = { ..challenge_off, debt: challenge_carry_debt(ch), attempt: challenge_next_attempt(ch.attempt), tier: challenge_next_tier(ch) }
    msg = "CHALLENGE QUIT score=${U64.to_str(ch.score)} debt=${U64.to_str(carry.debt)} carried (survives into the next campaign) solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)}. Back to the spreadsheet -- setup exactly as you left it."
    challenge_reply(model, carry, [msg, challenge_score_line(carry), challenge_buttons(carry)])
}

challenge_status : Model -> Model
challenge_status = |model| {
    ch = model.challenge
    if ch.phase == 0 {
        reply_lines(model, [
            "CHALLENGE: no challenge running. Type PLAY to start.",
            challenge_goal,
            challenge_score_line(ch),
            challenge_danger_line(ch),
            challenge_buttons(ch),
        ])
    } else if ch.phase == 1 {
        reply_lines(model, List.concat(["STATUS:"], challenge_prompt_lines(ch)))
    } else if ch.phase == 2 {
        reply_lines(model, [challenge_status_line(ch), challenge_goal, challenge_score_line(ch), challenge_danger_line(ch), "Round solved - type NEXT for a harder round.", challenge_buttons(ch)])
    } else if ch.phase == 5 {
        reply_lines(model, [challenge_status_line(ch), challenge_goal, challenge_score_line(ch), challenge_danger_line(ch), "Round failed - type RETRY (or NEXT) to retry it with fresh tries plus one mercy try.", challenge_buttons(ch)])
    } else if ch.phase == 3 {
        reply_lines(model, ["*** YOU WIN! *** CHALLENGE WIN score=${U64.to_str(ch.score)} grade=${challenge_grade_capped(ch.score, ch.debt)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)} hints=${U64.to_str(ch.hints)} debt=${U64.to_str(ch.debt)}", challenge_buttons(ch)])
    } else {
        reply_lines(model, ["*** GAME OVER *** CHALLENGE LOSE score=${U64.to_str(ch.score)} grade=${challenge_grade_capped(ch.score, ch.debt)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)} hints=${U64.to_str(ch.hints)} debt=${U64.to_str(ch.debt)}", challenge_buttons(ch)])
    }
}

# One hint per round, always costly: what score cannot pay becomes debt
# repaid from the next award, so a hint at score 0 is never free and
# repeat hints cannot be farmed.
challenge_hint : Model -> Model
challenge_hint = |model| {
    ch = model.challenge
    if ch.phase == 0 {
        challenge_notice(model, "CHALLENGE: no challenge running. Type PLAY to start.")
    } else if ch.phase != 1 {
        challenge_notice(model, "CHALLENGE: no live round to hint. Type NEXT, PLAY, or QUIT. No charge.")
    } else if ch.hint_round == ch.round_no {
        challenge_notice(model, "CHALLENGE: hint already used this round (one per round). No charge -- ANSWER a number, STATUS, or QUIT.")
    } else {
        paid = if ch.score >= challenge_hint_cost { challenge_hint_cost } else { ch.score }
        owed = challenge_hint_cost - paid
        ch2 = { ..ch, score: ch.score - paid, debt: ch.debt + owed, hints: ch.hints + 1, hint_round: ch.round_no }
        cost_line = if owed > 0 {
            "HINT (costs ${U64.to_str(challenge_hint_cost)} points: ${U64.to_str(paid)} from score, ${U64.to_str(owed)} added to hint debt): ${challenge_hint_text(ch.round_no)}"
        } else {
            "HINT (costs ${U64.to_str(challenge_hint_cost)} points): ${challenge_hint_text(ch.round_no)}"
        }
        lines = List.concat([cost_line], challenge_prompt_lines(ch2))
        challenge_reply(model, ch2, lines)
    }
}

challenge_next : Model -> Model
challenge_next = |model| {
    ch = model.challenge
    if ch.phase == 2 {
        ch2 = { ..ch, phase: 1, round_no: ch.round_no + 1, tries: challenge_tries_for(ch.tier), hint_round: 0 }
        lines = List.concat(
            ["Round ${U64.to_str(ch2.round_no)}/${U64.to_str(challenge_total_rounds)} - ${challenge_theme(ch2.round_no)}: harder, base ${U64.to_str(challenge_base_points(ch2.round_no, ch2.tier))} points."],
            challenge_prompt_lines(ch2),
        )
        challenge_reply(model, ch2, lines)
    } else if ch.phase == 5 {
        challenge_retry_round(model, ch)
    } else if ch.phase == 1 {
        challenge_notice(model, "CHALLENGE: finish this round first -- ANSWER a number, HINT, STATUS, RESTART, or QUIT. Nothing changed.")
    } else if ch.phase == 0 {
        challenge_notice(model, "CHALLENGE: no challenge running. Type PLAY to start.")
    } else {
        challenge_notice(model, "CHALLENGE: campaign over. Type PLAY AGAIN to play again or QUIT to exit.")
    }
}

challenge_retry : Model -> Model
challenge_retry = |model| {
    ch = model.challenge
    if ch.phase == 5 {
        challenge_retry_round(model, ch)
    } else if ch.phase == 0 {
        challenge_notice(model, "CHALLENGE: no challenge running to retry. Type PLAY to start.")
    } else if ch.phase == 1 {
        challenge_notice(model, "CHALLENGE: this round is still live -- ANSWER a number (tries left: ${U64.to_str(ch.tries)}), HINT, or QUIT. Nothing changed.")
    } else if ch.phase == 2 {
        challenge_notice(model, "CHALLENGE: round already solved -- type NEXT for the harder round, not RETRY. Nothing changed.")
    } else {
        challenge_notice(model, "CHALLENGE: campaign over. Type PLAY AGAIN to play again or QUIT to exit.")
    }
}

# Retrying keeps score, debt, and the used-hint mark for this round:
# failing on purpose buys neither points nor a second hint. Loss
# eases the retry with one mercy try (try bonus stays capped).
challenge_retry_round : Model, Challenge -> Model
challenge_retry_round = |model, ch| {
    mercy_tries = challenge_tries_for(ch.tier) + 1
    ch2 = { ..ch, phase: 1, tries: mercy_tries }
    lines = List.concat(
        ["Retrying round ${U64.to_str(ch.round_no)}/${U64.to_str(challenge_total_rounds)} (${challenge_theme(ch.round_no)}) with ${U64.to_str(mercy_tries)} tries (one mercy try -- loss eases the retry). Lives left: ${U64.to_str(ch.lives)}."],
        challenge_prompt_lines(ch2),
    )
    challenge_reply(model, ch2, lines)
}

# Accepts "68", "-5", "49.95", and a leading "=" (formula style).
# Length- and precision-capped so fixed-point parsing can neither
# overflow nor silently truncate extra decimals into a correct answer.
parse_challenge_answer : Str -> Try(I64, [BadNum])
parse_challenge_answer = |raw| {
    trimmed = trim_spaces_str(raw)
    body = if Str.starts_with(trimmed, "=") {
        trim_spaces_str(drop_prefix_bytes(trimmed, 1))
    } else {
        trimmed
    }
    bytes = Str.to_utf8(body)
    len = List.len(bytes)
    if len == 0 or len > 12 or !frac_digits_ok(bytes, 0, len, Bool.False, 0) {
        Err(BadNum)
    } else {
        parse_fp_bytes(bytes, 0, len)
    }
}

frac_digits_ok : List(U8), U64, U64, Bool, U64 -> Bool
frac_digits_ok = |bytes, idx, len, seen_dot, digits| {
    if idx >= len {
        digits <= 6
    } else if RocText.byte_at(bytes, idx) == 46 {
        if seen_dot { Bool.False } else { frac_digits_ok(bytes, idx + 1, len, Bool.True, digits) }
    } else if seen_dot and is_digit(RocText.byte_at(bytes, idx)) {
        frac_digits_ok(bytes, idx + 1, len, seen_dot, digits + 1)
    } else {
        frac_digits_ok(bytes, idx + 1, len, seen_dot, digits)
    }
}

is_bare_answer : Str -> Bool
is_bare_answer = |raw| match parse_challenge_answer(raw) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

challenge_answer : Model, Str -> Model
challenge_answer = |model, raw| {
    ch = model.challenge
    if ch.phase == 0 {
        challenge_notice(model, "CHALLENGE: no challenge running. Type PLAY to start, then ANSWER <number>. No try used.")
    } else if ch.phase == 2 {
        challenge_notice(model, "CHALLENGE: round already solved. Type NEXT for the harder round. No try used.")
    } else if ch.phase == 5 {
        challenge_notice(model, "CHALLENGE: round failed. Type RETRY to retry it with fresh tries plus one mercy try. No try used.")
    } else if ch.phase != 1 {
        challenge_notice(model, "CHALLENGE: campaign over. Type PLAY AGAIN to play again or QUIT to exit. No try used.")
    } else if trim_spaces_str(raw) == "" {
        reply_lines(model, List.concat(["ANSWER: type the exact value, e.g. ANSWER 42 -- or just type the number. No try used."], challenge_prompt_lines(ch)))
    } else {
        match parse_challenge_answer(raw) {
            Err(_) => challenge_notice(model, "CHALLENGE: answer must be one number with at most 6 decimals (e.g. ANSWER 12.5). No try used.")
            Ok(got) => {
                target = challenge_answer_fp(ch)
                if got == target {
                    challenge_correct(model, ch)
                } else {
                    challenge_wrong(model, ch, got, target)
                }
            }
        }
    }
}

challenge_correct : Model, Challenge -> Model
challenge_correct = |model, ch| {
    base = challenge_base_points(ch.round_no, ch.tier)
    try_bonus = if ch.tries > 3 { 50 } else if ch.tries > 1 { (ch.tries - 1) * 25 } else { 0 }
    streak_bonus = ch.streak * 10
    award = base + try_bonus + streak_bonus
    debt_paid = if ch.debt >= award { award } else { ch.debt }
    new_score = ch.score + (award - debt_paid)
    new_debt = ch.debt - debt_paid
    new_streak = ch.streak + 1
    new_solved = ch.solved + 1
    debt_note = if debt_paid > 0 { " Hint debt repaid: ${U64.to_str(debt_paid)}." } else { "" }
    correct_line = "CORRECT! +${U64.to_str(award)} points (base ${U64.to_str(base)} + try bonus ${U64.to_str(try_bonus)} + streak bonus ${U64.to_str(streak_bonus)}).${debt_note} Score: ${U64.to_str(new_score)}."
    if ch.round_no >= challenge_total_rounds {
        ch2 = { ..ch, phase: 3, score: new_score, debt: new_debt, streak: new_streak, solved: new_solved }
        lines = [
            correct_line,
            "*** YOU WIN! ***",
            "CHALLENGE WIN score=${U64.to_str(new_score)} grade=${challenge_grade_capped(new_score, new_debt)} lives=${U64.to_str(ch.lives)} hints=${U64.to_str(ch.hints)} debt=${U64.to_str(new_debt)} streak=${U64.to_str(new_streak)} solved=${U64.to_str(new_solved)}/${U64.to_str(challenge_total_rounds)}",
            challenge_score_line(ch2),
            "Win escalates: the next campaign plays at tier ${U64.to_str(challenge_next_tier(ch2))} with fresh numbers.",
            challenge_goal,
            "Type PLAY AGAIN to play again or QUIT to exit challenge mode (sheet setup preserved).",
            challenge_buttons(ch2),
        ]
        challenge_reply(model, ch2, lines)
    } else {
        ch2 = { ..ch, phase: 2, score: new_score, debt: new_debt, streak: new_streak, solved: new_solved }
        lines = [
            correct_line,
            challenge_status_line(ch2),
            "Type NEXT for round ${U64.to_str(ch.round_no + 1)}/${U64.to_str(challenge_total_rounds)} (${challenge_theme(ch.round_no + 1)}, base ${U64.to_str(challenge_base_points(ch.round_no + 1, ch.tier))} points -- harder).",
            challenge_buttons(ch2),
        ]
        challenge_reply(model, ch2, lines)
    }
}

challenge_wrong : Model, Challenge, I64, I64 -> Model
challenge_wrong = |model, ch, got, target| {
    direction = if got > target { "TOO HIGH" } else { "TOO LOW" }
    diff = if got > target { got - target } else { target - got }
    closeness = if diff <= target / 10 { " Close!" } else { " Not close." }
    tries_left = if ch.tries > 0 { ch.tries - 1 } else { 0 }
    if tries_left > 0 {
        ch2 = { ..ch, tries: tries_left, streak: 0 }
        danger = if tries_left == 1 { " DANGER: last try on this round!" } else { "" }
        lines = List.concat(
            ["WRONG - ${direction}.${closeness} Tries left: ${U64.to_str(tries_left)}.${danger}"],
            challenge_prompt_lines(ch2),
        )
        challenge_reply(model, ch2, lines)
    } else {
        lives_left = if ch.lives > 0 { ch.lives - 1 } else { 0 }
        if lives_left == 0 {
            ch2 = { ..ch, phase: 4, tries: 0, lives: 0, streak: 0 }
            lines = [
                "WRONG - ${direction}.${closeness} No tries left.",
                "*** GAME OVER ***",
                "CHALLENGE LOSE score=${U64.to_str(ch.score)} grade=${challenge_grade_capped(ch.score, ch.debt)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)} hints=${U64.to_str(ch.hints)} debt=${U64.to_str(ch.debt)}",
                challenge_score_line(ch2),
                "Loss eases: the next campaign plays at tier ${U64.to_str(challenge_next_tier(ch2))} with fresh numbers; unpaid hint debt carries over.",
                "The answer was ${format_fp(target)}.",
                "Type PLAY AGAIN to play again or QUIT to exit challenge mode (sheet setup preserved).",
                challenge_buttons(ch2),
            ]
            challenge_reply(model, ch2, lines)
        } else {
            ch2 = { ..ch, phase: 5, tries: 0, lives: lives_left, streak: 0 }
            danger = if lives_left == 1 { " DANGER: last life!" } else { "" }
            lines = [
                "WRONG - ${direction}.${closeness} No tries left - you lose a life. Lives left: ${U64.to_str(lives_left)}.${danger}",
                challenge_status_line(ch2),
                "Type RETRY to retry round ${U64.to_str(ch.round_no)}/${U64.to_str(challenge_total_rounds)} with fresh tries plus one mercy try (score and hint debt kept).",
                challenge_buttons(ch2),
            ]
            challenge_reply(model, ch2, lines)
        }
    }
}

challenge_view_text : Model -> Str
challenge_view_text = |model| {
    ch = model.challenge
    if ch.phase == 0 {
        "Formula Challenge: type PLAY for a 7-round escalating formula-puzzle campaign. ${challenge_goal} ${challenge_score_line(ch)} ${challenge_danger_line(ch)}"
    } else if ch.phase == 1 {
        "${challenge_status_line(ch)} ${challenge_goal} ${challenge_question(ch)} Answer with ANSWER <number> or just the number. Sheet frozen (setup preserved, no formula oracle)."
    } else if ch.phase == 2 {
        "${challenge_status_line(ch)} ${challenge_goal} Round solved - type NEXT for a harder round."
    } else if ch.phase == 5 {
        "${challenge_status_line(ch)} ${challenge_goal} Round failed - type RETRY to retry it."
    } else if ch.phase == 3 {
        "*** YOU WIN! *** CHALLENGE WIN score=${U64.to_str(ch.score)} grade=${challenge_grade_capped(ch.score, ch.debt)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)} ${challenge_score_line(ch)} - type PLAY AGAIN or QUIT to exit."
    } else {
        "*** GAME OVER *** CHALLENGE LOSE score=${U64.to_str(ch.score)} grade=${challenge_grade_capped(ch.score, ch.debt)} solved=${U64.to_str(ch.solved)}/${U64.to_str(challenge_total_rounds)} ${challenge_score_line(ch)} - type PLAY AGAIN or QUIT to exit."
    }
}

# Additive snapshot fields: debt/hint_round are omitted while zero, so
# snapshots from before they existed (and no-debt states) are unchanged.
challenge_json : Challenge -> RocJson
challenge_json = |ch| {
    base_fields = [
        { key: "phase", value: RocJson.Number(U64.to_str(ch.phase)) },
        { key: "round_no", value: RocJson.Number(U64.to_str(ch.round_no)) },
        { key: "tries", value: RocJson.Number(U64.to_str(ch.tries)) },
        { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
        { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
        { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
        { key: "hints", value: RocJson.Number(U64.to_str(ch.hints)) },
        { key: "solved", value: RocJson.Number(U64.to_str(ch.solved)) },
    ]
    with_debt = if ch.debt > 0 {
        List.append(base_fields, { key: "debt", value: RocJson.Number(U64.to_str(ch.debt)) })
    } else {
        base_fields
    }
    with_hint = if ch.hint_round > 0 {
        List.append(with_debt, { key: "hint_round", value: RocJson.Number(U64.to_str(ch.hint_round)) })
    } else {
        with_debt
    }
    with_attempt = if ch.attempt > 0 {
        List.append(with_hint, { key: "attempt", value: RocJson.Number(U64.to_str(ch.attempt)) })
    } else {
        with_hint
    }
    fields = if ch.tier > 0 {
        List.append(with_attempt, { key: "tier", value: RocJson.Number(U64.to_str(ch.tier)) })
    } else {
        with_attempt
    }
    RocJson.Object(fields)
}

# Serialised whenever anything must survive: a live/finished campaign,
# or phase-0 carried debt/attempt/tier. All-zero stays omitted, so
# legacy and debt-free snapshots are byte-identical.
challenge_present : Challenge -> Bool
challenge_present = |ch|
    ch.phase != 0 or ch.debt > 0 or ch.attempt > 0 or ch.tier > 0

# Legacy snapshots have no "challenge" key and restore with it off.
# Forged or inconsistent challenge state restores as phase 0 -- but
# any hint debt/hints it claims still carry (capped), so editing a
# snapshot cannot launder debt. Phase 0 with carried debt/attempt/
# tier is valid and round-trips; score is capped at what solved
# rounds could honestly have earned at that tier.
restore_challenge : RocJson -> { challenge : Challenge, valid : Bool }
restore_challenge = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => { challenge: challenge_off, valid: Bool.True }
    Ok(obj) => {
        phase = RocJson.get_number_u64_or(obj, "phase", 0)
        round_no = RocJson.get_number_u64_or(obj, "round_no", 0)
        tries = RocJson.get_number_u64_or(obj, "tries", 0)
        lives = RocJson.get_number_u64_or(obj, "lives", 0)
        score = RocJson.get_number_u64_or(obj, "score", 0)
        streak = RocJson.get_number_u64_or(obj, "streak", 0)
        hints = RocJson.get_number_u64_or(obj, "hints", 0)
        solved = RocJson.get_number_u64_or(obj, "solved", 0)
        debt = RocJson.get_number_u64_or(obj, "debt", 0)
        hint_round = RocJson.get_number_u64_or(obj, "hint_round", 0)
        attempt = RocJson.get_number_u64_or(obj, "attempt", 0)
        tier = RocJson.get_number_u64_or(obj, "tier", 0)
        carry_only = phase == 0 and round_no == 0 and tries == 0 and lives == 0
            and score == 0 and streak == 0 and hints == 0 and solved == 0
            and hint_round == 0 and debt <= 90
        expected_solved = if phase == 2 or phase == 3 {
            round_no
        } else if phase == 1 or phase == 4 or phase == 5 {
            if round_no > 0 { round_no - 1 } else { 99 }
        } else {
            99
        }
        max_tries = challenge_tries_for(tier) + (if lives < 3 { 1 } else { 0 })
        tries_ok = if phase == 1 or phase == 2 or phase == 3 {
            tries >= 1 and tries <= max_tries
        } else {
            tries == 0
        }
        lives_ok = if phase == 4 {
            lives == 0
        } else if phase == 5 {
            lives >= 1 and lives <= 2
        } else {
            lives >= 1 and lives <= 3
        }
        streak_ok = streak <= solved and (phase != 4 and phase != 5 or streak == 0) and (phase != 2 and phase != 3 or streak >= 1)
        debt_ok = if hints > challenge_total_rounds { Bool.False } else { debt <= hints * challenge_hint_cost }
        valid = attempt <= 9999 and tier <= 3 and (carry_only or (
            phase >= 1 and phase <= 5
            and round_no >= 1 and round_no <= challenge_total_rounds
            and solved == expected_solved
            and (phase != 3 or (round_no == challenge_total_rounds and solved == challenge_total_rounds))
            and tries_ok and lives_ok and streak_ok
            and score <= challenge_max_score(solved, tier)
            and hints <= round_no
            and debt_ok
            and (hint_round == 0 or hint_round == round_no)
            and (hint_round == 0 or hints >= 1)
        ))
        if valid {
            { valid: Bool.True, challenge: {
                phase: phase,
                round_no: round_no,
                tries: tries,
                lives: lives,
                score: score,
                streak: streak,
                hints: hints,
                solved: solved,
                debt: debt,
                hint_round: hint_round,
                attempt: attempt,
                tier: tier,
            } }
        } else {
            spent = (if hints > 3 { 3 } else { hints }) * challenge_hint_cost
            owed = if debt > spent { debt } else { spent }
            carry = if owed > 90 { 90 } else { owed }
            if carry > 0 {
                { valid: Bool.False, challenge: { ..challenge_off, debt: carry, attempt: challenge_next_attempt(if attempt <= 9999 { attempt } else { 0 }), tier: if tier <= 3 { tier } else { 0 } } }
            } else {
                { valid: Bool.False, challenge: challenge_off }
            }
        }
    }
}

json_text_or_number : RocJson, Str -> Str
json_text_or_number = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match v {
        String(s) => s
        Number(n) => n
        _ => ""
    }
    Err(_) => ""
}

json_answer_text : RocJson -> Str
json_answer_text = |doc| {
    a = json_text_or_number(doc, "answer")
    if a != "" {
        a
    } else {
        b = json_text_or_number(doc, "value")
        if b != "" {
            b
        } else {
            c = json_text_or_number(doc, "guess")
            if c != "" { c } else { json_text_or_number(doc, "text") }
        }
    }
}

# --- DAG Dependency Graph & Topological Evaluation -------------------------

RawCell : { id : Str, expr : Str }

PreparedCell : {
    id : Str,
    expr : Str,
    is_formula : Bool,
    sandbox_blocked : Bool,
    tokens : List(Token),
    deps : List(Str),
}

evaluate_sheet : List(RawCell) -> { cells : List(CellEntry), order : List(Str) }
evaluate_sheet = |raw_cells| {
    sorted_raw = sort_raw_cells(raw_cells)
    defined_ids = List.map(sorted_raw, |c| c.id)
    prepared = List.map(sorted_raw, |rc| prepare_cell(rc, defined_ids))
    kahn = topo_sort_kahn(prepared, [], [])
    evaluated_map = eval_in_order(kahn.order, prepared, [])
    final_cells = List.map(prepared, |pc| {
        v = if List.any(kahn.cyclic, |cid| cid == pc.id) {
            Cycle
        } else {
            lookup_eval(evaluated_map, pc.id)
        }
        {
            id: pc.id,
            expr: pc.expr,
            val: v,
            deps: pc.deps,
        }
    })
    { cells: final_cells, order: kahn.order }
}

prepare_cell : RawCell, List(Str) -> PreparedCell
prepare_cell = |rc, defined_ids| {
    trimmed = trim_spaces_str(rc.expr)
    if Str.starts_with(trimmed, "=") {
        body = trim_spaces_str(drop_prefix_bytes(trimmed, 1))
        if is_sandbox_forbidden(body) {
            {
                id: rc.id,
                expr: rc.expr,
                is_formula: Bool.True,
                sandbox_blocked: Bool.True,
                tokens: [],
                deps: [],
            }
        } else {
            toks = tokenize_formula(body)
            all_deps = extract_deps_from_tokens(toks, 0, List.len(toks), [])
            defined_deps = List.keep_if(all_deps, |d| List.any(defined_ids, |x| x == d))
            {
                id: rc.id,
                expr: rc.expr,
                is_formula: Bool.True,
                sandbox_blocked: Bool.False,
                tokens: toks,
                deps: defined_deps,
            }
        }
    } else {
        {
            id: rc.id,
            expr: rc.expr,
            is_formula: Bool.False,
            sandbox_blocked: Bool.False,
            tokens: [],
            deps: [],
        }
    }
}

topo_sort_kahn : List(PreparedCell), List(Str), List(Str) -> { order : List(Str), cyclic : List(Str) }
topo_sort_kahn = |cells, done, _unused| {
    ready = List.fold(cells, [], |acc, c| {
        if List.any(done, |d| d == c.id) {
            acc
        } else {
            all_met = List.all(c.deps, |dep| List.any(done, |d| d == dep))
            if all_met { List.append(acc, c.id) } else { acc }
        }
    })
    if List.is_empty(ready) {
        remaining = List.fold(cells, [], |acc, c| {
            if List.any(done, |d| d == c.id) { acc } else { List.append(acc, c.id) }
        })
        { order: done, cyclic: remaining }
    } else {
        topo_sort_kahn(cells, List.concat(done, ready), [])
    }
}

EvalPair : { id : Str, val : CellVal }

eval_in_order : List(Str), List(PreparedCell), List(EvalPair) -> List(EvalPair)
eval_in_order = |order, prepared, acc| {
    List.fold(order, acc, |env, cid| {
        v = match find_prepared(prepared, cid) {
            Ok(pc) => eval_prepared_cell(pc, env)
            Err(_) => Empty
        }
        List.append(env, { id: cid, val: v })
    })
}

find_prepared : List(PreparedCell), Str -> Try(PreparedCell, [NotFound])
find_prepared = |cells, cid| match List.find_first(cells, |c| c.id == cid) {
    Ok(c) => Ok(c)
    Err(_) => Err(NotFound)
}

lookup_eval : List(EvalPair), Str -> CellVal
lookup_eval = |env, cid| match List.find_first(env, |p| p.id == cid) {
    Ok(p) => p.val
    Err(_) => Empty
}

eval_prepared_cell : PreparedCell, List(EvalPair) -> CellVal
eval_prepared_cell = |pc, env| {
    if !pc.is_formula {
        eval_literal(pc.expr)
    } else if pc.sandbox_blocked {
        ErrVal("sandbox_forbidden")
    } else if List.is_empty(pc.tokens) {
        ErrVal("SyntaxError")
    } else if List.any(pc.tokens, is_invalid_token) {
        ErrVal("SyntaxError")
    } else {
        match parse_expr(pc.tokens, 0, env, 0) {
            Ok(res) =>
                if res.next == List.len(pc.tokens) {
                    res.val
                } else {
                    ErrVal("SyntaxError")
                }
            Err(ParseErr(msg)) =>
                if msg == "#CYCLE!" {
                    Cycle
                } else {
                    ErrVal(msg)
                }
        }
    }
}

is_invalid_token : Token -> Bool
is_invalid_token = |t| match t {
    TInvalid => Bool.True
    _ => Bool.False
}

eval_literal : Str -> CellVal
eval_literal = |raw| {
    t = trim_spaces_str(raw)
    if t == "" {
        Empty
    } else {
        bytes = Str.to_utf8(t)
        len = List.len(bytes)
        if len >= 2 and RocText.byte_at(bytes, 0) == 34 and RocText.byte_at(bytes, len - 1) == 34 {
            Text(RocText.text_of(List.sublist(bytes, { start: 1, len: len - 2 })))
        } else {
            match parse_fp_bytes(bytes, 0, len) {
                Ok(n) => Num(n)
                Err(_) => Text(RocText.text_of(bytes))
            }
        }
    }
}

# --- Ambient Python Sandbox Detection --------------------------------------

is_sandbox_forbidden : Str -> Bool
is_sandbox_forbidden = |expr| {
    bytes = Str.to_utf8(expr)
    clean = RocText.text_of(bytes)
    low = RocText.text_of(RocText.lowercase_bytes(bytes))
    Str.contains(clean, "__import__")
        or Str.contains(clean, "__builtins__")
        or Str.contains(clean, "__subclasses__")
        or Str.contains(clean, "__globals__")
        or Str.contains(low, "import ")
        or Str.contains(low, "import\t")
        or low == "import"
        or Str.contains(low, "os.")
        or Str.contains(low, "sys.")
        or Str.contains(low, "open(")
        or Str.contains(low, "subprocess")
        or Str.contains(low, "socket")
        or Str.contains(low, "eval(")
        or Str.contains(low, "exec(")
        or Str.contains(low, "compile(")
        or Str.contains(low, "getattr(")
}

# --- Formula Tokenizer -----------------------------------------------------

tokenize_formula : Str -> List(Token)
tokenize_formula = |body| {
    bytes = Str.to_utf8(body)
    tokenize_loop(bytes, 0, List.len(bytes), [])
}

tokenize_loop : List(U8), U64, U64, List(Token) -> List(Token)
tokenize_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            tokenize_loop(bytes, idx + 1, len, acc)
        } else if b == 43 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TPlus))
        } else if b == 45 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TMinus))
        } else if b == 42 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TStar))
        } else if b == 47 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TSlash))
        } else if b == 37 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TPercent))
        } else if b == 40 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TLParen))
        } else if b == 41 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TRParen))
        } else if b == 44 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TComma))
        } else if b == 58 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TColon))
        } else if b == 34 or b == 39 {
            scanned = scan_string_lit(bytes, idx + 1, len, b, [])
            if scanned.ok {
                tokenize_loop(bytes, scanned.next, len, List.append(acc, TStr(scanned.text)))
            } else {
                List.append(acc, TInvalid)
            }
        } else if is_digit(b) {
            scanned = scan_number_lit(bytes, idx, len)
            match parse_fp_bytes(bytes, idx, scanned) {
                Ok(n) => tokenize_loop(bytes, scanned, len, List.append(acc, TNum(n)))
                Err(_) => List.append(acc, TInvalid)
            }
        } else if is_ident_start(b) {
            end_i = scan_ident(bytes, idx, len)
            ident = RocText.text_of(List.sublist(bytes, { start: idx, len: end_i - idx }))
            tokenize_loop(bytes, end_i, len, List.append(acc, TIdent(ident)))
        } else {
            List.append(acc, TInvalid)
        }
    }
}

scan_string_lit : List(U8), U64, U64, U8, List(U8) -> { ok : Bool, text : Str, next : U64 }
scan_string_lit = |bytes, idx, len, quote, acc| {
    if idx >= len {
        { ok: Bool.False, text: "", next: len }
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == quote {
            { ok: Bool.True, text: RocText.text_of(acc), next: idx + 1 }
        } else if b == 92 and idx + 1 < len {
            scan_string_lit(bytes, idx + 2, len, quote, List.append(acc, RocText.byte_at(bytes, idx + 1)))
        } else {
            scan_string_lit(bytes, idx + 1, len, quote, List.append(acc, b))
        }
    }
}

scan_number_lit : List(U8), U64, U64 -> U64
scan_number_lit = |bytes, idx, len| {
    i1 = scan_digits(bytes, idx, len)
    if i1 < len and RocText.byte_at(bytes, i1) == 46 {
        scan_digits(bytes, i1 + 1, len)
    } else {
        i1
    }
}

scan_digits : List(U8), U64, U64 -> U64
scan_digits = |bytes, idx, len|
    if idx < len and is_digit(RocText.byte_at(bytes, idx)) { scan_digits(bytes, idx + 1, len) } else { idx }

scan_ident : List(U8), U64, U64 -> U64
scan_ident = |bytes, idx, len|
    if idx < len and is_ident_char(RocText.byte_at(bytes, idx)) { scan_ident(bytes, idx + 1, len) } else { idx }

# --- Dependency Extraction -------------------------------------------------

extract_deps_from_tokens : List(Token), U64, U64, List(Str) -> List(Str)
extract_deps_from_tokens = |toks, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        match token_at(toks, idx) {
            TIdent(name) => {
                if idx + 2 < len {
                    match token_at(toks, idx + 1) {
                        TColon => match token_at(toks, idx + 2) {
                            TIdent(end_name) => {
                                refs = expand_range_ids(name, end_name)
                                next_acc = add_unique_strs(acc, refs)
                                extract_deps_from_tokens(toks, idx + 3, len, next_acc)
                            }
                            _ => extract_deps_from_tokens(toks, idx + 1, len, acc)
                        }
                        TLParen => extract_deps_from_tokens(toks, idx + 1, len, acc)
                        _ => {
                            cid = normalize_cell_id(name)
                            next_acc = if cid != "" { add_unique_str(acc, cid) } else { acc }
                            extract_deps_from_tokens(toks, idx + 1, len, next_acc)
                        }
                    }
                } else {
                    is_call = if idx + 1 < len {
                        match token_at(toks, idx + 1) {
                            TLParen => Bool.True
                            _ => Bool.False
                        }
                    } else {
                        Bool.False
                    }
                    next_acc = if is_call {
                        acc
                    } else {
                        cid = normalize_cell_id(name)
                        if cid != "" { add_unique_str(acc, cid) } else { acc }
                    }
                    extract_deps_from_tokens(toks, idx + 1, len, next_acc)
                }
            }
            _ => extract_deps_from_tokens(toks, idx + 1, len, acc)
        }
    }
}

# --- Recursive Descent Formula Evaluator -----------------------------------

parse_expr : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_expr = |toks, idx, env, depth| {
    if depth > 48 {
        Err(ParseErr("SyntaxError"))
    } else {
        parse_add_sub(toks, idx, env, depth + 1)
    }
}

parse_add_sub : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_add_sub = |toks, idx, env, depth| {
    match parse_mul_div(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_add_sub_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_add_sub_tail : List(Token), U64, CellVal, List(EvalPair), U64 -> ParseOutcome
parse_add_sub_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TPlus => match parse_mul_div(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 0) {
                    Ok(v) => parse_add_sub_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TMinus => match parse_mul_div(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 1) {
                    Ok(v) => parse_add_sub_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_mul_div : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_mul_div = |toks, idx, env, depth| {
    match parse_unary(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_mul_div_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_mul_div_tail : List(Token), U64, CellVal, List(EvalPair), U64 -> ParseOutcome
parse_mul_div_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TStar => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 2) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TSlash => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 3) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TPercent => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 4) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_unary : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_unary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TMinus => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(inner) => match inner.val {
                    Num(n) => Ok({ val: Num(0 - n), next: inner.next })
                    ErrVal(m) => Err(ParseErr(m))
                    Cycle => Err(ParseErr("#CYCLE!"))
                    _ => Err(ParseErr("TypeError"))
                }
            }
            TPlus => parse_unary(toks, idx + 1, env, depth)
            _ => parse_primary(toks, idx, env, depth)
        }
    }
}

parse_primary : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_primary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TNum(n) => Ok({ val: Num(n), next: idx + 1 })
            TStr(s) => Ok({ val: Text(s), next: idx + 1 })
            TLParen => match parse_expr(toks, idx + 1, env, depth + 1) {
                Err(e) => Err(e)
                Ok(inner) =>
                    if inner.next < List.len(toks) {
                        match token_at(toks, inner.next) {
                            TRParen => Ok({ val: inner.val, next: inner.next + 1 })
                            _ => Err(ParseErr("SyntaxError"))
                        }
                    } else {
                        Err(ParseErr("SyntaxError"))
                    }
            }
            TIdent(name) => {
                is_call = if idx + 1 < List.len(toks) {
                    match token_at(toks, idx + 1) {
                        TLParen => Bool.True
                        _ => Bool.False
                    }
                } else {
                    Bool.False
                }
                if is_call {
                    parse_call(name, toks, idx + 2, env, depth + 1)
                } else {
                    cid = normalize_cell_id(name)
                    if cid == "" {
                        Err(ParseErr("NameError"))
                    } else {
                        v = lookup_eval(env, cid)
                        match v {
                            Empty => Ok({ val: Num(0), next: idx + 1 })
                            Cycle => Err(ParseErr("#CYCLE!"))
                            ErrVal(m) => Err(ParseErr(m))
                            _ => Ok({ val: v, next: idx + 1 })
                        }
                    }
                }
            }
            _ => Err(ParseErr("SyntaxError"))
        }
    }
}

parse_call : Str, List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_call = |fname, toks, idx, env, depth| {
    match parse_arg_list(toks, idx, env, depth, []) {
        Err(e) => Err(e)
        Ok(parsed) => match eval_builtin(upper_ascii(fname), parsed.args) {
            Ok(v) => Ok({ val: v, next: parsed.next })
            Err(e) => Err(e)
        }
    }
}

parse_arg_list : List(Token), U64, List(EvalPair), U64, List(ArgVal) -> Try({ args : List(ArgVal), next : U64 }, [ParseErr(Str)])
parse_arg_list = |toks, idx, env, depth, acc| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TRParen => Ok({ args: acc, next: idx + 1 })
            _ => {
                match parse_one_arg(toks, idx, env, depth) {
                    Err(e) => Err(e)
                    Ok(arg_res) => {
                        next_acc = List.append(acc, arg_res.arg)
                        if arg_res.next >= List.len(toks) {
                            Err(ParseErr("SyntaxError"))
                        } else {
                            match token_at(toks, arg_res.next) {
                                TRParen => Ok({ args: next_acc, next: arg_res.next + 1 })
                                TComma => parse_arg_list(toks, arg_res.next + 1, env, depth, next_acc)
                                _ => Err(ParseErr("SyntaxError"))
                            }
                        }
                    }
                }
            }
        }
    }
}

parse_one_arg : List(Token), U64, List(EvalPair), U64 -> Try({ arg : ArgVal, next : U64 }, [ParseErr(Str)])
parse_one_arg = |toks, idx, env, depth| {
    is_range = if idx + 2 < List.len(toks) {
        match token_at(toks, idx) {
            TIdent(_) => match token_at(toks, idx + 1) {
                TColon => match token_at(toks, idx + 2) {
                    TIdent(_) => Bool.True
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
    } else {
        Bool.False
    }
    if is_range {
        start_id = match token_at(toks, idx) {
            TIdent(s) => s
            _ => ""
        }
        end_id = match token_at(toks, idx + 2) {
            TIdent(s) => s
            _ => ""
        }
        refs = expand_range_ids(start_id, end_id)
        if List.is_empty(refs) {
            Err(ParseErr("SyntaxError"))
        } else {
            vals = List.map(refs, |cid| lookup_eval(env, cid))
            Ok({ arg: ARange(vals), next: idx + 3 })
        }
    } else {
        match parse_expr(toks, idx, env, depth) {
            Err(e) => Err(e)
            Ok(res) => Ok({ arg: ASingle(res.val), next: res.next })
        }
    }
}

eval_builtin : Str, List(ArgVal) -> Try(CellVal, [ParseErr(Str)])
eval_builtin = |name, args| {
    match name {
        "SUM" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => Ok(Num(List.fold(nums, 0, |a, b| a + b)))
        }
        "AVG" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => {
                cnt = List.len(nums)
                if cnt == 0 {
                    Err(ParseErr("ZeroDivisionError"))
                } else {
                    total = List.fold(nums, 0, |a, b| a + b)
                    div_fp_val(total, cnt.to_i64_wrap() * fp_scale)
                }
            }
        }
        "MIN" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => match List.get(nums, 0) {
                Err(_) => Ok(Num(0))
                Ok(first) => Ok(Num(List.fold(nums, first, |a, b| if b < a { b } else { a })))
            }
        }
        "MAX" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => match List.get(nums, 0) {
                Err(_) => Ok(Num(0))
                Ok(first) => Ok(Num(List.fold(nums, first, |a, b| if b > a { b } else { a })))
            }
        }
        "COUNT" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => Ok(Num(List.len(nums).to_i64_wrap() * fp_scale))
        }
        "ROUND" => {
            if List.len(args) == 1 {
                match arg_as_num(args, 0) {
                    Ok(x) => Ok(Num(round_fp(x, 0)))
                    Err(e) => Err(e)
                }
            } else if List.len(args) == 2 {
                match arg_as_num(args, 0) {
                    Err(e) => Err(e)
                    Ok(x) => match arg_as_num(args, 1) {
                        Err(e) => Err(e)
                        Ok(d_fp) => {
                            nd = d_fp / fp_scale
                            Ok(Num(round_fp(x, nd)))
                        }
                    }
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "ABS" => {
            if List.len(args) == 1 {
                match arg_as_num(args, 0) {
                    Ok(x) => Ok(Num(if x < 0 { 0 - x } else { x }))
                    Err(e) => Err(e)
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "LEN" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => {
                        s = val_to_str(v)
                        Ok(Num(List.len(Str.to_utf8(s)).to_i64_wrap() * fp_scale))
                    }
                    Ok(ARange(vs)) => Ok(Num(List.len(vs).to_i64_wrap() * fp_scale))
                    Err(_) => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "UPPER" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => Ok(Text(upper_ascii(val_to_str(v))))
                    _ => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "LOWER" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => Ok(Text(lower_ascii(val_to_str(v))))
                    _ => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        _ => Err(ParseErr("SyntaxError"))
    }
}

arg_as_num : List(ArgVal), U64 -> Try(I64, [ParseErr(Str)])
arg_as_num = |args, idx| match List.get(args, idx) {
    Ok(ASingle(Num(n))) => Ok(n)
    Ok(ASingle(Cycle)) => Err(ParseErr("#CYCLE!"))
    Ok(ASingle(ErrVal(m))) => Err(ParseErr(m))
    _ => Err(ParseErr("TypeError"))
}

flatten_nums : List(ArgVal) -> Try(List(I64), [ParseErr(Str)])
flatten_nums = |args| flatten_nums_loop(args, 0, List.len(args), [])

flatten_nums_loop : List(ArgVal), U64, U64, List(I64) -> Try(List(I64), [ParseErr(Str)])
flatten_nums_loop = |args, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        match List.get(args, idx) {
            Ok(ASingle(v)) => match push_cell_num(acc, v) {
                Ok(next) => flatten_nums_loop(args, idx + 1, len, next)
                Err(e) => Err(e)
            }
            Ok(ARange(vs)) => match push_cell_nums(acc, vs, 0, List.len(vs)) {
                Ok(next) => flatten_nums_loop(args, idx + 1, len, next)
                Err(e) => Err(e)
            }
            Err(_) => Ok(acc)
        }
    }
}

push_cell_nums : List(I64), List(CellVal), U64, U64 -> Try(List(I64), [ParseErr(Str)])
push_cell_nums = |acc, vs, idx, len| {
    if idx >= len {
        Ok(acc)
    } else {
        match List.get(vs, idx) {
            Ok(v) => match push_cell_num(acc, v) {
                Ok(next) => push_cell_nums(next, vs, idx + 1, len)
                Err(e) => Err(e)
            }
            Err(_) => Ok(acc)
        }
    }
}

push_cell_num : List(I64), CellVal -> Try(List(I64), [ParseErr(Str)])
push_cell_num = |acc, v| match v {
    Num(n) => Ok(List.append(acc, n))
    Empty => Ok(acc)
    Text(_) => Ok(acc)
    Cycle => Err(ParseErr("#CYCLE!"))
    ErrVal(m) => Err(ParseErr(m))
}

# --- Fixed-Point Arithmetic (scale = 1_000_000) ----------------------------

apply_binop : CellVal, CellVal, U8 -> Try(CellVal, [ParseErr(Str)])
apply_binop = |lhs, rhs, op| {
    match lhs {
        Cycle => Err(ParseErr("#CYCLE!"))
        ErrVal(m) => Err(ParseErr(m))
        Text(s1) => match rhs {
            Text(s2) => if op == 0 { Ok(Text("${s1}${s2}")) } else { Err(ParseErr("TypeError")) }
            _ => Err(ParseErr("TypeError"))
        }
        Num(a) => match rhs {
            Num(b) =>
                if op == 0 {
                    Ok(Num(a + b))
                } else if op == 1 {
                    Ok(Num(a - b))
                } else if op == 2 {
                    Ok(Num(mul_fp(a, b)))
                } else if op == 3 {
                    div_fp_val(a, b)
                } else {
                    mod_fp_val(a, b)
                }
            Cycle => Err(ParseErr("#CYCLE!"))
            ErrVal(m) => Err(ParseErr(m))
            _ => Err(ParseErr("TypeError"))
        }
        Empty => match rhs {
            Num(b) => apply_binop(Num(0), Num(b), op)
            _ => Err(ParseErr("TypeError"))
        }
    }
}

mul_fp : I64, I64 -> I64
mul_fp = |a, b| {
    neg = (a < 0) != (b < 0)
    aa = if a < 0 { 0 - a } else { a }
    bb = if b < 0 { 0 - b } else { b }
    qa = aa / fp_scale
    ra = aa % fp_scale
    qb = bb / fp_scale
    rb = bb % fp_scale
    mag = qa * bb + ra * qb + (ra * rb + 500_000) / fp_scale
    if neg { 0 - mag } else { mag }
}

div_fp_val : I64, I64 -> Try(CellVal, [ParseErr(Str)])
div_fp_val = |a, b| {
    if b == 0 {
        Err(ParseErr("ZeroDivisionError"))
    } else {
        neg = (a < 0) != (b < 0)
        aa = if a < 0 { 0 - a } else { a }
        bb = if b < 0 { 0 - b } else { b }
        whole = aa / bb
        rem0 = aa % bb
        frac = div_frac_digits(rem0, bb, 6, 0)
        mag = whole * fp_scale + frac
        Ok(Num(if neg { 0 - mag } else { mag }))
    }
}

div_frac_digits : I64, I64, U64, I64 -> I64
div_frac_digits = |rem, denom, left, acc| {
    if left == 0 {
        if rem * 2 >= denom { acc + 1 } else { acc }
    } else {
        scaled = rem * 10
        digit = scaled / denom
        next_rem = scaled % denom
        div_frac_digits(next_rem, denom, left - 1, acc * 10 + digit)
    }
}

mod_fp_val : I64, I64 -> Try(CellVal, [ParseErr(Str)])
mod_fp_val = |a, b| {
    if b == 0 {
        Err(ParseErr("ZeroDivisionError"))
    } else {
        aa = if a < 0 { 0 - a } else { a }
        bb = if b < 0 { 0 - b } else { b }
        rem = aa % bb
        Ok(Num(if a < 0 { 0 - rem } else { rem }))
    }
}

round_fp : I64, I64 -> I64
round_fp = |x, ndigits| {
    clamped = if ndigits < 0 { 0 } else if ndigits > 6 { 6 } else { ndigits }
    unit = pow10_i64(6 - clamped)
    neg = x < 0
    ax = if neg { 0 - x } else { x }
    rounded = ((ax + (unit / 2)) / unit) * unit
    if neg { 0 - rounded } else { rounded }
}

pow10_i64 : I64 -> I64
pow10_i64 = |n| match n {
    0 => 1
    1 => 10
    2 => 100
    3 => 1_000
    4 => 10_000
    5 => 100_000
    _ => 1_000_000
}

parse_fp_bytes : List(U8), U64, U64 -> Try(I64, [BadNum])
parse_fp_bytes = |bytes, start, end_i| {
    if start >= end_i {
        Err(BadNum)
    } else {
        first = RocText.byte_at(bytes, start)
        neg = first == 45
        idx0 = if first == 45 or first == 43 { start + 1 } else { start }
        if idx0 >= end_i {
            Err(BadNum)
        } else {
            parse_fp_whole(bytes, idx0, end_i, 0, Bool.False, neg)
        }
    }
}

parse_fp_whole : List(U8), U64, U64, I64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_whole = |bytes, idx, end_i, whole, saw_digit, neg| {
    if idx >= end_i {
        if saw_digit {
            mag = whole * fp_scale
            Ok(if neg { 0 - mag } else { mag })
        } else {
            Err(BadNum)
        }
    } else {
        b = RocText.byte_at(bytes, idx)
        if is_digit(b) {
            parse_fp_whole(bytes, idx + 1, end_i, whole * 10 + (b - 48).to_i64(), Bool.True, neg)
        } else if b == 46 {
            parse_fp_frac(bytes, idx + 1, end_i, whole, 0, 0, saw_digit, neg)
        } else {
            Err(BadNum)
        }
    }
}

parse_fp_frac : List(U8), U64, U64, I64, I64, U64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_frac = |bytes, idx, end_i, whole, frac, digits, saw_any, neg| {
    if idx >= end_i {
        if saw_any or digits > 0 {
            scaled_frac = pad_frac(frac, digits)
            mag = whole * fp_scale + scaled_frac
            Ok(if neg { 0 - mag } else { mag })
        } else {
            Err(BadNum)
        }
    } else {
        b = RocText.byte_at(bytes, idx)
        if is_digit(b) {
            next_frac = if digits < 6 { frac * 10 + (b - 48).to_i64() } else { frac }
            next_digits = if digits < 6 { digits + 1 } else { digits }
            parse_fp_frac(bytes, idx + 1, end_i, whole, next_frac, next_digits, Bool.True, neg)
        } else {
            Err(BadNum)
        }
    }
}

pad_frac : I64, U64 -> I64
pad_frac = |frac, digits|
    if digits >= 6 { frac } else { pad_frac(frac * 10, digits + 1) }

format_fp : I64 -> Str
format_fp = |n| {
    if n == 0 {
        "0"
    } else {
        neg = n < 0
        an = if neg { 0 - n } else { n }
        whole = an / fp_scale
        frac = an % fp_scale
        sign = if neg { "-" } else { "" }
        if frac == 0 {
            "${sign}${I64.to_str(whole)}"
        } else {
            frac_s = trim_trailing_zeros(pad6(I64.to_str(frac)))
            "${sign}${I64.to_str(whole)}.${frac_s}"
        }
    }
}

pad6 : Str -> Str
pad6 = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len >= 6 {
        RocText.text_of(bytes)
    } else {
        zeros = List.repeat(48.U8, 6 - len)
        RocText.text_of(List.concat(zeros, bytes))
    }
}

trim_trailing_zeros : Str -> Str
trim_trailing_zeros = |s| {
    bytes = Str.to_utf8(s)
    end_i = trim_tz_loop(bytes, List.len(bytes))
    RocText.text_of(List.sublist(bytes, { start: 0, len: end_i }))
}

trim_tz_loop : List(U8), U64 -> U64
trim_tz_loop = |bytes, end_i|
    if end_i > 1 and RocText.byte_at(bytes, end_i - 1) == 48 { trim_tz_loop(bytes, end_i - 1) } else { end_i }

val_to_str : CellVal -> Str
val_to_str = |v| match v {
    Num(n) => format_fp(n)
    Text(s) => s
    Cycle => "#CYCLE!"
    ErrVal(msg) => "#ERR: ${msg}"
    Empty => ""
}

val_to_json : CellVal -> RocJson
val_to_json = |v| match v {
    Num(n) => RocJson.Number(format_fp(n))
    Text(s) => RocJson.String(s)
    Cycle => RocJson.String("#CYCLE!")
    ErrVal(msg) => RocJson.String("#ERR: ${msg}")
    Empty => RocJson.String("")
}

# --- Cell Reference & Range Helpers (A1..Z99) ------------------------------

parse_cell_coord : Str -> Try({ col : U8, row : U64 }, [InvalidCell])
parse_cell_coord = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len < 2 or len > 3 {
        Err(InvalidCell)
    } else {
        c0 = upper_byte(RocText.byte_at(bytes, 0))
        if c0 < 65 or c0 > 90 {
            Err(InvalidCell)
        } else {
            d1 = RocText.byte_at(bytes, 1)
            if d1 < 49 or d1 > 57 {
                Err(InvalidCell)
            } else if len == 2 {
                Ok({ col: c0, row: (d1 - 48).to_u64() })
            } else {
                d2 = RocText.byte_at(bytes, 2)
                if d2 < 48 or d2 > 57 {
                    Err(InvalidCell)
                } else {
                    row = (d1 - 48).to_u64() * 10 + (d2 - 48).to_u64()
                    Ok({ col: c0, row: row })
                }
            }
        }
    }
}

coord_to_id : U8, U64 -> Str
coord_to_id = |col, row| "${RocText.text_of([col])}${U64.to_str(row)}"

normalize_cell_id : Str -> Str
normalize_cell_id = |s| match parse_cell_coord(s) {
    Ok(c) => coord_to_id(c.col, c.row)
    Err(_) => ""
}

expand_range_ids : Str, Str -> List(Str)
expand_range_ids = |a, b| match parse_cell_coord(a) {
    Err(_) => []
    Ok(c1) => match parse_cell_coord(b) {
        Err(_) => []
        Ok(c2) => {
            lo_c = if c1.col <= c2.col { c1.col } else { c2.col }
            hi_c = if c1.col >= c2.col { c1.col } else { c2.col }
            lo_r = if c1.row <= c2.row { c1.row } else { c2.row }
            hi_r = if c1.row >= c2.row { c1.row } else { c2.row }
            expand_cols(lo_c, hi_c, lo_r, hi_r, [])
        }
    }
}

expand_cols : U8, U8, U64, U64, List(Str) -> List(Str)
expand_cols = |col, hi_c, lo_r, hi_r, acc| {
    if col > hi_c {
        acc
    } else {
        next_acc = expand_rows(col, lo_r, hi_r, acc)
        if col == 255 { next_acc } else { expand_cols(col + 1, hi_c, lo_r, hi_r, next_acc) }
    }
}

expand_rows : U8, U64, U64, List(Str) -> List(Str)
expand_rows = |col, row, hi_r, acc| {
    if row > hi_r {
        acc
    } else {
        expand_rows(col, row + 1, hi_r, List.append(acc, coord_to_id(col, row)))
    }
}

cell_sort_key : Str -> U64
cell_sort_key = |id| match parse_cell_coord(id) {
    Ok(c) => c.col.to_u64() * 1000 + c.row
    Err(_) => 999999
}

sort_raw_cells : List(RawCell) -> List(RawCell)
sort_raw_cells = |cells| List.fold(cells, [], insert_raw_sorted)

insert_raw_sorted : List(RawCell), RawCell -> List(RawCell)
insert_raw_sorted = |sorted, item| insert_raw_loop(sorted, item, 0, List.len(sorted), [])

insert_raw_loop : List(RawCell), RawCell, U64, U64, List(RawCell) -> List(RawCell)
insert_raw_loop = |sorted, item, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Ok(cur) =>
                if cell_sort_key(item.id) < cell_sort_key(cur.id) {
                    rest = List.sublist(sorted, { start: idx, len: len - idx })
                    List.concat(List.append(acc, item), rest)
                } else {
                    insert_raw_loop(sorted, item, idx + 1, len, List.append(acc, cur))
                }
            Err(_) => List.append(acc, item)
        }
    }
}

upsert_raw_pair : List(RawCell), Str, Str -> List(RawCell)
upsert_raw_pair = |cells, id, expr| {
    if List.any(cells, |c| c.id == id) {
        List.map(cells, |c| if c.id == id { { id: id, expr: expr } } else { c })
    } else {
        List.append(cells, { id: id, expr: expr })
    }
}

lookup_val : List(CellEntry), Str -> CellVal
lookup_val = |cells, id| match List.find_first(cells, |c| c.id == id) {
    Ok(c) => c.val
    Err(_) => Empty
}

# --- Semantic UI View, Layout, Stdio View ----------------------------------

view : Model -> Str
view = |model| layout(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    header_row = Ui.row([
        Ui.header_cell("Cell"),
        Ui.header_cell("Formula"),
        Ui.header_cell("Value"),
        Ui.header_cell("Deps"),
    ])
    data_rows = List.map(model.cells, |c| {
        Ui.row([
            Ui.data_cell(c.id),
            Ui.data_cell(c.expr),
            Ui.data_cell(val_to_str(c.val)),
            Ui.data_cell(Str.join_with(c.deps, ",")),
        ])
    })
    grid_table = Ui.table_with_caps("Spreadsheet", Ui.default_table_caps, List.concat([header_row], data_rows))
    initial_expr = match List.find_first(model.cells, |c| c.id == "A1") {
        Ok(cell) => cell.expr
        Err(_) => ""
    }
    formula_panel = if sheet_frozen(model) {
        Ui.panel("Formula Bar", [
            Ui.heading(3, "Sheet frozen during the challenge -- setup preserved, no formula oracle. QUIT exits the challenge to edit."),
        ])
    } else {
        Ui.panel("Formula Bar", [
            Ui.form("set_cell", [
                Ui.field("text", "Cell (A1..Z99)", "cell", "A1"),
                Ui.field("text", "Formula or Value", "expr", initial_expr),
                Ui.button("SET", "Set Cell"),
            ]),
        ])
    }
    challenge_panel = Ui.panel("Challenge", [
        Ui.heading(2, challenge_view_text(model)),
        Ui.heading(3, challenge_buttons(model.challenge)),
    ])
    # Semantic actions mirror the declared Buttons row for this state,
    # so the default-controls deck never offers a dead button.
    actions = if model.challenge.phase == 1 {
        if model.challenge.hint_round == model.challenge.round_no {
            [
                Ui.action("answer", "ANSWER", "Answer"),
                Ui.action("status", "STATUS", "Status"),
                Ui.action("help", "HELP", "Help"),
                Ui.action("restart", "RESTART", "Restart"),
                Ui.action("quit", "QUIT", "Quit"),
            ]
        } else {
            [
                Ui.action("answer", "ANSWER", "Answer"),
                Ui.action("hint", "HINT", "Hint"),
                Ui.action("status", "STATUS", "Status"),
                Ui.action("help", "HELP", "Help"),
                Ui.action("restart", "RESTART", "Restart"),
                Ui.action("quit", "QUIT", "Quit"),
            ]
        }
    } else if model.challenge.phase == 2 {
        [
            Ui.action("next", "NEXT", "Next"),
            Ui.action("status", "STATUS", "Status"),
            Ui.action("help", "HELP", "Help"),
            Ui.action("restart", "RESTART", "Restart"),
            Ui.action("quit", "QUIT", "Quit"),
        ]
    } else if model.challenge.phase == 5 {
        [
            Ui.action("retry", "RETRY", "Retry"),
            Ui.action("status", "STATUS", "Status"),
            Ui.action("help", "HELP", "Help"),
            Ui.action("restart", "RESTART", "Restart"),
            Ui.action("quit", "QUIT", "Quit"),
        ]
    } else if model.challenge.phase == 3 or model.challenge.phase == 4 {
        [
            Ui.action("play_again", "PLAY AGAIN", "Play Again"),
            Ui.action("restart", "RESTART", "Restart"),
            Ui.action("status", "STATUS", "Status"),
            Ui.action("help", "HELP", "Help"),
            Ui.action("quit", "QUIT", "Quit"),
        ]
    } else {
        [
            Ui.action("play", "PLAY", "Play"),
            Ui.action("help", "HELP", "Help"),
            Ui.action("list", "LIST", "List"),
            Ui.action("eval", "EVAL", "Eval"),
            Ui.action("status", "STATUS", "Status"),
            Ui.action("quit", "QUIT", "Quit"),
        ]
    }
    status = Ui.status_bar_text(
        "Sheets",
        "cells=${U64.to_str(List.len(model.cells))} order=${Str.join_with(model.eval_order, ",")} vp=${U64.to_str(width)}x${U64.to_str(height)} | ${model.last_reply}",
    )
    doc = Ui.doc(
        "Sheets (Excel-but-Python)",
        Ui.document([
            Ui.page("Sheets", [
                Ui.heading(1, "Sheets (Excel-but-Python)"),
                Ui.panel("Grid", [grid_table]),
                formula_panel,
                challenge_panel,
                status,
            ]),
        ]),
        actions,
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(model.stdio_lines)

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

records : Model -> Str
records = |model| {
    values_obj = List.map(model.cells, |c| { key: c.id, value: val_to_json(c.val) })
    cells_arr = List.map(model.cells, |c| {
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "expr", value: RocJson.String(c.expr) },
            { key: "value", value: val_to_json(c.val) },
            { key: "deps", value: RocJson.from_strings(c.deps) },
        ])
    })
    base_fields = [
        { key: "app_id", value: RocJson.String("sheets") },
        { key: "ok", value: RocJson.Bool(Bool.True) },
        { key: "eval_order", value: RocJson.from_strings(model.eval_order) },
        { key: "values", value: RocJson.Object(values_obj) },
        { key: "cells", value: RocJson.Array(cells_arr) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_reply", value: RocJson.String(model.last_reply) },
    ]
    fields = if !challenge_present(model.challenge) {
        base_fields
    } else {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    cells_arr = List.map(model.cells, |c| {
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "expr", value: RocJson.String(c.expr) },
        ])
    })
    base_fields = [
        { key: "v", value: RocJson.String("SH1") },
        { key: "cells", value: RocJson.Array(cells_arr) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_reply", value: RocJson.String(model.last_reply) },
        { key: "stdio_lines", value: RocJson.from_strings(model.stdio_lines) },
    ]
    fields = if !challenge_present(model.challenge) {
        base_fields
    } else {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if RocJson.get_string_or(doc, "v", "") != "SH1" {
                init(0)
            } else {
                # Forgery bounds: at most one entry per grid cell, a
                # capped step counter, and a capped transcript.
                raw_cells = List.fold(json_arr_or(doc, "cells"), [], |acc, item| {
                    cid = normalize_cell_id(RocJson.get_string_or(item, "id", ""))
                    if cid == "" or List.len(acc) >= 2574 {
                        acc
                    } else {
                        upsert_raw_pair(acc, cid, RocJson.get_string_or(item, "expr", ""))
                    }
                })
                evaled = evaluate_sheet(raw_cells)
                checked_challenge = restore_challenge(doc)
                restored_challenge = checked_challenge.challenge
                had_challenge = match RocJson.get(doc, "challenge") {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
                invalid_challenge = had_challenge and !checked_challenge.valid
                saved_reply = RocJson.get_string_or(doc, "last_reply", "RESTORED")
                reply = if invalid_challenge {
                    "RESTORED: invalid challenge snapshot discarded; sheet restored, challenge off, any claimed hint debt carried. Type PLAY to start."
                } else {
                    saved_reply
                }
                lines = List.fold(json_arr_or(doc, "stdio_lines"), [], |acc, it| {
                    if List.len(acc) >= 50 {
                        acc
                    } else {
                        text = match RocJson.as_string(it) {
                            Ok(s) => s
                            Err(_) => ""
                        }
                        List.append(acc, text)
                    }
                })
                stdio_lines = if invalid_challenge {
                    [reply, challenge_buttons(restored_challenge)]
                } else if List.is_empty(lines) {
                    [reply]
                } else {
                    lines
                }
                raw_steps = RocJson.get_number_u64_or(doc, "steps", 0)
                {
                    cells: evaled.cells,
                    eval_order: evaled.order,
                    steps: if raw_steps > 1000000 { 1000000 } else { raw_steps },
                    last_reply: reply,
                    stdio_lines: stdio_lines,
                    challenge: restored_challenge,
                }
            }
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

json_arr_or : RocJson, Str -> List(RocJson)
json_arr_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(xs) => xs
        Err(_) => []
    }
    Err(_) => []
}

token_at : List(Token), U64 -> Token
token_at = |toks, idx| List.get(toks, idx) ?? TInvalid

add_unique_str : List(Str), Str -> List(Str)
add_unique_str = |xs, s| if List.any(xs, |x| x == s) { xs } else { List.append(xs, s) }

add_unique_strs : List(Str), List(Str) -> List(Str)
add_unique_strs = |acc, items| List.fold(items, acc, add_unique_str)

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = skip_non_sp(bytes, i0, len)
    first = if i1 > i0 { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_sp(bytes, i1, len)
    rest = if i2 < len { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_sp : List(U8), U64, U64 -> U64
skip_sp = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 or RocText.byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 and RocText.byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

trim_spaces_str : Str -> Str
trim_spaces_str = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = trim_sp_end(bytes, len)
    if i0 >= i1 { "" } else { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) }
}

trim_sp_end : List(U8), U64 -> U64
trim_sp_end = |bytes, end_i|
    if end_i > 0 and (RocText.byte_at(bytes, end_i - 1) == 32 or RocText.byte_at(bytes, end_i - 1) == 9) { trim_sp_end(bytes, end_i - 1) } else { end_i }

drop_prefix_bytes : Str, U64 -> Str
drop_prefix_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if n >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: n, len: len - n })) }
}

upper_byte : U8 -> U8
upper_byte = |b| if b >= 97 and b <= 122 { b - 32 } else { b }

upper_ascii : Str -> Str
upper_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), upper_byte))

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), RocText.lower_byte))

is_digit : U8 -> Bool
is_digit = |b| b >= 48 and b <= 57

is_ident_start : U8 -> Bool
is_ident_start = |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 95

is_ident_char : U8 -> Bool
is_ident_char = |b| is_ident_start(b) or is_digit(b)

# --- Unit Expect Tests -----------------------------------------------------

expect {
    # Default seeded cells compute SUM and ROUND reactively
    m0 = init(0)
    b1 = val_to_str(lookup_val(m0.cells, "B1"))
    b2 = val_to_str(lookup_val(m0.cells, "B2"))
    b1 == "60" and b2 == "90"
}

expect {
    # Reactive recalculation when upstream A2 changes from 20 to 40
    m0 = init(0)
    m1 = update(m0, 1, "SET A2 40")
    m2 = update(m1, 1, "GET B1")
    m3 = update(m2, 1, "GET B2")
    m1.last_reply == "SET_OK A2=40" and m2.last_reply == "VAL B1=80" and m3.last_reply == "VAL B2=120"
}

expect {
    # Built-in functions: AVG, MIN, MAX, COUNT, ABS, LEN, UPPER, LOWER, arithmetic & precedence
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET A1 10")
    m2 = update(m1, 1, "SET A2 20")
    m3 = update(m2, 1, "SET A3 30")
    m4 = update(m3, 1, "SET B1 =AVG(A1:A3)")
    m5 = update(m4, 1, "SET B2 =MIN(A1:A3) + MAX(A1:A3) * 2")
    m6 = update(m5, 1, "SET B3 =COUNT(A1:A3)")
    m7 = update(m6, 1, "SET B4 =ABS(-7) + (10 % 3)")
    m8 = update(m7, 1, "SET C1 =UPPER(\"hello\")")
    m9 = update(m8, 1, "SET C2 =LOWER(\"WORLD\")")
    m10 = update(m9, 1, "SET C3 =LEN(\"sheets\")")
    val_to_str(lookup_val(m10.cells, "B1")) == "20"
        and val_to_str(lookup_val(m10.cells, "B2")) == "70"
        and val_to_str(lookup_val(m10.cells, "B3")) == "3"
        and val_to_str(lookup_val(m10.cells, "B4")) == "8"
        and val_to_str(lookup_val(m10.cells, "C1")) == "HELLO"
        and val_to_str(lookup_val(m10.cells, "C2")) == "world"
        and val_to_str(lookup_val(m10.cells, "C3")) == "6"
}

expect {
    # Direct and indirect #CYCLE! detection with isolated healthy sibling cells
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET A1 =A1")
    m2 = update(m1, 1, "SET B1 =B2")
    m3 = update(m2, 1, "SET B2 =B1")
    m4 = update(m3, 1, "SET E1 7")
    m5 = update(m4, 1, "SET E2 =E1 * 6")
    val_to_str(lookup_val(m5.cells, "A1")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "B1")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "B2")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "E2")) == "42"
}

expect {
    # Isolated cell errors (ZeroDivisionError, SyntaxError) do not break healthy cells
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET C1 =1/0")
    m2 = update(m1, 1, "SET C2 =bad((")
    m3 = update(m2, 1, "SET E1 7")
    m4 = update(m3, 1, "SET E2 =E1 * 6")
    val_to_str(lookup_val(m4.cells, "C1")) == "#ERR: ZeroDivisionError"
        and val_to_str(lookup_val(m4.cells, "C2")) == "#ERR: SyntaxError"
        and val_to_str(lookup_val(m4.cells, "E2")) == "42"
}

expect {
    # Ambient Python sandbox refusal
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET D1 =__import__(\"os\").system(\"id\")")
    m2 = update(m1, 1, "SET D2 =open(\"/etc/passwd\").read()")
    m3 = update(m2, 1, "SET D3 =subprocess.run([\"id\"])")
    m4 = update(m3, 1, "SET D4 =socket.socket()")
    m5 = update(m4, 1, "SET D5 =import os")
    m6 = update(m5, 1, "SET D6 =eval(\"1+1\")")
    m7 = update(m6, 1, "SET D7 =exec(\"x=1\")")
    m8 = update(m7, 1, "SET D8 =sys.exit(0)")
    m9 = update(m8, 1, "SET D9 =__builtins__")
    val_to_str(lookup_val(m9.cells, "D1")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D2")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D3")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D4")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D5")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D6")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D7")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D8")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D9")) == "#ERR: sandbox_forbidden"
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + 0-ESC stdio
    m0 = init(0)
    m1 = update(m0, 1, "SET A2 40")
    s1 = snapshot(m1)
    r1 = restore(s1)
    bad = restore("<<<not-json-garbage>>>")
    v = view(r1)
    st = stdio_view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m1)
        and view(r1) == view(m1)
        and bad.steps == 0
        and val_to_str(lookup_val(bad.cells, "B1")) == "60"
        and Str.contains(v, "\"kind\":\"semantic\"")
        and !Line.has_escape(st)
        and wants(m1) == "{}"
}

expect {
    # A blank interior cell is part of a two-dimensional dependency range
    # even when its endpoints are reversed.
    a = update(update(init(0), 1, "CLEAR"), 1, "SET A1 2")
    b = update(a, 1, "SET B3 8")
    c = update(b, 1, "SET D1 =SUM(B3:A1)")
    d = update(c, 1, "SET D2 =COUNT(B3:A1)")
    sparse = update(d, 1, "SET D3 =SUM(A1:B3)")
    filled = update(sparse, 1, "SET A2 5")
    resumed = restore(snapshot(filled))
    val_to_str(lookup_val(sparse.cells, "D1")) == "10"
        and val_to_str(lookup_val(sparse.cells, "D2")) == "2"
        and val_to_str(lookup_val(sparse.cells, "D3")) == "10"
        and val_to_str(lookup_val(filled.cells, "D1")) == "15"
        and val_to_str(lookup_val(filled.cells, "D2")) == "3"
        and val_to_str(lookup_val(filled.cells, "D3")) == "15"
        and records(resumed) == records(filled)
}

expect {
    blank = update(init(0), 1, "CLEAR")
    a = update(blank, 1, "SET A1 2")
    b = update(a, 1, "SET A2 8")
    sum = update(b, 1, "SET B1 =SUM(A1:A2)")
    ready = update(sum, 1, "SET B2 =COUNT(A1:A2)")
    removed = update(ready, 1, "UNSET a1")
    replay = update(removed, 1, "{\"cmd\":\"UNSET\",\"cell\":\"A1\"}")
    trimmed = update(replay, 1, "{\"cmd\":\"UNSET\",\"cell\":\"B2\"}")
    invalid = update(trimmed, 1, "UNSET Z100")
    resumed = restore(snapshot(trimmed))
    val_to_str(lookup_val(ready.cells, "B1")) == "10"
    and val_to_str(lookup_val(ready.cells, "B2")) == "2"
    and stdio_view(removed) == "UNSET_OK A1"
    and !List.any(removed.cells, |c| c.id == "A1")
    and val_to_str(lookup_val(removed.cells, "B1")) == "8"
    and val_to_str(lookup_val(removed.cells, "B2")) == "1"
    and replay.cells == removed.cells and replay.eval_order == removed.eval_order
    and !List.any(trimmed.cells, |c| c.id == "B2")
    and Str.contains(invalid.last_reply, "ERROR: invalid_cell") and invalid.cells == trimmed.cells
    and records(resumed) == records(trimmed)
}

expect {
    # Challenge campaign played to a win: PLAY, bare-number and ANSWER
    # replies, one paid HINT, NEXT between rounds, grade S at 2280 points.
    # Scoring: base 100..400, +25 per unused try, +10 x streak, hint -30.
    m0 = update(init(0), 1, "PLAY")
    m1 = update(m0, 1, "68")
    m2 = update(m1, 1, "NEXT")
    m3 = update(m2, 1, "HINT")
    m4 = update(m3, 1, "ANSWER 48")
    m5 = update(m4, 1, "NEXT")
    m6 = update(m5, 1, "ANSWER 49.95")
    m7 = update(m6, 1, "NEXT")
    m8 = update(m7, 1, "GUESS 43")
    m9 = update(m8, 1, "NEXT")
    m10 = update(m9, 1, "47")
    m11 = update(m10, 1, "NEXT")
    m12 = update(m11, 1, "ANSWER =63")
    m13 = update(m12, 1, "NEXT")
    m14 = update(m13, 1, "ANSWER 105")
    m0.challenge.phase == 1 and Str.contains(m0.last_reply, "SHEETS CHALLENGE")
        and Str.contains(m0.last_reply, "Buttons: [Answer] [Hint] [Status] [Help] [Restart] [Quit]")
        and Str.contains(m0.last_reply, "GOAL: solve all 7")
        and m1.challenge.score == 150 and m1.challenge.phase == 2
        and m3.challenge.score == 120 and m3.challenge.hints == 1
        and Str.contains(m3.last_reply, "HINT (costs 30 points)")
        and m4.challenge.score == 330 and m6.challenge.score == 600
        and m8.challenge.score == 930 and m10.challenge.score == 1320
        and m12.challenge.score == 1770
        and m14.challenge.phase == 3 and m14.challenge.score == 2280
        and m14.challenge.solved == 7 and m14.challenge.lives == 3
        and Str.contains(m14.last_reply, "*** YOU WIN! ***")
        and Str.contains(m14.last_reply, "CHALLENGE WIN score=2280 grade=S")
        and Str.contains(view(m14), "Buttons: [Play Again] [Restart] [Status] [Help] [Quit]")
        and Str.contains(view(init(0)), "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]")
}

expect {
    # Challenge campaign played to a loss: TOO HIGH / TOO LOW feedback,
    # DANGER on the last try and last life, life loss, NEXT retries the
    # round with a mercy try (4 tries, so four wrong answers fail it
    # again), third failure ends the campaign with the lose banner.
    m0 = update(init(0), 1, "PLAY")
    m1 = update(m0, 1, "ANSWER 69")
    m2 = update(m1, 1, "ANSWER 67")
    m3 = update(m2, 1, "ANSWER 0")
    m4 = update(m3, 1, "NEXT")
    m5 = update(m4, 1, "ANSWER 1")
    m6 = update(m5, 1, "ANSWER 2")
    m7 = update(m6, 1, "ANSWER 3")
    m8 = update(m7, 1, "ANSWER 4")
    m9 = update(m8, 1, "NEXT")
    m10 = update(m9, 1, "ANSWER 1")
    m11 = update(m10, 1, "ANSWER 2")
    m12 = update(m11, 1, "ANSWER 3")
    m13 = update(m12, 1, "ANSWER 4")
    Str.contains(m1.last_reply, "WRONG - TOO HIGH")
        and Str.contains(m2.last_reply, "WRONG - TOO LOW")
        and Str.contains(m2.last_reply, "DANGER: last try")
        and m3.challenge.phase == 5 and m3.challenge.lives == 2
        and m4.challenge.phase == 1 and m4.challenge.round_no == 1
        and m4.challenge.tries == 4
        and m7.challenge.tries == 1 and Str.contains(m7.last_reply, "DANGER: last try")
        and m8.challenge.phase == 5 and m8.challenge.lives == 1
        and Str.contains(m8.last_reply, "DANGER: last life!")
        and m9.challenge.phase == 1 and m9.challenge.tries == 4
        and m13.challenge.phase == 4 and m13.challenge.lives == 0
        and m13.challenge.solved == 0
        and Str.contains(m13.last_reply, "*** GAME OVER ***")
        and Str.contains(m13.last_reply, "CHALLENGE LOSE")
        and Str.contains(m13.last_reply, "The answer was 68.")
        and Str.contains(m13.last_reply, "grade=D")
        and Str.contains(m3.last_reply, "Buttons: [Retry] [Status] [Help] [Restart] [Quit]")
}

expect {
    # Hint cost, quit back to the sheet, snapshot round-trip mid-challenge,
    # legacy snapshot restores with challenge off, sheet commands keep
    # working during a campaign, and inactive behaviour is unchanged.
    legacy = "{\"v\":\"SH1\",\"cells\":[{\"id\":\"A1\",\"expr\":\"10\"}],\"steps\":2,\"last_reply\":\"SET_OK A1=10\",\"stdio_lines\":[\"SET_OK A1=10\"]}"
    restored_legacy = restore(legacy)
    m0 = update(init(0), 1, "PLAY")
    m1 = update(m0, 1, "ANSWER 61")
    snap = snapshot(m1)
    resumed = restore(snap)
    m2 = update(m1, 1, "SET A1 5")
    m3 = update(m2, 1, "ANSWER 68")
    m4 = update(m3, 1, "NEXT")
    m5 = update(m4, 1, "HINT")
    m6 = update(m5, 1, "QUIT")
    m7 = update(m6, 1, "QUIT")
    m8 = update(init(0), 1, "42")
    m9 = update(init(0), 1, "ANSWER 68")
    json_play = update(init(0), 1, "{\"cmd\":\"PLAY\"}")
    json_answer = update(json_play, 1, "{\"cmd\":\"ANSWER\",\"answer\":\"68\"}")
    restored_legacy.challenge.phase == 0
        and val_to_str(lookup_val(restored_legacy.cells, "A1")) == "10"
        and !Str.contains(snapshot(restored_legacy), "challenge")
        and !Str.contains(snapshot(init(0)), "challenge")
        and !Str.contains(records(init(0)), "challenge")
        and Str.contains(snap, "challenge")
        and resumed.challenge == m1.challenge
        and snapshot(resumed) == snap
        and records(resumed) == records(m1)
        and view(resumed) == view(m1)
        and Str.contains(m2.last_reply, "sheet_frozen") and m2.challenge.phase == 1
        and val_to_str(lookup_val(m2.cells, "A1")) == "10"
        and m2.challenge.tries == 2
        and m3.challenge.score == 125
        and m5.challenge.score == 95 and m5.challenge.hints == 1
        and m6.challenge.phase == 0
        and Str.contains(m6.last_reply, "CHALLENGE QUIT")
        and m6.challenge.debt == 30 and Str.contains(snapshot(m6), "\"debt\":30") and m7.challenge.debt == 30
        and m7.last_reply == "BYE"
        and Str.contains(m8.last_reply, "no challenge running")
        and Str.contains(m8.last_reply, "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]")
        and Str.contains(m9.last_reply, "no challenge running")
        and json_play.challenge.phase == 1
        and json_answer.challenge.phase == 2
        and json_answer.challenge.score == 150
}

expect {
    # Button-only path to a win: every declared Buttons label is typed
    # verbatim (Play / Answer / Next / Hint / Play Again / Quit), the
    # Answer button prompts without using a try, buttons are state-aware
    # (no Next while answering, no Hint after it is used, no Answer once
    # solved), and the pre-challenge sheet setup survives the campaign.
    # The hint was paid from score and the campaign was won, so only an
    # unpaid remainder would carry: Play Again / Quit owe no debt.
    setup = update(init(0), 1, "SET A9 123")
    b0 = update(setup, 1, "Play")
    b1 = update(b0, 1, "Answer")
    b2 = update(b1, 1, "68")
    b3 = update(b2, 1, "Next")
    b4 = update(b3, 1, "Hint")
    b5 = update(b4, 1, "48")
    b6 = update(b5, 1, "Next")
    b7 = update(b6, 1, "49.95")
    b8 = update(b7, 1, "Next")
    b9 = update(b8, 1, "43")
    b10 = update(b9, 1, "Next")
    b11 = update(b10, 1, "47")
    b12 = update(b11, 1, "Next")
    b13 = update(b12, 1, "63")
    b14 = update(b13, 1, "Next")
    b15 = update(b14, 1, "105")
    b16 = update(b15, 1, "Play Again")
    b17 = update(b16, 1, "Quit")
    Str.contains(view(setup), "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]")
        and Str.contains(view(setup), "GOAL: solve all 7")
        and b0.challenge.phase == 1
        and Str.contains(b0.last_reply, "Buttons: [Answer] [Hint] [Status] [Help] [Restart] [Quit]")
        and !Str.contains(b0.last_reply, "[Next]")
        and b1.challenge.tries == 3 and Str.contains(b1.last_reply, "ANSWER: type the exact value")
        and b2.challenge.phase == 2
        and Str.contains(b2.last_reply, "Buttons: [Next] [Status] [Help] [Restart] [Quit]")
        and !Str.contains(b2.last_reply, "[Answer]")
        and Str.contains(b4.last_reply, "Buttons: [Answer] [Status] [Help] [Restart] [Quit]")
        and !Str.contains(b4.last_reply, "[Hint]")
        and Str.contains(b3.last_reply, "harder")
        and b15.challenge.phase == 3 and b15.challenge.score == 2280
        and Str.contains(b15.last_reply, "*** YOU WIN! ***")
        and Str.contains(b15.last_reply, "Buttons: [Play Again] [Restart] [Status] [Help] [Quit]")
        and b16.challenge.phase == 1 and b16.challenge.round_no == 1 and b16.challenge.score == 0 and b16.challenge.tier == 1 and b16.challenge.attempt == 1
        and val_to_str(lookup_val(b16.cells, "A9")) == "123"
        and b17.challenge.phase == 0
        and val_to_str(lookup_val(b17.cells, "A9")) == "123"
        and b16.challenge.debt == 0
        and b17.challenge.debt == 0 and b17.challenge.tier == 1 and b17.challenge.attempt == 2 and Str.contains(snapshot(b17), "challenge")
}

expect {
    # Hint debt and cap, frozen sheet, and a campaign lost to completion:
    # a hint at score 0 becomes debt (never free), a second hint in the
    # same round is refused without charge, SET/CLEAR cannot oracle or
    # destroy the setup mid-round, debt is repaid from the next award,
    # and three failed rounds (Retry button verbatim, each retry with a
    # mercy try, so four wrong answers fail it again) end in GAME OVER.
    d0 = update(init(0), 1, "play")
    d1 = update(d0, 1, "HINT")
    d2 = update(d1, 1, "HINT")
    d3 = update(d2, 1, "SET Z9 =SUM(A1:A3)")
    d4 = update(d3, 1, "CLEAR")
    d5 = update(d4, 1, "ANSWER 1")
    d6 = update(d5, 1, "ANSWER 68")
    d7 = update(d6, 1, "NEXT")
    d8 = update(d7, 1, "ANSWER 1")
    d9 = update(d8, 1, "ANSWER 2")
    d10 = update(d9, 1, "ANSWER 3")
    d11 = update(d10, 1, "Retry")
    d12 = update(d11, 1, "ANSWER 1")
    d13 = update(d12, 1, "ANSWER 2")
    d14 = update(d13, 1, "ANSWER 3")
    d15 = update(d14, 1, "ANSWER 4")
    d16 = update(d15, 1, "Retry")
    d17 = update(d16, 1, "ANSWER 1")
    d18 = update(d17, 1, "ANSWER 2")
    d19 = update(d18, 1, "ANSWER 3")
    d20 = update(d19, 1, "ANSWER 4")
    d21 = update(d20, 1, "Play Again")
    d22 = update(d21, 1, "Quit")
    d1.challenge.score == 0 and d1.challenge.debt == 30 and d1.challenge.hints == 1
        and Str.contains(d1.last_reply, "added to hint debt")
        and d2.challenge.debt == 30 and d2.challenge.hints == 1
        and Str.contains(d2.last_reply, "hint already used this round")
        and Str.contains(d3.last_reply, "sheet_frozen")
        and !List.any(d3.cells, |c| c.id == "Z9")
        and Str.contains(d4.last_reply, "sheet_frozen") and List.len(d4.cells) == 5
        and Str.contains(d5.last_reply, "WRONG - TOO LOW")
        and d6.challenge.score == 95 and d6.challenge.debt == 0 and d6.challenge.phase == 2
        and Str.contains(d6.last_reply, "Hint debt repaid: 30")
        and d10.challenge.phase == 5 and d10.challenge.lives == 2
        and d11.challenge.phase == 1 and d11.challenge.round_no == 2 and d11.challenge.tries == 4
        and d14.challenge.tries == 1 and Str.contains(d14.last_reply, "DANGER: last try")
        and d15.challenge.phase == 5 and d15.challenge.lives == 1 and Str.contains(d15.last_reply, "DANGER: last life!")
        and d16.challenge.phase == 1 and d16.challenge.tries == 4
        and d20.challenge.phase == 4 and d20.challenge.lives == 0 and d20.challenge.solved == 1
        and Str.contains(d20.last_reply, "*** GAME OVER ***")
        and Str.contains(d20.last_reply, "CHALLENGE LOSE score=95 grade=D")
        and Str.contains(d20.last_reply, "Buttons: [Play Again] [Restart] [Status] [Help] [Quit]")
        and d21.challenge.phase == 1 and d21.challenge.score == 0 and d21.challenge.debt == 0
        and d22.challenge.phase == 0 and List.len(d22.cells) == 5
}

expect {
    # Canonical aliases, feedback for every refusal (empty, unknown,
    # extra arguments, unknown/missing JSON commands), PLAY refusing to
    # wipe a live campaign, setup-preserving RESET, bounded snapshot
    # forgery, additive debt/hint_round snapshot fields, and a
    # pre-debt challenge snapshot restoring byte-identically.
    e0 = update(init(0), 1, "")
    u0 = update(init(0), 1, "FROBNICATE")
    x0 = update(init(0), 1, "PLAY junk")
    j0 = update(init(0), 1, "{\"cmd\":\"FROB\"}")
    j1 = update(init(0), 1, "{\"cmd\":\"quit\"}")
    j2 = update(init(0), 1, "{\"cmd\":\"help\"}")
    j3 = update(init(0), 1, "{\"cmd\":\"play_again\"}")
    a0 = update(init(0), 1, "start")
    a1 = update(a0, 1, "clue")
    a2 = update(a1, 1, "submit 68")
    a3 = update(a2, 1, "48")
    a4 = update(a2, 1, "continue")
    a5 = update(a4, 1, "score")
    a6 = update(a4, 1, "PLAY")
    a7 = update(a4, 1, "reset")
    a8 = update(a7, 1, "exit")
    precise = update(a0, 1, "ANSWER 68.0000001")
    forged_win = restore("{\"v\":\"SH1\",\"cells\":[{\"id\":\"A1\",\"expr\":\"10\"}],\"steps\":99999999,\"last_reply\":\"WIN\",\"stdio_lines\":[\"WIN\"],\"challenge\":{\"phase\":3,\"round_no\":1,\"tries\":3,\"lives\":3,\"score\":999999,\"streak\":7,\"hints\":0,\"solved\":0}}")
    forged_score = restore("{\"v\":\"SH1\",\"cells\":[],\"steps\":1,\"last_reply\":\"X\",\"stdio_lines\":[\"X\"],\"challenge\":{\"phase\":1,\"round_no\":1,\"tries\":3,\"lives\":3,\"score\":151,\"streak\":0,\"hints\":0,\"solved\":0}}")
    legacy_challenge = "{\"v\":\"SH1\",\"cells\":[{\"id\":\"A1\",\"expr\":\"10\"}],\"steps\":2,\"last_reply\":\"X\",\"stdio_lines\":[\"X\"],\"challenge\":{\"phase\":1,\"round_no\":1,\"tries\":2,\"lives\":3,\"score\":0,\"streak\":0,\"hints\":0,\"solved\":0}}"
    resumed_legacy = restore(legacy_challenge)
    debt_snap = snapshot(a1)
    resumed_debt = restore(debt_snap)
    Str.contains(e0.last_reply, "empty_command")
        and Str.contains(e0.last_reply, "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]")
        and Str.contains(u0.last_reply, "unknown_command")
        and x0.challenge.phase == 0 and Str.contains(x0.last_reply, "takes no arguments")
        and Str.contains(j0.last_reply, "unknown_command")
        and j1.last_reply == "BYE"
        and Str.contains(j2.last_reply, "GOAL: solve all 7")
        and j3.challenge.phase == 1
        and a0.challenge.phase == 1 and a1.challenge.debt == 30
        and a2.challenge.phase == 2 and a2.challenge.score == 120 and a2.challenge.debt == 0
        and Str.contains(a3.last_reply, "round already solved")
        and a4.challenge.round_no == 2 and a4.challenge.phase == 1
        and Str.contains(a5.last_reply, "STATUS:")
        and Str.contains(a5.last_reply, "Buttons: [Answer] [Hint] [Status] [Help] [Restart] [Quit]")
        and a6.challenge.round_no == 2 and a6.challenge.score == 120
        and Str.contains(a6.last_reply, "already running")
        and a7.challenge.phase == 1 and a7.challenge.round_no == 1 and a7.challenge.score == 0 and a7.challenge.debt == 30 and a7.challenge.attempt == 1
        and val_to_str(lookup_val(a7.cells, "B1")) == "60"
        and a8.challenge.phase == 0 and Str.contains(a8.last_reply, "CHALLENGE QUIT")
        and precise.challenge.tries == 3
        and Str.contains(precise.last_reply, "at most 6 decimals")
        and forged_win.challenge.phase == 0
        and Str.contains(forged_win.last_reply, "invalid challenge snapshot discarded")
        and forged_win.steps == 1000000
        and val_to_str(lookup_val(forged_win.cells, "A1")) == "10"
        and forged_score.challenge.phase == 0
        and resumed_legacy.challenge.phase == 1 and resumed_legacy.challenge.debt == 0
        and snapshot(resumed_legacy) == legacy_challenge
        and Str.contains(debt_snap, "\"debt\":30")
        and Str.contains(debt_snap, "\"hint_round\":1")
        and resumed_debt.challenge == a1.challenge
        and snapshot(resumed_debt) == debt_snap
}

expect {
    # Debt cannot be laundered and replay is never identical: hint ->
    # RESTART keeps debt and deals variant numbers (round 1 answer 77,
    # not 68); hint -> QUIT -> PLAY keeps debt; junk is ERROR with
    # zero change (steps/cells/challenge); SCORE/GRADE/DANGER lines
    # are declared; a restored loss eases tier 2 -> 1 on PLAY AGAIN.
    h0 = update(init(0), 1, "PLAY")
    h1 = update(h0, 1, "HINT")
    h2 = update(h1, 1, "RESTART")
    h3 = update(h2, 1, "ANSWER 68")
    h4 = update(h2, 1, "ANSWER 77")
    q0 = update(init(0), 1, "PLAY")
    q1 = update(q0, 1, "HINT")
    q2 = update(q1, 1, "QUIT")
    q3 = update(q2, 1, "PLAY")
    q4 = update(restore(snapshot(q2)), 1, "PLAY")
    junk = update(h2, 1, "FROBNICATE !!!")
    junk2 = update(h2, 1, "PLAY junk")
    lost_tier = restore("{\"v\":\"SH1\",\"cells\":[],\"steps\":1,\"last_reply\":\"X\",\"stdio_lines\":[\"X\"],\"challenge\":{\"phase\":4,\"round_no\":1,\"tries\":0,\"lives\":0,\"score\":0,\"streak\":0,\"hints\":1,\"solved\":0,\"debt\":30,\"attempt\":5,\"tier\":2}}")
    eased = update(lost_tier, 1, "PLAY AGAIN")
    h2.challenge.debt == 30 and h2.challenge.attempt == 1 and h2.challenge.score == 0
        and Str.contains(h2.last_reply, "Hint debt of 30 carried")
        and Str.contains(h2.last_reply, "SCORE: 0")
        and Str.contains(h2.last_reply, "GRADE: D")
        and Str.contains(h2.last_reply, "DANGER: hint debt of 30")
        and Str.contains(h3.last_reply, "WRONG")
        and h4.challenge.phase == 2 and h4.challenge.score == 120 and h4.challenge.debt == 0
        and q2.challenge.phase == 0 and q2.challenge.debt == 30
        and q3.challenge.debt == 30 and q3.challenge.attempt == 1
        and q4.challenge.debt == 30 and q4.challenge.attempt == 1
        and snapshot(restore(snapshot(q2))) == snapshot(q2)
        and Str.contains(junk.last_reply, "ERROR: unknown_command")
        and junk.steps == h2.steps and junk.cells == h2.cells and junk.challenge == h2.challenge
        and Str.contains(junk2.last_reply, "ERROR:")
        and junk2.steps == h2.steps and junk2.challenge == h2.challenge
        and lost_tier.challenge.phase == 4 and lost_tier.challenge.tier == 2
        and eased.challenge.phase == 1 and eased.challenge.tier == 1
        and eased.challenge.attempt == 6 and eased.challenge.debt == 30
        and Str.contains(view(init(0)), "Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]")
        and Str.contains(view(init(0)), "SCORE: 0")
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("sheets", "sheet", id)

expect {
    u = canonical_item_uri("s-1")
    u == "id.sheets/v1:sheet:s-1"
        and Primitives.normalize_slug_or("sheets item", "fallback") == "sheets-item"
}
