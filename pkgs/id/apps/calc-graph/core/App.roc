import lib.Ui
import lib.Line
import lib.RocJson
import primitives.OptionalCap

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
    game : Str,
    seed : U64,
    last_msg : Str,
}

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
init = |seed| { expr: "", win: default_window, steps: 0, game: "", seed, last_msg: "READY calc-graph" }

help_text : Str
help_text = "Commands: plot <expr> | view <xmin> <xmax> <ymin> <ymax> | zoom in|out | pan left|right|up|down | reset (window only) | clear | challenge | check | hint | next | restart | help. Hint debt and losses survive a retry. Buttons, text box and Quake terminal send the same commands; case and aliases (submit, clue, retry) do not matter."

with_msg : Model, Str -> Model
with_msg = |model, msg| { expr: model.expr, win: model.win, steps: model.steps + 1, game: model.game, seed: model.seed, last_msg: msg }

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    name = lower_ascii(cmd.command)
    no_args = List.is_empty(cmd.args)
    match name {
        "" => fail(model, "ERROR empty command - try help")
        "challenge" | "start" | "play" => if no_args { challenge_cmd(model, "challenge") } else { fail(model, "ERROR challenge takes no arguments") }
        "check" | "submit" | "judge" => if no_args { challenge_cmd(model, "check") } else { fail(model, "ERROR check takes no arguments - plot first, then check") }
        "hint" | "clue" => if no_args { challenge_cmd(model, "hint") } else { fail(model, "ERROR hint takes no arguments") }
        "next" | "continue" => if no_args { challenge_cmd(model, "next") } else { fail(model, "ERROR next takes no arguments") }
        "restart" | "retry" | "again" => if no_args { challenge_cmd(model, "restart") } else { fail(model, "ERROR restart takes no arguments") }
        "help" | "usage" => if no_args { with_msg(model, help_text) } else { fail(model, "ERROR help takes no arguments") }
        "plot" | "graph" | "draw" => plot(model, Str.trim(rest_after_command(line)))
        "clear" | "erase" => if no_args { { expr: "", win: model.win, steps: model.steps + 1, game: model.game, seed: model.seed, last_msg: "CLEARED function (window and challenge kept)" } } else { fail(model, "ERROR clear takes no arguments") }
        "reset" | "home" => if no_args { set_window(model, default_window, "VIEW-RESET (function and challenge kept)") } else { fail(model, "ERROR reset takes no arguments") }
        "view" => match parse_window(cmd.args) {
            Ok(w) => set_window(model, w, "VIEW")
            Err(_) => fail(model, "ERROR view needs xmin xmax ymin ymax")
        }
        "zoom" => {
            word = lower_ascii(List.first(cmd.args) ?? "")
            if List.len(cmd.args) != 1 {
                fail(model, "ERROR zoom in or zoom out")
            } else if word == "in" or word == "+" {
                set_window(model, zoom(model.win, 0.25), "ZOOM")
            } else if word == "out" or word == "-" {
                set_window(model, zoom(model.win, 1.0), "ZOOM")
            } else {
                fail(model, "ERROR zoom in or zoom out")
            }
        }
        "pan" => {
            word = lower_ascii(List.first(cmd.args) ?? "")
            if List.len(cmd.args) != 1 {
                fail(model, "ERROR pan left, right, up or down")
            } else if word == "left" or word == "l" {
                set_window(model, pan(model.win, 0.0 - 1.0, 0.0), "PAN")
            } else if word == "right" or word == "r" {
                set_window(model, pan(model.win, 1.0, 0.0), "PAN")
            } else if word == "up" or word == "u" {
                set_window(model, pan(model.win, 0.0, 1.0), "PAN")
            } else if word == "down" or word == "d" {
                set_window(model, pan(model.win, 0.0, 0.0 - 1.0), "PAN")
            } else {
                fail(model, "ERROR pan left, right, up or down")
            }
        }
        _ => fail(model, "ERROR unknown command - try help")
    }
}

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
fail = |model, msg| { expr: model.expr, win: model.win, steps: model.steps + 1, game: model.game, seed: model.seed, last_msg: msg }

