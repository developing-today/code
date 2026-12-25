import lib.Ui
import lib.Line
import lib.RocJson

## calc-graph: a function plotter (Starter Conformance Library calculator
## family, slice 3 of #21551).
##
## `plot <expr>` draws y = f(x) as Unicode Braille, 40 x 10 cells, each cell a
## 2 x 4 grid of dots (80 x 40 dots in all). Every number is a Roc `Dec`, so
## the sample table, roots and extrema are exact base-10 values. The app is
## pure (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface):
## - `plot <expr>`              e.g. `plot x^2 - 2`, `plot 2x(x - 1)`, `plot 1/x`
##   (`+ - * /`, `^` with a whole exponent 0..64, unary minus, parentheses,
##   implicit multiplication before `x` or `(`, constants `pi` and `e`)
## - `view <xmin> <xmax> <ymin> <ymax>`
## - `zoom in` / `zoom out`     halve or double the window about its centre
## - `pan left|right|up|down`   move the window a quarter of its span
## - `reset`                    window back to [-10, 10] x [-10, 10]
## - `clear`                    forget the function
## - `challenge`                start the challenge game (see below)
## - `answer <number>`          answer the current challenge question
## - `hint`                     buy a clue for 5 points
## - `next`                     after a win/loss, a harder challenge
## - `quit`                     leave the challenge, back to the plotter
##
## Challenge mode: reach the goal score before 3 strikes (lives). Questions
## cycle deterministically (a counter, no randomness) through evaluating
## f(x), reading a slope, reading a y-intercept and finding a root of a
## line, and the coefficients grow every cycle of four and every level.
## A correct answer scores 20 points plus a streak bonus (5 per streak,
## capped at 20) plus 5 per level above the first; a wrong answer is a
## strike and resets the streak. Either way the next round's question is
## posed. `next` after a win or loss keeps the banked score, raises the
## level and sets a higher goal; `quit` returns to the calculator with
## the plot untouched.
##
## Precedence follows the usual rules: `-x^2` is `-(x^2)` and `2^3^2` is
## `2^9`. A point where f is undefined (division by zero, overflow, a
## fractional exponent) is left blank and breaks the line there.

Token : [Num(Dec), X, Plus, Minus, Times, Divide, Caret, LParen, RParen]

Parsed : { value : Dec, next : U64 }

Window : { xmin : Dec, xmax : Dec, ymin : Dec, ymax : Dec }

Sample : { x : Dec, y : Dec, ok : Bool }

Extrema : { have : Bool, min_x : Dec, min_y : Dec, max_x : Dec, max_y : Dec }

Model : {
    expr : Str,
    win : Window,
    steps : U64,
    last_msg : Str,
    game : Game,
}

## Challenge-mode state. `status` is "idle", "playing", "won" or "lost";
## `counter` counts questions posed so far and deterministically drives
## the next question, so a restored game continues the same sequence.
Game : {
    status : Str,
    score : U64,
    goal : U64,
    lives : U64,
    streak : U64,
    round_no : U64,
    level : U64,
    counter : U64,
    question : Str,
    hint_text : Str,
    expected : Dec,
}

ChallengeQuestion : { text : Str, hint_text : Str, expected : Dec }

cols : U64
cols = 40

rows : U64
rows = 10

dots_wide : U64
dots_wide = 80

dots_high : U64
dots_high = 40

max_roots : U64
max_roots = 4

max_input : U64
max_input = 160

max_number_len : U64
max_number_len = 32

max_exponent : U64
max_exponent = 64

limit : Dec
limit = 10000000000000000000.0

## The smallest window span accepted, so 40 rows still have distinct values.
min_span : Dec
min_span = 0.000001

## The largest window bound accepted.
max_bound : Dec
max_bound = 1000000000.0

default_window : Window
default_window = { xmin: 0.0 - 10.0, xmax: 10.0, ymin: 0.0 - 10.0, ymax: 10.0 }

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
init = |_seed| { expr: "", win: default_window, steps: 0, last_msg: "READY calc-graph", game: idle_game }

