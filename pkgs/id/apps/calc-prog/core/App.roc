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
##
## Challenge game (additive; every calculator command above keeps working,
## including mid-run, so the register can be used to work an answer out):
## - `challenge`   start a run of escalating base-conversion / bitwise
##                 questions (deterministic counter in the model)
## - `answer <n>`  submit an answer (`eval <n>` / `guess <n>` also work);
##                 correct scores 10 + streak bonus, wrong is a strike
## - `hint`        a real clue for 5 points, once per question
## - `next`        after a win/lose, a harder run keeping the banked score
## - `quit`        leave the run and return to the plain calculator
## Reach the goal (banked score + 100) to win; 3 strikes loses the run.

Model : {
    value : U64,
    width : U64,
    signed : Bool,
    steps : U64,
    last_msg : Str,
    game_mode : U64,
    score : U64,
    game_goal : U64,
    strikes : U64,
    streak : U64,
    game_round : U64,
    game_level : U64,
    counter : U64,
    expected : U64,
    q_kind : U64,
    q_a : U64,
    q_b : U64,
    hint_used : Bool,
}

## game_mode: 0 calculator, 1 playing, 2 won, 3 lost.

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
init = |_seed| { value: 0, width: 64, signed: Bool.False, steps: 0, last_msg: "READY calc-prog", game_mode: 0, score: 0, game_goal: 100, strikes: 0, streak: 0, game_round: 0, game_level: 1, counter: 0, expected: 0, q_kind: 0, q_a: 0, q_b: 0, hint_used: Bool.False }

help_text : Str
help_text = "COMMANDS: set <n> | and <n> | or <n> | xor <n> | not | add <n> | sub <n> | mul <n> | neg | shl <k> | shr <k> | rol <k> | ror <k> | flip <bit> | swap | width <8|16|32|64> | signed | unsigned | clear | challenge | answer <n> | hint | next | quit | reset | help | usage"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    arg = Str.trim(rest_after_command(line))
    w = model.width
    match cmd.command {
        "" => model
        "reset" => init(0)
        "help" => fail(model, help_text)
        "usage" => fail(model, help_text)
        "clear" => set_value(model, 0, "CLEARED")
        "challenge" => challenge_cmd(model)
        "play" => challenge_cmd(model)
        "answer" => answer_cmd(model, arg)
        "eval" => answer_cmd(model, arg)
        "guess" => answer_cmd(model, arg)
        "hint" => hint_cmd(model)
        "next" => next_cmd(model)
        "quit" => quit_cmd(model)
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
                { value: U64.bitwise_and(model.value, width_mask(nw)), width: nw, signed: model.signed, steps: model.steps + 1, last_msg: "WIDTH ${nw.to_str()}", game_mode: model.game_mode, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
            } else {
                fail(model, "ERROR width must be 8, 16, 32 or 64")
            }
            Err(_) => fail(model, "ERROR width must be 8, 16, 32 or 64")
        }
        "signed" => { value: model.value, width: w, signed: Bool.True, steps: model.steps + 1, last_msg: "SIGNED", game_mode: model.game_mode, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
        "unsigned" => { value: model.value, width: w, signed: Bool.False, steps: model.steps + 1, last_msg: "UNSIGNED", game_mode: model.game_mode, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
        _ => fail(model, "ERROR unknown command")
    }
}

