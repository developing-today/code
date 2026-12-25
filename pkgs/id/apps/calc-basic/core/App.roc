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
## - `challenge`          start an arithmetic challenge run (see below)
## - `answer <n>`         answer the current challenge question (or just
##                        evaluate any expression with the answer as its value)
## - `hint`               buy a clue about the answer for 5 points
## - `next`               after a win/lose, start a harder run, keeping score
## - `quit`               leave challenge mode, back to the calculator
##
## Challenge mode is additive: outside a run every calculator command
## behaves exactly as before. A run asks escalating `+`/`-`/`*` questions
## generated deterministically from the step counter when the run starts.
## A correct answer scores 20 points plus a 5-point streak bonus per
## consecutive correct answer; a wrong answer loses one of 3 lives and
## resets the streak. Reaching the goal score wins the run; losing all
## 3 lives loses it. `next` then starts the next level (higher goal,
## larger operands) with the banked score kept.
##
## Every value stays within +/- 10^19; a result outside that range is an
## overflow error, never a crash, and division by zero is an error.

Token : [Num(Dec), Plus, Minus, Times, Divide, Percent, LParen, RParen, Ans, Mem]

Parsed : { value : Dec, next : U64 }

Ctx : { ans : Dec, mem : Dec }

Entry : { expr : Str, result : Str }

## Challenge run state. `state` is "off", "playing", "won" or "lost".
## `score` is the banked total across runs; `run_score` is this run's
## progress toward `goal`. `a`, `b`, `op` and `answer` are the current
## question, generated deterministically from `seed`, `level` and `round`.
Game : {
    state : Str,
    score : U64,
    run_score : U64,
    goal : U64,
    lives : U64,
    streak : U64,
    round : U64,
    level : U64,
    seed : U64,
    a : U64,
    b : U64,
    op : Str,
    answer : U64,
    hints : U64,
}

Model : {
    ans : Dec,
    mem : Dec,
    tape : List(Entry),
    steps : U64,
    last_msg : Str,
    game : Game,
}

fresh_game : Game
fresh_game = {
    state: "off",
    score: 0,
    run_score: 0,
    goal: 100,
    lives: 3,
    streak: 0,
    round: 0,
    level: 1,
    seed: 0,
    a: 0,
    b: 0,
    op: "+",
    answer: 0,
    hints: 0,
}

## Points needed to win a run at this level: 100, 140, 180, ...
goal_for : U64 -> U64
goal_for = |level| 60 + level * 40

hint_cost : U64
hint_cost = 5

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
init = |_seed| { ans: 0.0, mem: 0.0, tape: [], steps: 0, last_msg: "READY calc-basic", game: fresh_game }

help_text : Str
help_text = "COMMANDS: eval <expr> | <expr> | m+ | m- | mr | mc | clear | ac | challenge | answer <n> | hint | next | quit | reset | help | usage"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    match cmd.command {
        "" => model
        "reset" => init(0)
        "help" => with_msg(model, help_text)
        "usage" => with_msg(model, help_text)
        "clear" => { ans: 0.0, mem: model.mem, tape: [], steps: model.steps + 1, last_msg: "CLEARED", game: model.game }
        "ac" => { ans: 0.0, mem: 0.0, tape: [], steps: model.steps + 1, last_msg: "ALL CLEARED", game: fresh_game }
        "mc" => { ans: model.ans, mem: 0.0, tape: model.tape, steps: model.steps + 1, last_msg: "MEMORY 0", game: model.game }
        "mr" => {
            shown = fmt_dec(model.mem)
            {
                ans: model.mem,
                mem: model.mem,
                tape: push_tape(model.tape, { expr: "mr", result: shown }),
                steps: model.steps + 1,
                last_msg: "RESULT ${shown}",
                game: model.game,
            }
        }
        "m+" => memory_apply(model, add_c(model.mem, model.ans))
        "m-" => memory_apply(model, sub_c(model.mem, model.ans))
        "challenge" => challenge_cmd(model, Str.trim(rest_after_command(line)))
        "play" => challenge_cmd(model, Str.trim(rest_after_command(line)))
        "game" => challenge_cmd(model, Str.trim(rest_after_command(line)))
        "answer" => answer_cmd(model, Str.trim(rest_after_command(line)))
        "guess" => answer_cmd(model, Str.trim(rest_after_command(line)))
        "hint" => hint_cmd(model)
        "next" => next_cmd(model)
        "quit" => quit_cmd(model)
        "eval" => calculate(model, Str.trim(rest_after_command(line)))
        _ => calculate(model, line)
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, last_msg: msg, game: model.game }

