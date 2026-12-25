import lib.Ui
import lib.Line
import lib.RocJson

## calc-prog: a programmer's calculator (Starter Conformance Library
## calculator family, slice 2 of #21551).
##
## The register is a bit pattern of the selected width (8, 16, 32 or 64
## bits). Every operation wraps modulo 2^width, exactly like fixed-width
## machine integers, and the register is shown at once in DEC, HEX, OCT and
## BIN. `signed` reads the same bits as two's complement. The app is pure
## (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface). <n> accepts decimal
## (optionally negative), 0x hex, 0o octal and 0b binary:
## - `set <n>`                        load the register
## - `and <n>` `or <n>` `xor <n>` `not`
## - `add <n>` `sub <n>` `mul <n>` `neg`   wrapping arithmetic
## - `shl <k>` `shr <k>` `rol <k>` `ror <k>`   shifts and rotations
##   (`shr` is arithmetic when the register is signed)
## - `flip <bit>`                     toggle one bit (the bit strip)
## - `swap`                           reverse the byte order within the width
## - `width 8|16|32|64`               change width (truncates the value)
## - `signed` / `unsigned`            change how DEC reads the bits
## - `clear`                          set the register to 0

Model : {
    value : U64,
    width : U64,
    signed : Bool,
    steps : U64,
    game : Str,
    last_msg : Str,
}

max_u64 : U64
max_u64 = 18446744073709551615

two_32 : U64
two_32 = 4294967296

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
init = |_seed| { value: 0, width: 64, signed: Bool.False, steps: 0, game: "", last_msg: "READY calc-prog" }

help_text : Str
help_text = "COMMANDS: set <n> | and <n> | or <n> | xor <n> | not | add <n> | sub <n> | mul <n> | neg | shl <k> | shr <k> | rol <k> | ror <k> | flip <bit> | swap | width <8|16|32|64> | signed | unsigned | clear | challenge | check | hint | next | reset | help | usage"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    arg = Str.trim(rest_after_command(line))
    w = model.width
    match cmd.command {
        "" => model
        "reset" => init(0)
        "challenge" => challenge_cmd(model, "challenge")
        "check" => challenge_cmd(model, "check")
        "hint" => challenge_cmd(model, "hint")
        "next" => challenge_cmd(model, "next")
        "help" => fail(model, help_text)
        "usage" => fail(model, help_text)
        "clear" => set_value(model, 0, "CLEARED")
        "set" => with_number(model, arg, |n| set_value(model, n, "SET"))
        "and" => with_number(model, arg, |n| set_value(model, U64.bitwise_and(model.value, n), "AND"))
        "or" => with_number(model, arg, |n| set_value(model, U64.bitwise_or(model.value, n), "OR"))
        "xor" => with_number(model, arg, |n| set_value(model, U64.bitwise_xor(model.value, n), "XOR"))
        "not" => set_value(model, U64.bitwise_xor(model.value, width_mask(w)), "NOT")
        "add" => with_number(model, arg, |n| set_value(model, wrap_add(model.value, n), "ADD"))
        "sub" => with_number(model, arg, |n| set_value(model, wrap_sub(model.value, n), "SUB"))
        "mul" => with_number(model, arg, |n| set_value(model, wrap_mul(model.value, n), "MUL"))
        "neg" => set_value(model, wrap_sub(0, model.value), "NEG")
        "shl" => with_count(model, arg, |k| set_value(model, shift_left(model.value, k, w), "SHL"))
        "shr" => with_count(model, arg, |k| set_value(model, shift_right(model, k), "SHR"))
        "rol" => with_count(model, arg, |k| set_value(model, rotate_left(model.value, k % w, w), "ROL"))
        "ror" => with_count(model, arg, |k| set_value(model, rotate_left(model.value, (w - k % w) % w, w), "ROR"))
        "flip" => match U64.from_str(arg) {
            Ok(bit) => if bit < w { set_value(model, U64.bitwise_xor(model.value, pow2(bit)), "FLIP ${bit.to_str()}") } else { fail(model, "ERROR bit out of range") }
            Err(_) => fail(model, "ERROR expected a bit index")
        }
        "swap" => set_value(model, byte_swap(model.value, w / 8), "SWAP")
        "width" => match U64.from_str(arg) {
            Ok(nw) => if nw == 8 or nw == 16 or nw == 32 or nw == 64 {
                { value: U64.bitwise_and(model.value, width_mask(nw)), width: nw, signed: model.signed, steps: model.steps + 1, game: model.game, last_msg: "WIDTH ${nw.to_str()}" }
            } else {
                fail(model, "ERROR width must be 8, 16, 32 or 64")
            }
            Err(_) => fail(model, "ERROR width must be 8, 16, 32 or 64")
        }
        "signed" => { value: model.value, width: w, signed: Bool.True, steps: model.steps + 1, game: model.game, last_msg: "SIGNED" }
        "unsigned" => { value: model.value, width: w, signed: Bool.False, steps: model.steps + 1, game: model.game, last_msg: "UNSIGNED" }
        _ => fail(model, "ERROR unknown command")
    }
}

