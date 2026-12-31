import lib.Ui
import lib.Line
import lib.RocJson
import primitives.OptionalCap

## calc-sci-rpn: a scientific calculator with RPN and algebraic modes
## (Starter Conformance Library calculator family, slice 5 of #21551).
##
## Every number is a Roc `Dec`. Square root, exp, ln, log, the trig
## functions and their inverses are computed in pure Roc (Newton steps and
## Taylor/atanh series on `Dec`), so results are bit-identical on every
## target. Displays round to 10 decimal places; the stack keeps full
## precision, so `0.1 0.2 +` is exactly `0.3`.
##
## Every change is appended to a journal of the lines that made it. `undo`
## and `redo` walk the journal, and a snapshot is the journal itself: restore
## replays it to the same state. (The host-backed `journal.append` /
## `journal.read` capability of the design is not wired for Roc apps yet;
## this journal lives in the app's own state.)
##
## Line protocol (identical on every surface):
## - RPN mode (default): space-separated words, applied left to right, the
##   whole line or nothing: numbers push; `+ - * / ^ hypot swap`; `neg inv
##   sqrt sq abs sin cos tan asin acos atan ln log exp`; `dup drop clear`;
##   `sum mean sd` over the whole stack; `pi e`; `sto <name>` stores the top,
##   `rcl <name>` or a bare `<name>` pushes it; `push` is ignored (so
##   `push 3` works)
## - algebraic mode: `2 + 3 * 4`, `hypot(x, 4)`, `sin(30)`, `-2^2`,
##   `r = 5`, with `ans` for the top of the stack; results are pushed
## - `rpn` / `alg` switch mode; `deg` / `rad` switch angle units
## - `eval <expr>` evaluates algebraically in either mode
## - `undo`, `redo`, `journal`, `reset`

Var : { name : Str, value : Dec }

CalculatorState : { stack : List(Dec), vars : List(Var), angle : Str, mode : Str }

Snap : { id : U64, line : Str, state : CalculatorState }

Entry : { line : Str, top : Str }

Model : {
    base : CalculatorState,
    journal : List(Snap),
    undone : List(Snap),
    next_id : U64,
    steps : U64,
    seed : U64,
    game : Str,
    last_msg : Str,
}

Token : [Num(Dec), Ident(Str), Plus, Minus, Times, Divide, Caret, LParen, RParen, Comma, Equals]

Parsed : { value : Dec, next : U64 }

max_stack : U64
max_stack = 64

max_journal : U64
max_journal = 64

max_input : U64
max_input = 200

max_name : U64
max_name = 16

limit : Dec
limit = 10000000000000000000.0

pi : Dec
pi = 3.141592653589793238

half_pi : Dec
half_pi = 1.570796326794896619

two_pi : Dec
two_pi = 6.283185307179586477

e_const : Dec
e_const = 2.718281828459045235

ln2 : Dec
ln2 = 0.693147180559945309

ln10 : Dec
ln10 = 2.302585092994045684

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

empty_state : CalculatorState
empty_state = { stack: [], vars: [], angle: "rad", mode: "rpn" }

init : U64 -> Model
init = |seed| { base: empty_state, journal: [], undone: [], next_id: 1, steps: 0, seed, game: "", last_msg: "READY calc-sci-rpn" }

current : Model -> CalculatorState
current = |model| match List.last(model.journal) {
    Ok(snap) => snap.state
    Err(_) => model.base
}

help_text : Str
help_text = "Commands: RPN (<nums> + - * / ^ hypot swap neg inv sqrt sq abs sin cos tan asin acos atan ln log exp dup drop sum mean sd pi e sto <n> rcl <n>) | rpn | alg | deg | rad | eval <expr> | undo | redo | journal | clear | challenge (begin/play) | check (submit) | hint (clue) | next (continue) | restart (again) | reset | help."

is_single_word_command : Str -> Bool
is_single_word_command = |command| List.any(["challenge", "begin", "play", "check", "submit", "hint", "clue", "next", "continue", "restart", "again", "help", "usage", "undo", "redo", "journal", "reset", "clear", "deg", "rad", "rpn", "alg"], |c| c == command)

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    command = lower(cmd.command)
    rest = Str.trim(rest_after_command(line))
    st = current(model)
    if List.len(Str.to_utf8(line)) > max_input {
        fail(model, "ERROR line too long")
    } else if line == "" {
        fail(model, "ERROR empty command - type help. ${buttons_line(model)}")
    } else if is_single_word_command(command) and rest != "" {
        fail(model, "ERROR ${command} takes no arguments - type help")
    } else {
        match command {
            "challenge" | "begin" | "play" => challenge_cmd(model, "challenge")
            "check" | "submit" => challenge_cmd(model, "check")
            "hint" | "clue" => challenge_cmd(model, "hint")
            "next" | "continue" => challenge_cmd(model, "next")
            "restart" | "again" => challenge_cmd(model, "restart")
            "help" | "usage" => fail(model, "${help_text} ${buttons_line(model)}")
            "undo" => undo(model)
            "redo" => redo(model)
            "journal" => fail(model, "JOURNAL ${U64.to_str(List.len(model.journal))} entries, ${U64.to_str(List.len(model.undone))} to redo")
            "reset" => commit(model, line, { stack: [], vars: [], angle: st.angle, mode: st.mode }, "RESET stack and variables cleared (mode, angle and challenge kept; undo restores)")
            "clear" => commit(model, line, { stack: [], vars: st.vars, angle: st.angle, mode: st.mode }, "STACK (empty)")
            "deg" => commit(model, line, { stack: st.stack, vars: st.vars, angle: "deg", mode: st.mode }, "ANGLE deg")
            "rad" => commit(model, line, { stack: st.stack, vars: st.vars, angle: "rad", mode: st.mode }, "ANGLE rad")
            "rpn" => commit(model, line, { stack: st.stack, vars: st.vars, angle: st.angle, mode: "rpn" }, "MODE rpn")
            "alg" => commit(model, line, { stack: st.stack, vars: st.vars, angle: st.angle, mode: "alg" }, "MODE alg")
            "eval" => apply_result(model, line, alg_line(Str.trim(rest_after_command(line)), st))
            _ => {
                outcome = if st.mode == "alg" { alg_line(line, st) } else { rpn_line(line, st) }
                apply_result(model, line, outcome)
            }
        }
    }
}

apply_result : Model, Str, Try({ state : CalculatorState, msg : Str }, Str) -> Model
apply_result = |model, line, outcome| match outcome {
    Ok(done) => commit(model, line, done.state, done.msg)
    Err(msg) => fail(model, msg)
}

fail : Model, Str -> Model
fail = |model, msg| {
    base: model.base,
    journal: model.journal,
    undone: model.undone,
    next_id: model.next_id,
    steps: model.steps + 1,
    seed: model.seed,
    game: model.game, last_msg: msg,
}

## Append one journal entry; past the cap the oldest entry folds into base.
commit : Model, Str, CalculatorState, Str -> Model
commit = |model, line, st, msg| {
    appended = List.append(model.journal, { id: model.next_id, line, state: st })
    over = List.len(appended) > max_journal
    base = if over {
        match List.first(appended) {
            Ok(oldest) => oldest.state
            Err(_) => model.base
        }
    } else {
        model.base
    }
    journal = if over { List.drop_first(appended, 1) } else { appended }
    { base, journal, undone: [], next_id: model.next_id + 1, steps: model.steps + 1, seed: model.seed, game: model.game, last_msg: msg }
}

undo : Model -> Model
undo = |model| match List.last(model.journal) {
    Err(_) => fail(model, "ERROR nothing to undo")
    Ok(snap) => {
        journal = List.drop_last(model.journal, 1)
        next = { base: model.base, journal, undone: List.append(model.undone, snap), next_id: model.next_id, steps: model.steps + 1, seed: model.seed, game: model.game, last_msg: "" }
        fail(next, "UNDO #${U64.to_str(snap.id)} ${snap.line}; ${stack_text(current(next).stack)}")
    }
}

redo : Model -> Model
redo = |model| match List.last(model.undone) {
    Err(_) => fail(model, "ERROR nothing to redo")
    Ok(snap) => {
        next = {
            base: model.base,
            journal: List.append(model.journal, snap),
            undone: List.drop_last(model.undone, 1),
            next_id: model.next_id,
            steps: model.steps,
            seed: model.seed,
            game: model.game, last_msg: "",
        }
        fail(next, "REDO #${U64.to_str(snap.id)} ${snap.line}; ${stack_text(snap.state.stack)}")
    }
}

stack_text : List(Dec) -> Str
stack_text = |stack| if List.is_empty(stack) { "STACK (empty)" } else { "STACK ${Str.join_with(List.map(stack, fmt10), " ")}" }

result_msg : List(Dec) -> Str
result_msg = |stack| match List.last(stack) {
    Ok(top) => "RESULT ${fmt10(top)}"
    Err(_) => "STACK (empty)"
}

## ---- RPN -------------------------------------------------------------------

rpn_line : Str, CalculatorState -> Try({ state : CalculatorState, msg : Str }, Str)
rpn_line = |line, st| {
    words = List.keep_if(Str.split_on(line, " "), |w| w != "")
    match rpn_words(words, 0, st) {
        Ok(next) => Ok({ state: next, msg: result_msg(next.stack) })
        Err(msg) => Err(msg)
    }
}