plot : Model, Str -> Model
plot = |model, expr| match compile(expr) {
    Ok(_) => { expr, win: model.win, steps: model.steps + 1, game: model.game, seed: model.seed, last_msg: "PLOT y = ${expr}" }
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
            game: model.game, seed: model.seed, last_msg: "${word} x ${fmt_dec(w.xmin)}..${fmt_dec(w.xmax)} y ${fmt_dec(w.ymin)}..${fmt_dec(w.ymax)}",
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
                "pi" | "Pi" | "pI" | "PI" => tokenize(bytes, stop, len, List.append(acc, Num(3.141592653589793238)))
                "e" | "E" => tokenize(bytes, stop, len, List.append(acc, Num(2.718281828459045235)))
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
    Err(_) => ["No function. Try: plot x^2 + 1"]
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

with_game : Model, Str, Str -> Model
with_game = |model, game, msg| { expr: model.expr, win: model.win, steps: model.steps + 1, game, seed: model.seed, last_msg: msg }

## ---- challenge mode (lane TR, hardened lanes XD, YX) -------------------
## `game` encodes "round:score:lives:state:hints[:losses]" (state 0
## playing, 1 won, 2 lost; empty = calculator only; legacy 4-field games
## read hints as 0, and the losses field is omitted while it is 0 so a
## first attempt encodes byte-identically to before). Use the calculator
## freely, then `check` submits the current plot for judging in a FIXED
## window (panning/zooming cannot hide or invent roots): a wrong check
## costs a life, each of at most 2 hints is a 25-point debt taken from
## the win payout (never free at score 0), and hint debt plus a 25-point
## loss penalty survive `restart`/`next` after a loss, so taking the
## exact-answer hint and deliberately losing cannot refund it or farm an
## S grade. `next` escalates after a win (fewer lives from round 6, one
## life from round 11, harder root targets each 5-round cycle) and
## `restart` retries after a loss. `challenge` never wipes an open or
## finished round. The seed picks the starting round and target variant
## (seed 0 = round 1, variant 0, the legacy targets).
buttons_for : Model -> Str
buttons_for = |model| if model.game == "" {
    "Buttons: [challenge] [help]"
} else if game_state(model) == 1 {
    "Buttons: [next] [help]"
} else if game_state(model) == 2 {
    "Buttons: [restart] [next] [help]"
} else {
    "Buttons: [check] [hint] [help]"
}

wide_window : Window
wide_window = { xmin: 0.0 - 100.0, xmax: 100.0, ymin: 0.0 - 100.0, ymax: 100.0 }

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

game_losses : Model -> U64
game_losses = |model| game_num(model.game, 5)

make_game : U64, U64, U64, U64, U64, U64 -> Str
make_game = |round, score, lives, state, hints, losses| if losses == 0 {
    "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${hints.to_str()}"
} else {
    "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${hints.to_str()}:${losses.to_str()}"
}

## Target variant: each 5-round cycle shifts the roots, and the seed's
## high part rotates the variant too (seed 0 keeps the legacy targets).
variant_for : U64, U64 -> U64
variant_for = |round, seed| ((round - 1) / 5 + seed / 5) % 6

lives_for_round : U64 -> U64
lives_for_round = |round| if round <= 5 { 3 } else if round <= 10 { 2 } else { 1 }

grade_for : Model -> Str
grade_for = |model| if model.game == "" {
    "-"
} else if game_state(model) == 2 {
    "F"
} else if game_state(model) != 1 {
    "pending"
} else if game_losses(model) > 0 {
    "C"
} else if game_hints(model) == 0 and game_lives(model) == lives_for_round(game_round(model)) {
    "S"
} else if game_hints(model) <= 1 and (game_lives(model) >= 2 or lives_for_round(game_round(model)) == 1) {
    "A"
} else if game_lives(model) >= 2 or lives_for_round(game_round(model)) == 1 {
    "B"
} else {
    "C"
}

challenge_line : Model -> Str
challenge_line = |model| if model.game == "" {
    "GOAL: press [challenge] for a scored target round (seed picks the first round and target variant)."
} else if game_state(model) == 1 {
    "GOAL round ${game_round(model).to_str()} WON score ${game_score(model).to_str()} grade ${grade_for(model)} - [next] for a harder round."
} else if game_state(model) == 2 {
    "GOAL round ${game_round(model).to_str()} LOST score ${game_score(model).to_str()} grade F - [restart] to retry this round, score kept, hint debt and loss penalty kept."
} else {
    "GOAL round ${game_round(model).to_str()}: ${challenge_prompt(game_round(model), model.seed)} Score ${game_score(model).to_str()} lives ${game_lives(model).to_str()} hint-debt ${(25 * game_hints(model) + 25 * game_losses(model)).to_str()}${if game_lives(model) == 1 { " DANGER last life" } else { "" }}"
}

start_round : Model, U64, U64, U64, U64 -> Model
start_round = |model, round, score, hints, losses| with_game(model, make_game(round, score, lives_for_round(round), 0, hints, losses), "CHALLENGE round ${round.to_str()}: ${challenge_prompt(round, model.seed)} Lives ${lives_for_round(round).to_str()}${if hints + losses > 0 { " Debt ${(25 * hints + 25 * losses).to_str()} carried from earlier attempts." } else { "" }} Plot, then check.")

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, cmd| match cmd {
    "challenge" => if model.game == "" {
        start_round(model, 1 + model.seed % 5, 0, 0, 0)
    } else if game_state(model) == 0 {
        with_game(model, model.game, "CHALLENGE still open: ${challenge_prompt(game_round(model), model.seed)} Use check to submit - challenge does not reset lives or score.")
    } else if game_state(model) == 1 {
        with_game(model, model.game, "CHALLENGE already WON grade ${grade_for(model)} - use next for a harder round.")
    } else {
        with_game(model, model.game, "CHALLENGE LOST grade F - use restart to retry round ${game_round(model).to_str()}, score kept.")
    }
    "next" => if model.game == "" {
        start_round(model, 1 + model.seed % 5, 0, 0, 0)
    } else if game_state(model) == 1 {
        start_round(model, game_round(model) + 1, game_score(model), 0, 0)
    } else if game_state(model) == 2 {
        start_round(model, game_round(model), game_score(model), game_hints(model), game_losses(model) + 1)
    } else {
        with_game(model, model.game, "CHALLENGE still open: ${challenge_prompt(game_round(model), model.seed)} Use check to submit.")
    }
    "restart" => if model.game != "" and game_state(model) == 2 {
        start_round(model, game_round(model), game_score(model), game_hints(model), game_losses(model) + 1)
    } else if model.game != "" and game_state(model) == 0 {
        with_game(model, model.game, "RESTART refused while round ${game_round(model).to_str()} is open (lives ${game_lives(model).to_str()}) - check to finish it; restart cannot refund lives.")
    } else if model.game != "" {
        with_game(model, model.game, "RESTART: round already WON grade ${grade_for(model)} - use next to escalate.")
    } else {
        start_round(model, 1 + model.seed % 5, 0, 0, 0)
    }
    "hint" => if model.game == "" or game_state(model) != 0 {
        with_game(model, model.game, "HINT: start with challenge first.")
    } else if game_hints(model) >= 2 {
        with_game(model, model.game, "HINT refused: both hints used (debt carried across retries) - plot and check.")
    } else {
        hints = game_hints(model) + 1
        with_game(model, make_game(game_round(model), game_score(model), game_lives(model), 0, hints, game_losses(model)), "HINT ${hints.to_str()}/2 (-25 from the win payout): ${challenge_hint(game_round(model), model.seed, hints)}")
    }
    _ => if model.game == "" or game_state(model) != 0 {
        with_game(model, model.game, "CHECK: no open challenge - start with challenge, next or restart.")
    } else if model.expr == "" {
        with_game(model, model.game, "CHECK refused: no function plotted yet, no life lost. ${challenge_prompt(game_round(model), model.seed)}")
    } else if challenge_met(model) {
        raw_payout = 100 + 25 * game_lives(model) + 25 * variant_for(game_round(model), model.seed)
        debt = 25 * game_hints(model) + 25 * game_losses(model)
        payout = if raw_payout > debt + 25 { raw_payout - debt } else { 25 }
        score = game_score(model) + payout
        won = with_game(model, make_game(game_round(model), score, game_lives(model), 1, game_hints(model), game_losses(model)), "CHALLENGE WON round ${game_round(model).to_str()} score ${score.to_str()} - next for a harder round.")
        { expr: won.expr, win: won.win, steps: won.steps, game: won.game, seed: won.seed, last_msg: "CHALLENGE WON round ${game_round(model).to_str()} +${payout.to_str()} score ${score.to_str()} grade ${grade_for(won)} - next for a harder round." }
    } else if game_lives(model) <= 1 {
        with_game(model, make_game(game_round(model), game_score(model), 0, 2, game_hints(model), game_losses(model)), "CHALLENGE LOST round ${game_round(model).to_str()} score ${game_score(model).to_str()} grade F - restart to retry (hint debt and a 25-point loss penalty carry over). Your roots: ${roots_text(model)}.")
    } else {
        lives = game_lives(model) - 1
        with_game(model, make_game(game_round(model), game_score(model), lives, 0, game_hints(model), game_losses(model)), "CHECK wrong - ${lives.to_str()} lives left${if lives == 1 { " DANGER last life" } else { "" }}. Your roots: ${roots_text(model)}. Goal: ${challenge_prompt(game_round(model), model.seed)}")
    }
}

roots_text : Model -> Str
roots_text = |model| {
    found = roots_of(model.expr, default_window)
    if List.is_empty(found) { "none" } else { Str.join_with(found, ", ") }
}

sqrt_root_text : U64 -> Str
sqrt_root_text = |variant| match variant {
    0 => "1.414214"
    1 => "1.732051"
    2 => "2"
    3 => "2.236068"
    4 => "2.449490"
    _ => "2.645751"
}

challenge_prompt : U64, U64 -> Str
challenge_prompt = |round, seed| {
    v = variant_for(round, seed)
    match (round - 1) % 5 {
        0 => "plot a quadratic (use x^2) whose roots are exactly -${(2 + v).to_str()} and ${(2 + v).to_str()}."
        1 => "plot a quadratic (use x^2) whose roots are exactly -${(3 + v).to_str()} and ${(1 + v).to_str()}."
        2 => "plot a reciprocal (use /) with no roots."
        3 => "plot a cubic (use x^3) whose only root is ${v.to_str()}."
        _ => "plot a quadratic (use x^2) whose roots are -${sqrt_root_text(v)} and ${sqrt_root_text(v)}."
    }
}

challenge_hint : U64, U64, U64 -> Str
challenge_hint = |round, seed, tier| {
    v = variant_for(round, seed)
    if tier <= 1 {
        match (round - 1) % 5 {
            0 => "use the factor form (x - a)(x + a) with a from the goal roots."
            1 => "use the factor form (x - a)(x - b) with a and b from the goal roots."
            2 => "a numerator that is never zero over a denominator containing x has no roots."
            3 => if v == 0 { "an odd power of x crosses zero only at x = 0." } else { "shift an odd power so it crosses zero only at the goal root." }
            _ => "roots at plus/minus a means x^2 minus a^2; a^2 here is a whole number."
        }
    } else {
        match (round - 1) % 5 {
            0 => "plot x^2 - ${((2 + v) * (2 + v)).to_str()}."
            1 => "plot x^2 + 2x - ${((3 + v) * (1 + v)).to_str()}."
            2 => "plot 1/x."
            3 => if v == 0 { "plot x^3." } else { "plot (x - ${v.to_str()})^3." }
            _ => "plot x^2 - ${(2 + v).to_str()}."
        }
    }
}

## Form is judged on a space-free lowercase copy, so X ^ 2, x*x and
## (x-2)(x+2) all count; roots must match in the default window AND the
## wide window, so extra roots parked outside the view do not pass.
## A lone "(x" is not a cubic and "x/x" is not a reciprocal: factored
## forms need as many x-factors as the degree, and a reciprocal needs
## x in the denominator.
normalized_expr : Str -> Str
normalized_expr = |expr| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(lower_ascii(expr)), |b| b != 32))

