import lib.Ui
import lib.Line
import lib.RocJson

## calc-units-fx: unit arithmetic with dimension checking, and currency
## conversion (Starter Conformance Library calculator family, slice 4 of
## #21551).
##
## Every quantity is a Roc `Dec` value in SI base units plus a dimension
## vector (length, mass, time, currency), so `5 m + 3 s` is refused as a
## dimension mismatch while `1 ft + 3 in to cm` is exactly `38.1 cm`.
##
## Currency uses the ECB euro reference rates of 2026-12-09, pinned in this
## file. The app is pure (L1) today and always shows where its rates come
## from: "pinned ECB 2026-12-09 (offline)", or the codes a person or host
## supplied with `rate`. A host that grants `http.fetch` can feed fresh ECB
## rates through the same `rate` line; that wiring is the L5 follow-up.
##
## Line protocol (identical on every surface):
## - `<expr>` or `<expr> to <unit>`  e.g. `1 mi to km`, `60 mi/h to km/h`,
##   `3 kg * 2 m / s^2`, `100 USD to GBP`, `20 EUR + 10 USD`
##   (`+ - * /`, `^` with a whole exponent -8..8, parentheses, a unit after a
##   number multiplies it)
## - `<n> degC|degF|K to degC|degF|K`  temperature conversion
## - `convert <expr>`   the same, spelled as a command
## - `rates`            show where the rates come from
## - `rate <CODE> <units per EUR>`  supply or override one rate
## - `pinned`           go back to the pinned table
## - `units`            list unit names
## - `clear`            clear the tape

Dims : { l : I64, m : I64, t : I64, c : I64 }

Qty : { v : Dec, d : Dims }

Token : [Num(Dec), Word(Str), Plus, Minus, Times, Divide, Caret, LParen, RParen]

Parsed : { q : Qty, next : U64 }

Rate : { code : Str, per_eur : Dec }

Entry : { input : Str, result : Str }

Model : {
    table : List(Rate),
    supplied : List(Str),
    tape : List(Entry),
    steps : U64,
    last_msg : Str,
}

pinned_date : Str
pinned_date = "2026-12-09"

## ECB euro foreign exchange reference rates, 2026-12-09 (units per 1 EUR).
pinned_rates : List(Rate)
pinned_rates = [
    { code: "USD", per_eur: 1.0880 },
    { code: "JPY", per_eur: 175.38 },
    { code: "CZK", per_eur: 24.453 },
    { code: "DKK", per_eur: 7.4742 },
    { code: "GBP", per_eur: 0.83390 },
    { code: "HUF", per_eur: 368.08 },
    { code: "PLN", per_eur: 4.4498 },
    { code: "RON", per_eur: 5.3490 },
    { code: "SEK", per_eur: 11.2430 },
    { code: "CHF", per_eur: 0.9303 },
    { code: "ISK", per_eur: 136.80 },
    { code: "NOK", per_eur: 10.7030 },
    { code: "TRY", per_eur: 55.5669 },
    { code: "AUD", per_eur: 1.6507 },
    { code: "BRL", per_eur: 6.1893 },
    { code: "CAD", per_eur: 1.5491 },
    { code: "CNY", per_eur: 7.2617 },
    { code: "HKD", per_eur: 8.5164 },
    { code: "IDR", per_eur: 19992.38 },
    { code: "ILS", per_eur: 3.5650 },
    { code: "INR", per_eur: 100.6385 },
    { code: "KRW", per_eur: 1435.52 },
    { code: "MXN", per_eur: 21.5384 },
    { code: "MYR", per_eur: 4.4972 },
    { code: "NZD", per_eur: 2.0037 },
    { code: "PHP", per_eur: 69.807 },
    { code: "SGD", per_eur: 1.4064 },
    { code: "THB", per_eur: 36.861 },
    { code: "ZAR", per_eur: 18.9299 },
]

max_tape : U64
max_tape = 8

max_input : U64
max_input = 160

max_number_len : U64
max_number_len = 32

max_exponent : U64
max_exponent = 8

max_rate : Dec
max_rate = 1000000000.0

limit : Dec
limit = 10000000000000000000.0

unit_names : Str
unit_names = "length m km cm mm um in ft yd mi nmi; mass kg g mg t lb oz st; time s ms min h hr day wk; volume L mL gal qt; area ha acre; energy J kJ cal kcal Wh kWh; power W kW; force N; pressure Pa kPa bar atm; frequency Hz; temperature degC degF K; currency EUR and the ECB codes"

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
init = |_seed| { table: pinned_rates, supplied: [], tape: [], steps: 0, last_msg: "READY calc-units-fx" }