rpn_words : List(Str), U64, CalculatorState -> Try(CalculatorState, Str)
rpn_words = |words, idx, st| match List.get(words, idx) {
    Err(_) => Ok(st)
    Ok(raw) => {
        w = lower(raw)
        if w == "push" {
            rpn_words(words, idx + 1, st)
        } else if w == "sto" {
            name = lower(List.get(words, idx + 1) ?? "")
            match List.last(st.stack) {
                Err(_) => Err("ERROR stack underflow: sto needs 1 number")
                Ok(top) => match set_var(st, name, top) {
                    Ok(next) => rpn_words(words, idx + 2, next)
                    Err(msg) => Err(msg)
                }
            }
        } else if w == "rcl" {
            name = lower(List.get(words, idx + 1) ?? "")
            match get_var(st, name) {
                Ok(v) => match push(st, v) {
                    Ok(next) => rpn_words(words, idx + 2, next)
                    Err(msg) => Err(msg)
                }
                Err(msg) => Err(msg)
            }
        } else {
            match rpn_word(w, st) {
                Ok(next) => rpn_words(words, idx + 1, next)
                Err(msg) => Err(msg)
            }
        }
    }
}

rpn_word : Str, CalculatorState -> Try(CalculatorState, Str)
rpn_word = |w, st| {
    if is_binary(w) {
        match pop2(st.stack) {
            Err(_) => Err("ERROR stack underflow: ${w} needs 2 numbers")
            Ok(p) => match apply_binary(w, p.a, p.b) {
                Ok(v) => Ok(with_stack(st, List.append(p.rest, v)))
                Err(msg) => Err(msg)
            }
        }
    } else if w == "swap" {
        match pop2(st.stack) {
            Err(_) => Err("ERROR stack underflow: swap needs 2 numbers")
            Ok(p) => Ok(with_stack(st, List.concat(p.rest, [p.b, p.a])))
        }
    } else if is_unary(w) {
        match List.last(st.stack) {
            Err(_) => Err("ERROR stack underflow: ${w} needs 1 number")
            Ok(x) => match apply_unary(w, x, st.angle) {
                Ok(v) => Ok(with_stack(st, List.append(List.drop_last(st.stack, 1), v)))
                Err(msg) => Err(msg)
            }
        }
    } else if w == "dup" {
        match List.last(st.stack) {
            Err(_) => Err("ERROR stack underflow: dup needs 1 number")
            Ok(x) => push(st, x)
        }
    } else if w == "drop" {
        if List.is_empty(st.stack) { Err("ERROR stack underflow: drop needs 1 number") } else { Ok(with_stack(st, List.drop_last(st.stack, 1))) }
    } else if w == "sum" or w == "mean" or w == "sd" {
        match stats(w, st.stack) {
            Ok(v) => Ok(with_stack(st, [v]))
            Err(msg) => Err(msg)
        }
    } else if w == "pi" {
        push(st, pi)
    } else if w == "e" {
        push(st, e_const)
    } else {
        match Dec.from_str(w) {
            Ok(v) => if abs_dec(v) > limit { Err("ERROR overflow") } else { push(st, v) }
            Err(_) => match get_var(st, w) {
                Ok(v) => push(st, v)
                Err(_) => Err("ERROR unknown word ${w}")
            }
        }
    }
}

is_binary : Str -> Bool
is_binary = |w| w == "+" or w == "-" or w == "*" or w == "/" or w == "^" or w == "hypot"

is_unary : Str -> Bool
is_unary = |w| {
    w == "neg" or w == "inv" or w == "sqrt" or w == "sq" or w == "abs" or w == "sin" or w == "cos" or w == "tan" or w == "asin" or w == "acos" or w == "atan" or w == "ln" or w == "log" or w == "exp"
}

pop2 : List(Dec) -> Try({ a : Dec, b : Dec, rest : List(Dec) }, Str)
pop2 = |stack| {
    n = List.len(stack)
    if n < 2 {
        Err("UNDERFLOW")
    } else {
        match List.get(stack, n - 2) {
            Ok(a) => match List.get(stack, n - 1) {
                Ok(b) => Ok({ a, b, rest: List.drop_last(stack, 2) })
                Err(_) => Err("UNDERFLOW")
            }
            Err(_) => Err("UNDERFLOW")
        }
    }
}

push : CalculatorState, Dec -> Try(CalculatorState, Str)
push = |st, v| if List.len(st.stack) >= max_stack { Err("ERROR stack is full (64)") } else { Ok(with_stack(st, List.append(st.stack, v))) }

with_stack : CalculatorState, List(Dec) -> CalculatorState
with_stack = |st, stack| { stack, vars: st.vars, angle: st.angle, mode: st.mode }

get_var : CalculatorState, Str -> Try(Dec, Str)
get_var = |st, name| match List.first(List.keep_if(st.vars, |v| v.name == name)) {
    Ok(v) => Ok(v.value)
    Err(_) => Err("ERROR unknown name ${name}")
}

set_var : CalculatorState, Str, Dec -> Try(CalculatorState, Str)
set_var = |st, name, value| {
    if !(valid_name(name)) {
        Err("ERROR a name is 1 to 16 letters and not a function or constant")
    } else {
        vars = List.append(List.keep_if(st.vars, |v| v.name != name), { name, value })
        Ok({ stack: st.stack, vars, angle: st.angle, mode: st.mode })
    }
}

valid_name : Str -> Bool
valid_name = |name| {
    bytes = Str.to_utf8(name)
    n = List.len(bytes)
    reserved = is_unary(name) or is_binary(name) or List.any(["pi", "e", "ans", "sto", "rcl", "push", "dup", "drop", "swap", "sum", "mean", "sd", "clear", "undo", "redo", "journal", "reset", "deg", "rad", "rpn", "alg", "eval", "challenge", "begin", "play", "check", "submit", "hint", "clue", "next", "continue", "restart", "again", "help", "usage"], |r| r == name)
    n >= 1 and n <= max_name and List.all(bytes, |b| b >= 97 and b <= 122) and !reserved
}

stats : Str, List(Dec) -> Try(Dec, Str)
stats = |w, stack| {
    if List.is_empty(stack) {
        Err("ERROR stack underflow: ${w} needs at least 1 number")
    } else {
        total = List.fold(stack, Ok(0.0), |acc, v| match acc {
            Ok(s) => checked(s + v)
            Err(msg) => Err(msg)
        })
        count = List.fold(stack, 0.0, |c, _| c + 1.0)
        match total {
            Err(msg) => Err(msg)
            Ok(s) => {
                if w == "sum" {
                    Ok(s)
                } else {
                    mean = s / count
                    if w == "mean" {
                        Ok(mean)
                    } else if count < 2.0 {
                        Err("ERROR stack underflow: sd needs at least 2 numbers")
                    } else {
                        squares = List.fold(stack, Ok(0.0), |acc, v| match acc {
                            Ok(q) => match mul_c(v - mean, v - mean) {
                                Ok(d) => checked(q + d)
                                Err(msg) => Err(msg)
                            }
                            Err(msg) => Err(msg)
                        })
                        match squares {
                            Ok(q) => Ok(sqrt_raw(q / (count - 1.0)))
                            Err(msg) => Err(msg)
                        }
                    }
                }
            }
        }
    }
}

## ---- functions -------------------------------------------------------------

apply_binary : Str, Dec, Dec -> Try(Dec, Str)
apply_binary = |name, a, b| match name {
    "+" => checked(a + b)
    "-" => checked(a - b)
    "*" => mul_c(a, b)
    "/" => div_c(a, b)
    "^" => pow_d(a, b)
    "hypot" => hypot(a, b)
    _ => Err("ERROR unknown function ${name}")
}

apply_unary : Str, Dec, Str -> Try(Dec, Str)
apply_unary = |name, x, angle| match name {
    "neg" => Ok(0.0 - x)
    "inv" => div_c(1.0, x)
    "sqrt" => if x < 0.0 { Err("ERROR domain: sqrt needs a number of at least 0") } else { Ok(sqrt_raw(x)) }
    "sq" => mul_c(x, x)
    "abs" => Ok(abs_dec(x))
    "sin" => Ok(sin_d(to_rad(x, angle)))
    "cos" => Ok(cos_d(to_rad(x, angle)))
    "tan" => tan_d(to_rad(x, angle))
    "asin" => match asin_d(x) {
        Ok(r) => Ok(from_rad(r, angle))
        Err(msg) => Err(msg)
    }
    "acos" => match asin_d(x) {
        Ok(r) => Ok(from_rad(half_pi - r, angle))
        Err(msg) => Err(msg)
    }
    "atan" => Ok(from_rad(atan_d(x), angle))
    "ln" => ln_d(x)
    "log" => match ln_d(x) {
        Ok(v) => Ok(v / ln10)
        Err(_) => Err("ERROR domain: log needs a number above 0")
    }
    "exp" => exp_d(x)
    _ => Err("ERROR unknown function ${name}")
}

to_rad : Dec, Str -> Dec
to_rad = |x, angle| if angle == "deg" { x / 180.0 * pi } else { x }

from_rad : Dec, Str -> Dec
from_rad = |r, angle| if angle == "deg" { r * 180.0 / pi } else { r }

hypot : Dec, Dec -> Try(Dec, Str)
hypot = |a, b| match mul_c(a, a) {
    Err(msg) => Err(msg)
    Ok(aa) => match mul_c(b, b) {
        Err(msg) => Err(msg)
        Ok(bb) => match checked(aa + bb) {
            Ok(s) => Ok(sqrt_raw(s))
            Err(msg) => Err(msg)
        }
    }
}

## Newton's method from (a + 1) / 2, which is never below sqrt(a), so the
## iterates fall monotonically; stop when they stop falling.
sqrt_raw : Dec -> Dec
sqrt_raw = |a| if a <= 0.0 { 0.0 } else { sqrt_loop(a, (a + 1.0) / 2.0, 0) }

sqrt_loop : Dec, Dec, U64 -> Dec
sqrt_loop = |a, g, i| {
    next = (g + a / g) / 2.0
    if next >= g or i >= 200 { g } else { sqrt_loop(a, next, i + 1) }
}

## Integer part, toward zero.
trunc_d : Dec -> Dec
trunc_d = |x| Dec.from_str(int_text(x)) ?? 0.0

