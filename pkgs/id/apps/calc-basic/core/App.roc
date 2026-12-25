import lib.Ui
import lib.Line
import lib.RocJson

## calc-basic: an exact base-10 calculator (Starter Conformance Library
## calculator family, slice 1 of #21551).
##
## Arithmetic runs on Roc `Dec` (128-bit fixed point, 18 decimal places), so
## `0.1 + 0.2` is exactly `0.3`. The app is pure (L1): it asks the host for
## nothing, and the same `update` drives every platform.
##
## Line protocol (identical on every surface):
## - any expression, e.g. `2 + 2`, `(1 + 2) * 3`, `50 * 10%`, `ans / 4`
##   (`+ - * /`, unary minus, parentheses, postfix `%` divides by 100,
##   `ans` is the last result, `mem` is the memory register)
## - `eval <expression>`  the same, spelled as a command
## - `mc` `mr` `m+` `m-`  memory clear, recall, add, subtract (on `ans`)
## - `clear`              reset `ans` and the tape, keep memory
## - `ac`                 reset everything
## - `challenge` `check` `hint` `next`  scored target rounds (see below)
## - `reset` `help`/`usage`
##
## Commands are exact and case-insensitive (so the declared [Challenge]
## style buttons work verbatim on text and terminal surfaces alike); a
## zero-argument command with extra words, an unknown word, and empty
## input all report an error instead of acting or staying silent.
##
## Every value stays within +/- 10^19; a result outside that range is an
## overflow error, never a crash, and division by zero is an error.

Token : [Num(Dec), Plus, Minus, Times, Divide, Percent, LParen, RParen, Ans, Mem]

Parsed : { value : Dec, next : U64 }

Ctx : { ans : Dec, mem : Dec }

Entry : { expr : Str, result : Str }

Model : {
    ans : Dec,
    mem : Dec,
    tape : List(Entry),
    steps : U64,
    game : Str,
    last_msg : Str,
}

max_tape : U64
max_tape = 8

max_input : U64
max_input = 160

max_number_len : U64
max_number_len = 32

limit : Dec
limit = 10000000000000000000.0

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

init : U64 -> Model
init = |_seed| { ans: 0.0, mem: 0.0, tape: [], steps: 0, game: "", last_msg: "READY calc-basic" }

help_text : Str
help_text = "COMMANDS: eval <expr> | <expr> | m+ | m- | mr | mc | clear | ac | challenge | check | hint | next | reset | help | usage (exact, case-insensitive)"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = ascii_lower(Str.trim(Line.format_line(raw_ev)))
    cmd = Line.parse_line(line)
    if line == "" {
        with_msg(model, "ERROR empty input - type an expression or help.")
    } else if is_zero_arg(cmd.command) and line != cmd.command {
        with_msg(model, "ERROR that command takes no arguments - type it alone, or help.")
    } else if is_alpha_word(cmd.command) and cmd.command != "ans" and cmd.command != "mem" and cmd.command != "eval" and !is_zero_arg(cmd.command) {
        with_msg(model, "ERROR unknown command - type help for commands.")
    } else {
        match cmd.command {
        "" => calculate(model, line)
        "reset" => init(0)
        "challenge" => challenge_cmd(model, "challenge")
        "check" => challenge_cmd(model, "check")
        "hint" => challenge_cmd(model, "hint")
        "next" => challenge_cmd(model, "next")
        "help" => with_msg(model, help_text)
        "usage" => with_msg(model, help_text)
        "clear" => { ans: 0.0, mem: model.mem, tape: [], steps: model.steps + 1, game: clear_fresh(model.game), last_msg: "CLEARED" }
        "ac" => { ans: 0.0, mem: 0.0, tape: [], steps: model.steps + 1, game: clear_fresh(model.game), last_msg: "ALL CLEARED" }
        "mc" => { ans: model.ans, mem: 0.0, tape: model.tape, steps: model.steps + 1, game: model.game, last_msg: "MEMORY 0" }
        "mr" => {
            shown = fmt_dec(model.mem)
            {
                ans: model.mem,
                mem: model.mem,
                tape: push_tape(model.tape, { expr: "mr", result: shown }),
                steps: model.steps + 1,
                game: mark_fresh(model), last_msg: "RESULT ${shown}",
            }
        }
        "m+" => memory_apply(model, add_c(model.mem, model.ans))
        "m-" => memory_apply(model, sub_c(model.mem, model.ans))
        "eval" => calculate(model, Str.trim(rest_after_command(line)))
        _ => calculate(model, line)
        }
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, game: model.game, last_msg: msg }

## ASCII-lowercase so declared buttons ([Challenge], [Check], ...) and
## typed commands match verbatim on every surface.
ascii_lower : Str -> Str
ascii_lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

is_zero_arg : Str -> Bool
is_zero_arg = |word| List.contains(["reset", "challenge", "check", "hint", "next", "help", "usage", "clear", "ac", "mc", "mr", "m+", "m-"], word)

is_alpha_word : Str -> Bool
is_alpha_word = |word| {
    bytes = Str.to_utf8(word)
    !List.is_empty(bytes) and List.all(bytes, is_alpha)
}