set_value : Model, U64, Str -> Model
set_value = |model, raw, label| {
    value = U64.bitwise_and(raw, width_mask(model.width))
    { value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "${label} ${dec_text(value, model.width, model.signed)}", game_mode: model.game_mode, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
}

fail : Model, Str -> Model
fail = |model, msg| { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: msg, game_mode: model.game_mode, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }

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


## ---- Challenge game -------------------------------------------------------
## Questions are derived from a deterministic counter in the model (no host
## randomness), escalating with round + level. The calculator register is
## untouched by the game, and calculator commands keep working mid-run.

challenge_cmd : Model -> Model
challenge_cmd = |model| {
    if model.game_mode == 1 {
        fail(model, "ERROR challenge already running; answer <n>, hint, or quit")
    } else if model.game_mode == 2 or model.game_mode == 3 {
        start_run(model, model.game_level + 1)
    } else {
        start_run(model, model.game_level)
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.game_mode == 2 or model.game_mode == 3 {
        start_run(model, model.game_level + 1)
    } else if model.game_mode == 1 {
        fail(model, "ERROR finish this run first (win or 3 strikes), or quit")
    } else {
        fail(model, "ERROR no finished run; type challenge to start")
    }
}

quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.game_mode == 0 {
        fail(model, "ERROR no challenge running; type challenge to start")
    } else {
        { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "QUIT challenge; banked score ${model.score.to_str()} kept. Calculator ready.", game_mode: 0, score: model.score, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
    }
}

start_run : Model, U64 -> Model
start_run = |model, lvl| {
    n = model.counter + 1
    q = make_question(n, 1, lvl)
    goal = model.score + 100
    { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "CHALLENGE level ${lvl.to_str()} goal ${goal.to_str()} score ${model.score.to_str()} lives 3 round 1: ${question_text(q.kind, q.a, q.b)} Answer with answer <n> (calculator commands still work).", game_mode: 1, score: model.score, game_goal: goal, strikes: 0, streak: 0, game_round: 1, game_level: lvl, counter: n, expected: q.expected, q_kind: q.kind, q_a: q.a, q_b: q.b, hint_used: Bool.False }
}

answer_cmd : Model, Str -> Model
answer_cmd = |model, arg| {
    if model.game_mode != 1 {
        fail(model, "ERROR no active challenge; type challenge to start")
    } else {
        match parse_number(arg) {
            Err(_) => fail(model, "ERROR expected a number")
            Ok(given) => {
                if given == model.expected {
                    bonus = if model.streak * 2 > 10 { 10 } else { model.streak * 2 }
                    points = 10 + bonus
                    advance(model, model.score + points, model.streak + 1, model.strikes, "CORRECT +${points.to_str()} points (streak ${(model.streak + 1).to_str()}).")
                } else {
                    advance(model, model.score, 0, model.strikes + 1, "WRONG strike ${(model.strikes + 1).to_str()}/3; correct answer was ${model.expected.to_str()}.")
                }
            }
        }
    }
}

## Move to the next question, or end the run on goal / 3 strikes.
advance : Model, U64, U64, U64, Str -> Model
advance = |model, new_score, new_streak, new_strikes, prefix| {
    if new_strikes >= 3 {
        { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "${prefix} LOSE final score ${new_score.to_str()} goal ${model.game_goal.to_str()}. Type next for a harder run keeping your banked score, or quit.", game_mode: 3, score: new_score, game_goal: model.game_goal, strikes: new_strikes, streak: new_streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
    } else if new_score >= model.game_goal {
        { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "${prefix} WIN score ${new_score.to_str()} reached goal ${model.game_goal.to_str()} at level ${model.game_level.to_str()}. Type next for a harder run keeping your banked score, or quit.", game_mode: 2, score: new_score, game_goal: model.game_goal, strikes: new_strikes, streak: new_streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: model.hint_used }
    } else {
        n = model.counter + 1
        next_round = model.game_round + 1
        q = make_question(n, next_round, model.game_level)
        { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "${prefix} Score ${new_score.to_str()}/${model.game_goal.to_str()} lives ${(3 - new_strikes).to_str()} round ${next_round.to_str()}: ${question_text(q.kind, q.a, q.b)}", game_mode: 1, score: new_score, game_goal: model.game_goal, strikes: new_strikes, streak: new_streak, game_round: next_round, game_level: model.game_level, counter: n, expected: q.expected, q_kind: q.kind, q_a: q.a, q_b: q.b, hint_used: Bool.False }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.game_mode != 1 {
        fail(model, "ERROR no active challenge; type challenge to start")
    } else if model.hint_used {
        fail(model, "ERROR hint already used for this question")
    } else {
        charged = if model.score >= 5 { model.score - 5 } else { 0 }
        { value: model.value, width: model.width, signed: model.signed, steps: model.steps + 1, last_msg: "HINT (-5 points, score ${charged.to_str()}): ${hint_text(model)} Question: ${question_text(model.q_kind, model.q_a, model.q_b)}", game_mode: model.game_mode, score: charged, game_goal: model.game_goal, strikes: model.strikes, streak: model.streak, game_round: model.game_round, game_level: model.game_level, counter: model.counter, expected: model.expected, q_kind: model.q_kind, q_a: model.q_a, q_b: model.q_b, hint_used: Bool.True }
    }
}

## kind: 0 hex->dec, 1 AND, 2 XOR, 3 8-bit shift-left, 4 8-bit NOT, 5 bin->dec.
make_question : U64, U64, U64 -> { kind : U64, a : U64, b : U64, expected : U64 }
make_question = |n, round_no, lvl| {
    span = if round_no + lvl <= 3 { 48 } else if round_no + lvl <= 5 { 96 } else if round_no + lvl <= 7 { 192 } else { 384 }
    a0 = 5 + (n * 37 + round_no * 17 + lvl * 13) % span
    b0 = 3 + (n * 53 + round_no * 29 + lvl * 7) % span
    kind = n % 6
    match kind {
        0 => { kind, a: a0, b: 0, expected: a0 }
        1 => { kind, a: a0, b: b0, expected: U64.bitwise_and(a0, b0) }
        2 => { kind, a: a0, b: b0, expected: U64.bitwise_xor(a0, b0) }
        3 => { kind, a: a0 % 256, b: 1 + n % 4, expected: shift_left(a0 % 256, 1 + n % 4, 8) }
        4 => { kind, a: a0 % 256, b: 0, expected: 255 - a0 % 256 }
        _ => { kind, a: a0, b: 0, expected: a0 }
    }
}

question_text : U64, U64, U64 -> Str
question_text = |kind, a, b| match kind {
    0 => "What is 0x${radix(a, 16, 2)} in decimal?"
    1 => "What is ${a.to_str()} AND ${b.to_str()} in decimal?"
    2 => "What is ${a.to_str()} XOR ${b.to_str()} in decimal?"
    3 => "In 8 bits (wrapping), what is ${a.to_str()} << ${b.to_str()} in decimal?"
    4 => "In 8 bits, what is NOT ${a.to_str()} in decimal?"
    _ => "What is 0b${radix(a, 2, 1)} in decimal?"
}

parity_text : U64 -> Str
parity_text = |n| if n % 2 == 0 { "even" } else { "odd" }

popcount : U64 -> U64
popcount = |n| if n == 0 { 0 } else { n % 2 + popcount(n / 2) }

## A real clue (method / parity / set-bit count), never the answer itself.
hint_text : Model -> Str
hint_text = |model| match model.q_kind {
    0 => "split the hex into nibbles: high nibble times 16 plus low nibble; the answer is ${parity_text(model.expected)}."
    1 => "work one bit column at a time (1 only where both have 1); the result has ${popcount(model.expected).to_str()} set bit(s) and is ${parity_text(model.expected)}."
    2 => "work one bit column at a time (1 only where the bits differ); the result has ${popcount(model.expected).to_str()} set bit(s) and is ${parity_text(model.expected)}."
    3 => "each left shift doubles the value; drop any bits pushed past bit 7; the answer is ${parity_text(model.expected)}."
    4 => "8-bit NOT flips every bit, so it equals 255 minus the shown value."
    _ => "read binary place values from the right (1, 2, 4, 8, ...), adding only where a 1 sits; the answer is ${parity_text(model.expected)}."
}

game_mode_text : Model -> Str
game_mode_text = |model| match model.game_mode {
    1 => "playing"
    2 => "won"
    3 => "lost"
    _ => "calculator"
}

game_status_text : Model -> Str
game_status_text = |model| {
    if model.game_mode == 1 {
        "Challenge round ${model.game_round.to_str()}: ${question_text(model.q_kind, model.q_a, model.q_b)}"
    } else if model.game_mode == 2 {
        "Challenge won at level ${model.game_level.to_str()} - type next for a harder run, or quit."
    } else if model.game_mode == 3 {
        "Challenge lost at level ${model.game_level.to_str()} - type next for a harder run, or quit."
    } else {
        "Challenge: type challenge to start a run (goal ${model.game_goal.to_str()})."
    }
}

score_line : Model -> Str
score_line = |model| "Score: ${model.score.to_str()}  Goal: ${model.game_goal.to_str()}  Lives: ${(3 - model.strikes).to_str()}  Streak: ${model.streak.to_str()}  Round: ${model.game_round.to_str()}  Level: ${model.game_level.to_str()}"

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

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    root = Ui.document([
        Ui.page("Programmer calculator", [
            Ui.heading(1, "Programmer calculator"),
            Ui.text("Width: ${model.width.to_str()} bits, ${mode_text(model)}"),
            Ui.text(score_line(model)),
            Ui.text(game_status_text(model)),
            Ui.text("[Challenge] [Hint] [Next] [Quit] [Answer]"),
            Ui.list("unordered", [
                Ui.item_text("DEC ${dec_text(model.value, model.width, model.signed)}"),
                Ui.item_text("HEX ${hex_text(model)}"),
                Ui.item_text("OCT ${oct_text(model)}"),
                Ui.item_text("BIN ${bin_text(model)}"),
            ]),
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
            Ui.action("challenge", "challenge", "Start challenge"),
            Ui.action("hint", "hint", "Hint (-5 points)"),
            Ui.action("next", "next", "Next harder run"),
            Ui.action("quit", "quit", "Quit challenge"),
            Ui.action("answer", "answer", "Answer challenge (answer <n>)"),
            Ui.action("reset", "reset", "Reset calculator"),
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
    score_line(model),
    game_status_text(model),
    "[Challenge] [Hint] [Next] [Quit] [Answer]",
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
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "goal", value: RocJson.Number(model.game_goal.to_str()) },
        { key: "lives", value: RocJson.Number((3 - model.strikes).to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "round", value: RocJson.Number(model.game_round.to_str()) },
        { key: "level", value: RocJson.Number(model.game_level.to_str()) },
        { key: "game_mode", value: RocJson.String(game_mode_text(model)) },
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
        { key: "game_mode", value: RocJson.Number(model.game_mode.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "game_goal", value: RocJson.Number(model.game_goal.to_str()) },
        { key: "strikes", value: RocJson.Number(model.strikes.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "game_round", value: RocJson.Number(model.game_round.to_str()) },
        { key: "game_level", value: RocJson.Number(model.game_level.to_str()) },
        { key: "counter", value: RocJson.Number(model.counter.to_str()) },
        { key: "expected", value: RocJson.Number(model.expected.to_str()) },
        { key: "q_kind", value: RocJson.Number(model.q_kind.to_str()) },
        { key: "q_a", value: RocJson.Number(model.q_a.to_str()) },
        { key: "q_b", value: RocJson.Number(model.q_b.to_str()) },
        { key: "hint_used", value: RocJson.Bool(model.hint_used) },
    ]),
)

## Snapshots are additive: fields absent in a legacy snapshot restore to
## calculator-mode defaults (score 0, goal 100, level 1).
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
        signed = bool_or(doc, "signed")
        raw_mode = RocJson.get_number_u64_or(doc, "game_mode", 0)
        raw_goal = RocJson.get_number_u64_or(doc, "game_goal", 0)
        raw_strikes = RocJson.get_number_u64_or(doc, "strikes", 0)
        raw_level = RocJson.get_number_u64_or(doc, "game_level", 0)
        {
            value: U64.bitwise_and(U64.from_str(value_text) ?? 0, width_mask(width)),
            width,
            signed,
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            last_msg: "RESTORED",
            game_mode: if raw_mode <= 3 { raw_mode } else { 0 },
            score: RocJson.get_number_u64_or(doc, "score", 0),
            game_goal: if raw_goal > 0 { raw_goal } else { 100 },
            strikes: if raw_strikes <= 3 { raw_strikes } else { 3 },
            streak: RocJson.get_number_u64_or(doc, "streak", 0),
            game_round: RocJson.get_number_u64_or(doc, "game_round", 0),
            game_level: if raw_level >= 1 { raw_level } else { 1 },
            counter: RocJson.get_number_u64_or(doc, "counter", 0),
            expected: RocJson.get_number_u64_or(doc, "expected", 0),
            q_kind: RocJson.get_number_u64_or(doc, "q_kind", 0),
            q_a: RocJson.get_number_u64_or(doc, "q_a", 0),
            q_b: RocJson.get_number_u64_or(doc, "q_b", 0),
            hint_used: bool_or(doc, "hint_used"),
        }
    }
}

bool_or = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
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

# Challenge game: start, answer correctly to a win, next keeps banked score.
answer_right : Model -> Model
answer_right = |m| update(m, 1, "answer ${m.expected.to_str()}")

answer_wrong : Model -> Model
answer_wrong = |m| update(m, 1, "answer ${(m.expected + 1).to_str()}")

expect {
    started = run(["challenge"])
    won = List.fold(List.repeat(0, 12), started, |m, _| if m.game_mode == 1 { answer_right(m) } else { m })
    harder = update(won, 1, "next")
    started.game_mode == 1
    and started.game_goal == 100
    and started.game_round == 1
    and Str.contains(started.last_msg, "CHALLENGE")
    and won.game_mode == 2
    and won.score >= won.game_goal
    and Str.contains(won.last_msg, "WIN")
    and harder.game_mode == 1
    and harder.game_level == 2
    and harder.score == won.score
    and harder.game_goal == won.score + 100
    and harder.strikes == 0
    and harder.game_round == 1
}

# Challenge game: three wrong answers lose; next starts a harder run.
expect {
    started = run(["challenge"])
    one = answer_wrong(started)
    lost = answer_wrong(answer_wrong(one))
    harder = update(lost, 1, "next")
    one.strikes == 1
    and one.streak == 0
    and Str.contains(one.last_msg, "WRONG strike 1/3")
    and lost.game_mode == 3
    and lost.strikes == 3
    and Str.contains(lost.last_msg, "LOSE")
    and harder.game_mode == 1
    and harder.game_level == 2
    and harder.score == lost.score
    and harder.strikes == 0
    and Str.starts_with(update(started, 1, "next").last_msg, "ERROR")
}

# Hint costs 5 points once per question and gives a clue, not the answer.
expect {
    started = run(["challenge"])
    scored = answer_right(started)
    hinted = update(scored, 1, "hint")
    again = update(hinted, 1, "hint")
    scored.score == 10
    and hinted.score == 5
    and hinted.hint_used
    and Str.contains(hinted.last_msg, "HINT (-5 points")
    and !Str.contains(hinted.last_msg, "answer was")
    and again.score == 5
    and Str.starts_with(again.last_msg, "ERROR")
    and Str.starts_with(update(init(0), 1, "hint").last_msg, "ERROR")
}

# Calculator commands keep working mid-run; quit returns to the calculator.
expect {
    started = run(["challenge"])
    used = update(started, 1, "set 0xFF")
    quit = update(used, 1, "quit")
    used.value == 255
    and used.game_mode == 1
    and used.expected == started.expected
    and quit.game_mode == 0
    and Str.contains(quit.last_msg, "QUIT")
    and update(quit, 1, "add 1").value == 256
    and Str.starts_with(update(init(0), 1, "answer 1").last_msg, "ERROR")
    and Str.starts_with(update(init(0), 1, "quit").last_msg, "ERROR")
}

# Answers accept hex via answer/eval; view/records expose the game state.
expect {
    started = run(["challenge"])
    via_hex = update(started, 1, "eval 0x${radix(started.expected, 16, 1)}")
    via_hex.score == 10
    and via_hex.streak == 1
    and Str.contains(view(started), "[Challenge] [Hint] [Next] [Quit]")
    and Str.contains(view(started), "Score:")
    and Str.contains(view(started), "Goal:")
    and Str.contains(view(started), "Lives:")
    and Str.contains(view(started), "Streak:")
    and Str.contains(view(started), "Round:")
    and Str.contains(stdio_view(started), "[Challenge]")
    and Str.contains(records(started), "\"score\"")
    and Str.contains(help_text, "challenge")
    and Str.contains(help_text, "answer <n>")
}

# Snapshot round-trips a mid-run game; a legacy snapshot restores defaults.
expect {
    mid = answer_right(run(["width 8", "set 0x5A", "challenge"]))
    back = restore(snapshot(mid))
    back.game_mode == 1
    and back.score == mid.score
    and back.game_goal == mid.game_goal
    and back.expected == mid.expected
    and back.counter == mid.counter
    and back.q_kind == mid.q_kind
    and back.value == 90
    and back.width == 8
}
expect {
    legacy = restore("{\"steps\":3,\"value\":\"255\",\"width\":8,\"signed\":true}")
    legacy.value == 255
    and legacy.width == 8
    and legacy.signed
    and legacy.steps == 3
    and legacy.game_mode == 0
    and legacy.score == 0
    and legacy.game_goal == 100
    and legacy.game_level == 1
    and legacy.strikes == 0
}