help_text : Str
help_text = "Commands: plot <expr> | view <xmin> <xmax> <ymin> <ymax> | zoom in|out | pan left|right|up|down | reset | clear | challenge | answer <number> | hint | next | quit | help"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    match cmd.command {
        "" => model
        "plot" => plot(model, Str.trim(rest_after_command(line)))
        "clear" => { expr: "", win: model.win, steps: model.steps + 1, last_msg: "CLEARED", game: model.game }
        "reset" => set_window(model, default_window, "VIEW")
        "help" | "usage" => with_msg(model, help_text)
        "view" => match parse_window(cmd.args) {
            Ok(w) => set_window(model, w, "VIEW")
            Err(_) => fail(model, "ERROR view needs xmin xmax ymin ymax")
        }
        "zoom" => {
            word = List.first(cmd.args) ?? ""
            if word == "in" {
                set_window(model, zoom(model.win, 0.25), "ZOOM")
            } else if word == "out" {
                set_window(model, zoom(model.win, 1.0), "ZOOM")
            } else {
                fail(model, "ERROR zoom in or zoom out")
            }
        }
        "pan" => {
            word = List.first(cmd.args) ?? ""
            if word == "left" {
                set_window(model, pan(model.win, 0.0 - 1.0, 0.0), "PAN")
            } else if word == "right" {
                set_window(model, pan(model.win, 1.0, 0.0), "PAN")
            } else if word == "up" {
                set_window(model, pan(model.win, 0.0, 1.0), "PAN")
            } else if word == "down" {
                set_window(model, pan(model.win, 0.0, 0.0 - 1.0), "PAN")
            } else {
                fail(model, "ERROR pan left, right, up or down")
            }
        }
        "challenge" => start_challenge(model)
        "answer" => answer_challenge(model, cmd.args)
        "hint" => hint_challenge(model)
        "next" => next_challenge(model)
        "quit" => quit_challenge(model)
        _ => fail(model, "ERROR unknown command")
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { expr: model.expr, win: model.win, steps: model.steps + 1, last_msg: msg, game: model.game }

## Exactly four decimal arguments: xmin xmax ymin ymax.
parse_window : List(Str) -> Try(Window, Str)
parse_window = |args| {
    if List.len(args) != 4 {
        Err("ARGS")
    } else {
        match dec_arg(args, 0) {
            Err(code) => Err(code)
            Ok(a) => match dec_arg(args, 1) {
                Err(code) => Err(code)
                Ok(b) => match dec_arg(args, 2) {
                    Err(code) => Err(code)
                    Ok(c) => match dec_arg(args, 3) {
                        Err(code) => Err(code)
                        Ok(d) => Ok({ xmin: a, xmax: b, ymin: c, ymax: d })
                    }
                }
            }
        }
    }
}

dec_arg : List(Str), U64 -> Try(Dec, Str)
dec_arg = |args, idx| match List.get(args, idx) {
    Ok(text) => match Dec.from_str(text) {
        Ok(value) => Ok(value)
        Err(_) => Err("NUMBER")
    }
    Err(_) => Err("ARGS")
}

fail : Model, Str -> Model
fail = |model, msg| { expr: model.expr, win: model.win, steps: model.steps + 1, last_msg: msg, game: model.game }

plot : Model, Str -> Model
plot = |model, expr| match compile(expr) {
    Ok(_) => { expr, win: model.win, steps: model.steps + 1, last_msg: "PLOT y = ${expr}", game: model.game }
    Err(code) => fail(model, error_msg(code))
}

set_window : Model, Window, Str -> Model
set_window = |model, w, word| {
    if !(window_ok(w)) {
        fail(model, "ERROR window must have xmin < xmax, ymin < ymax, spans of at least 0.000001 and bounds within 10^9")
    } else {
        {
            expr: model.expr,
            win: w,
            steps: model.steps + 1,
            last_msg: "${word} x ${fmt_dec(w.xmin)}..${fmt_dec(w.xmax)} y ${fmt_dec(w.ymin)}..${fmt_dec(w.ymax)}",
            game: model.game,
        }
    }
}

window_ok : Window -> Bool
window_ok = |w| {
    in_range = abs_dec(w.xmin) <= max_bound and abs_dec(w.xmax) <= max_bound and abs_dec(w.ymin) <= max_bound and abs_dec(w.ymax) <= max_bound
    in_range and w.xmax - w.xmin >= min_span and w.ymax - w.ymin >= min_span
}

## New half-span = old span * factor (0.25 halves the window, 1.0 doubles it).
zoom : Window, Dec -> Window
zoom = |w, factor| {
    cx = (w.xmin + w.xmax) / 2.0
    cy = (w.ymin + w.ymax) / 2.0
    hx = (w.xmax - w.xmin) * factor
    hy = (w.ymax - w.ymin) * factor
    { xmin: cx - hx, xmax: cx + hx, ymin: cy - hy, ymax: cy + hy }
}

pan : Window, Dec, Dec -> Window
pan = |w, sx, sy| {
    dx = (w.xmax - w.xmin) / 4.0 * sx
    dy = (w.ymax - w.ymin) / 4.0 * sy
    { xmin: w.xmin + dx, xmax: w.xmax + dx, ymin: w.ymin + dy, ymax: w.ymax + dy }
}

## ---- challenge mode ---------------------------------------------------------

idle_game : Game
idle_game = {
    status: "idle",
    score: 0,
    goal: 100,
    lives: 3,
    streak: 0,
    round_no: 0,
    level: 1,
    counter: 0,
    question: "",
    hint_text: "",
    expected: 0.0,
}

## A fresh game at `level` with `score` banked towards `goal`, posing the
## next deterministic question after `counter_before`.
playing_game : U64, U64, U64, U64 -> Game
playing_game = |counter_before, level, score, goal| {
    counter = counter_before + 1
    q = make_question(counter, level)
    {
        status: "playing",
        score,
        goal,
        lives: 3,
        streak: 0,
        round_no: 1,
        level,
        counter,
        question: q.text,
        hint_text: q.hint_text,
        expected: q.expected,
    }
}

## The same game one round on, posing the next deterministic question.
advance_game : Game, U64, U64, U64 -> Game
advance_game = |game, score, streak, lives| {
    counter = game.counter + 1
    q = make_question(counter, game.level)
    {
        status: "playing",
        score,
        goal: game.goal,
        lives,
        streak,
        round_no: game.round_no + 1,
        level: game.level,
        counter,
        question: q.text,
        hint_text: q.hint_text,
        expected: q.expected,
    }
}

finished_game : Game, Str, U64, U64, U64 -> Game
finished_game = |game, status, score, streak, lives| {
    status,
    score,
    goal: game.goal,
    lives,
    streak,
    round_no: game.round_no,
    level: game.level,
    counter: game.counter,
    question: "",
    hint_text: "",
    expected: 0.0,
}

with_game : Model, Game, Str -> Model
with_game = |model, game, msg| {
    expr: model.expr,
    win: model.win,
    steps: model.steps + 1,
    last_msg: msg,
    game,
}

start_challenge : Model -> Model
start_challenge = |model| {
    game = playing_game(model.game.counter, 1, 0, 100)
    with_game(model, game, "CHALLENGE level 1: reach goal 100 points before 3 strikes. Round 1: ${game.question} Answer with: answer <number>")
}

answer_challenge : Model, List(Str) -> Model
answer_challenge = |model, args| {
    if model.game.status != "playing" {
        fail(model, "ERROR no challenge in progress; type challenge to start")
    } else {
        match dec_arg(args, 0) {
            Err(_) => fail(model, "ERROR answer needs a number, e.g. answer 7")
            Ok(given) => {
                if abs_dec(given - model.game.expected) <= 0.000001 {
                    correct_answer(model)
                } else {
                    wrong_answer(model)
                }
            }
        }
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    game = model.game
    streak = game.streak + 1
    points = 20 + streak_bonus(game.streak) + level_bonus(game.level)
    score = game.score + points
    if score >= game.goal {
        won = finished_game(game, "won", score, streak, game.lives)
        with_game(model, won, "CORRECT +${points.to_str()} points. Challenge won! Score ${score.to_str()} reached goal ${game.goal.to_str()}. Type next for a harder challenge or quit.")
    } else {
        next_game = advance_game(game, score, streak, game.lives)
        with_game(model, next_game, "CORRECT +${points.to_str()} points. Score ${score.to_str()} of goal ${game.goal.to_str()}, streak ${streak.to_str()}. Round ${next_game.round_no.to_str()}: ${next_game.question}")
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    game = model.game
    lives = if game.lives <= 1 { 0 } else { game.lives - 1 }
    if lives == 0 {
        lost = finished_game(game, "lost", game.score, 0, 0)
        with_game(model, lost, "WRONG strike 3 of 3. Challenge lost with score ${game.score.to_str()} of goal ${game.goal.to_str()}; the answer was ${fmt_dec(game.expected)}. Type next for a harder challenge or quit.")
    } else {
        next_game = advance_game(game, game.score, 0, lives)
        with_game(model, next_game, "WRONG strike ${(3 - lives).to_str()} of 3, lives left ${lives.to_str()}, streak reset. Round ${next_game.round_no.to_str()}: ${next_game.question}")
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    game = model.game
    if game.status != "playing" {
        fail(model, "ERROR no challenge in progress; type challenge to start")
    } else {
        score = if game.score >= 5 { game.score - 5 } else { 0 }
        hinted = {
            status: game.status,
            score,
            goal: game.goal,
            lives: game.lives,
            streak: game.streak,
            round_no: game.round_no,
            level: game.level,
            counter: game.counter,
            question: game.question,
            hint_text: game.hint_text,
            expected: game.expected,
        }
        with_game(model, hinted, "${game.hint_text} (-5 points, score ${score.to_str()} of goal ${game.goal.to_str()})")
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    game = model.game
    if game.status == "won" or game.status == "lost" {
        level = cap_u64(game.level + 1, 99)
        goal = game.score + 100 + 50 * (level - 1)
        next_game = playing_game(game.counter, level, game.score, goal)
        with_game(model, next_game, "CHALLENGE level ${level.to_str()}: banked score ${game.score.to_str()}, new goal ${goal.to_str()} points before 3 strikes. Round 1: ${next_game.question} Answer with: answer <number>")
    } else {
        fail(model, "ERROR next is available after winning or losing a challenge")
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    game = model.game
    if game.status == "idle" {
        fail(model, "ERROR no challenge to quit")
    } else {
        idle = {
            status: "idle",
            score: game.score,
            goal: game.goal,
            lives: 3,
            streak: 0,
            round_no: 0,
            level: 1,
            counter: game.counter,
            question: "",
            hint_text: "",
            expected: 0.0,
        }
        with_game(model, idle, "QUIT challenge. Back to the calculator. Banked score ${game.score.to_str()}.")
    }
}

streak_bonus : U64 -> U64
streak_bonus = |streak| if streak >= 4 { 20 } else { streak * 5 }

level_bonus : U64 -> U64
level_bonus = |level| if level >= 5 { 20 } else if level <= 1 { 0 } else { (level - 1) * 5 }

cap_u64 : U64, U64 -> U64
cap_u64 = |value, cap| if value > cap { cap } else { value }

## Small whole numbers as Dec, by counting up (callers cap the input).
dec_of_u64 : U64 -> Dec
dec_of_u64 = |n| if n == 0 { 0.0 } else { 1.0 + dec_of_u64(n - 1) }

## The deterministic question for `counter` (1-based) at `level`. Kinds
## cycle evaluate / slope / y-intercept / root; every cycle of four (the
## tier) and every level grows the coefficients, so rounds escalate.
make_question : U64, U64 -> ChallengeQuestion
make_question = |counter, level| {
    tier = cap_u64((counter - 1) / 4, 20)
    level_growth = cap_u64(level - 1, 20)
    slope_mag = 2.0 + dec_of_u64(counter % 3) + dec_of_u64(tier) + 2.0 * dec_of_u64(level_growth)
    slope = if counter % 5 == 4 { 0.0 - slope_mag } else { slope_mag }
    base_const = match counter % 8 {
        1 => 2.0
        2 => 0.0 - 3.0
        3 => 1.0
        4 => 0.0 - 4.0
        5 => 0.0
        6 => 4.0
        7 => 0.0 - 1.0
        _ => 3.0
    }
    growth = dec_of_u64(tier + level_growth)
    const_term = if base_const > 0.0 {
        base_const + growth
    } else if base_const < 0.0 {
        base_const - growth
    } else {
        growth
    }
    line = line_text(slope, const_term)
    match (counter - 1) % 4 {
        0 => {
            at_x = 2.0 + dec_of_u64(counter % 3) + dec_of_u64(tier)
            {
                text: "Evaluate f(${fmt_dec(at_x)}) for f(x) = ${line}.",
                hint_text: "Hint: substitute x = ${fmt_dec(at_x)} into f(x) = ${line}; multiply ${fmt_dec(slope)} by ${fmt_dec(at_x)} first, then apply the constant term.",
                expected: slope * at_x + const_term,
            }
        }
        1 => {
            text: "What is the slope of y = ${line}?",
            hint_text: "Hint: in y = mx + c, the slope m is the coefficient of x; find the number multiplying x.",
            expected: slope,
        }
        2 => {
            text: "What is the y-intercept of y = ${line}?",
            hint_text: "Hint: set x = 0; the y-intercept is the constant term c in y = mx + c.",
            expected: const_term,
        }
        _ => {
            root_at = dec_of_u64(counter % 5) - 2.0 + dec_of_u64(tier) + dec_of_u64(level_growth)
            root_line = line_text(slope, 0.0 - slope * root_at)
            {
                text: "What is the root (x-intercept) of y = ${root_line}?",
                hint_text: "Hint: set y = 0 in y = ${root_line}, move the constant term to the other side, then divide by the coefficient of x.",
                expected: root_at,
            }
        }
    }
}

## "3x + 2" / "-3x - 4" / "2x + 0" for slope and constant term.
line_text : Dec, Dec -> Str
line_text = |slope, const_term| {
    if const_term >= 0.0 {
        "${fmt_dec(slope)}x + ${fmt_dec(const_term)}"
    } else {
        "${fmt_dec(slope)}x - ${fmt_dec(0.0 - const_term)}"
    }
}

## Challenge status, prompt and button row, shared by both views.
challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    game = model.game
    status_line = "Challenge: status ${game.status} goal ${game.goal.to_str()} score ${game.score.to_str()} lives ${game.lives.to_str()} streak ${game.streak.to_str()} round ${game.round_no.to_str()} level ${game.level.to_str()}"
    prompt = match game.status {
        "playing" => "Question: ${game.question} (answer <number>, hint costs 5 points, quit leaves)"
        "won" => "Challenge won! Type next for a harder challenge keeping your banked score, or quit."
        "lost" => "Challenge lost. Type next for a harder challenge keeping your banked score, or quit."
        _ => "Type challenge to start: reach the goal score before 3 strikes."
    }
    [status_line, prompt, "[Challenge] [Hint] [Next]"]
}

error_msg : Str -> Str
error_msg = |code| match code {
    "EMPTY" => "ERROR empty expression"
    "TOOLONG" => "ERROR expression too long"
    _ => "ERROR syntax"
}

## Tokenize and check the grammar. Errors that depend on x (division by
## zero, overflow, a bad exponent) are not syntax errors: those points are
## simply undefined on the plot.
compile : Str -> Try(List(Token), Str)
compile = |text| {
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
                    match evaluate_at(toks, 1.0) {
                        Ok(_) => Ok(toks)
                        Err(code) => if code == "SYNTAX" { Err(code) } else { Ok(toks) }
                    }
                }
            }
        }
    }
}

evaluate_at : List(Token), Dec -> Try(Dec, Str)
evaluate_at = |toks, x| match parse_expr(toks, 0, x) {
    Err(code) => Err(code)
    Ok(parsed) => if parsed.next == List.len(toks) { Ok(parsed.value) } else { Err("SYNTAX") }
}

## f(x) for the source text, or an error code.
eval_text : Str, Dec -> Try(Dec, Str)
eval_text = |text, x| match compile(text) {
    Ok(toks) => evaluate_at(toks, x)
    Err(code) => Err(code)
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
        } else if b == 94 {
            tokenize(bytes, idx + 1, len, List.append(acc, Caret))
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
                    Ok(value) => if abs_dec(value) > limit { Err("SYNTAX") } else { tokenize(bytes, stop, len, List.append(acc, Num(value))) }
                    Err(_) => Err("SYNTAX")
                }
            }
        } else if is_alpha(b) {
            stop = scan_while(bytes, idx, len, is_alpha)
            word = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
            match word {
                "x" => tokenize(bytes, stop, len, List.append(acc, X))
                "X" => tokenize(bytes, stop, len, List.append(acc, X))
                "pi" => tokenize(bytes, stop, len, List.append(acc, Num(3.141592653589793238)))
                "e" => tokenize(bytes, stop, len, List.append(acc, Num(2.718281828459045235)))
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
parse_expr : List(Token), U64, Dec -> Try(Parsed, Str)
parse_expr = |toks, idx, x| match parse_term(toks, idx, x) {
    Ok(first) => expr_rest(toks, first, x)
    Err(code) => Err(code)
}

expr_rest : List(Token), Parsed, Dec -> Try(Parsed, Str)
expr_rest = |toks, acc, x| match List.get(toks, acc.next) {
    Ok(Plus) => match combine(parse_term(toks, acc.next + 1, x), acc.value, add_c) {
        Ok(next) => expr_rest(toks, next, x)
        Err(code) => Err(code)
    }
    Ok(Minus) => match combine(parse_term(toks, acc.next + 1, x), acc.value, sub_c) {
        Ok(next) => expr_rest(toks, next, x)
        Err(code) => Err(code)
    }
    _ => Ok(acc)
}

## term := unary (('*' | '/') unary | implicit-times unary)*
## Implicit multiplication applies before `x` and `(`: `2x`, `3(x + 1)`.
parse_term : List(Token), U64, Dec -> Try(Parsed, Str)
parse_term = |toks, idx, x| match parse_unary(toks, idx, x) {
    Ok(first) => term_rest(toks, first, x)
    Err(code) => Err(code)
}

term_rest : List(Token), Parsed, Dec -> Try(Parsed, Str)
term_rest = |toks, acc, x| match List.get(toks, acc.next) {
    Ok(Times) => match combine(parse_unary(toks, acc.next + 1, x), acc.value, mul_c) {
        Ok(next) => term_rest(toks, next, x)
        Err(code) => Err(code)
    }
    Ok(Divide) => match combine(parse_unary(toks, acc.next + 1, x), acc.value, div_c) {
        Ok(next) => term_rest(toks, next, x)
        Err(code) => Err(code)
    }
    Ok(X) => match combine(parse_unary(toks, acc.next, x), acc.value, mul_c) {
        Ok(next) => term_rest(toks, next, x)
        Err(code) => Err(code)
    }
    Ok(LParen) => match combine(parse_unary(toks, acc.next, x), acc.value, mul_c) {
        Ok(next) => term_rest(toks, next, x)
        Err(code) => Err(code)
    }
    _ => Ok(acc)
}

## unary := ('-' | '+') unary | power
parse_unary : List(Token), U64, Dec -> Try(Parsed, Str)
parse_unary = |toks, idx, x| match List.get(toks, idx) {
    Ok(Minus) => match parse_unary(toks, idx + 1, x) {
        Ok(inner) => Ok({ value: 0.0 - inner.value, next: inner.next })
        Err(code) => Err(code)
    }
    Ok(Plus) => parse_unary(toks, idx + 1, x)
    _ => parse_power(toks, idx, x)
}

## power := primary ('^' unary)?   (right associative: 2^3^2 = 2^9)
parse_power : List(Token), U64, Dec -> Try(Parsed, Str)
parse_power = |toks, idx, x| match parse_primary(toks, idx, x) {
    Err(code) => Err(code)
    Ok(base) => match List.get(toks, base.next) {
        Ok(Caret) => match parse_unary(toks, base.next + 1, x) {
            Err(code) => Err(code)
            Ok(exponent) => match pow_c(base.value, exponent.value) {
                Ok(value) => Ok({ value, next: exponent.next })
                Err(code) => Err(code)
            }
        }
        _ => Ok(base)
    }
}

## primary := number | 'x' | '(' expr ')'
parse_primary : List(Token), U64, Dec -> Try(Parsed, Str)
parse_primary = |toks, idx, x| match List.get(toks, idx) {
    Ok(Num(value)) => Ok({ value, next: idx + 1 })
    Ok(X) => Ok({ value: x, next: idx + 1 })
    Ok(LParen) => match parse_expr(toks, idx + 1, x) {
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
abs_dec = |v| if v < 0.0 { 0.0 - v } else { v }

checked : Dec -> Try(Dec, Str)
checked = |v| if abs_dec(v) > limit { Err("OVERFLOW") } else { Ok(v) }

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

## base ^ n for a whole n in 0..64, by repeated checked multiplication.
pow_c : Dec, Dec -> Try(Dec, Str)
pow_c = |base, exponent| {
    text = fmt_dec(exponent)
    if List.any(Str.to_utf8(text), |b| b == 46 or b == 45) {
        Err("EXP")
    } else {
        match U64.from_str(text) {
            Ok(n) => if n > max_exponent { Err("EXP") } else { pow_loop(base, n, 1.0) }
            Err(_) => Err("EXP")
        }
    }
}

pow_loop : Dec, U64, Dec -> Try(Dec, Str)
pow_loop = |base, n, acc| {
    if n == 0 {
        Ok(acc)
    } else {
        match mul_c(acc, base) {
            Ok(next) => pow_loop(base, n - 1, next)
            Err(code) => Err(code)
        }
    }
}

## ---- sampling --------------------------------------------------------------

## One sample per dot column, at the column's centre.
samples : List(Token), Window -> List(Sample)
samples = |toks, w| {
    dx = (w.xmax - w.xmin) / 80.0
    sample_loop(toks, w.xmin + dx / 2.0, dx, 0, [])
}

sample_loop : List(Token), Dec, Dec, U64, List(Sample) -> List(Sample)
sample_loop = |toks, x, dx, k, acc| {
    if k >= dots_wide {
        acc
    } else {
        s = match evaluate_at(toks, x) {
            Ok(y) => { x, y, ok: Bool.True }
            Err(_) => { x, y: 0.0, ok: Bool.False }
        }
        sample_loop(toks, x + dx, dx, k + 1, List.append(acc, s))
    }
}

## Dot row (0 = top) of a y value, or an error when it is outside the window.
row_of : Dec, Window -> Try(U64, Str)
row_of = |y, w| {
    if y > w.ymax or y < w.ymin {
        Err("OUT")
    } else {
        dy = (w.ymax - w.ymin) / 40.0
        Ok(row_loop(y, w.ymax - dy, dy, 0))
    }
}

row_loop : Dec, Dec, Dec, U64 -> U64
row_loop = |y, threshold, dy, r| {
    if r + 1 >= dots_high {
        r
    } else if y > threshold {
        r
    } else {
        row_loop(y, threshold - dy, dy, r + 1)
    }
}

## Dot column of an x value, or an error when it is outside the window.
col_of : Dec, Window -> Try(U64, Str)
col_of = |x, w| {
    if x > w.xmax or x < w.xmin {
        Err("OUT")
    } else {
        dx = (w.xmax - w.xmin) / 80.0
        Ok(col_loop(x, w.xmin + dx, dx, 0))
    }
}

col_loop : Dec, Dec, Dec, U64 -> U64
col_loop = |x, threshold, dx, c| {
    if c + 1 >= dots_wide {
        c
    } else if x < threshold {
        c
    } else {
        col_loop(x, threshold + dx, dx, c + 1)
    }
}

## Braille dot bit for a dot at (column 0..1, row 0..3) inside one cell.
dot_bit : U64, U64 -> U64
dot_bit = |dc, dr| {
    if dc == 0 {
        if dr == 0 { 1 } else if dr == 1 { 2 } else if dr == 2 { 4 } else { 64 }
    } else {
        if dr == 0 { 8 } else if dr == 1 { 16 } else if dr == 2 { 32 } else { 128 }
    }
}

set_dot : List(U64), U64, U64 -> List(U64)
set_dot = |grid, sx, sy| {
    if sx >= dots_wide or sy >= dots_high {
        grid
    } else {
        idx = (sy / 4) * cols + sx / 2
        bit = dot_bit(sx % 2, sy % 4)
        match List.get(grid, idx) {
            Ok(cur) => List.set(grid, idx, U64.bitwise_or(cur, bit)) ?? grid
            Err(_) => grid
        }
    }
}

## Set the dots of column sx from row a to row b (either order).
fill_column : List(U64), U64, U64, U64 -> List(U64)
fill_column = |grid, sx, a, b| {
    lo = if a < b { a } else { b }
    hi = if a < b { b } else { a }
    fill_loop(grid, sx, lo, hi)
}

fill_loop : List(U64), U64, U64, U64 -> List(U64)
fill_loop = |grid, sx, r, hi| {
    if r > hi {
        grid
    } else {
        fill_loop(set_dot(grid, sx, r), sx, r + 1, hi)
    }
}

## Axes are dotted (every other dot) so the curve stays distinguishable.
draw_axes : List(U64), Window -> List(U64)
draw_axes = |grid, w| {
    with_x_axis = match row_of(0.0, w) {
        Ok(r) => List.fold(count_up(dots_wide), grid, |g, c| if c % 2 == 0 { set_dot(g, c, r) } else { g })
        Err(_) => grid
    }
    match col_of(0.0, w) {
        Ok(c) => List.fold(count_up(dots_high), with_x_axis, |g, r| if r % 2 == 0 { set_dot(g, c, r) } else { g })
        Err(_) => with_x_axis
    }
}

## The curve: a dot per in-window sample, joined to the previous in-window
## sample by a vertical run so steep parts stay connected.
draw_curve : List(U64), List(Sample), Window -> List(U64)
draw_curve = |grid, ss, w| {
    start = { grid, prev: 0, have_prev: Bool.False, col: 0 }
    done = List.fold(ss, start, |st, s| {
        here = if s.ok { row_of(s.y, w) } else { Err("UNDEF") }
        match here {
            Ok(r) => {
                g = if st.have_prev { fill_column(st.grid, st.col, st.prev, r) } else { set_dot(st.grid, st.col, r) }
                { grid: g, prev: r, have_prev: Bool.True, col: st.col + 1 }
            }
            Err(_) => { grid: st.grid, prev: 0, have_prev: Bool.False, col: st.col + 1 }
        }
    })
    done.grid
}

plot_grid : List(Token), Window -> List(U64)
plot_grid = |toks, w| draw_curve(draw_axes(List.repeat(0, cols * rows), w), samples(toks, w), w)

## UTF-8 bytes of U+2800 + mask (the Braille pattern block).
braille_bytes : U64 -> List(U8)
braille_bytes = |mask| {
    m = mask % 256
    [226, 160 + (m / 64).to_u8_wrap(), 128 + (m % 64).to_u8_wrap()]
}

grid_lines : List(U64) -> List(Str)
grid_lines = |grid| List.map(count_up(rows), |r| {
    cells = List.sublist(grid, { start: r * cols, len: cols })
    Str.from_utf8_lossy(List.fold(cells, [], |acc, m| List.concat(acc, braille_bytes(m))))
})

count_up : U64 -> List(U64)
count_up = |n| count_loop(0, n, [])

count_loop : U64, U64, List(U64) -> List(U64)
count_loop = |i, n, acc| if i >= n { acc } else { count_loop(i + 1, n, List.append(acc, i)) }

## ---- analysis --------------------------------------------------------------

## Up to four roots in the window: exact zeros at sample points, plus a
## bisection (40 halvings) wherever f changes sign between neighbouring
## samples. A sign change across a pole (like 1/x at 0) is rejected because
## f does not approach zero there.
roots : List(Token), List(Sample) -> List(Dec)
roots = |toks, ss| {
    start = { prev: { x: 0.0, y: 0.0, ok: Bool.False }, found: [] }
    done = List.fold(ss, start, |st, s| {
        found = if !(s.ok) {
            st.found
        } else if s.y == 0.0 {
            List.append(st.found, s.x)
        } else if st.prev.ok and st.prev.y != 0.0 and (st.prev.y < 0.0) != (s.y < 0.0) {
            match bisect(toks, st.prev.x, st.prev.y, s.x, 40) {
                Ok(r) => List.append(st.found, r)
                Err(_) => st.found
            }
        } else {
            st.found
        }
        { prev: s, found }
    })
    List.take_first(done.found, max_roots)
}

bisect : List(Token), Dec, Dec, Dec, U64 -> Try(Dec, Str)
bisect = |toks, lo, flo, hi, n| {
    mid = (lo + hi) / 2.0
    match evaluate_at(toks, mid) {
        Err(code) => Err(code)
        Ok(fm) => {
            if n == 0 or fm == 0.0 {
                if abs_dec(fm) <= 0.001 { Ok(mid) } else { Err("POLE") }
            } else if (fm < 0.0) == (flo < 0.0) {
                bisect(toks, mid, fm, hi, n - 1)
            } else {
                bisect(toks, lo, flo, mid, n - 1)
            }
        }
    }
}

## Smallest and largest sampled value (whether or not it is in the window).
extrema : List(Sample) -> Extrema
extrema = |ss| List.fold(ss, { have: Bool.False, min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 }, |acc, s| {
    if !(s.ok) {
        acc
    } else if !(acc.have) {
        { have: Bool.True, min_x: s.x, min_y: s.y, max_x: s.x, max_y: s.y }
    } else {
        lower = s.y < acc.min_y
        higher = s.y > acc.max_y
        {
            have: Bool.True,
            min_x: if lower { s.x } else { acc.min_x },
            min_y: if lower { s.y } else { acc.min_y },
            max_x: if higher { s.x } else { acc.max_x },
            max_y: if higher { s.y } else { acc.max_y },
        }
    }
})

## The text fallback: f at 9 evenly spaced x values across the window.
table : List(Token), Window -> List({ x : Str, y : Str })
table = |toks, w| {
    step = (w.xmax - w.xmin) / 8.0
    done = List.fold(count_up(9), { x: w.xmin, rows: [] }, |acc, _| {
        y = match evaluate_at(toks, acc.x) {
            Ok(v) => round6(v)
            Err(_) => "undefined"
        }
        { x: acc.x + step, rows: List.append(acc.rows, { x: round6(acc.x), y }) }
    })
    done.rows
}

## ---- formatting ------------------------------------------------------------

## Render a Dec without trailing fractional zeros: 10.0 -> "10", 0.50 -> "0.5".
fmt_dec : Dec -> Str
fmt_dec = |value| {
    bytes = Str.to_utf8(Dec.to_str(value))
    has_point = List.any(bytes, |b| b == 46)
    trimmed = if has_point { drop_trailing_fraction(bytes) } else { bytes }
    text = Str.from_utf8_lossy(trimmed)
    if text == "-0" { "0" } else { text }
}

## Round half away from zero to 6 decimal places, then render.
round6 : Dec -> Str
round6 = |value| {
    nudged = if value < 0.0 { value - 0.0000005 } else { value + 0.0000005 }
    bytes = Str.to_utf8(Dec.to_str(nudged))
    cut = match find_point(bytes, 0, List.len(bytes)) {
        Ok(p) => List.take_first(bytes, p + 7)
        Err(_) => bytes
    }
    text = Str.from_utf8_lossy(drop_trailing_fraction(cut))
    if text == "-0" { "0" } else { text }
}

find_point : List(U8), U64, U64 -> Try(U64, Str)
find_point = |bytes, idx, len| {
    if idx >= len {
        Err("NONE")
    } else if (List.get(bytes, idx) ?? 0) == 46 {
        Ok(idx)
    } else {
        find_point(bytes, idx + 1, len)
    }
}

drop_trailing_fraction : List(U8) -> List(U8)
drop_trailing_fraction = |bytes| {
    if !(List.any(bytes, |b| b == 46)) {
        bytes
    } else {
        match List.last(bytes) {
            Ok(b) => if b == 48 { drop_trailing_fraction(List.drop_last(bytes, 1)) } else if b == 46 { List.drop_last(bytes, 1) } else { bytes }
            Err(_) => bytes
        }
    }
}

## Text after the first space of the raw line (the command word removed).
rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = scan_while(bytes, 0, len, |b| b != 32)
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

window_text : Window -> Str
window_text = |w| "x ${fmt_dec(w.xmin)}..${fmt_dec(w.xmax)}, y ${fmt_dec(w.ymin)}..${fmt_dec(w.ymax)}"

## Summary lines shared by the stdio view and the semantic view.
analysis_lines : Model -> List(Str)
analysis_lines = |model| match compile(model.expr) {
    Err(_) => ["No function. Try: plot x^2 - 2"]
    Ok(toks) => {
        ss = samples(toks, model.win)
        found = roots(toks, ss)
        root_text = if List.is_empty(found) { "none in view" } else { Str.join_with(List.map(found, round6), ", ") }
        ext = extrema(ss)
        ext_lines = if ext.have {
            [
                "min y = ${round6(ext.min_y)} at x = ${round6(ext.min_x)} (sampled)",
                "max y = ${round6(ext.max_y)} at x = ${round6(ext.max_x)} (sampled)",
            ]
        } else {
            ["undefined across the window"]
        }
        List.concat(["y = ${model.expr}", "roots: ${root_text}"], ext_lines)
    }
}

plot_lines : Model -> List(Str)
plot_lines = |model| match compile(model.expr) {
    Err(_) => []
    Ok(toks) => grid_lines(plot_grid(toks, model.win))
}

table_lines : Model -> List(Str)
table_lines = |model| match compile(model.expr) {
    Err(_) => []
    Ok(toks) => List.map(table(toks, model.win), |r| "f(${r.x}) = ${r.y}")
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    plot_items = List.map(plot_lines(model), |l| Ui.text(l))
    table_rows = match compile(model.expr) {
        Err(_) => []
        Ok(toks) => List.map(table(toks, model.win), |r| Ui.row([Ui.data_cell(r.x), Ui.data_cell(r.y)]))
    }
    root = Ui.document([
        Ui.page(
            "Function plotter",
            List.concat(
                [
                    Ui.heading(1, "Function plotter"),
                    Ui.text("Window: ${window_text(model.win)}"),
                    Ui.card("Plot", plot_items),
                    Ui.list("unordered", List.map(analysis_lines(model), |l| Ui.item_text(l))),
                    Ui.table("Samples", List.concat([Ui.row([Ui.header_cell("x"), Ui.header_cell("f(x)")])], table_rows)),
                ],
                List.concat(
                    List.map(challenge_lines(model), |l| Ui.text(l)),
                    [Ui.text("Status: ${model.last_msg}"), Ui.text(help_text)],
                ),
            ),
        ),
    ])
    Ui.render_json(
        Ui.doc("Function plotter", root, [
            Ui.action("plot", "plot x^2 - 2", "Plot a function of x"),
            Ui.action("zoom-in", "zoom in", "Zoom in"),
            Ui.action("zoom-out", "zoom out", "Zoom out"),
            Ui.action("pan-left", "pan left", "Pan left"),
            Ui.action("pan-right", "pan right", "Pan right"),
            Ui.action("reset", "reset", "Reset the window"),
            Ui.action("challenge", "challenge", "Start the challenge game"),
            Ui.action("hint", "hint", "Buy a hint for 5 points"),
            Ui.action("next", "next", "Next harder challenge after a win or loss"),
            Ui.action("quit", "quit", "Quit the challenge"),
            Ui.action("clear", "clear", "Clear the function"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "GRAPH ${window_text(model.win)}"
    lines = List.concat(List.concat(List.concat(List.concat([header], plot_lines(model)), analysis_lines(model)), table_lines(model)), challenge_lines(model))
    Line.format_lines(List.append(lines, model.last_msg))
}

records : Model -> Str
records = |model| {
    root_values = match compile(model.expr) {
        Err(_) => []
        Ok(toks) => List.map(roots(toks, samples(toks, model.win)), |r| RocJson.String(round6(r)))
    }
    base_fields = [
        { key: "app_id", value: RocJson.String("calc-graph") },
        { key: "expr", value: RocJson.String(model.expr) },
        { key: "window", value: window_json(model.win) },
        { key: "roots", value: RocJson.Array(root_values) },
    ]
    game_fields = if model.game.counter == 0 {
        []
    } else {
        [
            { key: "score", value: RocJson.Number(model.game.score.to_str()) },
            { key: "goal", value: RocJson.Number(model.game.goal.to_str()) },
            { key: "lives", value: RocJson.Number(model.game.lives.to_str()) },
            { key: "streak", value: RocJson.Number(model.game.streak.to_str()) },
            { key: "round", value: RocJson.Number(model.game.round_no.to_str()) },
            { key: "level", value: RocJson.Number(model.game.level.to_str()) },
            { key: "challenge_status", value: RocJson.String(model.game.status) },
        ]
    }
    encode_or_empty(RocJson.Object(List.concat(base_fields, game_fields)))
}

window_json : Window -> RocJson
window_json = |w| RocJson.Object([
    { key: "xmin", value: RocJson.String(Dec.to_str(w.xmin)) },
    { key: "xmax", value: RocJson.String(Dec.to_str(w.xmax)) },
    { key: "ymin", value: RocJson.String(Dec.to_str(w.ymin)) },
    { key: "ymax", value: RocJson.String(Dec.to_str(w.ymax)) },
])

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## Dec values are stored as decimal strings so a round trip is exact.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "expr", value: RocJson.String(model.expr) },
        { key: "window", value: window_json(model.win) },
        { key: "game_status", value: RocJson.String(model.game.status) },
        { key: "game_score", value: RocJson.Number(model.game.score.to_str()) },
        { key: "game_goal", value: RocJson.Number(model.game.goal.to_str()) },
        { key: "game_lives", value: RocJson.Number(model.game.lives.to_str()) },
        { key: "game_streak", value: RocJson.Number(model.game.streak.to_str()) },
        { key: "game_round", value: RocJson.Number(model.game.round_no.to_str()) },
        { key: "game_level", value: RocJson.Number(model.game.level.to_str()) },
        { key: "game_counter", value: RocJson.Number(model.game.counter.to_str()) },
        { key: "game_question", value: RocJson.String(model.game.question) },
        { key: "game_hint", value: RocJson.String(model.game.hint_text) },
        { key: "game_answer", value: RocJson.String(fmt_dec(model.game.expected)) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        raw_expr = str_field(doc, "expr")
        expr = match compile(raw_expr) {
            Ok(_) => raw_expr
            Err(_) => ""
        }
        w = match RocJson.get(doc, "window") {
            Ok(wv) => {
                candidate = {
                    xmin: dec_field(wv, "xmin"),
                    xmax: dec_field(wv, "xmax"),
                    ymin: dec_field(wv, "ymin"),
                    ymax: dec_field(wv, "ymax"),
                }
                if window_ok(candidate) { candidate } else { default_window }
            }
            Err(_) => default_window
        }
        raw_status = str_field(doc, "game_status")
        question = str_field(doc, "game_question")
        status = if (raw_status == "playing" or raw_status == "won" or raw_status == "lost") and !(raw_status == "playing" and question == "") {
            raw_status
        } else {
            "idle"
        }
        goal_raw = RocJson.get_number_u64_or(doc, "game_goal", 100)
        level_raw = RocJson.get_number_u64_or(doc, "game_level", 1)
        game = {
            status,
            score: cap_u64(RocJson.get_number_u64_or(doc, "game_score", 0), 1000000),
            goal: if goal_raw == 0 { 100 } else { cap_u64(goal_raw, 1000000) },
            lives: cap_u64(RocJson.get_number_u64_or(doc, "game_lives", 3), 3),
            streak: cap_u64(RocJson.get_number_u64_or(doc, "game_streak", 0), 100000),
            round_no: cap_u64(RocJson.get_number_u64_or(doc, "game_round", 0), 100000),
            level: if level_raw == 0 { 1 } else { cap_u64(level_raw, 99) },
            counter: cap_u64(RocJson.get_number_u64_or(doc, "game_counter", 0), 100000),
            question,
            hint_text: str_field(doc, "game_hint"),
            expected: dec_field(doc, "game_answer"),
        }
        { expr, win: w, steps: RocJson.get_number_u64_or(doc, "steps", 0), last_msg: "RESTORED", game }
    }
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(t) => Line.format_line(t)
        Err(_) => ""
    }
    Err(_) => ""
}

dec_field : RocJson, Str -> Dec
dec_field = |doc, key| match Dec.from_str(str_field(doc, key)) {
    Ok(value) => value
    Err(_) => 0.0
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(t) => t
    Err(_) => "{}"
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

roots_of : Str, Window -> List(Str)
roots_of = |expr, w| match compile(expr) {
    Ok(toks) => List.map(roots(toks, samples(toks, w)), round6)
    Err(_) => []
}

expect init(0).win == default_window
expect eval_text("2x + 1", 3.0) == Ok(7.0)
expect eval_text("x^2", -3.0) == Ok(9.0)
expect eval_text("-x^2", 3.0) == Ok(0.0 - 9.0)
expect eval_text("2^3^2", 0.0) == Ok(512.0)
expect eval_text("3(x + 1)", 1.0) == Ok(6.0)
expect eval_text("x^0", 5.0) == Ok(1.0)
expect eval_text("0.1x + 0.2", 1.0) == Ok(0.3)
expect eval_text("1/x", 0.0) == Err("DIV0")
expect eval_text("2^x", 0.5) == Err("EXP")
expect eval_text("2^65", 0.0) == Err("EXP")
expect eval_text("10^20", 0.0) == Err("OVERFLOW")
expect eval_text("x +", 1.0) == Err("SYNTAX")
expect eval_text("y + 1", 1.0) == Err("SYNTAX")
expect eval_text("", 1.0) == Err("EMPTY")
expect run(["plot x^2 - 2"]).last_msg == "PLOT y = x^2 - 2"
expect run(["plot 1/x"]).expr == "1/x"
expect run(["plot x +"]).last_msg == "ERROR syntax"
expect run(["plot sin(x)"]).last_msg == "ERROR syntax"
expect run(["plot x^2", "plot )"]).expr == "x^2"
expect roots_of("x^2 - 2", default_window) == ["-1.414214", "1.414214"]
expect roots_of("x - 2", default_window) == ["2"]
expect roots_of("(x - 1)(x + 3)", default_window) == ["-3", "1"]
expect roots_of("1/x", default_window) == []
expect roots_of("x^2 + 1", default_window) == []
expect roots_of("x", default_window) == ["0"]
expect round6(1.4142135623) == "1.414214"
expect round6(1.9999999999) == "2"
expect round6(0.0 - 0.0000001) == "0"
expect round6(0.0 - 2.5) == "-2.5"
expect braille_bytes(0) == [226, 160, 128]
expect braille_bytes(255) == [226, 163, 191]
expect dot_bit(0, 3) == 64 and dot_bit(1, 3) == 128 and dot_bit(1, 0) == 8
expect set_dot(List.repeat(0, cols * rows), 1, 5) == List.concat(List.repeat(0, cols), List.concat([16], List.repeat(0, cols * rows - cols - 1)))
expect row_of(10.0, default_window) == Ok(0)
expect row_of(0.0 - 10.0, default_window) == Ok(39)
expect row_of(0.0, default_window) == Ok(20)
expect row_of(10.5, default_window) == Err("OUT")
expect col_of(0.0 - 10.0, default_window) == Ok(0)
expect col_of(0.0, default_window) == Ok(40)
expect col_of(10.0, default_window) == Ok(79)
expect {
    m = run(["plot x"])
    lines = plot_lines(m)
    List.len(lines) == rows and List.all(lines, |l| List.len(Str.to_utf8(l)) == cols * 3)
}
expect {
    # A constant above the window draws only the axes.
    with_axes = grid_lines(draw_axes(List.repeat(0, cols * rows), default_window))
    plot_lines(run(["plot 50"])) == with_axes
}
expect {
    ext = match compile("x^2") {
        Ok(toks) => extrema(samples(toks, default_window))
        Err(_) => { have: Bool.False, min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 }
    }
    ext.have and ext.min_y == 0.015625 and ext.max_y == 97.515625
}
expect {
    rows_out = match compile("x^2") {
        Ok(toks) => table(toks, default_window)
        Err(_) => []
    }
    List.map(rows_out, |r| r.y) == ["100", "56.25", "25", "6.25", "0", "6.25", "25", "56.25", "100"]
}
expect run(["zoom in"]).win == { xmin: 0.0 - 5.0, xmax: 5.0, ymin: 0.0 - 5.0, ymax: 5.0 }
expect run(["zoom out"]).win == { xmin: 0.0 - 20.0, xmax: 20.0, ymin: 0.0 - 20.0, ymax: 20.0 }
expect run(["pan right", "pan up"]).win == { xmin: 0.0 - 5.0, xmax: 15.0, ymin: 0.0 - 5.0, ymax: 15.0 }
expect run(["view 0 4 -1 1"]).win == { xmin: 0.0, xmax: 4.0, ymin: 0.0 - 1.0, ymax: 1.0 }
expect run(["view 4 0 -1 1"]).last_msg == "ERROR window must have xmin < xmax, ymin < ymax, spans of at least 0.000001 and bounds within 10^9"
expect run(["view 1 2"]).last_msg == "ERROR view needs xmin xmax ymin ymax"
expect run(["zoom in", "reset"]).win == default_window
expect run(["plot x", "clear"]).expr == ""
expect run(["zoom sideways"]).last_msg == "ERROR zoom in or zoom out"
expect {
    m = run(["plot x^3 - x", "view -2 2 -3 3"])
    r = restore(snapshot(m))
    r.expr == m.expr and r.win == m.win and r.steps == m.steps
}
expect restore("{{bad").expr == ""
expect Str.contains(stdio_view(run(["plot x^2 - 2"])), "roots: -1.414214, 1.414214")
expect Str.contains(view(run(["plot x^2 - 4"])), "roots: -2, 2")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect !Line.has_escape(stdio_view(run(["plot x\u(001b)[31m"])))
expect Str.contains(records(run(["plot x - 3"])), "\"roots\":[\"3\"]")

expect {
    m = run(["challenge"])
    m.game.status == "playing" and m.game.score == 0 and m.game.goal == 100 and m.game.lives == 3 and m.game.streak == 0 and m.game.round_no == 1 and Str.contains(m.game.question, "Evaluate f(3) for f(x) = 3x + 2")
}
expect {
    # Four correct answers (evaluate, slope, intercept, root) reach the goal.
    m = run(["challenge", "answer 11", "answer 4", "answer 1", "answer 2"])
    m.game.status == "won" and m.game.score == 110 and m.game.streak == 4 and m.game.lives == 3 and Str.contains(m.last_msg, "Challenge won")
}
expect {
    m = run(["challenge", "answer 999", "answer 999", "answer 999"])
    m.game.status == "lost" and m.game.lives == 0 and m.game.score == 0 and m.game.streak == 0 and Str.contains(m.last_msg, "Challenge lost")
}
expect {
    m = run(["challenge", "answer 11", "hint"])
    m.game.score == 15 and m.game.status == "playing" and Str.contains(m.last_msg, "Hint:") and Str.contains(m.last_msg, "coefficient of x")
}
expect {
    # next after a win: harder level, banked score kept, higher goal.
    m = run(["challenge", "answer 11", "answer 4", "answer 1", "answer 2", "next"])
    m.game.status == "playing" and m.game.level == 2 and m.game.score == 110 and m.game.goal == 260 and m.game.lives == 3 and m.game.round_no == 1 and Str.contains(m.game.question, "7x + 2")
}
expect {
    m = run(["challenge", "answer 999", "answer 999", "answer 999", "next"])
    m.game.status == "playing" and m.game.level == 2 and m.game.score == 0 and m.game.goal == 150 and m.game.lives == 3
}
expect {
    m = run(["plot x^2", "challenge", "answer 11", "quit", "plot x - 1"])
    m.game.status == "idle" and m.expr == "x - 1" and m.game.score == 20 and Str.contains(m.last_msg, "PLOT")
}
expect run(["challenge", "answer nope"]).game.lives == 3
expect {
    m = run(["challenge", "answer 999", "answer 4"])
    m.game.lives == 2 and m.game.streak == 1 and m.game.score == 20 and m.game.round_no == 3
}
expect {
    # Legacy snapshot without any game_* keys restores as an idle game.
    r = restore("{\"steps\":2,\"expr\":\"x - 3\",\"window\":{\"xmin\":\"-10\",\"xmax\":\"10\",\"ymin\":\"-10\",\"ymax\":\"10\"}}")
    r.expr == "x - 3" and r.steps == 2 and r.game.status == "idle" and r.game.score == 0 and r.game.goal == 100 and r.game.lives == 3
}
expect {
    m = run(["challenge", "answer 11", "hint"])
    r = restore(snapshot(m))
    r.game.status == "playing" and r.game.score == 15 and r.game.goal == 100 and r.game.counter == 2 and r.game.question == m.game.question and r.game.expected == m.game.expected
}
expect Str.contains(records(run(["challenge", "answer 11"])), "\"score\":20") and !Str.contains(records(init(0)), "\"score\"")
expect {
    text = stdio_view(run(["challenge"]))
    Str.contains(text, "[Challenge] [Hint] [Next]") and Str.contains(text, "goal 100") and Str.contains(text, "score 0") and Str.contains(text, "lives 3") and Str.contains(text, "streak 0") and Str.contains(text, "round 1") and Str.contains(view(run(["challenge"])), "[Challenge] [Hint] [Next]")
## UX conformance oracle: help/usage preserve expr/win without leaking across mutations; semantic view exposes help, clear, and reset.
expect {
    m_plot = run(["plot x^2 - 2", "zoom in"])
    m_help = update(m_plot, 1, "help")
    m_usage = update(m_plot, 1, "usage")
    m_after = update(m_help, 1, "plot x + 1")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.expr == m_plot.expr
    and m_help.win == m_plot.win
    and !Str.contains(m_after.last_msg, "Commands:")
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"clear\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}