memory_apply : Model, Try(Dec, Str) -> Model
memory_apply = |model, outcome| match outcome {
    Ok(mem) => { ans: model.ans, mem, tape: model.tape, steps: model.steps + 1, game: model.game, last_msg: "MEMORY ${fmt_dec(mem)}" }
    Err(code) => { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, game: model.game, last_msg: error_msg(code) }
}

calculate : Model, Str -> Model
calculate = |model, expr| match evaluate(expr, { ans: model.ans, mem: model.mem }) {
    Ok(value) => {
        shown = fmt_dec(value)
        {
            ans: value,
            mem: model.mem,
            tape: push_tape(model.tape, { expr, result: shown }),
            steps: model.steps + 1,
            game: mark_fresh(model), last_msg: "RESULT ${shown}",
        }
    }
    Err(code) => { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, game: model.game, last_msg: error_msg(code) }
}

push_tape : List(Entry), Entry -> List(Entry)
push_tape = |tape, entry| List.take_last(List.append(tape, entry), max_tape)

error_msg : Str -> Str
error_msg = |code| match code {
    "DIV0" => "ERROR division by zero"
    "OVERFLOW" => "ERROR overflow"
    "EMPTY" => "ERROR empty expression"
    "TOOLONG" => "ERROR expression too long"
    _ => "ERROR syntax"
}

## Evaluate one expression against the current `ans` and memory.
evaluate : Str, Ctx -> Try(Dec, Str)
evaluate = |text, ctx| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len > max_input {
        Err("TOOLONG")
    } else {
        match tokenize(bytes, 0, len, []) {
            Err(code) => Err(code)
            Ok(toks) => {
                if List.is_empty(toks) {
                    Err("EMPTY")
                } else {
                    match parse_expr(toks, 0, ctx) {
                        Err(code) => Err(code)
                        Ok(parsed) => if parsed.next == List.len(toks) { Ok(parsed.value) } else { Err("SYNTAX") }
                    }
                }
            }
        }
    }
}

tokenize : List(U8), U64, U64, List(Token) -> Try(List(Token), Str)
tokenize = |bytes, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == 32 {
            tokenize(bytes, idx + 1, len, acc)
        } else if b == 43 {
            tokenize(bytes, idx + 1, len, List.append(acc, Plus))
        } else if b == 45 {
            tokenize(bytes, idx + 1, len, List.append(acc, Minus))
        } else if b == 42 {
            tokenize(bytes, idx + 1, len, List.append(acc, Times))
        } else if b == 47 {
            tokenize(bytes, idx + 1, len, List.append(acc, Divide))
        } else if b == 37 {
            tokenize(bytes, idx + 1, len, List.append(acc, Percent))
        } else if b == 40 {
            tokenize(bytes, idx + 1, len, List.append(acc, LParen))
        } else if b == 41 {
            tokenize(bytes, idx + 1, len, List.append(acc, RParen))
        } else if is_number_byte(b) {
            stop = scan_while(bytes, idx, len, is_number_byte)
            if stop - idx > max_number_len {
                Err("SYNTAX")
            } else {
                text = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
                match Dec.from_str(text) {
                    Ok(value) => if abs_dec(value) > limit { Err("OVERFLOW") } else { tokenize(bytes, stop, len, List.append(acc, Num(value))) }
                    Err(_) => Err("SYNTAX")
                }
            }
        } else if is_alpha(b) {
            stop = scan_while(bytes, idx, len, is_alpha)
            word = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
            match word {
                "ans" => tokenize(bytes, stop, len, List.append(acc, Ans))
                "mem" => tokenize(bytes, stop, len, List.append(acc, Mem))
                _ => Err("SYNTAX")
            }
        } else {
            Err("SYNTAX")
        }
    }
}

is_number_byte : U8 -> Bool
is_number_byte = |b| (b >= 48 and b <= 57) or b == 46

is_alpha : U8 -> Bool
is_alpha = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90)

scan_while : List(U8), U64, U64, (U8 -> Bool) -> U64
scan_while = |bytes, idx, len, pred| {
    if idx >= len {
        idx
    } else if pred(List.get(bytes, idx) ?? 0) {
        scan_while(bytes, idx + 1, len, pred)
    } else {
        idx
    }
}

## expr := term (('+' | '-') term)*
parse_expr : List(Token), U64, Ctx -> Try(Parsed, Str)
parse_expr = |toks, idx, ctx| match parse_term(toks, idx, ctx) {
    Ok(first) => expr_rest(toks, first, ctx)
    Err(code) => Err(code)
}

expr_rest : List(Token), Parsed, Ctx -> Try(Parsed, Str)
expr_rest = |toks, acc, ctx| match List.get(toks, acc.next) {
    Ok(Plus) => match combine(parse_term(toks, acc.next + 1, ctx), acc.value, add_c) {
        Ok(next) => expr_rest(toks, next, ctx)
        Err(code) => Err(code)
    }
    Ok(Minus) => match combine(parse_term(toks, acc.next + 1, ctx), acc.value, sub_c) {
        Ok(next) => expr_rest(toks, next, ctx)
        Err(code) => Err(code)
    }
    _ => Ok(acc)
}