memory_apply : Model, Try(Dec, Str) -> Model
memory_apply = |model, outcome| match outcome {
    Ok(mem) => { ans: model.ans, mem, tape: model.tape, steps: model.steps + 1, last_msg: "MEMORY ${fmt_dec(mem)}", game: model.game }
    Err(code) => { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, last_msg: error_msg(code), game: model.game }
}

calculate : Model, Str -> Model
calculate = |model, expr| match evaluate(expr, { ans: model.ans, mem: model.mem }) {
    Ok(value) => {
        if model.game.state == "playing" {
            attempt(model, value, expr)
        } else {
            shown = fmt_dec(value)
            {
                ans: value,
                mem: model.mem,
                tape: push_tape(model.tape, { expr, result: shown }),
                steps: model.steps + 1,
                last_msg: "RESULT ${shown}",
                game: model.game,
            }
        }
    }
    Err(code) => { ans: model.ans, mem: model.mem, tape: model.tape, steps: model.steps + 1, last_msg: error_msg(code), game: model.game }
}

## --- Challenge mode -----------------------------------------------------

sub_sat : U64, U64 -> U64
sub_sat = |a, b| if a >= b { a - b } else { 0 }

prompt_text : Game -> Str
prompt_text = |game| "What is ${U64.to_str(game.a)} ${game.op} ${U64.to_str(game.b)}?"

game_status : Game -> Str
game_status = |game| "Score ${U64.to_str(game.score)} run ${U64.to_str(game.run_score)}/${U64.to_str(game.goal)} lives ${U64.to_str(game.lives)} streak ${U64.to_str(game.streak)} round ${U64.to_str(game.round)} level ${U64.to_str(game.level)}"

## Deterministic question for a run: operands grow with level and round,
## operators cycle + - *. Subtraction never goes negative and the second
## multiplication operand stays small, so answers stay mental-arithmetic
## sized. The seed is the step counter when the run started.
with_question : Game, U64 -> Game
with_question = |game, round| {
    seed = game.seed % 997
    span = 6 + game.level * 2 + round * 2
    raw_a = 2 + ((seed * 7 + round * 5 + game.level * 3) % span)
    raw_b = 2 + ((seed * 11 + round * 3 + game.level * 5) % (span - 1))
    op_slot = (round + game.level + 1) % 3
    op = if op_slot == 0 { "+" } else if op_slot == 1 { "-" } else { "*" }
    swapped = op == "-" and raw_a < raw_b
    a = if swapped { raw_b } else { raw_a }
    b0 = if swapped { raw_a } else { raw_b }
    b = if op == "*" { 2 + (b0 % 6) } else { b0 }
    answer = match op {
        "+" => a + b
        "-" => a - b
        _ => a * b
    }
    {
        state: game.state,
        score: game.score,
        run_score: game.run_score,
        goal: game.goal,
        lives: game.lives,
        streak: game.streak,
        round,
        level: game.level,
        seed: game.seed,
        a,
        b,
        op,
        answer,
        hints: game.hints,
    }
}