occurrences : Str, Str -> U64
occurrences = |text, needle| List.len(Str.split_on(text, needle)) - 1

challenge_met : Model -> Bool
challenge_met = |model| {
    form = normalized_expr(model.expr)
    found = roots_of(model.expr, default_window)
    wide = roots_of(model.expr, wide_window)
    v = variant_for(game_round(model), model.seed)
    quadratic = Str.contains(form, "x^2") or Str.contains(form, "x*x") or occurrences(form, "(x") >= 2
    cubic = Str.contains(form, "x^3") or Str.contains(form, "x*x*x") or Str.contains(form, ")^3") or occurrences(form, "(x") >= 3
    reciprocal = (Str.contains(form, "/x") or Str.contains(form, "/(x") or Str.contains(form, "x^-1") or Str.contains(form, "x^(-1)")) and !Str.contains(form, "x/x") and !Str.contains(form, "(x)/") and !Str.contains(form, "x/(")
    match (game_round(model) - 1) % 5 {
        0 => quadratic and found == ["-${(2 + v).to_str()}", "${(2 + v).to_str()}"] and wide == ["-${(2 + v).to_str()}", "${(2 + v).to_str()}"]
        1 => quadratic and found == ["-${(3 + v).to_str()}", "${(1 + v).to_str()}"] and wide == ["-${(3 + v).to_str()}", "${(1 + v).to_str()}"]
        2 => reciprocal and found == [] and wide == []
        3 => cubic and found == ["${v.to_str()}"] and wide == ["${v.to_str()}"]
        _ => quadratic and found == ["-${sqrt_root_text(v)}", "${sqrt_root_text(v)}"] and wide == ["-${sqrt_root_text(v)}", "${sqrt_root_text(v)}"]
    }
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
        Ui.page("Function plotter", [
            Ui.heading(1, "Function plotter"),
            Ui.text("Window: ${window_text(model.win)}"),
            Ui.card("Plot", plot_items),
            Ui.list("unordered", List.map(analysis_lines(model), |l| Ui.item_text(l))),
            Ui.table_with_caps("Samples", Ui.default_table_caps, List.concat([Ui.row([Ui.header_cell("x"), Ui.header_cell("f(x)")])], table_rows)),
            Ui.text(challenge_line(model)),
            Ui.text(buttons_for(model)),
            Ui.text("Status: ${model.last_msg}"),
            Ui.text(help_text),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Function plotter", root, [
            Ui.action("plot", "plot x^2 + 1", "Plot a function of x"),
            Ui.action("zoom-in", "zoom in", "Zoom in"),
            Ui.action("zoom-out", "zoom out", "Zoom out"),
            Ui.action("pan-left", "pan left", "Pan left"),
            Ui.action("pan-right", "pan right", "Pan right"),
            Ui.action("reset", "reset", "Reset the window"),
            Ui.action("challenge", "challenge", "Start a scored challenge"),
            Ui.action("check", "check", "Submit plot for judging"),
            Ui.action("hint", "hint", "Hint: 25-point debt from the win payout"),
            Ui.action("next", "next", "Next challenge round"),
            Ui.action("restart", "restart", "Retry a lost challenge round"),
            Ui.action("clear", "clear", "Clear the function"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "GRAPH ${window_text(model.win)}"
    lines = List.concat(List.concat(List.concat([header], plot_lines(model)), analysis_lines(model)), table_lines(model))
    Line.format_lines(List.concat(lines, [challenge_line(model), buttons_for(model), model.last_msg]))
}

records : Model -> Str
records = |model| {
    root_values = match compile(model.expr) {
        Err(_) => []
        Ok(toks) => List.map(roots(toks, samples(toks, model.win)), |r| RocJson.String(round6(r)))
    }
    encode_or_empty(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("calc-graph") },
            { key: "expr", value: RocJson.String(model.expr) },
            { key: "window", value: window_json(model.win) },
            { key: "roots", value: RocJson.Array(root_values) },
            { key: "challenge_round", value: RocJson.Number(game_round(model).to_str()) },
            { key: "challenge_score", value: RocJson.Number(game_score(model).to_str()) },
            { key: "challenge_lives", value: RocJson.Number(game_lives(model).to_str()) },
            { key: "challenge_hints", value: RocJson.Number(game_hints(model).to_str()) },
            { key: "challenge_losses", value: RocJson.Number(game_losses(model).to_str()) },
            { key: "challenge_grade", value: RocJson.String(grade_for(model)) },
            { key: "challenge_seed", value: RocJson.Number(model.seed.to_str()) },
        ]),
    )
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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

## Dec values are stored as decimal strings so a round trip is exact.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "expr", value: RocJson.String(model.expr) },
        { key: "window", value: window_json(model.win) },
        { key: "game", value: RocJson.String(model.game) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "game_check", value: RocJson.Number(game_checksum(model.game, model.expr).to_str()) },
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
        seed = RocJson.get_number_u64_or(doc, "seed", 0)
        raw_game = str_field(doc, "game")
        check_ok = match RocJson.get(doc, "game_check") {
            Ok(_) => RocJson.get_number_u64_or(doc, "game_check", 0) == game_checksum(raw_game, raw_expr)
            Err(_) => Bool.True
        }
        game = if check_ok and valid_game(raw_game, seed) { raw_game } else { "" }
        { expr, win: w, steps: RocJson.get_number_u64_or(doc, "steps", 0), game, seed, last_msg: "RESTORED" }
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

## Tamper-evidence for new snapshots (legacy snapshots without game_check
## or seed still restore, calculator-only or with a capped valid game).
## This is not a secret: it stops casual edits and softlock states, and
## valid_game caps round/score/lives/state/hints/losses to reachable ranges.
game_checksum : Str, Str -> U64
game_checksum = |game, expr| List.fold(Str.to_utf8("${game}|${expr}"), 7, |acc, b| (acc * 31 + b.to_u64()) % 1000003)

canonical_num : Str -> Bool
canonical_num = |text| {
    bytes = Str.to_utf8(text)
    !(List.is_empty(bytes))
    and List.all(bytes, |b| b >= 48 and b <= 57)
    and (List.len(bytes) == 1 or (List.first(bytes) ?? 48) != 48)
}

## Reachable states only: canonical fields, lives no more than the round
## starts with, score a multiple of 25 no larger than the wins that can
## have happened since the seed's starting round (at most 300 a win),
## and a won round has banked at least the 25-point payout floor.
valid_game : Str, U64 -> Bool
valid_game = |g, seed| if g == "" {
    Bool.True
} else {
    parts = Str.split_on(g, ":")
    round = game_num(g, 0)
    score = game_num(g, 1)
    lives = game_num(g, 2)
    state = game_num(g, 3)
    hints = game_num(g, 4)
    losses = game_num(g, 5)
    start = 1 + seed % 5
    wins = if round < start { 0 } else if state == 1 { round - start + 1 } else { round - start }
    (List.len(parts) == 4 or List.len(parts) == 5 or List.len(parts) == 6)
    and List.all(parts, canonical_num)
    and round >= start and round <= 1000
    and score % 25 == 0 and score <= 300 * wins
    and (state != 1 or score >= 25)
    and lives <= lives_for_round(round) and state <= 2 and hints <= 2 and losses <= 1000
    and (if state == 2 { lives == 0 } else { lives >= 1 })
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

run_seed : U64, List(Str) -> Model
run_seed = |seed, lines| List.fold(lines, init(seed), |acc, line| update(acc, 1, line))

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

# Challenge mode (lane TR): scored root-target rounds over the plotter.
# Lane XD hardening expects are appended after the TR block below.
expect run(["challenge", "plot x^2 - 4", "check"]).last_msg == "CHALLENGE WON round 1 +175 score 175 grade S - next for a harder round."
expect run(["challenge", "plot x - 2", "check"]).game == "1:0:2:0:0"
expect {
    m = run(["challenge", "plot x - 2", "check", "check", "check"])
    game_state(m) == 2 and Str.contains(m.last_msg, "CHALLENGE LOST")
}
expect {
    m = run(["challenge", "plot x^2 - 4", "check", "next", "plot x^2 + 2x - 3", "check"])
    game_round(m) == 2 and game_state(m) == 1 and game_score(m) == 350
}
expect {
    m = run(["challenge", "plot x^2 - 4", "check"])
    r = restore(snapshot(m))
    r.game == m.game and r.expr == m.expr
}
expect Str.contains(view(init(0)), "Buttons: [challenge] [help]")
expect Str.contains(records(run(["challenge"])), "\"challenge_round\":1")

# Lane XD: win all five rounds to completion, then escalation bites.
expect {
    m = run(["challenge", "plot x^2 - 4", "check", "next", "plot x^2 + 2x - 3", "check", "next", "plot 1/x", "check", "next", "plot x^3", "check", "next", "plot x^2 - 2", "check"])
    game_round(m) == 5 and game_state(m) == 1 and game_score(m) == 875 and grade_for(m) == "S"
    and game_lives(update(m, 1, "next")) == 2
}
# Lane XD: lose to completion, grade F, restart retries with score kept, then win.
expect {
    lost = run(["challenge", "plot x - 2", "check", "check", "check"])
    retried = update(lost, 1, "restart")
    won = run(["challenge", "plot x - 2", "check", "check", "check", "restart", "plot x^2 - 4", "check"])
    game_state(lost) == 2 and grade_for(lost) == "F" and Str.contains(lost.last_msg, "CHALLENGE LOST")
    and game_state(retried) == 0 and game_lives(retried) == 3 and game_round(retried) == 1
    and game_state(won) == 1 and game_score(won) == 150
}
# Lane XD: hints are debt, never free at score 0; third hint refused.
expect {
    m = run(["challenge", "hint", "hint", "hint", "plot x^2 - 4", "check"])
    game_score(m) == 125 and grade_for(m) == "B"
    and Str.contains(run(["challenge", "hint", "hint", "hint"]).last_msg, "HINT refused")
    and Str.contains(run(["challenge", "hint"]).last_msg, "factor form")
}
# Lane XD: case-insensitive aliases, factored/spaced forms, fixed-window judging.
expect {
    m = run(["CHALLENGE", "Plot (x - 2)(x + 2)", "SUBMIT"])
    zoomed = run(["challenge", "plot X ^ 2 - 4", "view 20 30 20 30", "check"])
    game_state(m) == 1 and game_state(zoomed) == 1
    and run(["zoom IN"]).win.xmax == 5.0 and run(["pan LEFT"]).win.xmin == 0.0 - 15.0
}
# Lane XD: extra roots parked outside the default window do not pass.
expect {
    m = run_seed(2, ["challenge", "plot (x - 50)/1", "check"])
    game_round(m) == 3 and game_state(m) == 0 and game_lives(m) == 2
}
# Lane XD: challenge/restart cannot wipe or refund an open round; empty
# check and malformed commands give feedback without costing a life.
expect {
    m = run(["challenge", "plot x - 2", "check", "challenge"])
    r = run(["challenge", "plot x - 2", "check", "restart"])
    e = run(["challenge", "check"])
    game_lives(m) == 2 and Str.contains(m.last_msg, "still open")
    and game_lives(r) == 2 and Str.contains(r.last_msg, "RESTART refused")
    and game_lives(e) == 3 and Str.contains(e.last_msg, "no life lost")
    and Str.contains(run([""]).last_msg, "ERROR empty")
    and Str.contains(run(["bogus"]).last_msg, "try help")
    and game_lives(run(["challenge", "check now"])) == 3
}
# Lane XD: seed picks the starting round; buttons row is verbatim in both views.
expect {
    m = run_seed(1, ["challenge", "plot x^2 + 2x - 3", "check"])
    game_round(m) == 2 and game_state(m) == 1
    and Str.contains(view(init(0)), "Buttons: [challenge] [help]")
    and Str.contains(stdio_view(init(0)), "Buttons: [challenge] [help]")
    and Str.contains(records(m), "\"challenge_grade\":\"S\"")
}
# Lane XD: legacy snapshots restore; forged/softlock games are dropped.
expect {
    legacy = restore("{\"steps\":2,\"expr\":\"x^2\",\"window\":{\"xmin\":\"-10\",\"xmax\":\"10\",\"ymin\":\"-10\",\"ymax\":\"10\"}}")
    legacy_game = restore("{\"steps\":2,\"expr\":\"x^2 - 4\",\"game\":\"1:0:2:0\"}")
    forged = restore("{\"steps\":0,\"expr\":\"x\",\"game\":\"999:999999:99:9\"}")
    tampered = restore("{\"steps\":0,\"expr\":\"x\",\"game\":\"1:0:3:0:0\",\"game_check\":1}")
    legacy.expr == "x^2" and legacy.game == "" and legacy.seed == 0
    and legacy_game.game == "1:0:2:0" and game_hints(legacy_game) == 0
    and forged.game == "" and tampered.game == ""
}

# Lane YX: state-aware verbatim buttons per phase (labels are commands).
expect {
    playing = run(["challenge"])
    won = run(["challenge", "plot x^2 - 4", "check"])
    lost = run(["challenge", "plot x - 2", "check", "check", "check"])
    Str.contains(stdio_view(playing), "Buttons: [check] [hint] [help]")
    and Str.contains(stdio_view(won), "Buttons: [next] [help]")
    and Str.contains(stdio_view(lost), "Buttons: [restart] [next] [help]")
    and Str.contains(view(playing), "Buttons: [check] [hint] [help]")
    and game_state(update(playing, 1, "check")) == 0
}
# Lane YX: hint debt and loss penalty survive losing on purpose and
# restarting; no S-grade or payout farming (100 + 75 - 50 - 25 = 100).
expect {
    lost = run(["challenge", "hint", "hint", "plot x - 2", "check", "check", "check"])
    retried = update(lost, 1, "restart")
    won = run(["challenge", "hint", "hint", "plot x - 2", "check", "check", "check", "restart", "plot x^2 - 4", "check"])
    game_hints(retried) == 2 and game_losses(retried) == 1 and game_lives(retried) == 3
    and Str.contains(update(retried, 1, "hint").last_msg, "HINT refused")
    and game_state(won) == 1 and game_score(won) == 100 and grade_for(won) == "C"
    and Str.contains(records(won), "\"challenge_losses\":1")
}
# Lane YX: degenerate forms do not win: (x) is not a cubic, x/x is not
# a reciprocal; the real forms still win their rounds.
expect {
    cubic_cheat = run_seed(3, ["challenge", "plot (x)", "check"])
    recip_cheat = run_seed(2, ["challenge", "plot x/x", "check"])
    cubic_real = run_seed(3, ["challenge", "plot (x)(x)(x)", "check"])
    game_state(cubic_cheat) == 0 and game_lives(cubic_cheat) == 2
    and game_state(recip_cheat) == 0 and game_lives(recip_cheat) == 2
    and game_state(cubic_real) == 1
}
# Lane YX: cycle 2 escalates targets (round 6 roots -3 and 3, 2 lives,
# variant bonus), and seed 5 rotates to variant 1 at round 1.
expect {
    m = run(["challenge", "plot x^2 - 4", "check", "next", "plot x^2 + 2x - 3", "check", "next", "plot 1/x", "check", "next", "plot x^3", "check", "next", "plot x^2 - 2", "check", "next", "plot x^2 - 9", "check"])
    seeded = run_seed(5, ["challenge", "plot x^2 - 9", "check"])
    game_round(m) == 6 and game_state(m) == 1 and game_score(m) == 1050 and grade_for(m) == "S"
    and game_round(seeded) == 1 and game_state(seeded) == 1 and game_score(seeded) == 200
    and Str.contains(run_seed(5, ["challenge"]).last_msg, "roots are exactly -3 and 3")
}
# Lane YX: forged reachable-range snapshots are dropped; a first-attempt
# game still encodes in the legacy 5-field form and round-trips.
expect {
    rich = restore("{\"steps\":0,\"expr\":\"x\",\"game\":\"1:175:3:0:0\"}")
    padded = restore("{\"steps\":0,\"expr\":\"x\",\"game\":\"01:0:3:0:0\"}")
    many_lives = restore("{\"steps\":0,\"expr\":\"x\",\"game\":\"11:0:3:0:0\"}")
    m = run(["challenge", "plot x - 2", "check"])
    rich.game == "" and padded.game == "" and many_lives.game == ""
    and m.game == "1:0:2:0:0" and restore(snapshot(m)).game == m.game
}
# Lane YX: no example in the empty view leaks a round answer, and junk
# commands change nothing but the message.
expect {
    m = run(["challenge", "plot x^2 - 4"])
    junk = update(m, 1, "check now")
    !Str.contains(stdio_view(init(0)), "plot x^2 - 2")
    and junk.game == m.game and junk.expr == m.expr and Str.contains(junk.last_msg, "ERROR")
}

## UX conformance oracle (sibling, unioned): help/usage preserve expr/win.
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

## Six-place plot labels: half away from zero, with symmetric carry and
## no negative zero. Use literals on each side of the exact midpoint.
expect round6(1.234567499999999999) == "1.234567"
expect round6(1.2345675) == "1.234568"
expect round6(1.234567500000000001) == "1.234568"
expect round6(-1.234567499999999999) == "-1.234567"
expect round6(-1.2345675) == "-1.234568"
expect round6(-1.234567500000000001) == "-1.234568"
expect round6(9.9999995) == "10"
expect round6(-9.9999995) == "-10"
expect round6(-0.000000499999999999) == "0"
expect round6(-0.0000005) == "-0.000001"