## term := unary (('*' | '/') unary)*
parse_term : List(Token), U64, Ctx -> Try(Parsed, Str)
parse_term = |toks, idx, ctx| match parse_unary(toks, idx, ctx) {
    Ok(first) => term_rest(toks, first, ctx)
    Err(code) => Err(code)
}

term_rest : List(Token), Parsed, Ctx -> Try(Parsed, Str)
term_rest = |toks, acc, ctx| match List.get(toks, acc.next) {
    Ok(Times) => match combine(parse_unary(toks, acc.next + 1, ctx), acc.value, mul_c) {
        Ok(next) => term_rest(toks, next, ctx)
        Err(code) => Err(code)
    }
    Ok(Divide) => match combine(parse_unary(toks, acc.next + 1, ctx), acc.value, div_c) {
        Ok(next) => term_rest(toks, next, ctx)
        Err(code) => Err(code)
    }
    _ => Ok(acc)
}

## unary := ('-' | '+') unary | primary '%'*
parse_unary : List(Token), U64, Ctx -> Try(Parsed, Str)
parse_unary = |toks, idx, ctx| match List.get(toks, idx) {
    Ok(Minus) => match parse_unary(toks, idx + 1, ctx) {
        Ok(inner) => Ok({ value: 0.0 - inner.value, next: inner.next })
        Err(code) => Err(code)
    }
    Ok(Plus) => parse_unary(toks, idx + 1, ctx)
    _ => match parse_primary(toks, idx, ctx) {
        Ok(inner) => Ok(postfix(toks, inner))
        Err(code) => Err(code)
    }
}

postfix : List(Token), Parsed -> Parsed
postfix = |toks, acc| match List.get(toks, acc.next) {
    Ok(Percent) => postfix(toks, { value: acc.value / 100.0, next: acc.next + 1 })
    _ => acc
}

## primary := number | 'ans' | 'mem' | '(' expr ')'
parse_primary : List(Token), U64, Ctx -> Try(Parsed, Str)
parse_primary = |toks, idx, ctx| match List.get(toks, idx) {
    Ok(Num(value)) => Ok({ value, next: idx + 1 })
    Ok(Ans) => Ok({ value: ctx.ans, next: idx + 1 })
    Ok(Mem) => Ok({ value: ctx.mem, next: idx + 1 })
    Ok(LParen) => match parse_expr(toks, idx + 1, ctx) {
        Ok(inner) => match List.get(toks, inner.next) {
            Ok(RParen) => Ok({ value: inner.value, next: inner.next + 1 })
            _ => Err("SYNTAX")
        }
        Err(code) => Err(code)
    }
    _ => Err("SYNTAX")
}

combine : Try(Parsed, Str), Dec, (Dec, Dec -> Try(Dec, Str)) -> Try(Parsed, Str)
combine = |rhs, lhs, op| match rhs {
    Ok(right) => match op(lhs, right.value) {
        Ok(value) => Ok({ value, next: right.next })
        Err(code) => Err(code)
    }
    Err(code) => Err(code)
}

abs_dec : Dec -> Dec
abs_dec = |x| if x < 0.0 { 0.0 - x } else { x }

## Every operand is within +/- limit (10^19), far below Dec's ~1.7 * 10^20
## maximum, so a sum or difference cannot overflow before this check.
checked : Dec -> Try(Dec, Str)
checked = |x| if abs_dec(x) > limit { Err("OVERFLOW") } else { Ok(x) }

add_c : Dec, Dec -> Try(Dec, Str)
add_c = |a, b| checked(a + b)

sub_c : Dec, Dec -> Try(Dec, Str)
sub_c = |a, b| checked(a - b)

mul_c : Dec, Dec -> Try(Dec, Str)
mul_c = |a, b| {
    left = abs_dec(a)
    right = abs_dec(b)
    if left > 1.0 and right > limit / left {
        Err("OVERFLOW")
    } else {
        checked(a * b)
    }
}

div_c : Dec, Dec -> Try(Dec, Str)
div_c = |a, b| {
    if b == 0.0 {
        Err("DIV0")
    } else {
        divisor = abs_dec(b)
        if divisor < 1.0 and abs_dec(a) > limit * divisor {
            Err("OVERFLOW")
        } else {
            checked(a / b)
        }
    }
}

## Render a Dec without trailing fractional zeros: 10.0 -> "10", 0.50 -> "0.5".
fmt_dec : Dec -> Str
fmt_dec = |value| {
    bytes = Str.to_utf8(Dec.to_str(value))
    has_point = List.any(bytes, |b| b == 46)
    trimmed = if has_point { drop_trailing_fraction(bytes) } else { bytes }
    text = Str.from_utf8_lossy(trimmed)
    if text == "-0" { "0" } else { text }
}

