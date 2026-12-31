import lib.Ui
import lib.Line
import lib.RocJson
import primitives.OptionalCap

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
##
## Challenge mode is a seeded 5-round campaign over the register (then
## endless rounds): `challenge` starts, `check` submits, `hint` trades
## award points for a tiered clue, `next` escalates/retries, `reset`
## restarts the campaign keeping width/signed/seed. Commands are
## case-insensitive (Line.parse_line folds case), bracketed button
## labels (`[check]`) and aliases (`submit`, `clue`, `again`, ...) drive
## exactly the same verbs as the declared `Buttons:` row, the text box
## and the terminal.

Model : {
    value : U64,
    width : U64,
    signed : Bool,
    steps : U64,
    seed : U64,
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
init = |seed| { value: 0, width: 64, signed: Bool.False, steps: 0, seed, game: "", last_msg: "READY calc-prog - challenge starts a seeded 5-round campaign (grade S at 800+)" }

help_text : Str
help_text = "COMMANDS: set <n> | and <n> | or <n> | xor <n> | not | add <n> | sub <n> | mul <n> | neg | shl <k> | shr <k> | rol <k> | ror <k> | flip <bit> | swap | width <8|16|32|64> | signed | unsigned | clear | challenge | check | hint | next | reset | help. GOAL: win the seeded 5-round campaign (then endless; fewer lives from round 6), grade S at 800+. check submits (wrong = -1 life), hint costs 25 award points (max 3/round; unpaid hint debt survives reset/retry, never refunded), next escalates after a win and retries after a loss for -50, reset restarts the campaign keeping width/signed/seed. Case, [brackets] and aliases (submit/clue/continue/again/load/toggle/byteswap/clr/?) are the same commands."

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    name = canonical_command(cmd.command)
    arg = Str.trim(rest_after_command(line))
    w = model.width
    no_arg = List.any(["not", "neg", "swap", "clear", "signed", "unsigned", "challenge", "check", "hint", "next", "reset", "help"], |c| c == name)
    if name == "" {
        fail(model, "ERROR empty command - type help")
    } else if no_arg and arg != "" {
        fail(model, "ERROR ${name} takes no argument (got${echo_arg(arg)})")
    } else {
        match name {
            "reset" => reset_model(model)
            "challenge" => challenge_cmd(model, "challenge")
            "check" => challenge_cmd(model, "check")
            "hint" => challenge_cmd(model, "hint")
            "next" => challenge_cmd(model, "next")
            "help" => fail(model, help_text)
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
                Ok(bit) => if bit < w { set_value(model, U64.bitwise_xor(model.value, pow2(bit)), "FLIP ${bit.to_str()}") } else { fail(model, "ERROR bit ${bit.to_str()} out of range for width ${w.to_str()} (0..${(w - 1).to_str()})") }
                Err(_) => if arg == "" { fail(model, "ERROR flip needs a bit index: flip <bit>") } else { fail(model, "ERROR expected a bit index, got${echo_arg(arg)}") }
            }
            "swap" => set_value(model, byte_swap(model.value, w / 8), "SWAP")
            "width" => match U64.from_str(arg) {
                Ok(nw) => if nw == 8 or nw == 16 or nw == 32 or nw == 64 {
                    { value: U64.bitwise_and(model.value, width_mask(nw)), width: nw, signed: model.signed, steps: model.steps + 1, seed: model.seed, game: bump_width(model), last_msg: "WIDTH ${nw.to_str()}" }
                } else {
                    fail(model, "ERROR width must be 8, 16, 32 or 64, got${echo_arg(arg)}")
                }
                Err(_) => if arg == "" { fail(model, "ERROR width needs a value: width <8|16|32|64>") } else { fail(model, "ERROR width must be 8, 16, 32 or 64, got${echo_arg(arg)}") }
            }
            "signed" => { value: model.value, width: w, signed: Bool.True, steps: model.steps + 1, seed: model.seed, game: bump_ops(model), last_msg: "SIGNED" }
            "unsigned" => { value: model.value, width: w, signed: Bool.False, steps: model.steps + 1, seed: model.seed, game: bump_ops(model), last_msg: "UNSIGNED" }
            _ => fail(model, "ERROR unknown command${echo_arg(name)} - type help")
        }
    }
}

## Bracketed button labels and aliases canonicalise to the one verb the
## Buttons row, text box and terminal all share (case is already folded
## by Line.parse_line).
canonical_command : Str -> Str
canonical_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    inner = if len >= 2 and (List.get(bytes, 0) ?? 0) == 91 and (List.get(bytes, len - 1) ?? 0) == 93 {
        Str.from_utf8_lossy(List.sublist(bytes, { start: 1, len: len - 2 }))
    } else {
        raw
    }
    if List.any(["start", "play"], |a| a == inner) {
        "challenge"
    } else if List.any(["submit", "enter", "verify"], |a| a == inner) {
        "check"
    } else if inner == "clue" {
        "hint"
    } else if inner == "continue" {
        "next"
    } else if List.any(["restart", "again"], |a| a == inner) {
        "reset"
    } else if List.any(["usage", "?", "h"], |a| a == inner) {
        "help"
    } else if inner == "clr" {
        "clear"
    } else if inner == "load" {
        "set"
    } else if inner == "toggle" {
        "flip"
    } else if List.any(["byteswap", "byte-swap"], |a| a == inner) {
        "swap"
    } else if inner == "w" {
        "width"
    } else if inner == "sign" {
        "signed"
    } else if inner == "unsign" {
        "unsigned"
    } else if inner == "invert" {
        "not"
    } else if inner == "negate" {
        "neg"
    } else {
        inner
    }
}