help_text : Str
help_text = "COMMANDS: convert <expr> | <expr> | rates | pinned | units | rate <code> <per-eur> | clear | reset | help | usage"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    match cmd.command {
        "" => model
        "reset" => init(0)
        "help" => with_msg(model, help_text)
        "usage" => with_msg(model, help_text)
        "clear" => { table: model.table, supplied: model.supplied, tape: [], steps: model.steps + 1, last_msg: "CLEARED" }
        "rates" => with_msg(model, "RATES ${banner(model)}; ${U64.to_str(List.len(model.table))} currencies plus EUR")
        "pinned" => { table: pinned_rates, supplied: [], tape: model.tape, steps: model.steps + 1, last_msg: "RATES ${banner(init(0))}" }
        "units" => with_msg(model, "UNITS ${unit_names}")
        "rate" => supply_rate(model, List.get(cmd.args, 0) ?? "", List.get(cmd.args, 1) ?? "")
        "convert" => calculate(model, Str.trim(rest_after_command(line)))
        _ => calculate(model, line)
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { table: model.table, supplied: model.supplied, tape: model.tape, steps: model.steps + 1, last_msg: msg }

banner : Model -> Str
banner = |model| {
    base = "pinned ECB ${pinned_date} (offline)"
    if List.is_empty(model.supplied) { base } else { "${base}; supplied ${Str.join_with(model.supplied, ", ")}" }
}

supply_rate : Model, Str, Str -> Model
supply_rate = |model, code, amount| {
    if !(is_currency_code(code)) or code == "EUR" {
        with_msg(model, "ERROR rate needs a three-letter code other than EUR, e.g. rate USD 1.09")
    } else {
        match Dec.from_str(amount) {
            Ok(per_eur) => {
                if per_eur <= 0.0 or per_eur > max_rate {
                    with_msg(model, "ERROR rate must be above 0 and at most 10^9 units per EUR")
                } else {
                    table = List.append(List.keep_if(model.table, |r| r.code != code), { code, per_eur })
                    supplied = List.append(List.keep_if(model.supplied, |c| c != code), code)
                    {
                        table,
                        supplied,
                        tape: model.tape,
                        steps: model.steps + 1,
                        last_msg: "RATE ${code} ${fmt_dec(per_eur)} per EUR (supplied)",
                    }
                }
            }
            Err(_) => with_msg(model, "ERROR rate needs a three-letter code other than EUR, e.g. rate USD 1.09")
        }
    }
}

calculate : Model, Str -> Model
calculate = |model, input| match evaluate(input, model.table) {
    Ok(result) => {
        {
            table: model.table,
            supplied: model.supplied,
            tape: List.take_last(List.append(model.tape, { input, result }), max_tape),
            steps: model.steps + 1,
            last_msg: "RESULT ${result}",
        }
    }
    Err(msg) => with_msg(model, msg)
}

## ---- evaluation ------------------------------------------------------------

## Evaluate a line to its display text ("38.1 cm"), or an error message.
evaluate : Str, List(Rate) -> Try(Str, Str)
evaluate = |text, table| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) > max_input {
        Err("ERROR expression too long")
    } else {
        parts = split_to(bytes)
        match tokenize(parts.lhs, 0, List.len(parts.lhs), []) {
            Err(msg) => Err(msg)
            Ok(lhs) => {
                if List.is_empty(lhs) {
                    Err("ERROR empty expression")
                } else if parts.has_to {
                    match tokenize(parts.rhs, 0, List.len(parts.rhs), []) {
                        Err(msg) => Err(msg)
                        Ok(rhs) => convert(lhs, rhs, Str.trim(Str.from_utf8_lossy(parts.rhs)), table)
                    }
                } else {
                    match temperature_word(lhs) {
                        Ok(_) => Err(temp_msg)
                        Err(_) => match full_expr(lhs, table) {
                            Ok(q) => Ok(show_si(q))
                            Err(msg) => Err(msg)
                        }
                    }
                }
            }
        }
    }
}

temp_msg : Str
temp_msg = "ERROR temperatures convert only on their own, e.g. 20 degC to degF"