drop_trailing_fraction : List(U8) -> List(U8)
drop_trailing_fraction = |bytes| match List.last(bytes) {
    Ok(b) => if b == 48 { drop_trailing_fraction(List.drop_last(bytes, 1)) } else if b == 46 { List.drop_last(bytes, 1) } else { bytes }
    Err(_) => bytes
}

## Text after the first space of the raw line (the command word removed).
rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = scan_while(bytes, 0, len, |b| b != 32)
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

with_game : Model, Str, Str -> Model
with_game = |model, game, msg| { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, game, last_msg: msg }

## ---- challenge mode (lane TR, second pass lane WE) ----------------------
## `game` encodes "round:score:lives:state:hints:fresh" (state 0 playing,
## 1 won, 2 lost; empty = calculator only). Legacy 4-field snapshots
## ("round:score:lives:state") restore with hints/fresh defaulting to 0.
## Use the calculator freely, then `check` submits the current display:
## only an expression entered *this round* counts (fresh), so a result
## staged before the round started cannot win it. A wrong check costs a
## life; the first `hint` each round honestly costs 25 off that round's
## payout (even at score 0; repeats are free and say so); winning banks
## 100 + 25 per remaining life minus any hint debt, with a grade; `next`
## escalates after a win (targets scale every 5-round cycle) and retries
## the same round after a loss.
game_num : Str, U64 -> U64
game_num = |g, idx| U64.from_str(List.get(Str.split_on(g, ":"), idx) ?? "0") ?? 0

game_round : Model -> U64
game_round = |model| game_num(model.game, 0)

game_score : Model -> U64
game_score = |model| game_num(model.game, 1)

game_lives : Model -> U64
game_lives = |model| game_num(model.game, 2)

game_state : Model -> U64
game_state = |model| game_num(model.game, 3)

game_hints : Model -> U64
game_hints = |model| game_num(model.game, 4)

game_fresh : Model -> U64
game_fresh = |model| game_num(model.game, 5)

make_game : U64, U64, U64, U64, U64, U64 -> Str
make_game = |round, score, lives, state, hints, fresh| "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${hints.to_str()}:${fresh.to_str()}"

## A successful entry during an open round earns fresh credit; clearing
## the tape revokes it. Outside a round the game string is untouched.
mark_fresh : Model -> Str
mark_fresh = |model| if model.game != "" and game_state(model) == 0 {
    make_game(game_round(model), game_score(model), game_lives(model), 0, game_hints(model), 1)
} else {
    model.game
}

clear_fresh : Str -> Str
clear_fresh = |g| if g == "" {
    ""
} else {
    make_game(game_num(g, 0), game_num(g, 1), game_num(g, 2), game_num(g, 3), game_num(g, 4), 0)
}

## Restored game strings are validated: a malformed or impossible round
## (round 0 would underflow the prompt cycle) falls back to calculator
## only, exactly like a legacy snapshot with no game field at all.
sanitize_game : Str -> Str
sanitize_game = |g| if g == "" {
    ""
} else {
    round = game_num(g, 0)
    score = game_num(g, 1)
    lives = game_num(g, 2)
    state = game_num(g, 3)
    hints = if game_num(g, 4) > 1 { 1 } else { game_num(g, 4) }
    fresh = if game_num(g, 5) > 1 { 1 } else { game_num(g, 5) }
    if round == 0 or round > 10000 or state > 2 or lives > 3 or (state != 2 and lives == 0) {
        ""
    } else {
        make_game(round, score, lives, state, hints, fresh)
    }
}

grade_for : U64, U64 -> Str
grade_for = |lives, hints| if lives == 3 and hints == 0 {
    "S"
} else if lives == 3 or (lives == 2 and hints == 0) {
    "A"
} else if lives == 2 or (lives == 1 and hints == 0) {
    "B"
} else {
    "C"
}