set_value : Model, U64, Str -> Model
set_value = |model, raw, label| {
    value = U64.bitwise_and(raw, width_mask(model.width))
    { value, width: model.width, signed: model.signed, steps: model.steps + 1, game: model.game, last_msg: "${label} ${dec_text(value, model.width, model.signed)}" }
}

fail : Model, Str -> Model
fail = |model, msg| { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, game: model.game, last_msg: msg }

with_number : Model, Str, (U64 -> Model) -> Model
with_number = |model, text, apply| match parse_number(text) {
    Ok(n) => apply(n)
    Err(_) => fail(model, "ERROR expected a number")
}

with_count : Model, Str, (U64 -> Model) -> Model
with_count = |model, text, apply| match U64.from_str(text) {
    Ok(k) => if k <= 64 { apply(k) } else { fail(model, "ERROR shift count must be 0 to 64") }
    Err(_) => fail(model, "ERROR expected a shift count")
}

## 2^n for n in 0..63.
pow2 : U64 -> U64
pow2 = |n| if n == 0 { 1 } else { 2 * pow2(n - 1) }

## The low `n` bits set, for n in 0..64.
low_mask : U64 -> U64
low_mask = |n| if n >= 64 { max_u64 } else { pow2(n) - 1 }

width_mask : U64 -> U64
width_mask = |w| low_mask(w)

## Addition modulo 2^64; callers mask to the register width.
wrap_add : U64, U64 -> U64
wrap_add = |a, b| if b > max_u64 - a { b - (max_u64 - a) - 1 } else { a + b }

## Subtraction modulo 2^64.
wrap_sub : U64, U64 -> U64
wrap_sub = |a, b| if a >= b { a - b } else { max_u64 - (b - a) + 1 }

## Multiplication modulo 2^64 from 32-bit halves, so no step overflows.
wrap_mul : U64, U64 -> U64
wrap_mul = |a, b| {
    a_hi = a / two_32
    a_lo = a % two_32
    b_hi = b / two_32
    b_lo = b % two_32
    cross = ((a_hi * b_lo) % two_32 + (a_lo * b_hi) % two_32) % two_32
    wrap_add(a_lo * b_lo, cross * two_32)
}

shift_left : U64, U64, U64 -> U64
shift_left = |v, k, w| if k >= w { 0 } else { U64.bitwise_and(v, low_mask(w - k)) * pow2(k) }

logical_shift_right : U64, U64 -> U64
logical_shift_right = |v, k| if k >= 64 { 0 } else { v / pow2(k) }

shift_right : Model, U64 -> U64
shift_right = |model, k| {
    w = model.width
    v = model.value
    negative = model.signed and U64.bitwise_and(v, pow2(w - 1)) != 0
    if !negative {
        if k >= w { 0 } else { logical_shift_right(v, k) }
    } else if k >= w {
        width_mask(w)
    } else {
        fill = U64.bitwise_xor(width_mask(w), low_mask(w - k))
        U64.bitwise_or(logical_shift_right(v, k), fill)
    }
}

rotate_left : U64, U64, U64 -> U64
rotate_left = |v, k, w| if k == 0 { v } else { U64.bitwise_or(shift_left(v, k, w), logical_shift_right(v, w - k)) }

byte_swap : U64, U64 -> U64
byte_swap = |v, bytes| List.fold(List.repeat(0, bytes), { out: 0, rest: v }, |acc, _| {
    { out: acc.out * 256 + acc.rest % 256, rest: acc.rest / 256 }
}).out