## Short echo of offending input for error messages (never unbounded).
echo_arg : Str -> Str
echo_arg = |text| if text != "" and List.len(Str.to_utf8(text)) <= 24 { " '${text}'" } else { "" }

## Reset restarts the campaign (or just clears the register when no
## campaign is running) and keeps the player's width/signed/seed setup
## instead of wiping it back to factory defaults.
reset_model : Model -> Model
reset_model = |model| if model.game == "" {
    { value: 0, width: model.width, signed: model.signed, steps: model.steps + 1, seed: model.seed, game: "", last_msg: "RESET register cleared; width/signed/seed kept - challenge starts the campaign" }
} else {
    debt = unpaid_debt(model)
    debt_note = if debt > 0 { " Hint debt ${debt.to_str()} tier(s) carried: hints already seen are never refunded by reset." } else { "" }
    { value: 0, width: model.width, signed: model.signed, steps: model.steps + 1, seed: model.seed, game: make_game(1, 0, 3, 0, 0, 0, 0, 0, debt), last_msg: "RESET campaign restarted at round 1, score 0; width/signed/seed kept.${debt_note} ${challenge_prompt(model.seed, 1)} Then check." }
}

set_value : Model, U64, Str -> Model
set_value = |model, raw, label| {
    value = U64.bitwise_and(raw, width_mask(model.width))
    playing = model.game != "" and game_state(model) == 0
    direct = label == "SET" or label == "CLEARED"
    taint = if playing and direct {
        if U64.bitwise_and(value, width_mask(target_width(game_round(model)))) == target_value(model.seed, game_round(model)) { 1 } else { 0 }
    } else {
        game_taint(model)
    }
    game = if playing {
        code = if value == model.value { 0 } else { finisher_code(label) }
        make_game(game_round(model), game_score(model), game_lives(model), 0, game_hints(model), game_ops(model) + 1, code, taint, game_debt(model))
    } else {
        model.game
    }
    note = if playing and taint == 1 and direct {
        " (direct set of the target does not count: set a non-target start, then finish properly)"
    } else if playing and value == model.value and !direct {
        " (no change: not a finishing move)"
    } else {
        ""
    }
    { value, width: model.width, signed: model.signed, steps: model.steps + 1, seed: model.seed, game, last_msg: "${label} ${dec_text(value, model.width, model.signed)}${note}" }
}

## Signedness is setup, not a finishing move: toggling it counts as a
## move in an open round but preserves the recorded finisher (help and
## errors likewise never erase a legitimately finished register).
bump_ops : Model -> Str
bump_ops = |model| if model.game != "" and game_state(model) == 0 {
    make_game(game_round(model), game_score(model), game_lives(model), 0, game_hints(model), game_ops(model) + 1, game_finisher(model), game_taint(model), game_debt(model))
} else {
    model.game
}

## A width change is not a finishing move and must not smuggle one in:
## constructing the target bits at the wrong width and then resizing
## (or truncating) onto the target clears the recorded finisher, so
## the finish has to be redone at the target width.
bump_width : Model -> Str
bump_width = |model| if model.game != "" and game_state(model) == 0 {
    make_game(game_round(model), game_score(model), game_lives(model), 0, game_hints(model), game_ops(model) + 1, 0, game_taint(model), game_debt(model))
} else {
    model.game
}

## Refusals, errors and help change nothing and do not count as steps.
fail : Model, Str -> Model
fail = |model, msg| { value: model.value, width: model.width, signed: model.signed, steps: model.steps, seed: model.seed, game: model.game, last_msg: msg }

with_number : Model, Str, (U64 -> Model) -> Model
with_number = |model, text, apply| match parse_number(text) {
    Ok(n) => apply(n)
    Err(_) => if text == "" { fail(model, "ERROR missing number (try 42, 0x2A, 0o52, 0b101010 or -1)") } else { fail(model, "ERROR expected a number, got${echo_arg(text)} (try 42, 0x2A, 0o52, 0b101010 or -1)") }
}