## Start a fresh run at `level`, keeping the banked `score`. The current
## step counter seeds the questions, so the same history replays the same run.
start_run : Model, U64, U64 -> Model
start_run = |model, level, score| {
    base = {
        state: "playing",
        score,
        run_score: 0,
        goal: goal_for(level),
        lives: 3,
        streak: 0,
        round: 1,
        level,
        seed: model.steps,
        a: 0,
        b: 0,
        op: "+",
        answer: 0,
        hints: 0,
    }
    game = with_question(base, 1)
    {
        ans: model.ans,
        mem: model.mem,
        tape: model.tape,
        steps: model.steps + 1,
        last_msg: "CHALLENGE level ${U64.to_str(level)}: ${prompt_text(game)} Goal ${U64.to_str(game.goal)} points, 3 lives. Answer with answer <n> or an expression. ${game_status(game)}",
        game,
    }
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, arg| {
    if arg == "off" {
        quit_cmd(model)
    } else if arg == "" or arg == "on" {
        match model.game.state {
            "playing" => with_msg(model, "CHALLENGE ${prompt_text(model.game)} ${game_status(model.game)}")
            "won" => start_run(model, model.game.level + 1, model.game.score)
            "lost" => start_run(model, model.game.level + 1, model.game.score)
            _ => start_run(model, model.game.level, model.game.score)
        }
    } else {
        with_msg(model, "ERROR usage: challenge | challenge off")
    }
}

next_cmd : Model -> Model
next_cmd = |model| match model.game.state {
    "playing" => with_msg(model, "CHALLENGE finish this run first: ${prompt_text(model.game)} ${game_status(model.game)}")
    "won" => start_run(model, model.game.level + 1, model.game.score)
    "lost" => start_run(model, model.game.level + 1, model.game.score)
    _ => start_run(model, model.game.level, model.game.score)
}

## Leave challenge mode. Quitting mid-run forfeits the run's unbanked
## points; quitting after a win/lose keeps the banked score and arms the
## next, harder level for the following `challenge`.
quit_cmd : Model -> Model
quit_cmd = |model| {
    game = model.game
    kept = if game.state == "playing" { sub_sat(game.score, game.run_score) } else { game.score }
    level = if game.state == "won" or game.state == "lost" { game.level + 1 } else { game.level }
    left = {
        state: "off",
        score: kept,
        run_score: 0,
        goal: goal_for(level),
        lives: 3,
        streak: 0,
        round: 0,
        level,
        seed: game.seed,
        a: 0,
        b: 0,
        op: "+",
        answer: 0,
        hints: 0,
    }
    {
        ans: model.ans,
        mem: model.mem,
        tape: model.tape,
        steps: model.steps + 1,
        last_msg: "CHALLENGE OFF score ${U64.to_str(kept)} banked; calculator ready",
        game: left,
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    game = model.game
    if game.state != "playing" {
        with_msg(model, "ERROR no challenge in progress; type challenge")
    } else {
        parity = if game.answer % 2 == 0 { "even" } else { "odd" }
        low = (game.answer / 10) * 10
        hinted = {
            state: game.state,
            score: sub_sat(game.score, hint_cost),
            run_score: sub_sat(game.run_score, hint_cost),
            goal: game.goal,
            lives: game.lives,
            streak: game.streak,
            round: game.round,
            level: game.level,
            seed: game.seed,
            a: game.a,
            b: game.b,
            op: game.op,
            answer: game.answer,
            hints: game.hints + 1,
        }
        {
            ans: model.ans,
            mem: model.mem,
            tape: model.tape,
            steps: model.steps + 1,
            last_msg: "HINT the answer is ${parity} and between ${U64.to_str(low)} and ${U64.to_str(low + 9)} (cost ${U64.to_str(hint_cost)} points). ${prompt_text(game)} ${game_status(hinted)}",
            game: hinted,
        }
    }
}

answer_cmd : Model, Str -> Model
answer_cmd = |model, expr| {
    if model.game.state != "playing" {
        with_msg(model, "ERROR no challenge in progress; type challenge")
    } else {
        match evaluate(expr, { ans: model.ans, mem: model.mem }) {
            Ok(value) => attempt(model, value, "answer ${fmt_dec(value)}")
            Err(code) => with_msg(model, error_msg(code))
        }
    }
}

## Score one answer attempt. `tape_expr` is what lands on the tape: the
## expression as typed, or the canonical `answer <n>` for answer/guess.
## A syntax error never reaches here, so it never costs a life.
attempt : Model, Dec, Str -> Model
attempt = |model, value, tape_expr| {
    game = model.game
    shown = fmt_dec(value)
    tape = push_tape(model.tape, { expr: tape_expr, result: shown })
    if shown == U64.to_str(game.answer) {
        points = 20 + game.streak * 5
        score = game.score + points
        run_score = game.run_score + points
        streak = game.streak + 1
        if run_score >= game.goal {
            done = {
                state: "won",
                score,
                run_score,
                goal: game.goal,
                lives: game.lives,
                streak,
                round: game.round,
                level: game.level,
                seed: game.seed,
                a: game.a,
                b: game.b,
                op: game.op,
                answer: game.answer,
                hints: game.hints,
            }
            {
                ans: value,
                mem: model.mem,
                tape,
                steps: model.steps + 1,
                last_msg: "CORRECT +${U64.to_str(points)} points. WIN! ${game_status(done)} Type next for level ${U64.to_str(game.level + 1)} or quit.",
                game: done,
            }
        } else {
            advanced = with_question(
                {
                    state: "playing",
                    score,
                    run_score,
                    goal: game.goal,
                    lives: game.lives,
                    streak,
                    round: game.round,
                    level: game.level,
                    seed: game.seed,
                    a: game.a,
                    b: game.b,
                    op: game.op,
                    answer: game.answer,
                    hints: game.hints,
                },
                game.round + 1,
            )
            {
                ans: value,
                mem: model.mem,
                tape,
                steps: model.steps + 1,
                last_msg: "CORRECT +${U64.to_str(points)} points. ${prompt_text(advanced)} ${game_status(advanced)}",
                game: advanced,
            }
        }
    } else {
        lives = sub_sat(game.lives, 1)
        if lives == 0 {
            done = {
                state: "lost",
                score: game.score,
                run_score: game.run_score,
                goal: game.goal,
                lives,
                streak: 0,
                round: game.round,
                level: game.level,
                seed: game.seed,
                a: game.a,
                b: game.b,
                op: game.op,
                answer: game.answer,
                hints: game.hints,
            }
            {
                ans: value,
                mem: model.mem,
                tape,
                steps: model.steps + 1,
                last_msg: "WRONG the answer was ${U64.to_str(game.answer)}. LOSE no lives left. ${game_status(done)} Type next for level ${U64.to_str(game.level + 1)} or quit.",
                game: done,
            }
        } else {
            hurt = {
                state: "playing",
                score: game.score,
                run_score: game.run_score,
                goal: game.goal,
                lives,
                streak: 0,
                round: game.round,
                level: game.level,
                seed: game.seed,
                a: game.a,
                b: game.b,
                op: game.op,
                answer: game.answer,
                hints: game.hints,
            }
            {
                ans: value,
                mem: model.mem,
                tape,
                steps: model.steps + 1,
                last_msg: "WRONG -1 life. ${prompt_text(game)} ${game_status(hurt)}",
                game: hurt,
            }
        }
    }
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

## Declared controls, rendered as text so simple decks can drive them.
button_row : Str
button_row = "[Challenge] [Hint] [Next] [Clear]"

challenge_line : Model -> Str
challenge_line = |model| {
    game = model.game
    base = "Challenge: ${game.state} Score: ${U64.to_str(game.score)} Goal: ${U64.to_str(game.goal)} Lives: ${U64.to_str(game.lives)} Streak: ${U64.to_str(game.streak)} Round: ${U64.to_str(game.round)} Level: ${U64.to_str(game.level)} Run: ${U64.to_str(game.run_score)}/${U64.to_str(game.goal)}"
    if game.state == "playing" {
        "${base} Question: ${prompt_text(game)}"
    } else {
        base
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
            Ui.text(challenge_line(model)),
            Ui.text(button_row),
            Ui.list("ordered", items),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Calculator", root, [
            Ui.action("eval", "eval 0.1 + 0.2", "Evaluate an expression"),
            Ui.action("m+", "m+", "Add display to memory"),
            Ui.action("m-", "m-", "Subtract display from memory"),
            Ui.action("mr", "mr", "Recall memory"),
            Ui.action("mc", "mc", "Clear memory"),
            Ui.action("clear", "clear", "Clear display and tape"),
            Ui.action("challenge", "challenge", "Start challenge mode"),
            Ui.action("hint", "hint", "Buy a challenge hint for 5 points"),
            Ui.action("next", "next", "Start the next challenge level"),
            Ui.action("quit", "quit", "Leave challenge mode"),
            Ui.action("reset", "reset", "Reset calculator"),
            Ui.action("help", "help", "Help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "CALC ans=${fmt_dec(model.ans)} mem=${fmt_dec(model.mem)}"
    lines = List.map(model.tape, |e| "${e.expr} = ${e.result}")
    Line.format_lines(List.concat(List.concat([header, challenge_line(model), button_row], lines), [model.last_msg]))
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
        { key: "challenge_state", value: RocJson.String(model.game.state) },
        { key: "score", value: RocJson.Number(U64.to_str(model.game.score)) },
        { key: "run_score", value: RocJson.Number(U64.to_str(model.game.run_score)) },
        { key: "goal", value: RocJson.Number(U64.to_str(model.game.goal)) },
        { key: "lives", value: RocJson.Number(U64.to_str(model.game.lives)) },
        { key: "streak", value: RocJson.Number(U64.to_str(model.game.streak)) },
        { key: "round", value: RocJson.Number(U64.to_str(model.game.round)) },
        { key: "level", value: RocJson.Number(U64.to_str(model.game.level)) },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## Dec values are stored as decimal strings so a round trip is exact.
## Challenge fields are additive `challenge_*` keys: snapshots written
## before challenge mode have none of them and restore as a fresh,
## switched-off game (see `restore`).
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "ans", value: RocJson.String(Dec.to_str(model.ans)) },
        { key: "mem", value: RocJson.String(Dec.to_str(model.mem)) },
        { key: "tape", value: tape_json(model.tape) },
        { key: "challenge_state", value: RocJson.String(model.game.state) },
        { key: "challenge_score", value: RocJson.Number(U64.to_str(model.game.score)) },
        { key: "challenge_run_score", value: RocJson.Number(U64.to_str(model.game.run_score)) },
        { key: "challenge_goal", value: RocJson.Number(U64.to_str(model.game.goal)) },
        { key: "challenge_lives", value: RocJson.Number(U64.to_str(model.game.lives)) },
        { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.game.streak)) },
        { key: "challenge_round", value: RocJson.Number(U64.to_str(model.game.round)) },
        { key: "challenge_level", value: RocJson.Number(U64.to_str(model.game.level)) },
        { key: "challenge_seed", value: RocJson.Number(U64.to_str(model.game.seed)) },
        { key: "challenge_a", value: RocJson.Number(U64.to_str(model.game.a)) },
        { key: "challenge_b", value: RocJson.Number(U64.to_str(model.game.b)) },
        { key: "challenge_op", value: RocJson.String(model.game.op) },
        { key: "challenge_answer", value: RocJson.Number(U64.to_str(model.game.answer)) },
        { key: "challenge_hints", value: RocJson.Number(U64.to_str(model.game.hints)) },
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
        # Legacy snapshots have no challenge_* keys: every lookup below
        # falls back to the fresh-game value, so they restore switched off.
        state_raw = str_field(doc, "challenge_state")
        state = if state_raw == "playing" or state_raw == "won" or state_raw == "lost" { state_raw } else { "off" }
        level_raw = RocJson.get_number_u64_or(doc, "challenge_level", 1)
        level = if level_raw == 0 { 1 } else { level_raw }
        goal_raw = RocJson.get_number_u64_or(doc, "challenge_goal", 0)
        goal = if goal_raw == 0 { goal_for(level) } else { goal_raw }
        lives_raw = RocJson.get_number_u64_or(doc, "challenge_lives", 3)
        lives = if lives_raw > 3 { 3 } else { lives_raw }
        op_raw = str_field(doc, "challenge_op")
        op = if op_raw == "-" or op_raw == "*" { op_raw } else { "+" }
        game = {
            state,
            score: RocJson.get_number_u64_or(doc, "challenge_score", 0),
            run_score: RocJson.get_number_u64_or(doc, "challenge_run_score", 0),
            goal,
            lives,
            streak: RocJson.get_number_u64_or(doc, "challenge_streak", 0),
            round: RocJson.get_number_u64_or(doc, "challenge_round", 0),
            level,
            seed: RocJson.get_number_u64_or(doc, "challenge_seed", 0),
            a: RocJson.get_number_u64_or(doc, "challenge_a", 0),
            b: RocJson.get_number_u64_or(doc, "challenge_b", 0),
            op,
            answer: RocJson.get_number_u64_or(doc, "challenge_answer", 0),
            hints: RocJson.get_number_u64_or(doc, "challenge_hints", 0),
        }
        {
            ans: dec_field(doc, "ans"),
            mem: dec_field(doc, "mem"),
            tape: List.take_last(tape, max_tape),
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            last_msg: "RESTORED",
            game,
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
expect run(["hello"]).last_msg == "ERROR syntax"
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

# Challenge mode. From a fresh start the step-counter seed is 0, so level 1
# asks 10 + 10, 3 - 2, 6 * 5, 9 + 4; perfect answers score
# 20 + 25 + 30 + 35 = 110, reaching the 100-point goal on round 4.
expect {
    m = run(["challenge", "answer 20", "answer 1", "answer 30", "answer 13"])
    m.game.state == "won"
    and m.game.score == 110
    and m.game.run_score == 110
    and m.game.goal == 100
    and m.game.lives == 3
    and m.game.streak == 4
    and Str.contains(m.last_msg, "WIN")
}
# An evaluated expression also answers; the calculator display and tape
# still update exactly as they do outside challenge mode.
expect {
    m = run(["challenge", "4 * 5"])
    m.game.state == "playing"
    and m.game.score == 20
    and m.game.round == 2
    and m.ans == 20.0
    and m.tape == [{ expr: "4 * 5", result: "20" }]
    and Str.contains(m.last_msg, "CORRECT")
}
# Three wrong answers lose the run and reveal the answer.
expect {
    m = run(["challenge", "answer 0", "answer 0", "answer 0"])
    m.game.state == "lost"
    and m.game.lives == 0
    and m.game.score == 0
    and Str.contains(m.last_msg, "LOSE")
    and Str.contains(m.last_msg, "the answer was 20")
}
# A hint costs 5 points and gives parity and a tens range, not the answer:
# round 2's answer is 1, so the clue is odd, between 0 and 9.
expect {
    m = run(["challenge", "answer 20", "hint"])
    m.game.score == 15
    and m.game.run_score == 15
    and m.game.hints == 1
    and m.game.lives == 3
    and Str.contains(m.last_msg, "HINT")
    and Str.contains(m.last_msg, "odd")
    and Str.contains(m.last_msg, "between 0 and 9")
}
# A wrong answer costs a life and resets the streak, so the next correct
# answer earns the base 20 points with no streak bonus.
expect {
    m = run(["challenge", "answer 20", "answer 99", "answer 1"])
    m.game.lives == 2
    and m.game.streak == 1
    and m.game.score == 40
    and m.game.round == 3
}
# A syntax error during a run is just an error; it costs no life.
expect {
    m = run(["challenge", "2 +"])
    m.game.state == "playing"
    and m.game.lives == 3
    and m.last_msg == "ERROR syntax"
}
# `next` after a win starts the harder level 2 (goal 140) keeping the
# banked score.
expect {
    m = run(["challenge", "answer 20", "answer 1", "answer 30", "answer 13", "next"])
    m.game.state == "playing"
    and m.game.level == 2
    and m.game.goal == 140
    and m.game.score == 110
    and m.game.run_score == 0
    and m.game.round == 1
    and m.game.lives == 3
}
# `next` after a loss also starts the harder level.
expect {
    m = run(["challenge", "answer 0", "answer 0", "answer 0", "next"])
    m.game.state == "playing"
    and m.game.level == 2
    and m.game.goal == 140
    and m.game.lives == 3
    and m.game.round == 1
}
# Quitting mid-run (either spelling) forfeits the run's unbanked points
# and returns to plain calculator behaviour.
expect {
    m = run(["challenge", "answer 20", "quit", "2 + 2"])
    n = run(["challenge", "answer 20", "challenge off"])
    m.game.state == "off"
    and m.game.score == 0
    and m.last_msg == "RESULT 4"
    and n.game.state == "off"
    and n.game.score == 0
}
# Aliases work and are canonicalised on the tape: `play` starts a run and
# `guess 0` is recorded as `answer 0`.
expect {
    m = run(["play", "guess 0"])
    m.game.state == "playing"
    and m.game.lives == 2
    and m.tape == [{ expr: "answer 0", result: "0" }]
}
# A legacy snapshot with no challenge_* keys restores as a switched-off
# game, and both the calculator and challenge mode work from it.
expect {
    m = restore("{\"steps\":2,\"ans\":\"4\",\"mem\":\"1\",\"tape\":[{\"expr\":\"2 + 2\",\"result\":\"4\"}]}")
    m.ans == 4.0
    and m.mem == 1.0
    and m.game.state == "off"
    and m.game.score == 0
    and m.game.goal == 100
    and update(m, 1, "ans + 1").last_msg == "RESULT 5"
    and update(m, 1, "challenge").game.state == "playing"
}
# A mid-run snapshot round-trips the whole game, and the restored run
# continues scoring where it left off.
expect {
    m = run(["challenge", "answer 20"])
    r = restore(snapshot(m))
    r.game == m.game
    and r.ans == m.ans
    and update(r, 1, "answer 1").game.score == 45
}
# The view declares the button row and shows score/goal/lives/streak/round;
# records carry score and goal.
expect {
    m = run(["challenge", "answer 20"])
    Str.contains(view(m), "[Challenge] [Hint] [Next] [Clear]")
    and Str.contains(view(m), "Score: 20")
    and Str.contains(view(m), "Goal: 100")
    and Str.contains(view(m), "Lives: 3")
    and Str.contains(view(m), "Streak: 1")
    and Str.contains(view(m), "Round: 2")
    and Str.contains(stdio_view(m), "[Challenge] [Hint] [Next] [Clear]")
    and Str.contains(records(m), "\"score\":20")
    and Str.contains(records(m), "\"goal\":100")
}
# Guards: `next` mid-run does not restart it, and `hint`/`answer` with no
# run in progress are errors that change nothing.
expect {
    m = run(["challenge", "next"])
    m.game.state == "playing"
    and m.game.round == 1
    and run(["hint"]).game.state == "off"
    and Str.starts_with(run(["hint"]).last_msg, "ERROR")
    and Str.starts_with(run(["answer 20"]).last_msg, "ERROR")
}
# Quitting after a win banks the score and arms the harder level, so the
# next `challenge` is level 2 with the 110 points kept.
expect {
    m = run(["challenge", "answer 20", "answer 1", "answer 30", "answer 13", "quit", "challenge"])
    m.game.state == "playing"
    and m.game.level == 2
    and m.game.goal == 140
    and m.game.score == 110
}