## Parse decimal (with optional leading '-'), 0x, 0o or 0b. Values that do
## not fit 64 bits are rejected; a negative number is its two's complement.
parse_number : Str -> Try(U64, [Invalid])
parse_number = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    first = List.get(bytes, 0) ?? 0
    second = List.get(bytes, 1) ?? 0
    if len == 0 {
        Err(Invalid)
    } else if first == 45 {
        match parse_digits(List.drop_first(bytes, 1), 10) {
            Ok(n) => Ok(wrap_sub(0, n))
            Err(e) => Err(e)
        }
    } else if first == 48 and (second == 120 or second == 88) {
        parse_digits(List.drop_first(bytes, 2), 16)
    } else if first == 48 and (second == 111 or second == 79) {
        parse_digits(List.drop_first(bytes, 2), 8)
    } else if first == 48 and (second == 98 or second == 66) {
        parse_digits(List.drop_first(bytes, 2), 2)
    } else {
        parse_digits(bytes, 10)
    }
}

parse_digits : List(U8), U64 -> Try(U64, [Invalid])
parse_digits = |bytes, base| {
    digits = List.keep_if(bytes, |b| b != 95)
    if List.is_empty(digits) {
        Err(Invalid)
    } else {
        accumulate(digits, 0, List.len(digits), base, 0)
    }
}

accumulate : List(U8), U64, U64, U64, U64 -> Try(U64, [Invalid])
accumulate = |digits, idx, len, base, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        d = digit_value(List.get(digits, idx) ?? 0)
        if d >= base {
            Err(Invalid)
        } else if acc > (max_u64 - d) / base {
            Err(Invalid)
        } else {
            accumulate(digits, idx + 1, len, base, acc * base + d)
        }
    }
}

digit_value : U8 -> U64
digit_value = |b| {
    if b >= 48 and b <= 57 {
        U8.to_u64(b - 48)
    } else if b >= 97 and b <= 102 {
        U8.to_u64(b - 87)
    } else if b >= 65 and b <= 70 {
        U8.to_u64(b - 55)
    } else {
        99
    }
}

digit_char : U64 -> Str
digit_char = |d| match Str.from_utf8([if d < 10 { 48 + d.to_u8_wrap() } else { 55 + d.to_u8_wrap() }]) {
    Ok(s) => s
    Err(_) => "?"
}

## Digits of `v` in `base`, most significant first, left-padded to `pad`.
radix : U64, U64, U64 -> Str
radix = |v, base, pad| {
    digits = radix_digits(v, base, [])
    padding = if List.len(digits) < pad { List.repeat("0", pad - List.len(digits)) } else { [] }
    Str.join_with(List.concat(padding, digits), "")
}

radix_digits : U64, U64, List(Str) -> List(Str)
radix_digits = |v, base, acc| {
    next = List.concat([digit_char(v % base)], acc)
    if v < base { next } else { radix_digits(v / base, base, next) }
}

dec_text : U64, U64, Bool -> Str
dec_text = |v, w, signed| {
    negative = signed and U64.bitwise_and(v, pow2(w - 1)) != 0
    if negative {
        magnitude = U64.bitwise_and(wrap_sub(0, v), width_mask(w))
        "-${magnitude.to_str()}"
    } else {
        v.to_str()
    }
}

hex_text : Model -> Str
hex_text = |model| "0x${radix(model.value, 16, model.width / 4)}"

oct_text : Model -> Str
oct_text = |model| "0o${radix(model.value, 8, 1)}"

## Binary grouped in nibbles, most significant first.
bin_text : Model -> Str
bin_text = |model| {
    bits = Str.to_utf8(radix(model.value, 2, model.width))
    Str.join_with(nibbles(bits, []), " ")
}

nibbles : List(U8), List(Str) -> List(Str)
nibbles = |bits, acc| {
    if List.is_empty(bits) {
        acc
    } else {
        nibbles(List.drop_first(bits, 4), List.append(acc, Str.from_utf8_lossy(List.take_first(bits, 4))))
    }
}

## Rest of the line after the command word.
rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = first_space(bytes, 0, len)
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

first_space : List(U8), U64, U64 -> U64
first_space = |bytes, idx, len| {
    if idx >= len {
        idx
    } else if (List.get(bytes, idx) ?? 0) == 32 {
        idx
    } else {
        first_space(bytes, idx + 1, len)
    }
}

mode_text : Model -> Str
mode_text = |model| if model.signed { "signed" } else { "unsigned" }

with_game : Model, Str, Str -> Model
with_game = |model, game, msg| { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, game, last_msg: msg }