with_count : Model, Str, (U64 -> Model) -> Model
with_count = |model, text, apply| match U64.from_str(text) {
    Ok(k) => if k <= 64 { apply(k) } else { fail(model, "ERROR shift count must be 0 to 64, got${echo_arg(text)}") }
    Err(_) => if text == "" { fail(model, "ERROR missing shift count: shl <k>") } else { fail(model, "ERROR expected a shift count, got${echo_arg(text)}") }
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
with_game = |model, game, msg| { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, seed: model.seed, game, last_msg: msg }

## ---- challenge mode ------------------------------------------------------
## A seeded 5-round campaign (rounds 6+ are endless with fewer lives).
## `game` encodes "round:score:lives:state:hints:ops:finisher:taint"
## (state 0 playing, 1 won, 2 lost, 3 campaign complete; empty =
## calculator only). Legacy 4-field "round:score:lives:state" snapshots
## still restore (hints/ops/finisher/taint default to 0). Use the
## calculator freely, then `check` submits the register: a wrong check
## costs a life and says what mismatched, `hint` costs 25 award points
## (never free, max 3 per round; unpaid tiers become hint debt that
## survives reset/retry), winning banks 100 + 25 per remaining
## life minus hint costs (floor 25), `next` escalates after a win and
## retries after a loss for -50. A direct `set`/`clear` onto the target
## is tainted and a no-change move is not a finishing move, so the
## required finishing operation must really construct the target.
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

game_ops : Model -> U64
game_ops = |model| game_num(model.game, 5)

game_finisher : Model -> U64
game_finisher = |model| game_num(model.game, 6)

game_taint : Model -> U64
game_taint = |model| game_num(model.game, 7)

## Unpaid hint tiers carried across reset/retry (field 8, omitted when
## 0 so debt-free snapshots stay byte-identical to the 8-field form).
game_debt : Model -> U64
game_debt = |model| game_num(model.game, 8)

make_game : U64, U64, U64, U64, U64, U64, U64, U64, U64 -> Str
make_game = |round, score, lives, state, hints, ops, finisher, taint, debt| {
    base = "${round.to_str()}:${score.to_str()}:${lives.to_str()}:${state.to_str()}:${hints.to_str()}:${ops.to_str()}:${finisher.to_str()}:${taint.to_str()}"
    if debt == 0 { base } else { "${base}:${debt.to_str()}" }
}

## Hint tiers seen but not yet paid for: an open or lost round owes
## its hints plus any carried debt; a won round already paid (any
## floor leftover is stored as its debt). Reset/retry therefore can
## never refund a hint, even at score 0.
unpaid_debt : Model -> U64
unpaid_debt = |model| {
    owed = if game_state(model) == 0 or game_state(model) == 2 { game_debt(model) + game_hints(model) } else { game_debt(model) }
    if owed > 99 { 99 } else { owed }
}

## Validate a restored game string; anything implausible (round 0,
## forged score/lives, unknown state, garbage fields) discards the
## challenge instead of trusting it. Score is capped at the maximum
## bankable before that round (175/won round), lives at the round's
## allowance, campaign-complete only on round 5, no finisher/taint
## without moves, hint debt at most 99 tiers. Client-held
## snapshots cannot be authenticated, so this bounds forgery to
## states a player could plausibly have reached.
sanitize_game : Str -> Str
sanitize_game = |text| {
    parts = Str.split_on(text, ":")
    len = List.len(parts)
    if text == "" {
        ""
    } else if len != 4 and len != 8 and len != 9 {
        ""
    } else {
        num = |idx| U64.from_str(List.get(parts, idx) ?? "") ?? 999999999
        round = num(0)
        score = num(1)
        lives = num(2)
        state = num(3)
        hints = if len >= 8 { num(4) } else { 0 }
        ops = if len >= 8 { num(5) } else { 0 }
        finisher = if len >= 8 { num(6) } else { 0 }
        taint = if len >= 8 { num(7) } else { 0 }
        debt = if len == 9 { num(8) } else { 0 }
        bounded_round = if round <= 10000 { round } else { 0 }
        max_lives = if len >= 8 { lives_for_round(bounded_round) } else { 3 }
        lives_ok = if state == 2 { lives == 0 } else { lives >= 1 and lives <= max_lives }
        score_cap = if (state == 0 or state == 2) and bounded_round >= 1 { 175 * (bounded_round - 1) } else { 175 * bounded_round }
        state_ok = state <= 3 and (state != 3 or round == 5)
        moves_ok = (finisher == 0 or ops >= 1) and (taint == 0 or ops >= 1)
        valid = round >= 1 and round <= 10000 and score <= score_cap and state_ok and lives_ok and hints <= 3 and ops <= 100000 and finisher <= 8 and taint <= 1 and debt <= 99 and moves_ok
        if valid { make_game(round, score, lives, state, hints, ops, finisher, taint, debt) } else { "" }
    }
}

kind_of : U64 -> U64
kind_of = |round| (round - 1) % 5

lives_for_round : U64 -> U64
lives_for_round = |round| if round <= 5 { 3 } else if round <= 10 { 2 } else { 1 }

award_for : U64, U64, U64 -> U64
award_for = |lives, hints, debt| {
    gross = 100 + 25 * lives
    cost = 25 * (hints + debt)
    if gross > cost + 25 { gross - cost } else { 25 }
}

## Hint tiers the award floor could not collect; they stay owed and
## are deducted from later rounds instead of being forgiven.
leftover_debt : U64, U64, U64 -> U64
leftover_debt = |lives, hints, debt| {
    capacity = 3 + lives
    owed = hints + debt
    if owed > capacity { owed - capacity } else { 0 }
}

grade_for : U64 -> Str
grade_for = |score| if score >= 800 {
    "S"
} else if score >= 700 {
    "A"
} else if score >= 550 {
    "B"
} else if score >= 400 {
    "C"
} else if score >= 200 {
    "D"
} else {
    "F"
}

target_width : U64 -> U64
target_width = |round| match kind_of(round) {
    2 => 16
    4 => 32
    _ => 8
}

target_signed : U64 -> Bool
target_signed = |round| kind_of(round) == 1

## Seeded targets: seed 0 keeps the original fixed targets for rounds
## 1-5 only; any other seed shifts every round's target, and endless
## rounds rotate even on seed 0, so the answers are not the same
## published constants on every seat or every cycle.
target_value : U64, U64 -> U64
target_value = |seed, round| {
    legacy = seed == 0 and round <= 5
    mix = wrap_mul(wrap_add(seed, round * 131), 2654435761)
    match kind_of(round) {
        0 => {
            d = if legacy { 0 } else { 1 + mix % 200 }
            t = (165 + d) % 256
            if t == 0 { 1 } else { t }
        }
        1 => 128 + (if legacy { 0 } else { mix % 96 })
        2 => {
            d = if legacy { 0 } else { 1 + mix % 8192 }
            t = (48879 + d) % 65536
            if t % 256 == 0 { (t + 1) % 65536 } else { t }
        }
        3 => {
            d = if legacy { 0 } else { 1 + mix % 180 }
            t = (44 + d) % 256
            if t == 0 { 1 } else { t }
        }
        _ => 305419896 + (if legacy { 0 } else { 1 + mix % 65535 })
    }
}

hex_of : U64, U64 -> Str
hex_of = |value, width| "0x${radix(value, 16, width / 4)}"

finisher_code : Str -> U64
finisher_code = |label| if Str.starts_with(label, "FLIP") {
    1
} else if label == "XOR" {
    2
} else if label == "OR" {
    3
} else if label == "SHL" {
    4
} else if label == "ROL" {
    5
} else if label == "SWAP" {
    6
} else if label == "ADD" {
    7
} else {
    8
}

finisher_name : U64 -> Str
finisher_name = |code| match code {
    1 => "flip"
    2 => "xor"
    3 => "or"
    4 => "shl"
    5 => "rol"
    6 => "swap"
    7 => "add"
    8 => "another operation"
    _ => "no finishing move"
}

allowed_finisher : U64, U64 -> Bool
allowed_finisher = |round, code| match kind_of(round) {
    0 => code == 1 or code == 2 or code == 3
    1 => code == 4 or code == 5 or code == 1
    2 => code == 2 or code == 3 or code == 1 or code == 6
    3 => code == 7
    _ => code == 6
}

required_finishers : U64 -> Str
required_finishers = |round| match kind_of(round) {
    0 => "flip, xor or or"
    1 => "shl, rol or flip"
    2 => "xor, or, flip or swap"
    3 => "add"
    _ => "swap"
}

challenge_prompt : U64, U64 -> Str
challenge_prompt = |seed, round| {
    target = target_value(seed, round)
    tail = "finishing with ${required_finishers(round)} (a direct set, or a no-change move, does not count)"
    match kind_of(round) {
        0 => "at width 8 reach HEX ${hex_of(target, 8)}, ${tail}."
        1 => "at width 8 signed reach DEC ${dec_text(target, 8, Bool.True)} (HEX ${hex_of(target, 8)}), ${tail}."
        2 => "at width 16 reach HEX ${hex_of(target, 16)}, ${tail}."
        3 => "at width 8 reach DEC ${target.to_str()} (HEX ${hex_of(target, 8)}) by wrapping addition, ${tail}."
        _ => "at width 32 reach HEX ${hex_of(target, 32)}, ${tail}."
    }
}

## Tiered hints: method, then a starting value, then the exact finish.
## Each tier costs 25 award points, so no hint is ever free.
challenge_hint : U64, U64, U64 -> Str
challenge_hint = |seed, round, tier| {
    target = target_value(seed, round)
    kind = kind_of(round)
    if tier == 0 {
        match kind {
            0 => "get one bit away from the target, then flip that bit."
            1 => "build the low bits first, then set the sign bit last."
            2 => "load the high byte first, then fill in the low byte."
            3 => "overshoot past 255 so the sum wraps onto the target."
            _ => "load the target byte-reversed, then swap."
        }
    } else if tier == 1 {
        match kind {
            0 => "width 8, set ${hex_of(U64.bitwise_xor(target, 1), 8)}."
            1 => "width 8, signed, set ${hex_of(U64.bitwise_xor(target, 128), 8)}."
            2 => "width 16, set ${hex_of(target - target % 256, 16)}."
            3 => "width 8, set ${if target == 200 { "100" } else { "200" }}."
            _ => "width 32, set ${hex_of(byte_swap(target, 4), 32)}."
        }
    } else {
        match kind {
            0 => "flip 0."
            1 => "flip 7."
            2 => "or ${hex_of(target % 256, 8)}."
            3 => "add ${((target + 256 - (if target == 200 { 100 } else { 200 })) % 256).to_str()}."
            _ => "swap."
        }
    }
}

challenge_line : Model -> Str
challenge_line = |model| if model.game == "" {
    "GOAL: win the seeded 5-round campaign (grade S at 800+, then endless rounds with fewer lives) - challenge to start."
} else if game_state(model) == 3 {
    "GOAL CAMPAIGN COMPLETE score ${game_score(model).to_str()} grade ${grade_for(game_score(model))} - next for endless round 6 (2 lives), reset to replay."
} else if game_state(model) == 1 {
    "GOAL round ${game_round(model).to_str()} WON score ${game_score(model).to_str()} grade ${grade_for(game_score(model))} - next for a harder round, reset to restart the campaign."
} else if game_state(model) == 2 {
    "GOAL round ${game_round(model).to_str()} LOST score ${game_score(model).to_str()} grade ${grade_for(game_score(model))} - next retries this round for -50, reset restarts the campaign."
} else {
    scope = if game_round(model) <= 5 { "round ${game_round(model).to_str()}/5" } else { "endless round ${game_round(model).to_str()}" }
    debt_note = if game_debt(model) > 0 { " hint-debt ${game_debt(model).to_str()} tier(s)" } else { "" }
    danger = if game_lives(model) == 1 { " DANGER: last life, a wrong check loses the round." } else { "" }
    "GOAL ${scope}: ${challenge_prompt(model.seed, game_round(model))} Score ${game_score(model).to_str()} grade ${grade_for(game_score(model))} lives ${game_lives(model).to_str()} award ${award_for(game_lives(model), game_hints(model), game_debt(model)).to_str()} hints ${game_hints(model).to_str()}/3${debt_note} moves ${game_ops(model).to_str()}.${danger}"
}

## Declared verbatim for the default-controls deck: only commands that
## do something right now are listed (no dead [next]/[hint]/[check]).
buttons_line : Model -> Str
buttons_line = |model| if model.game == "" {
    "Buttons: [challenge] [help] [reset]"
} else if game_state(model) == 0 {
    if game_hints(model) >= 3 { "Buttons: [check] [help] [reset]" } else { "Buttons: [check] [hint] [help] [reset]" }
} else {
    "Buttons: [next] [help] [reset]"
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, cmd| match cmd {
    "challenge" => if model.game == "" {
        with_game(model, make_game(1, 0, 3, 0, 0, 0, 0, 0, 0), "CHALLENGE round 1/5: ${challenge_prompt(model.seed, 1)} Then check.")
    } else {
        fail(model, "CHALLENGE already in progress (score ${game_score(model).to_str()} kept): ${if game_state(model) == 0 { "check to submit" } else { "next to continue" }}, reset to restart the campaign (hint debt is kept).")
    }
    "next" => if model.game == "" {
        fail(model, "NEXT refused: no campaign yet - challenge to start round 1.")
    } else if game_state(model) == 0 {
        fail(model, "NEXT refused: round ${game_round(model).to_str()} is still open - ${challenge_prompt(model.seed, game_round(model))} Use check to submit.")
    } else if game_state(model) == 2 {
        round = game_round(model)
        score = if game_score(model) >= 50 { game_score(model) - 50 } else { 0 }
        debt = unpaid_debt(model)
        debt_note = if debt > 0 { ", hint debt ${debt.to_str()} tier(s) carried" } else { "" }
        with_game(model, make_game(round, score, lives_for_round(round), 0, 0, 0, 0, 0, debt), "CHALLENGE retry round ${round.to_str()} (-50, score ${score.to_str()}, ${lives_for_round(round).to_str()} lives${debt_note}): ${challenge_prompt(model.seed, round)} Then check.")
    } else {
        round = game_round(model) + 1
        scope = if round <= 5 { "round ${round.to_str()}/5" } else { "endless round ${round.to_str()}" }
        with_game(model, make_game(round, game_score(model), lives_for_round(round), 0, 0, 0, 0, 0, game_debt(model)), "CHALLENGE ${scope} (${lives_for_round(round).to_str()} lives): ${challenge_prompt(model.seed, round)} Then check.")
    }
    "hint" => if model.game != "" and game_state(model) == 0 and game_hints(model) < 3 {
        hints = game_hints(model) + 1
        game = make_game(game_round(model), game_score(model), game_lives(model), 0, hints, game_ops(model), game_finisher(model), game_taint(model), game_debt(model))
        with_game(model, game, "HINT ${hints.to_str()}/3 (-25 award, award now ${award_for(game_lives(model), hints, game_debt(model)).to_str()}): ${challenge_hint(model.seed, game_round(model), game_hints(model))}")
    } else if model.game != "" and game_state(model) == 0 {
        fail(model, "HINT refused: all 3 hints for this round are used (award ${award_for(game_lives(model), game_hints(model), game_debt(model)).to_str()}).")
    } else {
        fail(model, "HINT refused: no open challenge - challenge to start, next after a win/loss.")
    }
    _ => if model.game == "" or game_state(model) != 0 {
        fail(model, "CHECK refused: no open challenge - challenge to start, next after a win/loss.")
    } else if challenge_met(model) {
        award = award_for(game_lives(model), game_hints(model), game_debt(model))
        score = game_score(model) + award
        state = if game_round(model) == 5 { 3 } else { 1 }
        game = make_game(game_round(model), score, game_lives(model), state, game_hints(model), game_ops(model), game_finisher(model), game_taint(model), leftover_debt(game_lives(model), game_hints(model), game_debt(model)))
        if state == 3 {
            with_game(model, game, "CAMPAIGN COMPLETE round 5 won (+${award.to_str()}) score ${score.to_str()} grade ${grade_for(score)} - next for endless round 6 (2 lives), reset to replay.")
        } else {
            with_game(model, game, "CHALLENGE WON round ${game_round(model).to_str()} (+${award.to_str()}) score ${score.to_str()} grade ${grade_for(score)} - next for a harder round.")
        }
    } else if game_lives(model) <= 1 {
        game = make_game(game_round(model), game_score(model), 0, 2, game_hints(model), game_ops(model), game_finisher(model), game_taint(model), game_debt(model))
        with_game(model, game, "CHALLENGE LOST round ${game_round(model).to_str()} (${wrong_reason(model)}) score ${game_score(model).to_str()} grade ${grade_for(game_score(model))} - next retries for -50, reset restarts the campaign.")
    } else {
        lives = game_lives(model) - 1
        game = make_game(game_round(model), game_score(model), lives, 0, game_hints(model), game_ops(model), game_finisher(model), game_taint(model), game_debt(model))
        danger = if lives == 1 { " DANGER: last life." } else { "" }
        with_game(model, game, "CHECK wrong (${wrong_reason(model)}) - ${lives.to_str()} lives left.${danger} ${challenge_prompt(model.seed, game_round(model))}")
    }
}

## Why a check failed, in the order a player should fix it. The target
## itself is already in the GOAL line, so naming it leaks nothing new.
wrong_reason : Model -> Str
wrong_reason = |model| {
    round = game_round(model)
    target = target_value(model.seed, round)
    if model.width != target_width(round) {
        "width ${model.width.to_str()}, need ${target_width(round).to_str()}"
    } else if target_signed(round) and !model.signed {
        "register is unsigned, need signed"
    } else if model.value != target {
        "register ${hex_of(model.value, model.width)}, need ${hex_of(target, target_width(round))}"
    } else if game_taint(model) == 1 {
        "target was loaded by a direct set: set a non-target start, then finish with ${required_finishers(round)}"
    } else {
        "finished with ${finisher_name(game_finisher(model))}, need ${required_finishers(round)}"
    }
}

challenge_met : Model -> Bool
challenge_met = |model| {
    round = game_round(model)
    model.width == target_width(round)
        and model.value == target_value(model.seed, round)
        and (!target_signed(round) or model.signed)
        and game_taint(model) == 0
        and allowed_finisher(round, game_finisher(model))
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
            Ui.text(buttons_line(model)),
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
            Ui.action("reset", "reset", "Restart campaign, keep setup"),
            Ui.action("challenge", "challenge", "Start a scored challenge"),
            Ui.action("check", "check", "Submit register for judging"),
            Ui.action("hint", "hint", "Tiered hint for 25 award points"),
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
    buttons_line(model),
    model.last_msg,
])

records : Model -> Str
records = |model| {
    grade = if model.game == "" { "-" } else { grade_for(game_score(model)) }
    encode_or_empty(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("calc-prog") },
            { key: "width", value: RocJson.Number(model.width.to_str()) },
            { key: "signed", value: RocJson.Bool(model.signed) },
            { key: "dec", value: RocJson.String(dec_text(model.value, model.width, model.signed)) },
            { key: "hex", value: RocJson.String(hex_text(model)) },
            { key: "challenge_round", value: RocJson.Number(game_round(model).to_str()) },
            { key: "challenge_score", value: RocJson.Number(game_score(model).to_str()) },
            { key: "challenge_lives", value: RocJson.Number(game_lives(model).to_str()) },
            { key: "challenge_state", value: RocJson.Number(game_state(model).to_str()) },
            { key: "challenge_hints", value: RocJson.Number(game_hints(model).to_str()) },
            { key: "challenge_grade", value: RocJson.String(grade) },
            { key: "challenge_hint_debt", value: RocJson.Number(game_debt(model).to_str()) },
        ]),
    )
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