int_text : Dec -> Str
int_text = |x| {
    bytes = Str.to_utf8(Dec.to_str(x))
    Str.from_utf8_lossy(List.take_first(bytes, scan_while(bytes, 0, List.len(bytes), |b| b != 46)))
}

pow_d : Dec, Dec -> Try(Dec, Str)
pow_d = |x, y| {
    if trunc_d(y) == y and abs_dec(y) <= 4096.0 {
        n = U64.from_str(int_text(abs_dec(y))) ?? 0
        match pow_int(x, n, 1.0) {
            Ok(p) => if y < 0.0 { div_c(1.0, p) } else { Ok(p) }
            Err(msg) => Err(msg)
        }
    } else if x > 0.0 {
        match ln_d(x) {
            Ok(l) => match mul_c(y, l) {
                Ok(t) => exp_d(t)
                Err(msg) => Err(msg)
            }
            Err(msg) => Err(msg)
        }
    } else if x == 0.0 and y > 0.0 {
        Ok(0.0)
    } else {
        Err("ERROR domain: a negative or zero base needs a whole exponent")
    }
}

pow_int : Dec, U64, Dec -> Try(Dec, Str)
pow_int = |base, n, acc| {
    if n == 0 {
        Ok(acc)
    } else {
        acc_next = if n % 2 == 1 { mul_c(acc, base) } else { Ok(acc) }
        match acc_next {
            Err(msg) => Err(msg)
            Ok(a) => {
                if n / 2 == 0 {
                    Ok(a)
                } else {
                    match mul_c(base, base) {
                        Ok(b2) => pow_int(b2, n / 2, a)
                        Err(msg) => Err(msg)
                    }
                }
            }
        }
    }
}

## exp by halving into |x| <= 0.5, a Taylor series, then squaring back.
exp_d : Dec -> Try(Dec, Str)
exp_d = |x| {
    if x > 43.0 {
        Err("ERROR overflow")
    } else if x < 0.0 - 42.0 {
        Ok(0.0)
    } else {
        reduced = halve(x, 0)
        square_times(exp_series(reduced.x, 1.0, 1.0, 1.0, 0), reduced.k)
    }
}

halve : Dec, U64 -> { x : Dec, k : U64 }
halve = |x, k| if abs_dec(x) > 0.5 { halve(x / 2.0, k + 1) } else { { x, k } }

exp_series : Dec, Dec, Dec, Dec, U64 -> Dec
exp_series = |x, term, sum, n, i| {
    next = term * x / n
    if next == 0.0 or i >= 60 { sum + next } else { exp_series(x, next, sum + next, n + 1.0, i + 1) }
}

square_times : Dec, U64 -> Try(Dec, Str)
square_times = |v, k| {
    if k == 0 {
        Ok(v)
    } else {
        match mul_c(v, v) {
            Ok(sq) => square_times(sq, k - 1)
            Err(msg) => Err(msg)
        }
    }
}

## ln by scaling into [1, 2) with powers of two, then the atanh series.
ln_d : Dec -> Try(Dec, Str)
ln_d = |x| {
    if x <= 0.0 {
        Err("ERROR domain: ln needs a number above 0")
    } else {
        scaled = scale(x, 0.0)
        s = (scaled.m - 1.0) / (scaled.m + 1.0)
        Ok(scaled.k * ln2 + 2.0 * atanh_series(s * s, s, s, 3.0, 0))
    }
}

scale : Dec, Dec -> { m : Dec, k : Dec }
scale = |m, k| {
    if m >= 2.0 {
        scale(m / 2.0, k + 1.0)
    } else if m < 1.0 {
        scale(m * 2.0, k - 1.0)
    } else {
        { m, k }
    }
}

atanh_series : Dec, Dec, Dec, Dec, U64 -> Dec
atanh_series = |s2, term, sum, n, i| {
    next = term * s2
    add = next / n
    if add == 0.0 or i >= 80 { sum + add } else { atanh_series(s2, next, sum + add, n + 2.0, i + 1) }
}

## sin by reduction into [-pi/2, pi/2] and a Taylor series.
sin_d : Dec -> Dec
sin_d = |x| {
    k = trunc_d(x / two_pi)
    r0 = x - k * two_pi
    r1 = if r0 > pi { r0 - two_pi } else if r0 < 0.0 - pi { r0 + two_pi } else { r0 }
    r = if r1 > half_pi { pi - r1 } else if r1 < 0.0 - half_pi { 0.0 - pi - r1 } else { r1 }
    sin_series(r * r, r, r, 1.0, 0)
}

sin_series : Dec, Dec, Dec, Dec, U64 -> Dec
sin_series = |r2, term, sum, n, i| {
    next = (0.0 - term) * r2 / ((2.0 * n) * (2.0 * n + 1.0))
    if next == 0.0 or i >= 40 { sum + next } else { sin_series(r2, next, sum + next, n + 1.0, i + 1) }
}

cos_d : Dec -> Dec
cos_d = |x| sin_d(x + half_pi)

tan_d : Dec -> Try(Dec, Str)
tan_d = |x| {
    c = cos_d(x)
    if abs_dec(c) < 0.000000000001 { Err("ERROR tan is undefined there") } else { div_c(sin_d(x), c) }
}

atan_d : Dec -> Dec
atan_d = |x| {
    if x < 0.0 {
        0.0 - atan_d(0.0 - x)
    } else if x > 1.0 {
        half_pi - atan_d(1.0 / x)
    } else if x > 0.25 {
        2.0 * atan_d(x / (1.0 + sqrt_raw(1.0 + x * x)))
    } else {
        atan_series(x * x, x, x, 3.0, 0)
    }
}

atan_series : Dec, Dec, Dec, Dec, U64 -> Dec
atan_series = |x2, term, sum, n, i| {
    next = (0.0 - term) * x2
    add = next / n
    if add == 0.0 or i >= 80 { sum + add } else { atan_series(x2, next, sum + add, n + 2.0, i + 1) }
}

asin_d : Dec -> Try(Dec, Str)
asin_d = |x| {
    if x > 1.0 or x < 0.0 - 1.0 {
        Err("ERROR domain: asin and acos need a number from -1 to 1")
    } else if x == 1.0 {
        Ok(half_pi)
    } else if x == 0.0 - 1.0 {
        Ok(0.0 - half_pi)
    } else {
        Ok(atan_d(x / sqrt_raw(1.0 - x * x)))
    }
}

abs_dec : Dec -> Dec
abs_dec = |v| if v < 0.0 { 0.0 - v } else { v }

checked : Dec -> Try(Dec, Str)
checked = |v| if abs_dec(v) > limit { Err("ERROR overflow") } else { Ok(v) }

mul_c : Dec, Dec -> Try(Dec, Str)
mul_c = |a, b| {
    left = abs_dec(a)
    right = abs_dec(b)
    if left > 1.0 and right > limit / left {
        Err("ERROR overflow")
    } else {
        checked(a * b)
    }
}

div_c : Dec, Dec -> Try(Dec, Str)
div_c = |a, b| {
    if b == 0.0 {
        Err("ERROR division by zero")
    } else {
        divisor = abs_dec(b)
        if divisor < 1.0 and abs_dec(a) > limit * divisor {
            Err("ERROR overflow")
        } else {
            checked(a / b)
        }
    }
}

## ---- algebraic -------------------------------------------------------------

alg_line : Str, CalculatorState -> Try({ state : CalculatorState, msg : Str }, Str)
alg_line = |line, st| {
    bytes = Str.to_utf8(line)
    match tokenize(bytes, 0, List.len(bytes), []) {
        Err(msg) => Err(msg)
        Ok(toks) => {
            if List.is_empty(toks) {
                Err("ERROR empty expression")
            } else {
                assign = match List.get(toks, 0) {
                    Ok(Ident(name)) => match List.get(toks, 1) {
                        Ok(Equals) => Ok(name)
                        _ => Err("NO")
                    }
                    _ => Err("NO")
                }
                match assign {
                    Ok(name) => match full_expr(List.drop_first(toks, 2), st) {
                        Err(msg) => Err(msg)
                        Ok(v) => match set_var(st, name, v) {
                            Ok(next) => Ok({ state: next, msg: "SET ${name} = ${fmt10(v)}" })
                            Err(msg) => Err(msg)
                        }
                    }
                    Err(_) => match full_expr(toks, st) {
                        Err(msg) => Err(msg)
                        Ok(v) => match push(st, v) {
                            Ok(next) => Ok({ state: next, msg: "RESULT ${fmt10(v)}" })
                            Err(msg) => Err(msg)
                        }
                    }
                }
            }
        }
    }
}

full_expr : List(Token), CalculatorState -> Try(Dec, Str)
full_expr = |toks, st| {
    if List.is_empty(toks) {
        Err("ERROR empty expression")
    } else {
        match parse_expr(toks, 0, st) {
            Err(msg) => Err(msg)
            Ok(p) => if p.next == List.len(toks) { Ok(p.value) } else { Err("ERROR syntax") }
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
        } else if b == 94 {
            tokenize(bytes, idx + 1, len, List.append(acc, Caret))
        } else if b == 40 {
            tokenize(bytes, idx + 1, len, List.append(acc, LParen))
        } else if b == 41 {
            tokenize(bytes, idx + 1, len, List.append(acc, RParen))
        } else if b == 44 {
            tokenize(bytes, idx + 1, len, List.append(acc, Comma))
        } else if b == 61 {
            tokenize(bytes, idx + 1, len, List.append(acc, Equals))
        } else if is_number_byte(b) {
            stop = scan_while(bytes, idx, len, is_number_byte)
            text = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
            match Dec.from_str(text) {
                Ok(value) => if abs_dec(value) > limit { Err("ERROR overflow") } else { tokenize(bytes, stop, len, List.append(acc, Num(value))) }
                Err(_) => Err("ERROR syntax")
            }
        } else if is_alpha(b) {
            stop = scan_while(bytes, idx, len, is_alpha)
            word = lower(Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx })))
            tokenize(bytes, stop, len, List.append(acc, Ident(word)))
        } else {
            Err("ERROR syntax")
        }
    }
}