challenge_line : Model -> Str
challenge_line = |model| if model.game == "" {
    "GOAL: press [Challenge] for a scored target round. [Challenge] [Check] [Hint] [Next] [Help]"
} else if game_state(model) == 1 {
    "GOAL round ${game_round(model).to_str()} WON score ${game_score(model).to_str()} grade ${grade_for(game_lives(model), game_hints(model))} - [Next] for a harder round. [Challenge] [Check] [Hint] [Next] [Help]"
} else if game_state(model) == 2 {
    "GOAL round ${game_round(model).to_str()} LOST score ${game_score(model).to_str()} - [Next] to retry the round. [Challenge] [Check] [Hint] [Next] [Help]"
} else {
    "GOAL round ${game_round(model).to_str()}: ${challenge_prompt(game_round(model))} Score ${game_score(model).to_str()} lives ${game_lives(model).to_str()}${if game_hints(model) == 1 { " hint -25 pending" } else { "" }}${if game_lives(model) == 1 { " DANGER last life" } else { "" }} [Challenge] [Check] [Hint] [Next] [Help]"
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, cmd| match cmd {
    "challenge" => if model.game != "" and game_state(model) == 0 {
        with_game(model, model.game, "CHALLENGE already open round ${game_round(model).to_str()}: ${challenge_prompt(game_round(model))} Use check to submit; reset abandons the run.")
    } else if model.game == "" {
        with_game(model, make_game(1, 0, 3, 0, 0, 0), "CHALLENGE round 1: ${challenge_prompt(1)} Then check.")
    } else {
        with_game(model, make_game(1, 0, 3, 0, 0, 0), "CHALLENGE new game, score reset, round 1: ${challenge_prompt(1)} Then check.")
    }
    "next" => if model.game == "" {
        with_game(model, make_game(1, 0, 3, 0, 0, 0), "CHALLENGE round 1: ${challenge_prompt(1)} Then check.")
    } else if game_state(model) == 2 {
        round = game_round(model)
        with_game(model, make_game(round, game_score(model), 3, 0, 0, 0), "CHALLENGE retry round ${round.to_str()}: ${challenge_prompt(round)} Then check.")
    } else if game_state(model) == 1 {
        round = game_round(model) + 1
        with_game(model, make_game(round, game_score(model), 3, 0, 0, 0), "CHALLENGE round ${round.to_str()}: ${challenge_prompt(round)} Then check.")
    } else {
        with_game(model, model.game, "CHALLENGE still open: ${challenge_prompt(game_round(model))} Use check to submit.")
    }
    "hint" => if model.game != "" and game_state(model) == 0 {
        if game_hints(model) == 1 {
            with_game(model, model.game, "HINT (already paid, no extra cost): ${challenge_hint(game_round(model))}")
        } else {
            with_game(model, make_game(game_round(model), game_score(model), game_lives(model), 0, 1, game_fresh(model)), "HINT (-25 from this round's payout): ${challenge_hint(game_round(model))}")
        }
    } else if model.game != "" and game_state(model) == 1 {
        with_game(model, model.game, "HINT: round already won - next for a harder round.")
    } else if model.game != "" {
        with_game(model, model.game, "HINT: round lost - next to retry it.")
    } else {
        with_game(model, model.game, "HINT: start with challenge first.")
    }
    _ => if model.game == "" or game_state(model) != 0 {
        with_game(model, model.game, "CHECK: no open challenge - start with challenge or next.")
    } else if game_fresh(model) == 0 {
        with_game(model, model.game, "CHECK: enter a fresh expression this round first - no life lost. ${challenge_prompt(game_round(model))}")
    } else if challenge_met(model) {
        payout = 100 + 25 * game_lives(model) - 25 * game_hints(model)
        score = game_score(model) + payout
        with_game(model, make_game(game_round(model), score, game_lives(model), 1, game_hints(model), game_fresh(model)), "CHALLENGE WON round ${game_round(model).to_str()} score ${score.to_str()} grade ${grade_for(game_lives(model), game_hints(model))} - next for a harder round.")
    } else if game_lives(model) <= 1 {
        with_game(model, make_game(game_round(model), game_score(model), 0, 2, game_hints(model), game_fresh(model)), "CHALLENGE LOST round ${game_round(model).to_str()} score ${game_score(model).to_str()} - next to retry the round.")
    } else {
        lives = game_lives(model) - 1
        with_game(model, make_game(game_round(model), game_score(model), lives, 0, game_hints(model), game_fresh(model)), "CHECK wrong - ${lives.to_str()} ${if lives == 1 { "life" } else { "lives" }} left.${if lives == 1 { " DANGER last life." } else { "" }} ${challenge_prompt(game_round(model))}")
    }
}

## Five target kinds cycle, scaling up each cycle so `next` after a win
## keeps escalating: round 6 wants 52, round 7 wants 0.6, and so on.
round_or_1 : U64 -> U64
round_or_1 = |round| if round == 0 { 1 } else { round }

challenge_cycle : U64 -> U64
challenge_cycle = |round| (round_or_1(round) - 1) / 5

challenge_kind : U64 -> U64
challenge_kind = |round| (round_or_1(round) - 1) % 5

challenge_target : U64 -> Str
challenge_target = |round| {
    cycle = challenge_cycle(round)
    match challenge_kind(round) {
        0 => U64.to_str(42 + 10 * cycle)
        1 => {
            tenths = 3 * (cycle + 1)
            if tenths % 10 == 0 { U64.to_str(tenths / 10) } else { "${U64.to_str(tenths / 10)}.${U64.to_str(tenths % 10)}" }
        }
        2 => U64.to_str(144 * (cycle + 1))
        3 => U64.to_str(5 * (cycle + 1))
        _ => U64.to_str(1000 * (cycle + 1))
    }
}

challenge_prompt : U64 -> Str
challenge_prompt = |round| match challenge_kind(round) {
    0 => "make ans exactly ${challenge_target(round)} with an expression using both * and +."
    1 => "make ans exactly ${challenge_target(round)} from 0.1 and 0.2 (exact decimal, no float error)."
    2 => "make ans exactly ${challenge_target(round)} with a parenthesised expression using *."
    3 => "make ans exactly ${challenge_target(round)} with an expression using %."
    _ => "store something in memory, then make ans exactly ${challenge_target(round)} with an expression using mem."
}

challenge_hint : U64 -> Str
challenge_hint = |round| {
    cycle = challenge_cycle(round)
    match challenge_kind(round) {
        0 => "try 6 * 7 + ${U64.to_str(10 * cycle)}, or any product plus a sum landing on ${challenge_target(round)}."
        1 => "(0.1 + 0.2) * ${U64.to_str(cycle + 1)} is exact here."
        2 => "(7 + 5) * ${U64.to_str(12 * (cycle + 1))}."
        3 => "${U64.to_str(50 * (cycle + 1))} * 10%."
        _ => "type ${challenge_target(round)}, m+, clear, then mem * 1 - or scale any stored value to ${challenge_target(round)}."
    }
}

last_expr : Model -> Str
last_expr = |model| match List.last(model.tape) {
    Ok(entry) => entry.expr
    Err(_) => ""
}

challenge_met : Model -> Bool
challenge_met = |model| {
    expr = last_expr(model)
    on_target = fmt_dec(model.ans) == challenge_target(game_round(model))
    match challenge_kind(game_round(model)) {
        0 => on_target and Str.contains(expr, "*") and Str.contains(expr, "+")
        1 => on_target and Str.contains(expr, "0.1") and Str.contains(expr, "0.2")
        2 => on_target and Str.contains(expr, "(") and Str.contains(expr, "*")
        3 => on_target and Str.contains(expr, "%")
        _ => on_target and model.mem != 0.0 and Str.contains(expr, "mem")
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.tape) {
        [Ui.item_text("(no calculations yet)")]
    } else {
        List.map(model.tape, |e| Ui.item_text("${e.expr} = ${e.result}"))
    }
    root = Ui.document([
        Ui.page("Calculator", [
            Ui.heading(1, "Calculator"),
            Ui.text("Display: ${fmt_dec(model.ans)}"),
            Ui.text("Memory: ${fmt_dec(model.mem)}"),
            Ui.list("ordered", items),
            Ui.text(challenge_line(model)),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Calculator", root, [
            Ui.action("eval", "eval 2 + 3 * 4", "Evaluate an example expression"),
            Ui.action("m+", "m+", "Add display to memory"),
            Ui.action("m-", "m-", "Subtract display from memory"),
            Ui.action("mr", "mr", "Recall memory"),
            Ui.action("mc", "mc", "Clear memory"),
            Ui.action("clear", "clear", "Clear display and tape"),
            Ui.action("ac", "ac", "Clear display, tape and memory"),
            Ui.action("reset", "reset", "Reset calculator"),
            Ui.action("challenge", "challenge", "Start a scored challenge"),
            Ui.action("check", "check", "Submit display for judging"),
            Ui.action("hint", "hint", "Hint for 25 points"),
            Ui.action("next", "next", "Next challenge round"),
            Ui.action("help", "help", "Help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "CALC ans=${fmt_dec(model.ans)} mem=${fmt_dec(model.mem)}"
    lines = List.map(model.tape, |e| "${e.expr} = ${e.result}")
    Line.format_lines(List.concat(List.concat([header], lines), [challenge_line(model), model.last_msg]))
}

tape_json : List(Entry) -> RocJson
tape_json = |tape| RocJson.Array(
    List.map(tape, |e| RocJson.Object([
        { key: "expr", value: RocJson.String(e.expr) },
        { key: "result", value: RocJson.String(e.result) },
    ])),
)

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("calc-basic") },
        { key: "ans", value: RocJson.String(fmt_dec(model.ans)) },
        { key: "mem", value: RocJson.String(fmt_dec(model.mem)) },
        { key: "tape", value: tape_json(model.tape) },
        { key: "challenge_round", value: RocJson.Number(game_round(model).to_str()) },
        { key: "challenge_score", value: RocJson.Number(game_score(model).to_str()) },
        { key: "challenge_lives", value: RocJson.Number(game_lives(model).to_str()) },
        { key: "challenge_state", value: RocJson.Number(game_state(model).to_str()) },
        { key: "challenge_grade", value: RocJson.String(if model.game != "" and game_state(model) == 1 { grade_for(game_lives(model), game_hints(model)) } else { "-" }) },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## Dec values are stored as decimal strings so a round trip is exact.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "ans", value: RocJson.String(Dec.to_str(model.ans)) },
        { key: "mem", value: RocJson.String(Dec.to_str(model.mem)) },
        { key: "tape", value: tape_json(model.tape) },
        { key: "game", value: RocJson.String(model.game) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        raw_tape = match RocJson.get(doc, "tape") {
            Ok(v) => match RocJson.as_array(v) {
                Ok(items) => items
                Err(_) => []
            }
            Err(_) => []
        }
        tape = List.fold(raw_tape, [], |acc, v| {
            expr = str_field(v, "expr")
            result = str_field(v, "result")
            if expr == "" { acc } else { List.append(acc, { expr, result }) }
        })
        {
            ans: dec_field(doc, "ans"),
            mem: dec_field(doc, "mem"),
            tape: List.take_last(tape, max_tape),
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            game: sanitize_game(str_field(doc, "game")), last_msg: "RESTORED",
        }
    }
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(text) => Line.format_line(text)
        Err(_) => ""
    }
    Err(_) => ""
}

## A restored value outside the calculator's range is treated as 0.
dec_field : RocJson, Str -> Dec
dec_field = |doc, key| match Dec.from_str(str_field(doc, key)) {
    Ok(value) => if abs_dec(value) > limit { 0.0 } else { value }
    Err(_) => 0.0
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

expect init(0).ans == 0.0
expect run(["0.1 + 0.2"]).last_msg == "RESULT 0.3"
expect run(["0.1 + 0.2"]).ans == 0.3
expect run(["2 + 2"]).last_msg == "RESULT 4"
expect run(["2 + 3 * 4"]).last_msg == "RESULT 14"
expect run(["(2 + 3) * 4"]).last_msg == "RESULT 20"
expect run(["10 - 2 - 3"]).last_msg == "RESULT 5"
expect run(["7 / 2"]).last_msg == "RESULT 3.5"
expect run(["-3 * -2"]).last_msg == "RESULT 6"
expect run(["50 * 10%"]).last_msg == "RESULT 5"
expect run(["1 / 0"]).last_msg == "ERROR division by zero"
expect run(["2 +"]).last_msg == "ERROR syntax"
expect run(["(1 + 2"]).last_msg == "ERROR syntax"
expect run(["hello"]).last_msg == "ERROR unknown command - type help for commands."
expect run(["10000000000 * 10000000000"]).last_msg == "ERROR overflow"
expect run(["1 / 0.0000000001 / 0.0000000001"]).last_msg == "ERROR overflow"
expect run(["eval 1.5 * 2"]).last_msg == "RESULT 3"
expect run(["6", "ans * 7"]).last_msg == "RESULT 42"
expect {
    m = run(["8", "m+", "2", "m+", "ac"])
    m.mem == 0.0 and m.ans == 0.0
}
expect {
    m = run(["8", "m+", "2", "m+", "clear", "mr"])
    m.ans == 10.0 and m.last_msg == "RESULT 10"
}
expect run(["8", "m+", "3", "m-", "mem * 2"]).last_msg == "RESULT 10"
expect run(["1 / 0", "ans + 1"]).last_msg == "RESULT 1"
expect {
    m = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], init(0), |acc, i| update(acc, 1, "${U64.to_str(i)} + 0"))
    List.len(m.tape) == max_tape
}
expect {
    m = run(["1 / 3", "m+", "ans * 2"])
    r = restore(snapshot(m))
    r.ans == m.ans and r.mem == m.mem and r.tape == m.tape and r.steps == m.steps
}
expect restore("{{bad").ans == 0.0
# Decimal conformance vectors (#22988, General Decimal Arithmetic spirit).
# Dec keeps 18 fractional digits; these pin the scale and rounding the
# calculator shows on every surface, so a port to another runtime must match.
expect run(["1 / 3"]).last_msg == "RESULT 0.333333333333333333"
expect run(["2 / 3"]).last_msg == "RESULT 0.666666666666666666"
expect run(["-2 / 3"]).last_msg == "RESULT -0.666666666666666666"
expect run(["1 / 3 * 3"]).last_msg == "RESULT 0.999999999999999999"
expect run(["100 / 7"]).last_msg == "RESULT 14.285714285714285714"
expect run(["0.000000000000000001"]).last_msg == "RESULT 0.000000000000000001"
expect run(["0.000000000000000001 * 0.1"]).last_msg == "RESULT 0"
expect run(["0.000000000000000001 / 2"]).last_msg == "RESULT 0"
expect run(["1.10 + 2.20"]).last_msg == "RESULT 3.3"
expect run(["1.005 * 1000"]).last_msg == "RESULT 1005"
expect run(["0.1 * 3"]).last_msg == "RESULT 0.3"
expect run(["-0.5 + 0.5"]).last_msg == "RESULT 0"
expect run(["1 - 0.000000000000000001"]).last_msg == "RESULT 0.999999999999999999"
expect run(["5000000000000000000 + 5000000000000000000"]).last_msg == "RESULT 10000000000000000000"
expect run(["5000000000000000000 + 5000000000000000001"]).last_msg == "ERROR overflow"
expect run(["12.5%"]).last_msg == "RESULT 0.125"
expect fmt_dec(10.0) == "10"
expect fmt_dec(0.0 - 0.25) == "-0.25"
expect Str.contains(view(run(["0.1 + 0.2"])), "0.1 + 0.2 = 0.3")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect !Line.has_escape(stdio_view(run(["2 + \u(001b)[31m2"])))
expect Str.contains(records(run(["2 + 2"])), "\"ans\":\"4\"")

# Interactive help/usage enumerate real commands, reset returns init(0), invalid input reports error.
expect {
    m = run(["5 + 2", "m+"])
    helped = update(m, 1, "help")
    used = update(m, 1, "usage")
    bad = update(m, 1, "1 / 0")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "eval <expr>")
    and Str.contains(helped.last_msg, "reset")
    and Str.contains(helped.last_msg, "clear")
    and used.last_msg == helped.last_msg
    and helped.ans == m.ans
    and helped.mem == m.mem
    and update(m, 1, "reset") == init(0)
    and Str.starts_with(bad.last_msg, "ERROR")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# Challenge mode (lane TR): scored target rounds over the calculator.
expect run(["challenge", "6 * 7 + 0", "check"]).last_msg == "CHALLENGE WON round 1 score 175 grade S - next for a harder round."
expect run(["challenge", "42", "check"]).last_msg == "CHECK wrong - 2 lives left. make ans exactly 42 with an expression using both * and +."
expect {
    m = run(["challenge", "1", "check", "1", "check", "1", "check"])
    game_state(m) == 2 and Str.contains(m.last_msg, "CHALLENGE LOST")
}
expect {
    m = run(["challenge", "6 * 7 + 0", "check", "next", "0.1 + 0.2", "check"])
    game_round(m) == 2 and game_state(m) == 1 and game_score(m) == 350
}
expect run(["challenge", "hint"]).game == "1:0:3:0:1:0"
expect {
    m = run(["challenge", "6 * 7 + 0", "check"])
    r = restore(snapshot(m))
    r.game == m.game and r.ans == m.ans
}
expect Str.contains(view(init(0)), "[Challenge] [Check] [Hint] [Next]")
expect Str.contains(records(run(["challenge"])), "\"challenge_round\":1")

# Second pass (lane WE): honest hint cost, no stale staging, verbatim
# buttons, exact commands, grade, escalation, retry, legacy snapshots.
expect run(["challenge", "hint", "6 * 7 + 0", "check"]).last_msg == "CHALLENGE WON round 1 score 150 grade A - next for a harder round."
expect {
    m = run(["challenge", "hint", "hint"])
    game_hints(m) == 1 and Str.contains(m.last_msg, "already paid")
}
expect {
    m = run(["6 * 7 + 0", "challenge", "check"])
    game_state(m) == 0 and game_lives(m) == 3 and Str.contains(m.last_msg, "fresh expression")
}
expect run(["6 * 7 + 0", "challenge", "check", "6 * 7 + 0", "check"]).last_msg == "CHALLENGE WON round 1 score 175 grade S - next for a harder round."
expect run(["Challenge", "6 * 7 + 0", "Check"]).last_msg == "CHALLENGE WON round 1 score 175 grade S - next for a harder round."
expect Str.starts_with(run(["HELP"]).last_msg, "COMMANDS:")
expect Str.contains(view(init(0)), "\"ac\"") and Str.contains(view(init(0)), "eval 2 + 3 * 4")
expect run([""]).last_msg == "ERROR empty input - type an expression or help."
expect {
    m = run(["challenge", "check now"])
    game_lives(m) == 3 and Str.contains(m.last_msg, "takes no arguments")
}
expect run(["5", "reset now"]).ans == 5.0
expect {
    m = run(["challenge", "hint", "challenge"])
    game_hints(m) == 1 and game_round(m) == 1 and Str.contains(m.last_msg, "already open")
}
expect {
    m = run(["challenge", "1", "check", "check"])
    game_lives(m) == 1 and Str.contains(m.last_msg, "DANGER") and Str.contains(challenge_line(m), "DANGER last life")
}
expect run(["challenge", "1", "check", "check", "6 * 7 + 0", "check"]).last_msg == "CHALLENGE WON round 1 score 125 grade B - next for a harder round."
expect {
    lost = run(["challenge", "1", "check", "check", "check"])
    retried = update(lost, 1, "next")
    won = run(["challenge", "1", "check", "check", "check", "next", "6 * 7 + 0", "check"])
    game_state(lost) == 2
    and game_round(retried) == 1 and game_lives(retried) == 3 and game_state(retried) == 0
    and game_state(won) == 1 and game_score(won) == 175
}
expect {
    through5 = run(["challenge", "6 * 7 + 0", "check", "next", "0.1 + 0.2", "check", "next", "(7 + 5) * 12", "check", "next", "50 * 10%", "check", "next", "1000", "m+", "mem * 1", "check", "next"])
    won6 = update(update(through5, 1, "6 * 7 + 10"), 1, "check")
    game_round(through5) == 6
    and Str.contains(challenge_line(through5), "exactly 52")
    and game_state(won6) == 1 and game_score(won6) == 1050
    and Str.contains(won6.last_msg, "grade S")
}
expect {
    legacy = restore("{\"ans\":\"42\",\"mem\":\"0\",\"tape\":[],\"steps\":3}")
    legacy_game = restore("{\"ans\":\"0.3\",\"mem\":\"0\",\"tape\":[],\"steps\":3,\"game\":\"2:175:2:1\"}")
    advanced = update(legacy_game, 1, "next")
    legacy.game == "" and legacy.ans == 42.0
    and legacy_game.game == "2:175:2:1:0:0"
    and advanced.game == "3:175:3:0:0:0"
}
expect restore("{\"game\":\"0:0:0:0\"}").game == ""
expect restore("{\"game\":\"junk\"}").game == ""
expect restore("{\"game\":\"1:0:0:0\"}").game == ""