## ---- challenge mode (lane TR) -------------------------------------------
## `game` encodes "round:score:lives:state" (state 0 playing, 1 won,
## 2 lost; empty = calculator only). Use the calculator freely, then
## `check` submits the current display for judging: a wrong check costs
## a life, `hint` costs 25 points, `next` escalates after a win.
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

make_game : U64, U64, U64, U64 -> Str
make_game = |round, score, lives, state| "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}"

challenge_line : Model -> Str
challenge_line = |model| if model.game == "" {
    "GOAL: press [Challenge] for a scored target round. [Challenge] [Check] [Hint] [Next] [Help]"
} else if game_state(model) == 1 {
    "GOAL round ${game_round(model).to_str()} WON score ${game_score(model).to_str()} - [Next] for a harder round. [Challenge] [Check] [Hint] [Next] [Help]"
} else if game_state(model) == 2 {
    "GOAL round ${game_round(model).to_str()} LOST score ${game_score(model).to_str()} - [Next] to retry. [Challenge] [Check] [Hint] [Next] [Help]"
} else {
    "GOAL round ${game_round(model).to_str()}: ${challenge_prompt(game_round(model))} Score ${game_score(model).to_str()} lives ${game_lives(model).to_str()}${if game_lives(model) == 1 { " DANGER last life" } else { "" }} [Challenge] [Check] [Hint] [Next] [Help]"
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, cmd| match cmd {
    "challenge" => with_game(model, make_game(1, 0, 3, 0), "CHALLENGE round 1: ${challenge_prompt(1)} Then check.")
    "next" => if model.game == "" or game_state(model) == 2 {
        round = if model.game == "" { 1 } else { game_round(model) }
        with_game(model, make_game(round, game_score(model), 3, 0), "CHALLENGE round ${round.to_str()}: ${challenge_prompt(round)} Then check.")
    } else if game_state(model) == 1 {
        round = game_round(model) + 1
        with_game(model, make_game(round, game_score(model), 3, 0), "CHALLENGE round ${round.to_str()}: ${challenge_prompt(round)} Then check.")
    } else {
        with_game(model, model.game, "CHALLENGE still open: ${challenge_prompt(game_round(model))} Use check to submit.")
    }
    "hint" => if model.game != "" and game_state(model) == 0 {
        score = if game_score(model) >= 25 { game_score(model) - 25 } else { 0 }
        with_game(model, make_game(game_round(model), score, game_lives(model), 0), "HINT (-25): ${challenge_hint(game_round(model))}")
    } else {
        with_game(model, model.game, "HINT: start with challenge first.")
    }
    _ => if model.game == "" or game_state(model) != 0 {
        with_game(model, model.game, "CHECK: no open challenge - start with challenge or next.")
    } else if challenge_met(model) {
        score = game_score(model) + 100 + 25 * game_lives(model)
        with_game(model, make_game(game_round(model), score, game_lives(model), 1), "CHALLENGE WON round ${game_round(model).to_str()} score ${score.to_str()} - next for a harder round.")
    } else if game_lives(model) <= 1 {
        with_game(model, make_game(game_round(model), game_score(model), 0, 2), "CHALLENGE LOST round ${game_round(model).to_str()} score ${game_score(model).to_str()} - next to retry.")
    } else {
        lives = game_lives(model) - 1
        with_game(model, make_game(game_round(model), game_score(model), lives, 0), "CHECK wrong - ${lives.to_str()} lives left. ${challenge_prompt(game_round(model))}")
    }
}

challenge_prompt : U64 -> Str
challenge_prompt = |round| match (round - 1) % 5 {
    0 => "at width 8 reach HEX 0xA5, finishing with flip, xor or or (not set)."
    1 => "at width 8 signed reach DEC -128, finishing with shl, rol or flip."
    2 => "at width 16 reach HEX 0xBEEF, finishing with xor, or, flip or swap."
    3 => "at width 8 reach 44 by wrapping addition (finish with add)."
    _ => "at width 32 reach HEX 0x12345678 finishing with swap."
}

challenge_hint : U64 -> Str
challenge_hint = |round| match (round - 1) % 5 {
    0 => "width 8, set 0xA4, flip 0."
    1 => "width 8, signed, set 1, shl 7."
    2 => "width 16, set 0xBE00, or 0xEF."
    3 => "width 8, set 200, add 100 wraps to 44."
    _ => "width 32, set 0x78563412, swap."
}

finished_with : Model, List(Str) -> Bool
finished_with = |model, labels| List.any(labels, |label| Str.starts_with(model.last_msg, label))

challenge_met : Model -> Bool
challenge_met = |model| match (game_round(model) - 1) % 5 {
    0 => model.width == 8 and model.value == 165 and finished_with(model, ["FLIP", "XOR", "OR"])
    1 => model.width == 8 and model.signed and model.value == 128 and finished_with(model, ["SHL", "ROL", "FLIP"])
    2 => model.width == 16 and model.value == 48879 and finished_with(model, ["XOR", "OR", "FLIP", "SWAP"])
    3 => model.width == 8 and model.value == 44 and finished_with(model, ["ADD"])
    _ => model.width == 32 and model.value == 305419896 and finished_with(model, ["SWAP"])
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    root = Ui.document([
        Ui.page("Programmer calculator", [
            Ui.heading(1, "Programmer calculator"),
            Ui.text("Width: ${model.width.to_str()} bits, ${mode_text(model)}"),
            Ui.list("unordered", [
                Ui.item_text("DEC ${dec_text(model.value, model.width, model.signed)}"),
                Ui.item_text("HEX ${hex_text(model)}"),
                Ui.item_text("OCT ${oct_text(model)}"),
                Ui.item_text("BIN ${bin_text(model)}"),
            ]),
            Ui.text(challenge_line(model)),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Programmer calculator", root, [
            Ui.action("set", "set 0xFF", "Load a value"),
            Ui.action("flip", "flip 0", "Toggle a bit"),
            Ui.action("not", "not", "Invert all bits"),
            Ui.action("shl", "shl 1", "Shift left"),
            Ui.action("shr", "shr 1", "Shift right"),
            Ui.action("width", "width 32", "Change width"),
            Ui.action("signed", "signed", "Read as signed"),
            Ui.action("unsigned", "unsigned", "Read as unsigned"),
            Ui.action("clear", "clear", "Clear value"),
            Ui.action("reset", "reset", "Reset calculator"),
            Ui.action("challenge", "challenge", "Start a scored challenge"),
            Ui.action("check", "check", "Submit register for judging"),
            Ui.action("hint", "hint", "Hint for 25 points"),
            Ui.action("next", "next", "Next challenge round"),
            Ui.action("help", "help", "Help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines([
    "PROG width=${model.width.to_str()} ${mode_text(model)}",
    "DEC ${dec_text(model.value, model.width, model.signed)}",
    "HEX ${hex_text(model)}",
    "OCT ${oct_text(model)}",
    "BIN ${bin_text(model)}",
    challenge_line(model),
    model.last_msg,
])

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("calc-prog") },
        { key: "width", value: RocJson.Number(model.width.to_str()) },
        { key: "signed", value: RocJson.Bool(model.signed) },
        { key: "dec", value: RocJson.String(dec_text(model.value, model.width, model.signed)) },
        { key: "hex", value: RocJson.String(hex_text(model)) },
        { key: "challenge_round", value: RocJson.Number(game_round(model).to_str()) },
        { key: "challenge_score", value: RocJson.Number(game_score(model).to_str()) },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## The register is stored as a decimal string, since 64-bit values do not
## survive a JSON number in every client.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "value", value: RocJson.String(model.value.to_str()) },
        { key: "width", value: RocJson.Number(model.width.to_str()) },
        { key: "signed", value: RocJson.Bool(model.signed) },
        { key: "game", value: RocJson.String(model.game) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        raw_width = RocJson.get_number_u64_or(doc, "width", 0)
        width = if raw_width == 8 or raw_width == 16 or raw_width == 32 { raw_width } else { 64 }
        value_text = match RocJson.get(doc, "value") {
            Ok(v) => match RocJson.as_string(v) {
                Ok(s) => s
                Err(_) => "0"
            }
            Err(_) => "0"
        }
        signed = match RocJson.get(doc, "signed") {
            Ok(v) => match RocJson.as_bool(v) {
                Ok(b) => b
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        {
            value: U64.bitwise_and(U64.from_str(value_text) ?? 0, width_mask(width)),
            width,
            signed,
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            game: str_field(doc, "game"), last_msg: "RESTORED",
        }
    }
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Line.format_line(s)
        Err(_) => ""
    }
    Err(_) => ""
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
}

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

expect run(["set 0xDEAD"]).value == 57005
expect run(["set 0xDEAD", "shl 4"]).value == 912080
expect run(["set 0b1010", "and 0b0110"]).value == 2
expect run(["set 0b1010", "or 0b0101"]).value == 15
expect run(["set 0xFF", "xor 0x0F"]).value == 240
expect run(["width 8", "set 0", "not"]).value == 255
expect run(["width 8", "set 200", "add 100"]).value == 44
expect run(["width 8", "set 3", "sub 5"]).value == 254
expect run(["width 16", "set 300", "mul 300"]).value == 24464
expect run(["set 0xFFFFFFFFFFFFFFFF", "add 2"]).value == 1
expect run(["set 0x100000000", "mul 0x100000000"]).value == 0
expect run(["set 0xFFFFFFFF", "mul 0xFFFFFFFF"]).value == 18446744065119617025
expect run(["width 8", "set -1"]).value == 255
expect run(["width 8", "signed", "set -1"]).last_msg == "SET -1"
expect run(["width 8", "signed", "set 0x80"]).last_msg == "SET -128"
expect run(["width 8", "signed", "set 0x80", "shr 2"]).value == 224
expect run(["width 8", "set 0x80", "shr 2"]).value == 32
expect run(["width 8", "set 0x81", "rol 1"]).value == 3
expect run(["width 8", "set 0x81", "ror 1"]).value == 192
expect run(["width 64", "set 1", "ror 1"]).value == 9223372036854775808
expect run(["width 16", "set 0x1234", "swap"]).value == 13330
expect run(["width 32", "set 0x12345678", "swap"]).value == 2018915346
expect run(["width 8", "flip 7"]).value == 128
expect run(["width 8", "flip 8"]).last_msg == "ERROR bit out of range"
expect run(["set 0x1FF", "width 8"]).value == 255
expect run(["set 0xZZ"]).last_msg == "ERROR expected a number"
expect run(["set 18446744073709551616"]).last_msg == "ERROR expected a number"
expect run(["width 12"]).last_msg == "ERROR width must be 8, 16, 32 or 64"
expect run(["width 8", "set 0x5A"]).value == 90
expect hex_text(run(["width 16", "set 0xBEEF"])) == "0xBEEF"
expect bin_text(run(["width 8", "set 0xA5"])) == "1010 0101"
expect oct_text(run(["set 8"])) == "0o10"
expect {
    m = run(["width 32", "signed", "set -42", "flip 3"])
    r = restore(snapshot(m))
    r.value == m.value and r.width == 32 and r.signed and r.steps == m.steps
}
expect restore("{{bad").width == 64
expect Str.contains(view(run(["set 255"])), "HEX 0x00000000000000FF")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect !Line.has_escape(stdio_view(run(["set \u(001b)[31m5"])))

# Interactive help/usage enumerate real commands, reset returns init(0), invalid command reports error.
expect {
    m = run(["width 8", "signed", "set 0x7F"])
    helped = update(m, 1, "help")
    used = update(m, 1, "usage")
    bad = update(m, 1, "bogus")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "set <n>")
    and Str.contains(helped.last_msg, "reset")
    and Str.contains(helped.last_msg, "clear")
    and used.last_msg == helped.last_msg
    and helped.value == m.value
    and helped.width == 8
    and helped.signed
    and update(m, 1, "reset") == init(0)
    and Str.starts_with(bad.last_msg, "ERROR")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# Challenge mode (lane TR): scored target rounds over the register.
expect run(["challenge", "width 8", "set 0xA4", "flip 0", "check"]).last_msg == "CHALLENGE WON round 1 score 175 - next for a harder round."
expect run(["challenge", "width 8", "set 0xA5", "check"]).game == "1:0:2:0"
expect {
    m = run(["challenge", "check", "check", "check"])
    game_state(m) == 2 and Str.contains(m.last_msg, "CHALLENGE LOST")
}
expect {
    m = run(["challenge", "width 8", "set 0xA4", "flip 0", "check", "next", "signed", "set 1", "shl 7", "check"])
    game_round(m) == 2 and game_state(m) == 1 and game_score(m) == 350
}
expect {
    m = run(["challenge", "width 8", "set 0xA4", "flip 0", "check"])
    r = restore(snapshot(m))
    r.game == m.game and r.value == m.value
}
expect Str.contains(view(init(0)), "[Challenge] [Check] [Hint] [Next]")
expect Str.contains(records(run(["challenge"])), "\"challenge_round\":1")