## expr := term (('+' | '-') term)*
parse_expr : List(Token), U64, CalculatorState -> Try(Parsed, Str)
parse_expr = |toks, idx, st| match parse_term(toks, idx, st) {
    Ok(first) => expr_rest(toks, first, st)
    Err(msg) => Err(msg)
}

expr_rest : List(Token), Parsed, CalculatorState -> Try(Parsed, Str)
expr_rest = |toks, acc, st| match List.get(toks, acc.next) {
    Ok(Plus) => match combine(parse_term(toks, acc.next + 1, st), acc.value, "+") {
        Ok(next) => expr_rest(toks, next, st)
        Err(msg) => Err(msg)
    }
    Ok(Minus) => match combine(parse_term(toks, acc.next + 1, st), acc.value, "-") {
        Ok(next) => expr_rest(toks, next, st)
        Err(msg) => Err(msg)
    }
    _ => Ok(acc)
}

## term := unary (('*' | '/') unary)*
parse_term : List(Token), U64, CalculatorState -> Try(Parsed, Str)
parse_term = |toks, idx, st| match parse_unary(toks, idx, st) {
    Ok(first) => term_rest(toks, first, st)
    Err(msg) => Err(msg)
}

term_rest : List(Token), Parsed, CalculatorState -> Try(Parsed, Str)
term_rest = |toks, acc, st| match List.get(toks, acc.next) {
    Ok(Times) => match combine(parse_unary(toks, acc.next + 1, st), acc.value, "*") {
        Ok(next) => term_rest(toks, next, st)
        Err(msg) => Err(msg)
    }
    Ok(Divide) => match combine(parse_unary(toks, acc.next + 1, st), acc.value, "/") {
        Ok(next) => term_rest(toks, next, st)
        Err(msg) => Err(msg)
    }
    _ => Ok(acc)
}

## unary := ('-' | '+') unary | power      (so -2^2 is -(2^2))
parse_unary : List(Token), U64, CalculatorState -> Try(Parsed, Str)
parse_unary = |toks, idx, st| match List.get(toks, idx) {
    Ok(Minus) => match parse_unary(toks, idx + 1, st) {
        Ok(inner) => Ok({ value: 0.0 - inner.value, next: inner.next })
        Err(msg) => Err(msg)
    }
    Ok(Plus) => parse_unary(toks, idx + 1, st)
    _ => parse_power(toks, idx, st)
}

## power := primary ('^' unary)?      (right associative)
parse_power : List(Token), U64, CalculatorState -> Try(Parsed, Str)
parse_power = |toks, idx, st| match parse_primary(toks, idx, st) {
    Err(msg) => Err(msg)
    Ok(base) => match List.get(toks, base.next) {
        Ok(Caret) => combine(parse_unary(toks, base.next + 1, st), base.value, "^")
        _ => Ok(base)
    }
}

## primary := number | name | name '(' expr (',' expr)? ')' | '(' expr ')'
parse_primary : List(Token), U64, CalculatorState -> Try(Parsed, Str)
parse_primary = |toks, idx, st| match List.get(toks, idx) {
    Ok(Num(value)) => Ok({ value, next: idx + 1 })
    Ok(Ident(name)) => match List.get(toks, idx + 1) {
        Ok(LParen) => call(toks, idx + 2, name, st)
        _ => match constant(name, st) {
            Ok(value) => Ok({ value, next: idx + 1 })
            Err(msg) => Err(msg)
        }
    }
    Ok(LParen) => match parse_expr(toks, idx + 1, st) {
        Ok(inner) => match List.get(toks, inner.next) {
            Ok(RParen) => Ok({ value: inner.value, next: inner.next + 1 })
            _ => Err("ERROR syntax")
        }
        Err(msg) => Err(msg)
    }
    _ => Err("ERROR syntax")
}

constant : Str, CalculatorState -> Try(Dec, Str)
constant = |name, st| {
    if name == "pi" {
        Ok(pi)
    } else if name == "e" {
        Ok(e_const)
    } else if name == "ans" {
        Ok(List.last(st.stack) ?? 0.0)
    } else {
        get_var(st, name)
    }
}

## A call: one argument for the unary functions, two for hypot and pow.
call : List(Token), U64, Str, CalculatorState -> Try(Parsed, Str)
call = |toks, idx, name, st| match parse_expr(toks, idx, st) {
    Err(msg) => Err(msg)
    Ok(first) => match List.get(toks, first.next) {
        Ok(RParen) => {
            if is_unary(name) {
                match apply_unary(name, first.value, st.angle) {
                    Ok(value) => Ok({ value, next: first.next + 1 })
                    Err(msg) => Err(msg)
                }
            } else {
                Err("ERROR ${name} is not a one-argument function")
            }
        }
        Ok(Comma) => match parse_expr(toks, first.next + 1, st) {
            Err(msg) => Err(msg)
            Ok(second) => match List.get(toks, second.next) {
                Ok(RParen) => {
                    op = if name == "pow" { "^" } else { name }
                    if op == "hypot" or op == "^" {
                        match apply_binary(op, first.value, second.value) {
                            Ok(value) => Ok({ value, next: second.next + 1 })
                            Err(msg) => Err(msg)
                        }
                    } else {
                        Err("ERROR ${name} is not a two-argument function")
                    }
                }
                _ => Err("ERROR syntax")
            }
        }
        _ => Err("ERROR syntax")
    }
}

combine : Try(Parsed, Str), Dec, Str -> Try(Parsed, Str)
combine = |rhs, lhs, op| match rhs {
    Ok(right) => match apply_binary(op, lhs, right.value) {
        Ok(value) => Ok({ value, next: right.next })
        Err(msg) => Err(msg)
    }
    Err(msg) => Err(msg)
}

## ---- text helpers ----------------------------------------------------------

is_number_byte : U8 -> Bool
is_number_byte = |b| (b >= 48 and b <= 57) or b == 46

is_alpha : U8 -> Bool
is_alpha = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90)

lower : Str -> Str
lower = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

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

rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = scan_while(bytes, 0, len, |b| b != 32)
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

## Round half away from zero to 10 decimals, without trailing zeros.
fmt10 : Dec -> Str
fmt10 = |value| {
    nudged = if value < 0.0 { value - 0.00000000005 } else { value + 0.00000000005 }
    bytes = Str.to_utf8(Dec.to_str(nudged))
    cut = match find_point(bytes, 0, List.len(bytes)) {
        Ok(p) => List.take_first(bytes, p + 11)
        Err(_) => bytes
    }
    text = Str.from_utf8_lossy(drop_trailing_fraction(cut))
    if text == "-0" { "0" } else { text }
}

## Exact text of a Dec, for snapshots.
exact : Dec -> Str
exact = |value| Dec.to_str(value)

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

## ---- views -----------------------------------------------------------------

with_game : Model, Str, Str -> Model
with_game = |model, game, msg| { base: model.base, journal: model.journal, undone: model.undone, next_id: model.next_id, steps: model.steps + 1, seed: model.seed, game, last_msg: msg }

## ---- challenge mode (lane TR, hardened lane XD) -------------------------
## A campaign is 5 escalating rounds (3 lives in rounds 1-2, then 2).
## `game` encodes "round:score:lives:state:baseline:hints:faults:offset:
## hinted_round[:debt:variant]" (state 0 playing, 1 round won, 2 campaign
## lost, 3 campaign won; empty = calculator only). Legacy 4-field games
## still parse, with the extra fields defaulting to 0, and a game with no
## debt and the legacy variant encodes byte-identically to the 9-field
## form. `debt` is unpaid hint/forfeit cost: it survives restart, loss
## and a new campaign and is deducted from the next payout, so a hint is
## never free. `variant` rotates the round targets (seed picks the first
## offset/variant; each new campaign or restart rotates both, so a
## memorised order/answer set does not replay). `baseline` is the last journal id when
## the round started: the finishing line must be committed after it, so a
## stack prepared before `challenge`/`next` cannot be submitted as-is.
## `offset` rotates the round order by seed, so init's seed is not ignored.
## Calculator lines, undo and redo never touch score/lives/hints, so they
## cannot refund a hint or a wrong check. Starting a round keeps the
## calculator stack/variables/mode/angle; only the baseline moves.
## Button labels are exact typed commands (the deck sends them verbatim),
## state-aware per phase: no dead buttons for actions that cannot run.
buttons_line : Model -> Str
buttons_line = |model| if model.game == "" {
    "Buttons: [challenge] [help]"
} else if game_state(model) == 0 {
    "Buttons: [check]${if game_hinted_round(model) == game_round(model) or game_hints(model) >= 5 { "" } else { " [hint]" }} [${if current(model).angle == "deg" { "rad" } else { "deg" }}] [restart] [help]"
} else {
    "Buttons: [next] [restart] [help]"
}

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

game_baseline : Model -> U64
game_baseline = |model| game_num(model.game, 4)

game_hints : Model -> U64
game_hints = |model| game_num(model.game, 5)

game_faults : Model -> U64
game_faults = |model| game_num(model.game, 6)

game_offset : Model -> U64
game_offset = |model| game_num(model.game, 7)

game_hinted_round : Model -> U64
game_hinted_round = |model| game_num(model.game, 8)

game_debt : Model -> U64
game_debt = |model| game_num(model.game, 9)

game_variant : Model -> U64
game_variant = |model| game_num(model.game, 10)

make_game : U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64 -> Str
make_game = |round, score, lives, state, baseline, hints, faults, offset, hinted, debt, variant| if debt == 0 and variant == 0 {
    "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${baseline.to_str()}:${hints.to_str()}:${faults.to_str()}:${offset.to_str()}:${hinted.to_str()}"
} else {
    "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${baseline.to_str()}:${hints.to_str()}:${faults.to_str()}:${offset.to_str()}:${hinted.to_str()}:${debt.to_str()}:${variant.to_str()}"
}