## The register and seed are stored as decimal strings, since 64-bit
## values do not survive a JSON number in every client. Legacy
## snapshots without `seed` (and with a 4-field `game`) still restore.
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "value", value: RocJson.String(model.value.to_str()) },
            { key: "width", value: RocJson.Number(model.width.to_str()) },
            { key: "signed", value: RocJson.Bool(model.signed) },
        { key: "game", value: RocJson.String(model.game) },
        { key: "seed", value: RocJson.String(model.seed.to_str()) },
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
        raw_game = str_field(doc, "game")
        game = sanitize_game(raw_game)
        seed_text = str_field(doc, "seed")
        seed = if seed_text != "" { U64.from_str(seed_text) ?? 0 } else { RocJson.get_number_u64_or(doc, "seed", 0) }
        {
            value: U64.bitwise_and(U64.from_str(value_text) ?? 0, width_mask(width)),
            width,
            signed,
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            seed,
            game,
            last_msg: if raw_game != "" and game == "" { "RESTORED (invalid challenge snapshot discarded)" } else { "RESTORED" },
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
expect run(["width 8", "flip 8"]).last_msg == "ERROR bit 8 out of range for width 8 (0..7)"
expect run(["set 0x1FF", "width 8"]).value == 255
expect Str.starts_with(run(["set 0xZZ"]).last_msg, "ERROR expected a number, got '0xZZ'")
expect Str.starts_with(run(["set 18446744073709551616"]).last_msg, "ERROR expected a number")
expect run(["width 12"]).last_msg == "ERROR width must be 8, 16, 32 or 64, got '12'"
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
    and update(m, 1, "reset").value == 0
    and update(m, 1, "reset").width == 8
    and update(m, 1, "reset").signed
    and Str.starts_with(bad.last_msg, "ERROR")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# Challenge mode: seeded campaign over the register (seed 0 = legacy targets).
expect run(["challenge", "width 8", "set 0xA4", "flip 0", "check"]).last_msg == "CHALLENGE WON round 1 (+175) score 175 grade F - next for a harder round."
expect run(["challenge", "width 8", "set 0xA5", "check"]).game == "1:0:2:0:0:2:8:1"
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
expect Str.contains(view(init(0)), "Buttons: [challenge] [help] [reset]")
expect Str.contains(records(run(["challenge"])), "\"challenge_round\":1")

# Full campaign win to completion (seed 0), then endless escalation.
expect {
    m = run(["challenge", "width 8", "set 0xA4", "flip 0", "check", "next", "signed", "set 1", "shl 7", "check", "next", "width 16", "unsigned", "set 0xBE00", "or 0xEF", "check", "next", "width 8", "set 200", "add 100", "check", "next", "width 32", "set 0x78563412", "swap", "check"])
    game_state(m) == 3 and game_score(m) == 875 and grade_for(game_score(m)) == "S"
    and Str.contains(m.last_msg, "CAMPAIGN COMPLETE")
    and buttons_line(m) == "Buttons: [next] [help] [reset]"
    and game_round(update(m, 1, "next")) == 6 and game_lives(update(m, 1, "next")) == 2
}

# Lose to completion, DANGER on the last life, retry costs 50.
expect {
    danger = run(["challenge", "check", "check"])
    lost = run(["challenge", "width 8", "set 0xA4", "flip 0", "check", "next", "check", "check", "check"])
    retry = update(lost, 1, "next")
    game_lives(danger) == 1 and Str.contains(challenge_line(danger), "DANGER")
    and Str.contains(danger.last_msg, "DANGER")
    and game_state(lost) == 2 and game_score(lost) == 175
    and game_round(retry) == 2 and game_score(retry) == 125 and game_lives(retry) == 3 and game_state(retry) == 0
}

# Hints are never free (even at score 0) and cap at 3 per round.
expect {
    m = run(["challenge", "hint", "width 8", "set 0xA4", "flip 0", "check"])
    capped = run(["challenge", "hint", "hint", "hint", "hint"])
    game_score(m) == 150 and game_hints(capped) == 3
    and Str.starts_with(capped.last_msg, "HINT refused")
    and buttons_line(capped) == "Buttons: [check] [help] [reset]"
}

# Direct-set taint and no-change moves cannot finish a round; setting a
# non-target start recovers, and help/setup do not erase a finisher.
expect {
    tainted = run(["challenge", "width 8", "set 0xA5", "or 0", "check"])
    flipped_back = run(["challenge", "width 8", "set 0xA5", "flip 0", "flip 0", "check"])
    recovered = run(["challenge", "width 8", "set 0xA5", "set 0xA4", "flip 0", "check"])
    preserved = run(["challenge", "width 8", "set 0xA4", "flip 0", "help", "signed", "check"])
    game_lives(tainted) == 2 and Str.contains(tainted.last_msg, "direct set")
    and game_lives(flipped_back) == 2 and Str.contains(flipped_back.last_msg, "direct set")
    and game_state(recovered) == 1 and game_state(preserved) == 1
    and Str.contains(run(["challenge", "width 8", "set 0xA4", "or 0"]).last_msg, "no change")
}

# Wrong checks diagnose width, signedness and finisher.
expect {
    finisher = run(["challenge", "width 8", "set 0xA6", "sub 1", "check"])
    unsigned = run(["challenge", "width 8", "set 0xA4", "flip 0", "check", "next", "set 0x81", "flip 0", "check"])
    Str.contains(run(["challenge", "check"]).last_msg, "width 64, need 8")
    and Str.contains(finisher.last_msg, "finished with another operation, need flip, xor or or")
    and Str.contains(unsigned.last_msg, "need signed")
}

# challenge/next/hint/check refusals never wipe an open campaign.
expect {
    m = run(["challenge", "width 8", "set 0xA4", "flip 0", "check", "next"])
    opened = run(["challenge", "width 8"])
    update(m, 1, "challenge").game == m.game
    and Str.contains(update(m, 1, "challenge").last_msg, "already in progress")
    and update(opened, 1, "next").game == opened.game
    and Str.starts_with(run(["check"]).last_msg, "CHECK refused")
    and Str.starts_with(run(["hint"]).last_msg, "HINT refused")
    and buttons_line(opened) == "Buttons: [check] [hint] [help] [reset]"
    and Str.contains(stdio_view(opened), "Buttons: [check] [hint] [help] [reset]")
}

# Reset restarts the campaign but keeps width/signed/seed setup.
expect {
    m = run(["width 8", "signed", "challenge", "set 0xA4", "flip 0", "check"])
    r = update(m, 1, "reset")
    seeded = update(update(init(42), 1, "challenge"), 1, "reset")
    game_round(r) == 1 and game_score(r) == 0 and r.width == 8 and r.signed and r.value == 0
    and seeded.seed == 42 and Str.contains(seeded.last_msg, "0xDB")
}

# Case, brackets, slash and aliases are the same commands everywhere.
expect {
    m = run(["[CHALLENGE]", "[width] 8", "LOAD 0xA4", "toggle 0", "Submit"])
    game_state(m) == 1 and game_score(m) == 175
    and Str.starts_with(run(["?"]).last_msg, "COMMANDS:")
    and Str.starts_with(run(["/help"]).last_msg, "COMMANDS:")
    and Str.contains(run(["clue"]).last_msg, "HINT refused")
}

# Seed actually moves the targets, and a seeded round is winnable;
# snapshot/restore preserves seed and the recorded finisher.
expect {
    target = target_value(42, 1)
    m = update(update(update(update(init(42), 1, "challenge"), 1, "width 8"), 1, "set ${U64.bitwise_xor(target, 1).to_str()}"), 1, "flip 0")
    restored = restore(snapshot(m))
    target == 219 and target_value(0, 1) == 165
    and restored.seed == 42 and restored.game == m.game
    and game_state(update(restored, 1, "check")) == 1
}

# Forged/implausible challenge snapshots are discarded, legacy
# 4-field and pre-challenge snapshots still restore.
expect {
    forged = restore("{\"steps\":3,\"value\":\"165\",\"width\":8,\"signed\":false,\"game\":\"1:999999:99:1\"}")
    round_zero = restore("{\"value\":\"0\",\"width\":8,\"game\":\"0:0:3:0\"}")
    legacy = restore("{\"steps\":3,\"value\":\"165\",\"width\":8,\"signed\":false,\"game\":\"1:0:3:0\"}")
    ancient = restore("{\"value\":\"5\",\"width\":8}")
    forged.game == "" and forged.value == 165 and Str.contains(forged.last_msg, "discarded")
    and round_zero.game == ""
    and legacy.game == "1:0:3:0:0:0:0:0" and legacy.value == 165 and legacy.seed == 0
    and ancient.value == 5 and ancient.game == "" and ancient.seed == 0
}

# Invalid input is loud, echoes the problem, and changes nothing.
expect {
    m = run(["set 5"])
    bad = update(m, 1, "bogus")
    bad.value == 5 and bad.steps == m.steps and Str.contains(bad.last_msg, "unknown command 'bogus'")
    and Str.contains(update(m, 1, "").last_msg, "empty command")
    and Str.contains(update(m, 1, "not 5").last_msg, "takes no argument")
    and update(m, 1, "not 5").value == 5
    and Str.contains(run(["set"]).last_msg, "missing number")
    and Str.contains(run(["flip"]).last_msg, "flip needs a bit index")
}

# Grade bands and the award floor.
expect grade_for(875) == "S" and grade_for(799) == "A" and grade_for(550) == "B" and grade_for(400) == "C" and grade_for(200) == "D" and grade_for(199) == "F" and award_for(3, 0, 0) == 175 and award_for(1, 3, 0) == 50 and award_for(1, 10, 0) == 25 and award_for(3, 0, 3) == 100 and leftover_debt(1, 3, 3) == 2 and leftover_debt(3, 3, 0) == 0

# Hint debt survives reset and lose/retry at score 0: hints already
# seen are never refunded, so the replayed round banks less.
expect {
    reset_farm = run(["challenge", "hint", "hint", "hint", "reset", "width 8", "set 0xA4", "flip 0", "check"])
    retry_farm = run(["challenge", "hint", "hint", "hint", "check", "check", "check", "next", "width 8", "set 0xA4", "flip 0", "check"])
    game_score(reset_farm) == 100 and game_score(retry_farm) == 100
    and Str.contains(run(["challenge", "hint", "reset"]).last_msg, "Hint debt 1")
    and Str.contains(challenge_line(run(["challenge", "hint", "reset"])), "hint-debt 1")
}

# Width resizing cannot smuggle a finisher or a direct set: building
# at the wrong width then resizing, and setting the target bits wide
# then flipping away and back, both fail; redoing the finish at the
# target width recovers.
expect {
    smuggled = run(["challenge", "width 16", "set 0xA4", "flip 0", "width 8", "check"])
    wide_set = run(["challenge", "width 16", "set 0xA5", "width 8", "flip 0", "flip 0", "check"])
    redone = run(["challenge", "width 16", "set 0xA4", "flip 0", "width 8", "flip 0", "flip 0", "check"])
    game_lives(smuggled) == 2 and Str.contains(smuggled.last_msg, "no finishing move")
    and game_lives(wide_set) == 2 and Str.contains(wide_set.last_msg, "direct set")
    and game_state(redone) == 1
}

# Seed 0 keeps rounds 1-5 legacy but endless targets rotate; next
# with no campaign is refused and changes nothing.
expect {
    target_value(0, 1) == 165 and target_value(0, 6) == 56
    and Str.starts_with(run(["next"]).last_msg, "NEXT refused")
    and run(["next"]).game == ""
}

# Reachable-state snapshot validation: forged endless lives, a
# campaign-complete state off round 5, score banked before any win,
# and a finisher with no moves are all discarded; a debt snapshot
# round-trips and debt-free encoding stays 8-field byte-identical.
expect {
    endless_lives = restore("{\"value\":\"0\",\"width\":8,\"game\":\"6:875:3:0:0:0:0:0\"}")
    early_complete = restore("{\"value\":\"0\",\"width\":8,\"game\":\"2:350:3:3:0:0:0:0\"}")
    unbanked = restore("{\"value\":\"0\",\"width\":8,\"game\":\"1:175:3:0:0:0:0:0\"}")
    ghost_finisher = restore("{\"value\":\"165\",\"width\":8,\"game\":\"1:0:3:0:0:0:1:0\"}")
    indebted = run(["challenge", "hint", "hint", "reset"])
    endless_lives.game == "" and early_complete.game == "" and unbanked.game == "" and ghost_finisher.game == ""
    and indebted.game == "1:0:3:0:0:0:0:0:2"
    and restore(snapshot(indebted)).game == indebted.game
    and run(["challenge"]).game == "1:0:3:0:0:0:0:0"
}

## This calculator is a word machine, not a fractional Dec calculator.
## Decimal input remains exact past binary64 precision, then wraps only
## at the explicitly chosen register width.
expect parse_number("9007199254740993") == Ok(9007199254740993)
expect parse_number("18446744073709551615") == Ok(18446744073709551615)
expect parse_number("18446744073709551616") == Err(Invalid)
expect parse_number("1.005") == Err(Invalid)
expect run(["width 64", "set 18446744073709551615", "add 1"]).value == 0
expect run(["width 64", "signed", "set 9223372036854775808"]).last_msg == "SET -9223372036854775808"
expect run(["width 8", "set 257"]).value == 1
expect {
    good = run(["set 9007199254740993"])
    rejected = update(good, 1, "set 18446744073709551616")
    restored = restore(snapshot(good))
    rejected.value == good.value and restored.value == good.value
}