convert : List(Token), List(Token), Str, List(Rate) -> Try(Str, Str)
convert = |lhs, rhs, target_text, table| {
    if List.is_empty(rhs) {
        Err("ERROR nothing after to")
    } else {
        match temperature_word(rhs) {
            Ok(to_unit) => convert_temperature(lhs, to_unit)
            Err(_) => match temperature_word(lhs) {
                Ok(_) => Err(temp_msg)
                Err(_) => match full_expr(lhs, table) {
                    Err(msg) => Err(msg)
                    Ok(source) => match full_expr(rhs, table) {
                        Err(msg) => Err(msg)
                        Ok(target) => {
                            if source.d != target.d {
                                Err("ERROR dimension mismatch: ${dims_text(source.d)} vs ${dims_text(target.d)}")
                            } else {
                                match single_currency(rhs, table) {
                                    Ok(per_eur) => match mul_c(source.v, per_eur) {
                                        Ok(v) => Ok("${money_text(v)} ${target_text}")
                                        Err(msg) => Err(msg)
                                    }
                                    Err(_) => match div_c(source.v, target.v) {
                                        Ok(v) => {
                                            shown = if source.d == currency { money_text(v) } else { round_text(v, 6) }
                                            Ok("${shown} ${target_text}")
                                        }
                                        Err(msg) => Err(msg)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

## A target that is exactly one currency code converts by multiplying with
## its rate, which keeps `100 USD to USD` at 100.00.
single_currency : List(Token), List(Rate) -> Try(Dec, Str)
single_currency = |toks, table| {
    if List.len(toks) != 1 {
        Err("NOT")
    } else {
        match List.get(toks, 0) {
            Ok(Word(code)) => if code == "EUR" { Ok(1.0) } else if is_currency_code(code) { lookup_rate(table, code) } else { Err("NOT") }
            _ => Err("NOT")
        }
    }
}

lookup_rate : List(Rate), Str -> Try(Dec, Str)
lookup_rate = |table, code| match List.first(List.keep_if(table, |r| r.code == code)) {
    Ok(r) => Ok(r.per_eur)
    Err(_) => Err("ERROR unknown currency ${code}")
}

## Temperatures carry an offset, so they convert only as `<n> unit to unit`.
temperature_word : List(Token) -> Try(Str, Str)
temperature_word = |toks| {
    words = List.keep_if(List.map(toks, |t| match t {
        Word(w) => w
        _ => ""
    }), |w| is_temperature(w))
    match List.first(words) {
        Ok(w) => Ok(w)
        Err(_) => Err("NONE")
    }
}

is_temperature : Str -> Bool
is_temperature = |w| w == "degC" or w == "degF" or w == "K"

convert_temperature : List(Token), Str -> Try(Str, Str)
convert_temperature = |lhs, to_unit| {
    negative = match List.first(lhs) {
        Ok(Minus) => Bool.True
        _ => Bool.False
    }
    body = if negative { List.drop_first(lhs, 1) } else { lhs }
    shape = if List.len(body) != 2 {
        Err(temp_msg)
    } else {
        match List.get(body, 0) {
            Ok(Num(n)) => match List.get(body, 1) {
                Ok(Word(u)) => Ok({ n: if negative { 0.0 - n } else { n }, u })
                _ => Err(temp_msg)
            }
            _ => Err(temp_msg)
        }
    }
    match shape {
        Err(msg) => Err(msg)
        Ok(s) => {
            if !(is_temperature(s.u)) {
                Err("ERROR dimension mismatch: ${s.u} is not a temperature")
            } else {
                celsius = to_celsius(s.n, s.u)
                if celsius < 0.0 - 273.15 {
                    Err("ERROR below absolute zero")
                } else {
                    Ok("${round_text(from_celsius(celsius, to_unit), 6)} ${to_unit}")
                }
            }
        }
    }
}

to_celsius : Dec, Str -> Dec
to_celsius = |n, u| if u == "degF" { (n - 32.0) * 5.0 / 9.0 } else if u == "K" { n - 273.15 } else { n }

from_celsius : Dec, Str -> Dec
from_celsius = |c, u| if u == "degF" { c * 9.0 / 5.0 + 32.0 } else if u == "K" { c + 273.15 } else { c }

## Split raw bytes at the first " to " into the expression and the target.
split_to : List(U8) -> { lhs : List(U8), rhs : List(U8), has_to : Bool }
split_to = |bytes| match find_to(bytes, 0, List.len(bytes)) {
    Ok(i) => {
        lhs: List.sublist(bytes, { start: 0, len: i }),
        rhs: List.sublist(bytes, { start: i + 4, len: List.len(bytes) - i - 4 }),
        has_to: Bool.True,
    }
    Err(_) => { lhs: bytes, rhs: [], has_to: Bool.False }
}

find_to : List(U8), U64, U64 -> Try(U64, Str)
find_to = |bytes, idx, len| {
    if idx + 4 > len {
        Err("NONE")
    } else if List.sublist(bytes, { start: idx, len: 4 }) == [32, 116, 111, 32] {
        Ok(idx)
    } else {
        find_to(bytes, idx + 1, len)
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
        } else if is_number_byte(b) {
            stop = scan_while(bytes, idx, len, is_number_byte)
            if stop - idx > max_number_len {
                Err("ERROR syntax")
            } else {
                text = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
                match Dec.from_str(text) {
                    Ok(value) => if abs_dec(value) > limit { Err("ERROR overflow") } else { tokenize(bytes, stop, len, List.append(acc, Num(value))) }
                    Err(_) => Err("ERROR syntax")
                }
            }
        } else if is_alpha(b) {
            stop = scan_while(bytes, idx, len, is_alpha)
            word = Str.from_utf8_lossy(List.sublist(bytes, { start: idx, len: stop - idx }))
            tokenize(bytes, stop, len, List.append(acc, Word(word)))
        } else {
            Err("ERROR syntax")
        }
    }
}

is_number_byte : U8 -> Bool
is_number_byte = |b| (b >= 48 and b <= 57) or b == 46

is_alpha : U8 -> Bool
is_alpha = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90)

is_upper : U8 -> Bool
is_upper = |b| b >= 65 and b <= 90

is_currency_code : Str -> Bool
is_currency_code = |w| {
    bytes = Str.to_utf8(w)
    List.len(bytes) == 3 and List.all(bytes, is_upper)
}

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

full_expr : List(Token), List(Rate) -> Try(Qty, Str)
full_expr = |toks, table| match parse_expr(toks, 0, table) {
    Err(msg) => Err(msg)
    Ok(p) => if p.next == List.len(toks) { Ok(p.q) } else { Err("ERROR syntax") }
}

## expr := term (('+' | '-') term)*
parse_expr : List(Token), U64, List(Rate) -> Try(Parsed, Str)
parse_expr = |toks, idx, table| match parse_term(toks, idx, table) {
    Ok(first) => expr_rest(toks, first, table)
    Err(msg) => Err(msg)
}

expr_rest : List(Token), Parsed, List(Rate) -> Try(Parsed, Str)
expr_rest = |toks, acc, table| match List.get(toks, acc.next) {
    Ok(Plus) => match combine(parse_term(toks, acc.next + 1, table), acc.q, q_add) {
        Ok(next) => expr_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    Ok(Minus) => match combine(parse_term(toks, acc.next + 1, table), acc.q, q_sub) {
        Ok(next) => expr_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    _ => Ok(acc)
}

## term := unary (('*' | '/') unary | unary)*   (a unit or '(' multiplies)
parse_term : List(Token), U64, List(Rate) -> Try(Parsed, Str)
parse_term = |toks, idx, table| match parse_unary(toks, idx, table) {
    Ok(first) => term_rest(toks, first, table)
    Err(msg) => Err(msg)
}

term_rest : List(Token), Parsed, List(Rate) -> Try(Parsed, Str)
term_rest = |toks, acc, table| match List.get(toks, acc.next) {
    Ok(Times) => match combine(parse_unary(toks, acc.next + 1, table), acc.q, q_mul) {
        Ok(next) => term_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    Ok(Divide) => match combine(parse_unary(toks, acc.next + 1, table), acc.q, q_div) {
        Ok(next) => term_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    Ok(Word(_)) => match combine(parse_unary(toks, acc.next, table), acc.q, q_mul) {
        Ok(next) => term_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    Ok(LParen) => match combine(parse_unary(toks, acc.next, table), acc.q, q_mul) {
        Ok(next) => term_rest(toks, next, table)
        Err(msg) => Err(msg)
    }
    _ => Ok(acc)
}

## unary := '-' unary | power
parse_unary : List(Token), U64, List(Rate) -> Try(Parsed, Str)
parse_unary = |toks, idx, table| match List.get(toks, idx) {
    Ok(Minus) => match parse_unary(toks, idx + 1, table) {
        Ok(inner) => Ok({ q: { v: 0.0 - inner.q.v, d: inner.q.d }, next: inner.next })
        Err(msg) => Err(msg)
    }
    Ok(Plus) => parse_unary(toks, idx + 1, table)
    _ => parse_power(toks, idx, table)
}

## power := primary ('^' '-'? whole-number)?
parse_power : List(Token), U64, List(Rate) -> Try(Parsed, Str)
parse_power = |toks, idx, table| match parse_primary(toks, idx, table) {
    Err(msg) => Err(msg)
    Ok(base) => match List.get(toks, base.next) {
        Ok(Caret) => {
            negative = match List.get(toks, base.next + 1) {
                Ok(Minus) => Bool.True
                _ => Bool.False
            }
            at = if negative { base.next + 2 } else { base.next + 1 }
            match List.get(toks, at) {
                Ok(Num(n)) => match whole(n) {
                    Ok(k) => match q_pow(base.q, k, negative) {
                        Ok(q) => Ok({ q, next: at + 1 })
                        Err(msg) => Err(msg)
                    }
                    Err(msg) => Err(msg)
                }
                _ => Err("ERROR exponent must be a whole number from -8 to 8")
            }
        }
        _ => Ok(base)
    }
}

whole : Dec -> Try(U64, Str)
whole = |n| {
    text = fmt_dec(n)
    if List.any(Str.to_utf8(text), |b| b == 46) {
        Err("ERROR exponent must be a whole number from -8 to 8")
    } else {
        match U64.from_str(text) {
            Ok(k) => if k > max_exponent { Err("ERROR exponent must be a whole number from -8 to 8") } else { Ok(k) }
            Err(_) => Err("ERROR exponent must be a whole number from -8 to 8")
        }
    }
}

## primary := number | unit | currency | '(' expr ')'
parse_primary : List(Token), U64, List(Rate) -> Try(Parsed, Str)
parse_primary = |toks, idx, table| match List.get(toks, idx) {
    Ok(Num(value)) => Ok({ q: { v: value, d: none }, next: idx + 1 })
    Ok(Word(w)) => match unit_of(w, table) {
        Ok(q) => Ok({ q, next: idx + 1 })
        Err(msg) => Err(msg)
    }
    Ok(LParen) => match parse_expr(toks, idx + 1, table) {
        Ok(inner) => match List.get(toks, inner.next) {
            Ok(RParen) => Ok({ q: inner.q, next: inner.next + 1 })
            _ => Err("ERROR syntax")
        }
        Err(msg) => Err(msg)
    }
    _ => Err("ERROR syntax")
}

combine : Try(Parsed, Str), Qty, (Qty, Qty -> Try(Qty, Str)) -> Try(Parsed, Str)
combine = |rhs, lhs, op| match rhs {
    Ok(right) => match op(lhs, right.q) {
        Ok(q) => Ok({ q, next: right.next })
        Err(msg) => Err(msg)
    }
    Err(msg) => Err(msg)
}

## ---- quantities ------------------------------------------------------------

none : Dims
none = { l: 0, m: 0, t: 0, c: 0 }

length : Dims
length = { l: 1, m: 0, t: 0, c: 0 }

mass : Dims
mass = { l: 0, m: 1, t: 0, c: 0 }

time : Dims
time = { l: 0, m: 0, t: 1, c: 0 }

currency : Dims
currency = { l: 0, m: 0, t: 0, c: 1 }

area : Dims
area = { l: 2, m: 0, t: 0, c: 0 }

volume : Dims
volume = { l: 3, m: 0, t: 0, c: 0 }

energy : Dims
energy = { l: 2, m: 1, t: 0 - 2, c: 0 }

power : Dims
power = { l: 2, m: 1, t: 0 - 3, c: 0 }

force : Dims
force = { l: 1, m: 1, t: 0 - 2, c: 0 }

pressure : Dims
pressure = { l: 0 - 1, m: 1, t: 0 - 2, c: 0 }

frequency : Dims
frequency = { l: 0, m: 0, t: 0 - 1, c: 0 }

unit_of : Str, List(Rate) -> Try(Qty, Str)
unit_of = |w, table| match w {
    "m" => Ok({ v: 1.0, d: length })
    "km" => Ok({ v: 1000.0, d: length })
    "cm" => Ok({ v: 0.01, d: length })
    "mm" => Ok({ v: 0.001, d: length })
    "um" => Ok({ v: 0.000001, d: length })
    "in" => Ok({ v: 0.0254, d: length })
    "ft" => Ok({ v: 0.3048, d: length })
    "yd" => Ok({ v: 0.9144, d: length })
    "mi" => Ok({ v: 1609.344, d: length })
    "nmi" => Ok({ v: 1852.0, d: length })
    "kg" => Ok({ v: 1.0, d: mass })
    "g" => Ok({ v: 0.001, d: mass })
    "mg" => Ok({ v: 0.000001, d: mass })
    "t" => Ok({ v: 1000.0, d: mass })
    "lb" => Ok({ v: 0.45359237, d: mass })
    "oz" => Ok({ v: 0.028349523125, d: mass })
    "st" => Ok({ v: 6.35029318, d: mass })
    "s" => Ok({ v: 1.0, d: time })
    "ms" => Ok({ v: 0.001, d: time })
    "min" => Ok({ v: 60.0, d: time })
    "h" => Ok({ v: 3600.0, d: time })
    "hr" => Ok({ v: 3600.0, d: time })
    "day" => Ok({ v: 86400.0, d: time })
    "wk" => Ok({ v: 604800.0, d: time })
    "L" => Ok({ v: 0.001, d: volume })
    "mL" => Ok({ v: 0.000001, d: volume })
    "gal" => Ok({ v: 0.003785411784, d: volume })
    "qt" => Ok({ v: 0.000946352946, d: volume })
    "ha" => Ok({ v: 10000.0, d: area })
    "acre" => Ok({ v: 4046.8564224, d: area })
    "J" => Ok({ v: 1.0, d: energy })
    "kJ" => Ok({ v: 1000.0, d: energy })
    "cal" => Ok({ v: 4.184, d: energy })
    "kcal" => Ok({ v: 4184.0, d: energy })
    "Wh" => Ok({ v: 3600.0, d: energy })
    "kWh" => Ok({ v: 3600000.0, d: energy })
    "W" => Ok({ v: 1.0, d: power })
    "kW" => Ok({ v: 1000.0, d: power })
    "N" => Ok({ v: 1.0, d: force })
    "Pa" => Ok({ v: 1.0, d: pressure })
    "kPa" => Ok({ v: 1000.0, d: pressure })
    "bar" => Ok({ v: 100000.0, d: pressure })
    "atm" => Ok({ v: 101325.0, d: pressure })
    "Hz" => Ok({ v: 1.0, d: frequency })
    "EUR" => Ok({ v: 1.0, d: currency })
    _ => {
        if is_temperature(w) {
            Err(temp_msg)
        } else if is_currency_code(w) {
            match lookup_rate(table, w) {
                Ok(per_eur) => match div_c(1.0, per_eur) {
                    Ok(v) => Ok({ v, d: currency })
                    Err(msg) => Err(msg)
                }
                Err(msg) => Err(msg)
            }
        } else {
            Err("ERROR unknown unit ${w}")
        }
    }
}

dims_add : Dims, Dims -> Dims
dims_add = |a, b| { l: a.l + b.l, m: a.m + b.m, t: a.t + b.t, c: a.c + b.c }

dims_sub : Dims, Dims -> Dims
dims_sub = |a, b| { l: a.l - b.l, m: a.m - b.m, t: a.t - b.t, c: a.c - b.c }

q_add : Qty, Qty -> Try(Qty, Str)
q_add = |a, b| {
    if a.d != b.d {
        Err("ERROR dimension mismatch: ${dims_text(a.d)} vs ${dims_text(b.d)}")
    } else {
        match checked(a.v + b.v) {
            Ok(v) => Ok({ v, d: a.d })
            Err(msg) => Err(msg)
        }
    }
}

q_sub : Qty, Qty -> Try(Qty, Str)
q_sub = |a, b| q_add(a, { v: 0.0 - b.v, d: b.d })

q_mul : Qty, Qty -> Try(Qty, Str)
q_mul = |a, b| match mul_c(a.v, b.v) {
    Ok(v) => Ok({ v, d: dims_add(a.d, b.d) })
    Err(msg) => Err(msg)
}

q_div : Qty, Qty -> Try(Qty, Str)
q_div = |a, b| match div_c(a.v, b.v) {
    Ok(v) => Ok({ v, d: dims_sub(a.d, b.d) })
    Err(msg) => Err(msg)
}

q_pow : Qty, U64, Bool -> Try(Qty, Str)
q_pow = |q, k, negative| match pow_loop(q, k, { v: 1.0, d: none }) {
    Err(msg) => Err(msg)
    Ok(p) => if negative { q_div({ v: 1.0, d: none }, p) } else { Ok(p) }
}

pow_loop : Qty, U64, Qty -> Try(Qty, Str)
pow_loop = |q, k, acc| {
    if k == 0 {
        Ok(acc)
    } else {
        match q_mul(acc, q) {
            Ok(next) => pow_loop(q, k - 1, next)
            Err(msg) => Err(msg)
        }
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

## ---- formatting ------------------------------------------------------------

## "m s^-1", "m kg s^-2", "EUR", or "1" when dimensionless.
dims_text : Dims -> Str
dims_text = |d| {
    parts = List.keep_if(
        [
            power_text("m", d.l),
            power_text("kg", d.m),
            power_text("s", d.t),
            power_text("EUR", d.c),
        ],
        |p| p != "",
    )
    if List.is_empty(parts) { "1" } else { Str.join_with(parts, " ") }
}

power_text : Str, I64 -> Str
power_text = |name, k| if k == 0 { "" } else if k == 1 { name } else { "${name}^${k.to_str()}" }

## A result with no target unit, in SI base units (currency in EUR).
show_si : Qty -> Str
show_si = |q| {
    if q.d == none {
        round_text(q.v, 6)
    } else if q.d == currency {
        "${money_text(q.v)} EUR"
    } else {
        "${round_text(q.v, 6)} ${dims_text(q.d)}"
    }
}

## Round half away from zero to `places` (2 or 6) decimals, then render
## without trailing zeros.
round_text : Dec, U64 -> Str
round_text = |value, places| {
    half = if places == 2 { 0.005 } else { 0.0000005 }
    nudged = if value < 0.0 { value - half } else { value + half }
    bytes = Str.to_utf8(Dec.to_str(nudged))
    cut = match find_point(bytes, 0, List.len(bytes)) {
        Ok(p) => List.take_first(bytes, p + places + 1)
        Err(_) => bytes
    }
    text = Str.from_utf8_lossy(drop_trailing_fraction(cut))
    if text == "-0" { "0" } else { text }
}

## Money always shows two decimals: 100 -> "100.00", 80.5 -> "80.50".
money_text : Dec -> Str
money_text = |value| {
    text = round_text(value, 2)
    bytes = Str.to_utf8(text)
    match find_point(bytes, 0, List.len(bytes)) {
        Err(_) => "${text}.00"
        Ok(p) => if List.len(bytes) - p == 2 { "${text}0" } else { text }
    }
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

fmt_dec : Dec -> Str
fmt_dec = |value| {
    text = Str.from_utf8_lossy(drop_trailing_fraction(Str.to_utf8(Dec.to_str(value))))
    if text == "-0" { "0" } else { text }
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

rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = scan_while(bytes, 0, len, |b| b != 32)
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

## ---- views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.tape) {
        [Ui.item_text("(no conversions yet)")]
    } else {
        List.map(model.tape, |e| Ui.item_text("${e.input} = ${e.result}"))
    }
    root = Ui.document([
        Ui.page("Units and currency", [
            Ui.heading(1, "Units and currency"),
            Ui.note("Rates: ${banner(model)}"),
            Ui.list("ordered", items),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Units and currency", root, [
            Ui.action("convert", "convert 1 mi to km", "Convert a quantity"),
            Ui.action("fx", "convert 100 USD to EUR", "Convert currency"),
            Ui.action("rates", "rates", "Show where the rates come from"),
            Ui.action("units", "units", "List unit names"),
            Ui.action("clear", "clear", "Clear the tape"),
            Ui.action("reset", "reset", "Reset calculator"),
            Ui.action("help", "help", "Help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "UNITS rates: ${banner(model)}"
    lines = List.map(model.tape, |e| "${e.input} = ${e.result}")
    Line.format_lines(List.concat(List.concat([header], lines), [model.last_msg]))
}

tape_json : List(Entry) -> RocJson
tape_json = |tape| RocJson.Array(
    List.map(tape, |e| RocJson.Object([
        { key: "input", value: RocJson.String(e.input) },
        { key: "result", value: RocJson.String(e.result) },
    ])),
)

supplied_json : Model -> RocJson
supplied_json = |model| RocJson.Array(
    List.map(model.supplied, |code| RocJson.Object([
        { key: "code", value: RocJson.String(code) },
        { key: "per_eur", value: RocJson.String(Dec.to_str(lookup_rate(model.table, code) ?? 0.0)) },
    ])),
)

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("calc-units-fx") },
        { key: "rates_source", value: RocJson.String("ECB euro reference rates") },
        { key: "rates_date", value: RocJson.String(pinned_date) },
        { key: "rates_mode", value: RocJson.String(rates_mode(model)) },
        { key: "supplied", value: supplied_json(model) },
        { key: "tape", value: tape_json(model.tape) },
    ]),
)

rates_mode : Model -> Str
rates_mode = |model| if List.is_empty(model.supplied) { "pinned" } else { "pinned+supplied" }

## Pure app today: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "supplied", value: supplied_json(model) },
        { key: "tape", value: tape_json(model.tape) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        tape = List.fold(RocJson.get_array_or(doc, "tape", []), [], |acc, v| {
            input = str_field(v, "input")
            result = str_field(v, "result")
            if input == "" { acc } else { List.append(acc, { input, result }) }
        })
        start = { table: pinned_rates, supplied: [], tape: List.take_last(tape, max_tape), steps: RocJson.get_number_u64_or(doc, "steps", 0), last_msg: "RESTORED" }
        rated = List.fold(RocJson.get_array_or(doc, "supplied", []), start, |m, v| {
            next = supply_rate(m, str_field(v, "code"), str_field(v, "per_eur"))
            if next.table != m.table {
                { table: next.table, supplied: next.supplied, tape: m.tape, steps: m.steps, last_msg: m.last_msg }
            } else {
                m
            }
        })
        rated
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

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(t) => t
    Err(_) => "{}"
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

result_of : Str -> Str
result_of = |line| run([line]).last_msg

expect result_of("1 mi to km") == "RESULT 1.609344 km"
expect result_of("1 ft + 3 in to cm") == "RESULT 38.1 cm"
expect result_of("60 mi/h to km/h") == "RESULT 96.56064 km/h"
expect result_of("2 kWh to J") == "RESULT 7200000 J"
expect result_of("1 gal to L") == "RESULT 3.785412 L"
expect result_of("1 acre to m^2") == "RESULT 4046.856422 m^2"
expect result_of("1 lb to g") == "RESULT 453.59237 g"
expect result_of("convert 1 h to s") == "RESULT 3600 s"
expect result_of("5 m + 3 s") == "ERROR dimension mismatch: m vs s"
expect result_of("1 m to s") == "ERROR dimension mismatch: m vs s"
expect result_of("1 foo to m") == "ERROR unknown unit foo"
expect result_of("1 / 0 m") == "ERROR division by zero"
expect result_of("5 m") == "RESULT 5 m"
expect result_of("10 km/h") == "RESULT 2.777778 m s^-1"
expect result_of("3 kg * 2 m / s^2") == "RESULT 6 m kg s^-2"
expect result_of("2 m^-1 * 4 m") == "RESULT 8"
expect result_of("2 m^1.5") == "ERROR exponent must be a whole number from -8 to 8"
expect result_of("1 N to kg m/s^2") == "RESULT 1 kg m/s^2"
expect result_of("100 degC to degF") == "RESULT 212 degF"
expect result_of("98.6 degF to degC") == "RESULT 37 degC"
expect result_of("0 K to degC") == "RESULT -273.15 degC"
expect result_of("-40 degC to degF") == "RESULT -40 degF"
expect result_of("-300 degC to K") == "ERROR below absolute zero"
expect result_of("5 degC + 1 m") == "ERROR temperatures convert only on their own, e.g. 20 degC to degF"
expect result_of("100 USD to EUR") == "RESULT 91.91 EUR"
expect result_of("100 USD to GBP") == "RESULT 76.65 GBP"
expect result_of("100 USD to USD") == "RESULT 100.00 USD"
expect result_of("20 EUR + 10 USD") == "RESULT 29.19 EUR"
expect result_of("100 XYZ to EUR") == "ERROR unknown currency XYZ"
expect result_of("100 USD to m") == "ERROR dimension mismatch: EUR vs m"
expect run(["rate USD 1.25", "100 USD to EUR"]).last_msg == "RESULT 80.00 EUR"
expect run(["rate USD 1.25"]).supplied == ["USD"]
expect run(["rate USD 1.25", "pinned", "100 USD to EUR"]).last_msg == "RESULT 91.91 EUR"
expect run(["rate EUR 2"]).last_msg == "ERROR rate needs a three-letter code other than EUR, e.g. rate USD 1.09"
expect run(["rate USD 0"]).last_msg == "ERROR rate must be above 0 and at most 10^9 units per EUR"
expect banner(init(0)) == "pinned ECB 2026-12-09 (offline)"
expect banner(run(["rate USD 1.25"])) == "pinned ECB 2026-12-09 (offline); supplied USD"
expect money_text(80.5) == "80.50"
expect money_text(3.0) == "3.00"
expect round_text(0.0 - 0.0000001, 6) == "0"
expect {
    m = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], init(0), |acc, i| update(acc, 1, "${U64.to_str(i)} m to cm"))
    List.len(m.tape) == max_tape
}
expect {
    m = run(["rate GBP 0.9", "1 mi to km", "100 USD to GBP"])
    r = restore(snapshot(m))
    r.tape == m.tape and r.supplied == m.supplied and r.steps == m.steps and r.last_msg == "RESTORED" and run(["rate GBP 0.9", "100 USD to GBP"]).last_msg == update(r, 1, "100 USD to GBP").last_msg
}
expect restore("{{bad").supplied == []
expect Str.contains(stdio_view(run(["1 mi to km"])), "1 mi to km = 1.609344 km")
expect Str.contains(view(init(0)), "pinned ECB 2026-12-09 (offline)")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect !Line.has_escape(stdio_view(run(["1 m\u(001b)[31m to cm"])))
expect Str.contains(records(run(["2 m to cm"])), "\"rates_mode\":\"pinned\"")

# Interactive help/usage enumerate real commands, reset returns init(0), invalid input reports error.
expect {
    m = run(["rate GBP 0.9", "1 mi to km"])
    helped = update(m, 1, "help")
    used = update(m, 1, "usage")
    bad = update(m, 1, "rate EUR 1.0")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "convert <expr>")
    and Str.contains(helped.last_msg, "reset")
    and Str.contains(helped.last_msg, "clear")
    and used.last_msg == helped.last_msg
    and helped.supplied == m.supplied
    and helped.tape == m.tape
    and update(m, 1, "reset") == init(0)
    and Str.starts_with(bad.last_msg, "ERROR")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}