last_id : Model -> U64
last_id = |model| match List.last(model.journal) {
    Ok(snap) => snap.id
    Err(_) => 0
}

round_lives : U64 -> U64
round_lives = |round| if (round - 1) % 5 >= 2 { 2 } else { 3 }

prompt_index : Model -> U64
prompt_index = |model| (game_round(model) - 1 + game_offset(model)) % 5

grade_of : U64 -> Str
grade_of = |score| if score >= 725 { "S" } else if score >= 600 { "A" } else if score >= 450 { "B" } else { "C" }

challenge_line : Model -> Str
challenge_line = |model| if model.game == "" {
    "GOAL: clear 5 escalating rounds (3 lives, then 2; hint -25 debt from payout, max 5 per campaign). Press [challenge]. ${buttons_line(model)}"
} else if game_state(model) == 3 {
    "GOAL CAMPAIGN WON score ${game_score(model).to_str()} grade ${grade_of(game_score(model))} hints ${game_hints(model).to_str()} faults ${game_faults(model).to_str()}${debt_text(model)} - [next] or [restart] for a new campaign. ${buttons_line(model)}"
} else if game_state(model) == 1 {
    "GOAL round ${game_round(model).to_str()}/5 WON score ${game_score(model).to_str()}${debt_text(model)} - [next] for a harder round. ${buttons_line(model)}"
} else if game_state(model) == 2 {
    "GOAL CAMPAIGN LOST round ${game_round(model).to_str()}/5 score ${game_score(model).to_str()} grade F${debt_text(model)} - [next] or [restart] for a new campaign. ${buttons_line(model)}"
} else {
    "GOAL round ${game_round(model).to_str()}/5: ${challenge_prompt(prompt_index(model), game_variant(model))} Score ${game_score(model).to_str()} lives ${game_lives(model).to_str()}${if game_lives(model) == 1 { " DANGER last life - a wrong check loses the campaign" } else { "" }} hints ${game_hints(model).to_str()} faults ${game_faults(model).to_str()}${debt_text(model)} ${buttons_line(model)}"
}

debt_text : Model -> Str
debt_text = |model| if game_debt(model) > 0 { " debt ${game_debt(model).to_str()}" } else { "" }

start_campaign : Model, Str -> Model
start_campaign = |model, label| {
    offset = if model.game == "" { model.seed % 5 } else { (game_offset(model) + 1) % 5 }
    variant = if model.game == "" { (model.seed / 5) % 3 } else { (game_variant(model) + 1) % 3 }
    with_game(model, make_game(1, 0, 3, 0, last_id(model), 0, 0, offset, 0, game_debt(model), variant), "${label} round 1/5: ${challenge_prompt(offset, variant)} Calculator kept; the finishing line must come after this. Then check.${debt_text(model)}")
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, cmd| match cmd {
    "challenge" => if model.game == "" or game_state(model) == 2 or game_state(model) == 3 {
        start_campaign(model, "CHALLENGE")
    } else {
        with_game(model, model.game, "CHALLENGE already open round ${game_round(model).to_str()}/5 score ${game_score(model).to_str()} lives ${game_lives(model).to_str()} kept - check to submit, next after a win, or restart (forfeit banked score, +1 fault).")
    }
    "restart" => if model.game == "" or game_state(model) == 2 or game_state(model) == 3 {
        start_campaign(model, "RESTART")
    } else {
        ## Forfeiting the banked score (plus any unpaid part of the 50
        ## forfeit as debt) closes the win-round-1/restart farming loop;
        ## hints, faults and debt survive, and the rounds rotate.
        shortfall = if game_score(model) >= 50 { 0 } else { 50 - game_score(model) }
        offset = (game_offset(model) + 1) % 5
        variant = (game_variant(model) + 1) % 3
        debt = if game_debt(model) + shortfall > 500 { 500 } else { game_debt(model) + shortfall }
        with_game(model, make_game(1, 0, 3, 0, last_id(model), game_hints(model), game_faults(model) + 1, offset, 0, debt, variant), "RESTART forfeit banked score, +1 fault${if debt > 0 { ", debt ${debt.to_str()}" } else { "" }}: round 1/5: ${challenge_prompt(offset, variant)} Calculator kept; the finishing line must come after this.")
    }
    "next" => if model.game == "" or game_state(model) == 2 or game_state(model) == 3 {
        start_campaign(model, "CHALLENGE")
    } else if game_state(model) == 1 {
        round = game_round(model) + 1
        lives = round_lives(round)
        idx = (round - 1 + game_offset(model)) % 5
        with_game(model, make_game(round, game_score(model), lives, 0, last_id(model), game_hints(model), game_faults(model), game_offset(model), game_hinted_round(model), game_debt(model), game_variant(model)), "CHALLENGE round ${round.to_str()}/5: ${challenge_prompt(idx, game_variant(model))} ${lives.to_str()} lives${if lives == 2 { " DANGER fewer lives from round 3" } else { "" }}. Calculator kept; the finishing line must come after this.")
    } else {
        with_game(model, model.game, "CHALLENGE still open round ${game_round(model).to_str()}/5 lives ${game_lives(model).to_str()} - no skipping; check to submit or restart (forfeit banked score, +1 fault).")
    }
    "hint" => if model.game != "" and game_state(model) == 0 and game_hints(model) >= 5 {
        with_game(model, model.game, "HINT cap reached (5 per campaign, no charge) - solve it or restart.")
    } else if model.game != "" and game_state(model) == 0 and game_hinted_round(model) == game_round(model) {
        with_game(model, model.game, "HINT already bought this round (no extra charge): ${challenge_hint(prompt_index(model))}")
    } else if model.game != "" and game_state(model) == 0 {
        debt = if game_debt(model) + 25 > 500 { 500 } else { game_debt(model) + 25 }
        with_game(model, make_game(game_round(model), game_score(model), game_lives(model), 0, game_baseline(model), game_hints(model) + 1, game_faults(model), game_offset(model), game_round(model), debt, game_variant(model)), "HINT (-25 debt, paid from the next payout even after restart or loss; once per round, max 5 per campaign): ${challenge_hint(prompt_index(model))}")
    } else {
        with_game(model, model.game, "HINT: no open challenge - start with challenge first.")
    }
    _ => if model.game == "" or game_state(model) != 0 {
        with_game(model, model.game, "CHECK: no open challenge - start with challenge or next.")
    } else if challenge_met(model) {
        payout_base = 100 + 25 * game_lives(model)
        paid = if game_debt(model) < payout_base { game_debt(model) } else { payout_base }
        payout = payout_base - paid
        debt = game_debt(model) - paid
        score = game_score(model) + payout
        if (game_round(model) - 1) % 5 == 4 {
            with_game(model, make_game(game_round(model), score, game_lives(model), 3, game_baseline(model), game_hints(model), game_faults(model), game_offset(model), game_hinted_round(model), debt, game_variant(model)), "CHALLENGE WON round ${game_round(model).to_str()}/5 (+${payout.to_str()}) CAMPAIGN WON score ${score.to_str()} grade ${grade_of(score)}${if debt > 0 { " debt ${debt.to_str()} carried" } else { "" }} - next or restart for a new campaign.")
        } else {
            with_game(model, make_game(game_round(model), score, game_lives(model), 1, game_baseline(model), game_hints(model), game_faults(model), game_offset(model), game_hinted_round(model), debt, game_variant(model)), "CHALLENGE WON round ${game_round(model).to_str()}/5 (+${payout.to_str()}) score ${score.to_str()}${if debt > 0 { " debt ${debt.to_str()} carried" } else { "" }} - next for a harder round.")
        }
    } else if game_lives(model) <= 1 {
        with_game(model, make_game(game_round(model), game_score(model), 0, 2, game_baseline(model), game_hints(model), game_faults(model) + 1, game_offset(model), game_hinted_round(model), game_debt(model), game_variant(model)), "CHECK wrong (${challenge_feedback(model)}) CHALLENGE LOST round ${game_round(model).to_str()}/5 CAMPAIGN LOST score ${game_score(model).to_str()} grade F${debt_text(model)} - next or restart for a new campaign.")
    } else {
        lives = game_lives(model) - 1
        with_game(model, make_game(game_round(model), game_score(model), lives, 0, game_baseline(model), game_hints(model), game_faults(model) + 1, game_offset(model), game_hinted_round(model), game_debt(model), game_variant(model)), "CHECK wrong (${challenge_feedback(model)}) - ${lives.to_str()} lives left${if lives == 1 { " DANGER last life" } else { "" }}. ${challenge_prompt(prompt_index(model), game_variant(model))}")
    }
}

challenge_prompt : U64, U64 -> Str
challenge_prompt = |idx, variant| match idx {
    0 => "leave exactly one stack value, ${if variant == 1 { "10" } else if variant == 2 { "13" } else { "5" }}, finishing with hypot as the last word or call."
    1 => "leave exactly one stack value, sqrt(${if variant == 1 { "3" } else if variant == 2 { "5" } else { "2" }}), finishing with sqrt as the last word or call."
    2 => "in deg mode leave exactly one stack value, ${if variant == 1 { "0.7071067812" } else if variant == 2 { "0.8660254038" } else { "0.5" }}, finishing with sin as the last word or call."
    3 => "leave exactly one stack value, ${if variant == 1 { "729" } else if variant == 2 { "256" } else { "1024" }}, finishing with ^ or pow as the last word or call."
    _ => "leave exactly one stack value, ${if variant == 1 { "2" } else if variant == 2 { "4" } else { "3" }}, finishing with log as the last word or call."
}

challenge_hint : U64 -> Str
challenge_hint = |idx| match idx {
    0 => "two nonzero legs of a right triangle, hypot last."
    1 => "the radicand is a small prime, sqrt last."
    2 => "deg first; a standard angle whose sine is the target, sin last."
    3 => "a small whole base to a whole exponent, ^ or pow last."
    _ => "a power of ten, log last."
}

challenge_target : U64, U64 -> Dec
challenge_target = |idx, variant| match idx {
    0 => if variant == 1 { 10.0 } else if variant == 2 { 13.0 } else { 5.0 }
    1 => if variant == 1 { 1.7320508076 } else if variant == 2 { 2.2360679775 } else { 1.4142135624 }
    2 => if variant == 1 { 0.7071067812 } else if variant == 2 { 0.8660254038 } else { 0.5 }
    3 => if variant == 1 { 729.0 } else if variant == 2 { 256.0 } else { 1024.0 }
    _ => if variant == 1 { 2.0 } else if variant == 2 { 4.0 } else { 3.0 }
}

last_line : Model -> Str
last_line = |model| match List.last(model.journal) {
    Ok(snap) => snap.line
    Err(_) => ""
}

top_is : Model, Dec -> Bool
top_is = |model, target| {
    st = current(model)
    match List.last(st.stack) {
        Ok(top) => List.len(st.stack) == 1 and abs_dec(top - target) < 0.0000001
        Err(_) => Bool.False
    }
}

## The finishing operation must be the last RPN word or a trailing call,
## matched case-insensitively and as a whole token: a variable such as
## `hypotx`, or `3 4 hypot 0 +`, does not count.
call_ends : Str, Str -> Bool
call_ends = |line, op| Str.ends_with(line, ")") and Str.contains(line, "${op}(") and !(op == "sin" and Str.contains(line, "asin("))

finished_with_op : Model -> Bool
finished_with_op = |model| {
    line = lower(Str.trim(last_line(model)))
    words = List.keep_if(Str.split_on(line, " "), |w| w != "")
    last_word = List.last(words) ?? ""
    ## Identity operands only in operand position, so a legitimately
    ## computed exponent/leg (2 9 1 + ^, 0 3 + 4 hypot) still counts.
    prev_word = if List.len(words) >= 2 { List.get(words, List.len(words) - 2) ?? "" } else { "" }
    prev2_word = if List.len(words) >= 3 { List.get(words, List.len(words) - 3) ?? "" } else { "" }
    identity_zero = prev_word == "0" or prev_word == "0.0" or prev2_word == "0" or prev2_word == "0.0" or Str.contains(line, "(0,") or Str.contains(line, ",0)") or Str.contains(line, ", 0)")
    identity_one = prev_word == "1" or Str.contains(line, ",1)") or Str.contains(line, ", 1)") or Str.ends_with(line, "^1")
    match prompt_index(model) {
        0 => (last_word == "hypot" or call_ends(line, "hypot")) and !identity_zero
        1 => last_word == "sqrt" or call_ends(line, "sqrt")
        2 => last_word == "sin" or call_ends(line, "sin")
        3 => (last_word == "^" or call_ends(line, "pow") or (Str.contains(line, "^") and !Str.contains(line, "+") and !Str.contains(line, "*"))) and !identity_one
        _ => last_word == "log" or call_ends(line, "log")
    }
}

challenge_met : Model -> Bool
challenge_met = |model| {
    idx = prompt_index(model)
    last_id(model) > game_baseline(model)
    and top_is(model, challenge_target(idx, game_variant(model)))
    and (idx != 2 or current(model).angle == "deg")
    and finished_with_op(model)
}

challenge_feedback : Model -> Str
challenge_feedback = |model| {
    idx = prompt_index(model)
    if last_id(model) <= game_baseline(model) {
        "no finishing line since this round started"
    } else if List.len(current(model).stack) != 1 {
        "leave exactly one stack value"
    } else if !(top_is(model, challenge_target(idx, game_variant(model)))) {
        "the stack value is not the target"
    } else if idx == 2 and current(model).angle != "deg" {
        "angles must be in deg mode"
    } else {
        "the finishing operation must be the last word or call"
    }
}

## A restored game must be well-formed and plausible; anything else is
## discarded to calculator-only instead of trusting forged score/lives.
numeric_field : Str -> Bool
numeric_field = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    n >= 1 and n <= 9 and List.all(bytes, |b| b >= 48 and b <= 57)
}

valid_game : Str -> Bool
valid_game = |g| if g == "" {
    Bool.True
} else {
    parts = Str.split_on(g, ":")
    n = List.len(parts)
    if (n != 4 and n != 9 and n != 11) or !(List.all(parts, numeric_field)) {
        Bool.False
    } else {
        round = game_num(g, 0)
        score = game_num(g, 1)
        lives = game_num(g, 2)
        state = game_num(g, 3)
        hinted = game_num(g, 8)
        debt = game_num(g, 9)
        ## Reachable-state bounds: 5 rounds, at most the perfect 800 in
        ## 25-point steps, lives capped per round, terminal states only
        ## where play can reach them, debt/variant in their real ranges.
        ## (Score is not capped per round: legacy restart snapshots could
        ## legitimately carry banked score back to round 1.)
        round >= 1 and round <= 5 and score <= 800 and score % 25 == 0
        and lives <= round_lives(round) and state <= 3
        and (state != 0 or lives >= 1)
        and (state != 1 or (round <= 4 and lives >= 1))
        and (state != 2 or lives == 0)
        and (state != 3 or (round == 5 and lives >= 1))
        and (n == 4 or (game_num(g, 5) <= 10000 and game_num(g, 6) <= 10000 and game_num(g, 7) <= 4 and hinted <= round and (hinted != round or game_num(g, 5) >= 1)))
        and (n != 11 or (debt <= 500 and debt % 25 == 0 and game_num(g, 10) <= 2))
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    st = current(model)
    stack_items = if List.is_empty(st.stack) {
        [Ui.item_text("(empty)")]
    } else {
        List.map(reverse_dec(st.stack, []), |v| Ui.item_text(fmt10(v)))
    }
    var_items = List.map(st.vars, |v| Ui.item_text("${v.name} = ${fmt10(v.value)}"))
    journal_items = List.map(List.take_last(model.journal, 8), |s| Ui.item_text("#${U64.to_str(s.id)} ${s.line}"))
    root = Ui.document([
        Ui.page("Scientific calculator", [
            Ui.heading(1, "Scientific calculator"),
            Ui.text("Mode: ${st.mode}, angles in ${st.angle}"),
            Ui.card("Stack (top first)", [Ui.list("ordered", stack_items)]),
            Ui.card("Variables", if List.is_empty(var_items) { [Ui.text("(none)")] } else { [Ui.list("unordered", var_items)] }),
            Ui.card("Journal", if List.is_empty(journal_items) { [Ui.text("(empty)")] } else { [Ui.list("unordered", journal_items)] }),
            Ui.text(challenge_line(model)),
            Ui.text("Status: ${model.last_msg}"),
            Ui.text(help_text),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Scientific calculator", root, [
            Ui.action("hypot", "hypot", "Apply hypot to the top two stack values"),
            Ui.action("undo", "undo", "Undo the last line"),
            Ui.action("redo", "redo", "Redo"),
            Ui.action("deg", "deg", "Angles in degrees"),
            Ui.action("rad", "rad", "Angles in radians"),
            Ui.action("alg", "alg", "Algebraic mode"),
            Ui.action("rpn", "rpn", "RPN mode"),
            Ui.action("challenge", "challenge", "Start a scored challenge"),
            Ui.action("check", "check", "Submit stack for judging"),
            Ui.action("hint", "hint", "Hint for 25 points"),
            Ui.action("next", "next", "Next challenge round"),
            Ui.action("restart", "restart", "Restart the challenge campaign"),
            Ui.action("reset", "reset", "Reset calculator"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

reverse_dec : List(Dec), List(Dec) -> List(Dec)
reverse_dec = |rest, acc| match List.last(rest) {
    Ok(v) => reverse_dec(List.drop_last(rest, 1), List.append(acc, v))
    Err(_) => acc
}

stdio_view : Model -> Str
stdio_view = |model| {
    st = current(model)
    header = "SCI ${st.mode} ${st.angle} ${stack_text(st.stack)}"
    Line.format_lines([header, challenge_line(model), model.last_msg])
}

state_json : CalculatorState -> RocJson
state_json = |st| RocJson.Object([
    { key: "stack", value: RocJson.Array(List.map(st.stack, |v| RocJson.String(exact(v)))) },
    {
        key: "vars",
        value: RocJson.Array(List.map(st.vars, |v| RocJson.Object([
            { key: "name", value: RocJson.String(v.name) },
            { key: "value", value: RocJson.String(exact(v.value)) },
        ]))),
    },
    { key: "angle", value: RocJson.String(st.angle) },
    { key: "mode", value: RocJson.String(st.mode) },
])

records : Model -> Str
records = |model| {
    st = current(model)
    encode_or_empty(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("calc-sci-rpn") },
            { key: "stack", value: RocJson.Array(List.map(st.stack, |v| RocJson.String(fmt10(v)))) },
            { key: "journal_len", value: RocJson.Number(U64.to_str(List.len(model.journal))) },
            { key: "mode", value: RocJson.String(st.mode) },
            { key: "angle", value: RocJson.String(st.angle) },
            { key: "challenge_round", value: RocJson.Number(game_round(model).to_str()) },
            { key: "challenge_score", value: RocJson.Number(game_score(model).to_str()) },
            { key: "challenge_lives", value: RocJson.Number(game_lives(model).to_str()) },
            { key: "challenge_state", value: RocJson.Number(game_state(model).to_str()) },
            { key: "challenge_hints", value: RocJson.Number(game_hints(model).to_str()) },
            { key: "challenge_faults", value: RocJson.Number(game_faults(model).to_str()) },
            { key: "challenge_grade", value: RocJson.String(if game_state(model) == 3 { grade_of(game_score(model)) } else if game_state(model) == 2 { "F" } else { "-" }) },
            { key: "challenge_debt", value: RocJson.Number(game_debt(model).to_str()) },
            { key: "challenge_variant", value: RocJson.Number(game_variant(model).to_str()) },
        ]),
    )
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

## A snapshot is the base state plus the journal's lines; restore replays
## them, so the restored state is the one the journal describes.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "first_id", value: RocJson.Number(U64.to_str(first_id(model))) },
        { key: "base", value: state_json(model.base) },
        { key: "lines", value: RocJson.Array(List.map(model.journal, |s| RocJson.String(s.line))) },
        { key: "game", value: RocJson.String(model.game) },
    ]),
)

first_id : Model -> U64
first_id = |model| match List.first(model.journal) {
    Ok(s) => s.id
    Err(_) => model.next_id
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        base = match RocJson.get(doc, "base") {
            Ok(b) => decode_state(b)
            Err(_) => empty_state
        }
        start = { base, journal: [], undone: [], next_id: RocJson.get_number_u64_or(doc, "first_id", 0), steps: 0, seed: RocJson.get_number_u64_or(doc, "seed", 0), game: "", last_msg: "" }
        replayed = List.fold(RocJson.get_array_or(doc, "lines", []), start, |m, v| update(m, 1, str_field_value(v)))
        restored_game = str_field(doc, "game")
        game = if valid_game(restored_game) { restored_game } else { "" }
        {
            base: replayed.base,
            journal: replayed.journal,
            undone: [],
            next_id: replayed.next_id,
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            seed: replayed.seed,
            game,
            last_msg: if restored_game != "" and game == "" { "RESTORED (invalid challenge discarded)" } else { "RESTORED" },
        }
    }
}

decode_state : RocJson -> CalculatorState
decode_state = |doc| {
    stack = List.fold(RocJson.get_array_or(doc, "stack", []), [], |acc, v| match Dec.from_str(str_field_value(v)) {
        Ok(d) => if abs_dec(d) > limit or List.len(acc) >= max_stack { acc } else { List.append(acc, d) }
        Err(_) => acc
    })
    vars = List.fold(RocJson.get_array_or(doc, "vars", []), [], |acc, v| {
        name = str_field(v, "name")
        match Dec.from_str(str_field(v, "value")) {
            Ok(d) => if valid_name(name) and abs_dec(d) <= limit and List.len(acc) < max_stack and !(List.any(acc, |old| old.name == name)) { List.append(acc, { name, value: d }) } else { acc }
            Err(_) => acc
        }
    })
    angle = if str_field(doc, "angle") == "deg" { "deg" } else { "rad" }
    mode = if str_field(doc, "mode") == "alg" { "alg" } else { "rpn" }
    { stack, vars, angle, mode }
}

str_field_value : RocJson -> Str
str_field_value = |v| match RocJson.as_string(v) {
    Ok(t) => Line.format_line(t)
    Err(_) => ""
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => str_field_value(v)
    Err(_) => ""
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(t) => t
    Err(_) => "{}"
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

msg_of : List(Str) -> Str
msg_of = |lines| run(lines).last_msg

top_of : List(Str) -> Str
top_of = |lines| match List.last(current(run(lines)).stack) {
    Ok(v) => fmt10(v)
    Err(_) => "(empty)"
}

expect msg_of(["3 4 hypot"]) == "RESULT 5"
expect msg_of(["push 3", "push 4", "hypot"]) == "RESULT 5"
expect current(run(["0.1 0.2 +"])).stack == [0.3]
expect msg_of(["2 sqrt"]) == "RESULT 1.4142135624"
expect msg_of(["deg", "30 sin"]) == "RESULT 0.5"
expect msg_of(["deg", "60 cos"]) == "RESULT 0.5"
expect msg_of(["deg", "45 tan"]) == "RESULT 1"
expect msg_of(["deg", "90 tan"]) == "ERROR tan is undefined there"
expect msg_of(["pi sin"]) == "RESULT 0"
expect msg_of(["1 exp"]) == "RESULT 2.7182818285"
expect msg_of(["e ln"]) == "RESULT 1"
expect msg_of(["1000 log"]) == "RESULT 3"
expect msg_of(["0.001 log"]) == "RESULT -3"
expect msg_of(["2 10 ^"]) == "RESULT 1024"
expect msg_of(["2 0.5 ^"]) == "RESULT 1.4142135624"
expect msg_of(["2 -2 ^"]) == "RESULT 0.25"
expect msg_of(["-8 0.5 ^"]) == "ERROR domain: a negative or zero base needs a whole exponent"
expect msg_of(["deg", "1 asin"]) == "RESULT 90"
expect msg_of(["deg", "1 atan"]) == "RESULT 45"
expect msg_of(["deg", "0.5 acos"]) == "RESULT 60"
expect msg_of(["2 asin"]) == "ERROR domain: asin and acos need a number from -1 to 1"
expect msg_of(["-1 sqrt"]) == "ERROR domain: sqrt needs a number of at least 0"
expect msg_of(["0 ln"]) == "ERROR domain: ln needs a number above 0"
expect msg_of(["50 exp"]) == "ERROR overflow"
expect msg_of(["1 0 /"]) == "ERROR division by zero"
expect current(run(["5", "1 0 /"])).stack == [5.0]
expect msg_of(["+"]) == "ERROR stack underflow: + needs 2 numbers"
expect msg_of(["1 2 3 sum"]) == "RESULT 6"
expect msg_of(["2 4 6 mean"]) == "RESULT 4"
expect msg_of(["2 4 4 4 5 5 7 9 sd"]) == "RESULT 2.1380899353"
expect msg_of(["1 2 swap -"]) == "RESULT 1"
expect msg_of(["7 dup *"]) == "RESULT 49"
expect msg_of(["7 drop"]) == "STACK (empty)"
expect msg_of(["frob"]) == "ERROR unknown word frob"
expect top_of(["5 sto r", "r r *"]) == "25"
expect top_of(["5 sto r", "drop", "rcl r"]) == "5"
expect msg_of(["5 sto sin"]) == "ERROR a name is 1 to 16 letters and not a function or constant"
expect msg_of(["alg", "2 + 3 * 4"]) == "RESULT 14"
expect msg_of(["alg", "-2^2"]) == "RESULT -4"
expect msg_of(["alg", "2^3^2"]) == "RESULT 512"
expect msg_of(["alg", "x = 3", "hypot(x, 4)"]) == "RESULT 5"
expect msg_of(["alg", "sin(30)"]) == "RESULT -0.9880316241"
expect msg_of(["deg", "alg", "sin(30) + cos(60)"]) == "RESULT 1"
expect msg_of(["alg", "pow(2, 10) / 4"]) == "RESULT 256"
expect msg_of(["alg", "6", "ans * 7"]) == "RESULT 42"
expect msg_of(["alg", "y + 1"]) == "ERROR unknown name y"
expect msg_of(["alg", "2 +"]) == "ERROR syntax"
expect msg_of(["eval 1 + 1"]) == "RESULT 2"
expect top_of(["1 2 +", "4 *", "undo"]) == "3"
expect top_of(["1 2 +", "4 *", "undo", "redo"]) == "12"
expect top_of(["1 2 +", "4 *", "undo", "undo"]) == "(empty)"
expect msg_of(["undo"]) == "ERROR nothing to undo"
expect msg_of(["1", "undo", "2", "redo"]) == "ERROR nothing to redo"
expect current(run(["deg", "undo"])).angle == "rad"
expect {
    m = run(["deg", "5 sto r", "30 sin", "alg", "r * 2"])
    r = restore(snapshot(m))
    current(r) == current(m) and List.len(r.journal) == List.len(m.journal) and r.steps == m.steps
}
expect {
    lines = List.concat(["0"], List.repeat("1 +", 69))
    m = run(lines)
    r = restore(snapshot(m))
    List.len(m.journal) == max_journal and top_of(lines) == "69" and current(r) == current(m)
}
expect restore("{{bad").journal == []
expect Str.contains(stdio_view(run(["3 4"])), "STACK 3 4")
expect Str.contains(view(run(["3 4 hypot"])), "Scientific calculator")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect reverse_dec([1.0, 2.0, 3.0], []) == [3.0, 2.0, 1.0]
expect !Line.has_escape(stdio_view(run(["3\u(001b)[31m"])))
expect Str.contains(records(run(["3 4 hypot"])), "\"stack\":[\"5\"]")

# Challenge mode (lane TR, hardened lane XD): 5-round campaign.
expect msg_of(["challenge", "3 4 hypot", "check"]) == "CHALLENGE WON round 1/5 (+175) score 175 - next for a harder round."
expect run(["challenge", "5", "check"]).game == "1:0:2:0:0:0:1:0:0"
expect {
    m = run(["challenge", "check", "check", "check"])
    game_state(m) == 2 and Str.contains(m.last_msg, "CHALLENGE LOST")
}
expect {
    m = run(["challenge", "3 4 hypot", "check", "next", "clear", "2 sqrt", "check"])
    game_round(m) == 2 and game_state(m) == 1 and game_score(m) == 350
}
expect {
    m = run(["challenge", "3 4 hypot", "check"])
    r = restore(snapshot(m))
    r.game == m.game and current(r) == current(m)
}
expect Str.contains(view(init(0)), "Buttons: [challenge] [help]")
expect Str.contains(records(run(["challenge"])), "\"challenge_round\":1")

## Lane XD: play a campaign win and a campaign loss to completion.
expect {
    m = run(["challenge", "3 4 hypot", "check", "next", "clear", "2 sqrt", "check", "next", "clear", "deg", "30 sin", "check", "next", "clear", "2 10 ^", "check", "next", "clear", "1000 log", "check"])
    game_state(m) == 3 and game_score(m) == 800 and Str.contains(m.last_msg, "CAMPAIGN WON") and Str.contains(m.last_msg, "grade S") and buttons_line(m) == "Buttons: [next] [restart] [help]"
}
expect {
    m = run(["challenge", "check", "check", "check"])
    n = update(m, 1, "next")
    game_state(m) == 2 and Str.contains(m.last_msg, "CAMPAIGN LOST") and Str.contains(m.last_msg, "grade F") and game_round(n) == 1 and game_score(n) == 0 and game_state(n) == 0
}
## No preloaded submission, substring variable, or trailing-op trick.
expect {
    m = run(["3 4 hypot", "challenge", "check"])
    w = run(["3 4 hypot", "challenge", "check", "clear", "3 4 hypot", "check"])
    game_lives(m) == 2 and Str.contains(m.last_msg, "no finishing line since this round started") and game_state(w) == 1 and game_score(w) == 150
}
expect game_lives(run(["5 sto hypotx", "challenge", "clear", "hypotx", "check"])) == 2
expect game_lives(run(["challenge", "3 4 hypot 0 +", "check"])) == 2
expect game_lives(run(["challenge", "0 5 hypot", "check"])) == 2
## Case-insensitive commands and aliases reach the same game.
expect game_state(run(["CHALLENGE", "3 4 HYPOT", "CHECK"])) == 1
expect game_state(run(["begin", "3 4 hypot", "submit"])) == 1
expect Str.contains(msg_of(["challenge", "clue"]), "HINT (-25")
## Hint is once per round and is paid from the payout; undo cannot refund
## a hint or a wrong check, and re-entering challenge cannot reset a round.
expect {
    m = run(["challenge", "hint", "hint", "3 4 hypot", "check"])
    game_hints(m) == 1 and game_score(m) == 150
}
expect game_score(run(["challenge", "hint", "3 4 hypot", "undo", "redo", "check"])) == 150
expect game_lives(run(["challenge", "5", "check", "undo"])) == 2
expect {
    m = run(["challenge", "check", "challenge"])
    game_lives(m) == 2 and Str.contains(m.last_msg, "already open")
}
expect {
    m = run(["challenge", "3 4 hypot", "check", "restart"])
    game_round(m) == 1 and game_score(m) == 0 and game_faults(m) == 1 and current(m).stack == [5.0]
}
## Silent input is now feedback; extra arguments change nothing.
expect Str.contains(msg_of([""]), "ERROR empty command")
expect {
    m = run(["challenge", "check now"])
    game_lives(m) == 3 and Str.contains(m.last_msg, "takes no arguments")
}
## Seed rotates the campaign; forged games are discarded, legacy games kept.
expect Str.contains(update(init(1), 1, "challenge").last_msg, "sqrt(2)")
expect Str.contains(update(init(5), 1, "challenge").last_msg, "hypot")
expect restore("{\"game\":\"1:999999:3:1\"}").game == ""
expect restore("{\"game\":\"x:y\"}").game == ""
expect {
    m = restore("{\"game\":\"2:175:3:1\"}")
    n = update(m, 1, "next")
    m.game == "2:175:3:1" and game_round(n) == 3 and game_lives(n) == 2
}
expect Str.contains(view(init(0)), "Buttons: [challenge] [help]")
expect Str.contains(stdio_view(init(0)), "Buttons: [challenge] [help]")
expect Str.contains(view(init(0)), "\"id\":\"restart\"")

## UX conformance oracle (sibling, unioned): help/usage preserve state.
expect {
    m_calc = run(["deg", "5 sto r", "3 4 hypot"])
    m_help = update(m_calc, 1, "help")
    m_usage = update(m_calc, 1, "usage")
    m_after = update(m_help, 1, "1 2 +")
    m_reset = update(m_calc, 1, "reset")
    Str.starts_with(m_help.last_msg, help_text)
    and Str.starts_with(m_usage.last_msg, help_text)
    and Str.contains(m_help.last_msg, "Buttons: [challenge] [help]")
    and current(m_help) == current(m_calc)
    and List.len(m_help.journal) == List.len(m_calc.journal)
    and !Str.contains(m_after.last_msg, "Commands:")
    and current(m_reset).stack == []
    and current(m_reset).vars == []
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

## Lane YX: state-aware verbatim buttons per phase (labels are commands).
expect buttons_line(init(0)) == "Buttons: [challenge] [help]"
expect buttons_line(run(["challenge"])) == "Buttons: [check] [hint] [deg] [restart] [help]"
expect buttons_line(run(["deg", "challenge"])) == "Buttons: [check] [hint] [rad] [restart] [help]"
expect buttons_line(run(["challenge", "hint"])) == "Buttons: [check] [deg] [restart] [help]"
expect buttons_line(run(["challenge", "3 4 hypot", "check"])) == "Buttons: [next] [restart] [help]"
expect buttons_line(run(["challenge", "check", "check", "check"])) == "Buttons: [next] [restart] [help]"
## Button-label playthroughs: win and lose using only button words.
expect {
    m = run(["challenge", "3 4 hypot", "check", "next", "clear", "2 sqrt", "check", "next", "clear", "deg", "30 sin", "check", "next", "clear", "2 10 ^", "check", "next", "clear", "1000 log", "check"])
    game_state(m) == 3 and game_score(m) == 800
}
expect game_state(run(["challenge", "check", "check", "check"])) == 2
## Hint debt is never free: it survives restart and campaign loss and is
## deducted from the next payout; restart forfeits banked score.
expect {
    m = run(["challenge", "hint", "restart"])
    w = run(["challenge", "hint", "restart", "clear", "3 sqrt", "check"])
    game_debt(m) == 75 and game_hints(m) == 1 and game_score(w) == 100 and game_debt(w) == 0
}
expect {
    m = run(["challenge", "hint", "check", "check", "check", "next"])
    w = update(update(m, 1, "clear"), 1, "3 sqrt")
    game_debt(m) == 25 and game_score(update(w, 1, "check")) == 150
}
expect {
    m = run(["challenge", "3 4 hypot", "check", "restart", "clear", "3 sqrt", "check", "restart"])
    game_score(m) == 0 and game_faults(m) == 2
}
## Hint cap survives restart; junk and extra arguments change nothing.
expect {
    m = run(["challenge", "hint", "restart", "hint", "restart", "hint", "restart", "hint", "restart", "hint", "hint"])
    game_hints(m) == 5 and Str.contains(m.last_msg, "cap reached")
}
expect {
    m = run(["challenge", "hint extra"])
    n = run(["challenge", "frob"])
    game_hints(m) == 0 and game_debt(m) == 0 and Str.contains(m.last_msg, "takes no arguments")
    and game_lives(n) == 3 and List.len(n.journal) == 0 and Str.contains(n.last_msg, "ERROR unknown word")
}
## Seed picks variant targets too (seed 0-4 legacy); new campaigns rotate.
expect {
    m = update(init(5), 1, "challenge")
    w = run(["challenge"])
    Str.contains(m.last_msg, "value, 10,") and game_variant(m) == 1 and game_variant(w) == 0
}
expect {
    m = List.fold(["challenge", "6 8 hypot", "check"], init(5), |acc, line| update(acc, 1, line))
    game_state(m) == 1 and game_score(m) == 175
}
expect {
    m = List.fold(["challenge", "5 12 hypot", "check"], init(10), |acc, line| update(acc, 1, line))
    game_state(m) == 1
}
## Identity operands are positional: computed exponent/leg still counts,
## a bare identity operand still does not.
expect {
    m = run(["challenge", "3 4 hypot", "check", "next", "clear", "2 sqrt", "check", "next", "clear", "deg", "30 sin", "check", "next", "clear", "2 9 1 + ^", "check"])
    game_state(m) == 1 and game_round(m) == 4
}
expect {
    m = run(["challenge", "0 3 + 4 hypot", "check"])
    game_state(m) == 1
}
## Forged reachable-state violations are discarded; legacy forms restore.
expect restore("{\"game\":\"6:0:3:0:0:0:0:0:0\"}").game == ""
expect restore("{\"game\":\"3:0:3:0:0:0:0:0:0\"}").game == ""
expect restore("{\"game\":\"5:0:2:1:0:0:0:0:0\"}").game == ""
expect restore("{\"game\":\"1:30:3:0\"}").game == ""
expect restore("{\"game\":\"1:0:3:0:0:0:0:0:0:30:0\"}").game == ""
expect restore("{\"game\":\"1:0:3:0:0:0:0:0:0:0:3\"}").game == ""
expect restore("{\"game\":\"2:175:3:1\"}").game == "2:175:3:1"
expect {
    m = List.fold(["challenge", "hint"], init(5), |acc, line| update(acc, 1, line))
    r = restore(snapshot(m))
    r.game == m.game and game_debt(r) == 25 and game_variant(r) == 1
}
## Reset keeps the challenge, its debt, mode and angle.
expect {
    m = run(["deg", "challenge", "hint", "3 4", "reset"])
    game_round(m) == 1 and game_debt(m) == 25 and current(m).stack == [] and current(m).angle == "deg"
}
expect game_debt(run(List.concat(["challenge"], List.repeat("restart", 12)))) == 500

## Ten-place display is not the saved stack precision. Exercise positive
## and negative half-away ties, carry and negative-zero suppression.
expect fmt10(1.234567890049999999) == "1.23456789"
expect fmt10(1.23456789005) == "1.2345678901"
expect fmt10(1.234567890050000001) == "1.2345678901"
expect fmt10(-1.234567890049999999) == "-1.23456789"
expect fmt10(-1.23456789005) == "-1.2345678901"
expect fmt10(-1.234567890050000001) == "-1.2345678901"
expect fmt10(9.99999999995) == "10"
expect fmt10(-9.99999999995) == "-10"
expect fmt10(-0.000000000049999999) == "0"
expect fmt10(-0.00000000005) == "-0.0000000001"
expect {
    saved = snapshot(run(["1.234567890049999999"]))
    reopened = restore(saved)
    current(reopened).stack == [1.234567890049999999] and snapshot(reopened) == saved
}
