import kit.Commands
import kit.Panel
import rng.Rng
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

## `mode` is 0 before any result, 1 for a password estimate (`a` characters
## from the classes in the bit mask `b`), 2 for a drawn passphrase (`words`
## holds word numbers) and 3 for one word looked up by dice (`a`). `rng` is the
## passphrase generator, started from `seed`, and `drawn` lists how many words
## each passphrase since then took, so a snapshot can replay it. `rate` is an
## extra guess rate a second, or 0. Challenge fields are additive: `phase` is
## 0 in tool mode, 1 in a live round, 2 after a win and 3 after a loss;
## `round` is the live round, or the next round after a win; `moves` counts
## moves left in a live round; `score` and `best` persist across reset.
## `target` is the low end of the current attempt's bit window, varied by
## `tries` (attempts started, kept across reset and reseeding) so one
## memorised command does not win every attempt at a round. `debt` is the
## part of a loss/forfeit penalty the score could not pay, repaid from
## future wins, so losing at score 0 is not free. `hinted` is 1 once the
## live round's one hint has been bought.
Model : { seed : U64, rng : U64, drawn : List(U64), rate : U64, mode : U64, a : U64, b : U64, words : List(U64), message : Str, ok : Bool, score : U64, best : U64, round : U64, moves : U64, phase : U64, target : U64, tries : U64, debt : U64, hinted : U64 }

title = "Password Entropy & Passphrase Estimator"
app_id = "password-entropy"
help = "Try check, then a password, or estimate 12 all. phrase 5 draws a passphrase; dice 16655 looks up a word by dice. stronger levels up the current result. challenge starts a scored round: land inside the bit window (it shifts each attempt) before moves run out."
more = "Commands: challenge (play), next (continue), hint (clue, costs 15 points), check <password>, estimate <length> <classes>, phrase [3-12] (passphrase), dice <five dice 1-6>, stronger (up), example, seed <n>, rate <guesses a second>, reset (restart), help. Classes: lower, upper, digits, symbols, space, all. Commands are case-insensitive; extra words are refused, not ignored."
note = "Entropy assumes every character or word was picked at random; a password a person makes up is usually much weaker."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id: app_id, title: title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${verdict(model)}\n${buttons(model)}"

button_if : Bool, Str -> List(Str)
button_if = |cond, label| if cond { [label] } else { [] }

## True when stronger would be refused at the estimate/phrase cap.
maxed : Model -> Bool
maxed = |model| (model.mode == 1 and model.a >= 200) or (model.mode == 2 and List.len(model.words) >= 12)

## Declared buttons: lowercase labels that are exactly the commands they send,
## valid for the current state. No dead buttons: hint only when the score can
## pay for this round's one hint, stronger only below its cap, and no result
## buttons in a finished round. No answer/step button (such as a sized
## estimate) is declared, since its label would give the round away.
buttons : Model -> Str
buttons = |model| {
    labels =
        if model.phase == 1 {
            List.join([button_if(!maxed(model), "[stronger]"), ["[phrase]"], button_if(model.score >= 15 and model.hinted == 0, "[hint]"), ["[help]", "[reset]"]])
        } else if model.phase == 2 or model.phase == 3 {
            ["[next]", "[help]", "[reset]"]
        } else if model.mode == 0 {
            ["[example]", "[phrase]", "[challenge]", "[help]", "[reset]"]
        } else {
            List.join([button_if(!maxed(model), "[stronger]"), ["[phrase]", "[example]", "[challenge]", "[help]", "[reset]"]])
        }
    "Buttons: ${Str.join_with(labels, " ")}"
}

## Arcade verdict: GOAL/DANGER/grade lines under every result. In a live
## round the exact bits stay hidden; only the band is shown.
verdict : Model -> Str
verdict = |model| {
    if model.phase == 1 {
        lo = model.target
        hi = lo + span_bits(model.round)
        owed = if model.debt > 0 { ", debt ${model.debt.to_str()} to repay" } else { "" }
        if model.mode == 0 {
            "GOAL: land ${lo.to_str()}-${hi.to_str()} bits in ${model.moves.to_str()} moves (round ${model.round.to_str()}, score ${model.score.to_str()}${owed}). DANGER: overshooting the window wastes a move."
        } else {
            whole = shr(found_bits(model), frac)
            band = if whole < lo { "below" } else { "above" }
            "GOAL: land ${lo.to_str()}-${hi.to_str()} bits. DANGER: ${band} the window, ${model.moves.to_str()} moves left (round ${model.round.to_str()}, score ${model.score.to_str()}${owed})."
        }
    } else if model.phase == 2 {
        owed = if model.debt > 0 { ", debt ${model.debt.to_str()} to repay" } else { "" }
        "WIN: round banked. Score ${model.score.to_str()} (best ${model.best.to_str()}${owed}). Press [next] for round ${model.round.to_str()}, or [reset] to return to the tool."
    } else if model.phase == 3 {
        owed = if model.debt > 0 { ", debt ${model.debt.to_str()} to repay" } else { "" }
        "LOSE: round ${model.round.to_str()} got away. Score ${model.score.to_str()} (best ${model.best.to_str()}${owed}). Press [next] to retry it, or [reset] to return to the tool."
    } else if model.mode == 0 {
        "Goal: reach 80+ bits, or press [challenge] for a scored round. Press [example] or [phrase], then [stronger] to level up."
    } else {
        whole = shr(found_bits(model), frac)
        if whole < 28 {
            "Grade: DANGER weak (${whole.to_str()} bits). Goal: 80+ bits — press [stronger], or [challenge] for a scored round."
        } else if whole < 50 {
            "Grade: fair (${whole.to_str()} bits). Goal: 80+ bits — press [stronger], or [challenge] for a scored round."
        } else if whole < 80 {
            "Grade: strong (${whole.to_str()} bits). Goal: 80+ bits — one [stronger] may do it."
        } else {
            "Grade: excellent (${whole.to_str()} bits). Goal reached: 80+ bits! Press [challenge] to play for score."
        }
    }
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${verdict(model)}\n${buttons(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |seed| { seed: seed, rng: seed, drawn: [], rate: 0, mode: 0, a: 0, b: 0, words: [], message: help, ok: Bool.True, score: 0, best: 0, round: 1, moves: 0, phase: 0, target: 50, tries: 0, debt: 0, hinted: 0 }

refuse : Model, Str -> Model
refuse = |model, text| { ..model, ok: Bool.False, message: text }

## A password of `length` characters from the classes in `mask`.
estimate : Model, U64, U64 -> Model
estimate = |model, length, mask| { ..model, mode: 1, a: length, b: mask, words: [], ok: Bool.True, message: note }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => refuse(model, "Use at most 200 UTF-8 bytes. Enter help for an example.")
    Multiline => refuse(model, Commands.multiline_message)
    Help => if single_word(raw) { { ..model, ok: Bool.True, message: "${more} ${help}" } } else { refuse(model, "Use help on its own; extra words change nothing.") }
    Reset => if single_word(raw) { reset_model(model) } else { refuse(model, "Use reset on its own; extra words change nothing and nothing was wiped.") }
    Example => if !single_word(raw) { refuse(model, "Use example on its own; extra words change nothing.") } else if model.phase == 2 or model.phase == 3 { refuse(model, "The round is over. Press next to play on, or reset to return to the tool.") } else { finish_move(model, estimate(model, 12, 15)) }
    Submit(words) => if lower(Commands.arg(words, 0)) == "check" {
        if model.phase == 2 or model.phase == 3 { refuse(model, "The round is over. Press next to play on, or reset to return to the tool.") } else { finish_move(model, check(model, raw)) }
    } else {
        apply(model, words)
    }
}

## True when the raw line is one word (tabs count as spaces), so a host that
## matches only the first word cannot let "reset now" wipe state.
single_word : Str -> Bool
single_word = |raw| {
    spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b }))
    List.len(List.keep_if(Str.split_on(spaced, " "), |w| w != "")) == 1
}

## Charges a loss/forfeit penalty: the score pays what it can and the rest
## becomes debt repaid from future wins, so quitting or losing at score 0
## still costs, and window-shopping by repeated forfeits is not free.
apply_penalty : Model, U64 -> { score : U64, debt : U64 }
apply_penalty = |model, penalty| {
    paid = if model.score >= penalty { penalty } else { model.score }
    { score: model.score - paid, debt: model.debt + (penalty - paid) }
}

## Reset clears the result and any live round, but keeps the setup: seed,
## extra rate, generator position, score, best, round, attempts and debt all
## survive, so reset cannot farm a fresh identical passphrase, reroll the
## window for free, or erase a score. Giving up a live round costs the same
## penalty as losing it.
reset_model : Model -> Model
reset_model = |model| {
    penalty = if model.phase == 1 { penalty_for(model.round) } else { 0 }
    charged = apply_penalty(model, penalty)
    owed = if charged.debt > 0 { ", debt ${charged.debt.to_str()} to repay from future wins" } else { "" }
    note_text =
        if model.phase == 1 {
            "Round forfeited (-${penalty.to_str()} points). Seed, rate and generator position kept; score ${charged.score.to_str()}${owed}, next challenge is round ${model.round.to_str()}."
        } else {
            "Reset. Seed, rate, generator position and score kept, so the next phrase continues the sequence instead of replaying it."
        }
    { ..model, mode: 0, a: 0, b: 0, words: [], phase: 0, moves: 0, hinted: 0, score: charged.score, debt: charged.debt, ok: Bool.True, message: note_text }
}

# --- fixed-point logarithms ------------------------------------------------------

## Fractional bits of the fixed-point numbers below.
frac : U64
frac = 30

shl = |x, n| U64.shl_wrap(x, n.to_u8_wrap())
shr = |x, n| U64.shr_zf_wrap(x, n.to_u8_wrap())

top_bit : U64, U64 -> U64
top_bit = |n, e| if e < 62 and shr(n, e + 1) > 0 { top_bit(n, e + 1) } else { e }

bit_steps : List(U64)
bit_steps = List.map_with_index(List.repeat(0, frac), |_zero, i| i)

## log2(n) for n of 1 or more, in units of 2^-30, by repeated squaring.
log2_fixed : U64 -> U64
log2_fixed = |n| {
    e = top_bit(n, 0)
    start = if e <= frac { shl(n, frac - e) } else { shr(n, e - frac) }
    out = List.fold(bit_steps, { x: start, r: shl(e, frac) }, |acc, i| {
        squared = shr(acc.x * acc.x, frac)
        halved = { x: shr(squared, 1), r: U64.bitwise_or(acc.r, shl(1, frac - 1 - i)) }
        kept = { x: squared, r: acc.r }
        if squared >= shl(2, frac) { halved } else { kept }
    })
    out.r
}

## 2^(2^-i) for i from 1 to 30, in units of 2^-30.
roots : List(U64)
roots = [1518500250, 1276901417, 1170923762, 1121280436, 1097253708, 1085434106, 1079572136, 1076653033, 1075196443, 1074468888, 1074105294, 1073923544, 1073832680, 1073787251, 1073764537, 1073753181, 1073747502, 1073744663, 1073743244, 1073742534, 1073742179, 1073742001, 1073741913, 1073741868, 1073741846, 1073741835, 1073741830, 1073741827, 1073741825, 1073741825]

## floor(2^(f / 2^30) * scale).
exp2_floor : U64, U64 -> U64
exp2_floor = |f, scale| {
    k = shr(f, frac)
    m = List.fold(bit_steps, shl(1, frac), |acc, i| {
        if U64.bitwise_and(shr(f, frac - 1 - i), 1) == 1 {
            shr(acc * (List.get(roots, i) ?? 0), frac)
        } else {
            acc
        }
    })
    product = m * scale
    if k <= frac { shr(product, frac - k) } else { shl(product, k - frac) }
}

## Bits rounded to tenths, as text.
bits_text : U64 -> Str
bits_text = |b| {
    tenths = (b * 10 + shl(1, frac - 1)) / shl(1, frac)
    "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"
}

log_minute = log2_fixed(60)
log_hour = log2_fixed(3600)
log_day = log2_fixed(86400)
log_year = log2_fixed(31557600)
log_kyear = log_year + log2_fixed(1000)
log_myear = log_year + log2_fixed(1000000)
log_byear = log_year + log2_fixed(1000000000)
log_tyear = log_year + log2_fixed(1000000000000)

unit : U64, Str -> Str
unit = |n, word| if n == 1 { "about 1 ${word}" } else { "about ${n.to_str()} ${word}s" }

## t tenths of a thousand, million or billion years.
large : U64, Str -> Str
large = |t, word| {
    whole = (t / 10).to_str()
    if t < 100 { "about ${whole}.${(t % 10).to_str()} ${word} years" } else { "about ${whole} ${word} years" }
}

## How long trying all 2^b guesses takes at `rate` guesses a second, in Julian years of 365.25 days.
duration : U64, U64 -> Str
duration = |b, rate| {
    lr = log2_fixed(rate)
    if b < lr {
        "less than a second"
    } else {
        ls = b - lr
        if ls < log_minute {
            unit(exp2_floor(ls, 1), "second")
        } else if ls < log_hour {
            unit(exp2_floor(ls - log_minute, 1), "minute")
        } else if ls < log_day {
            unit(exp2_floor(ls - log_hour, 1), "hour")
        } else if ls < log_year {
            unit(exp2_floor(ls - log_day, 1), "day")
        } else if ls < log_kyear {
            unit(exp2_floor(ls - log_year, 1), "year")
        } else if ls < log_myear {
            large(exp2_floor(ls - log_kyear, 10), "thousand")
        } else if ls < log_byear {
            large(exp2_floor(ls - log_myear, 10), "million")
        } else if ls < log_tyear {
            large(exp2_floor(ls - log_byear, 10), "billion")
        } else {
            "more than a trillion years"
        }
    }
}

# --- text helpers ----------------------------------------------------------------

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

three : U64 -> Str
three = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

grouped : U64 -> Str
grouped = |n| if n < 1000 { n.to_str() } else { "${grouped(n / 1000)},${three(n % 1000)}" }

## Used for words that are not a number of 1 to 16 digits.
bad_number : U64
bad_number = 18446744073709551615

number : Str -> U64
number = |word| {
    bytes = Str.to_utf8(word)
    if List.len(bytes) >= 1 and List.len(bytes) <= 16 and List.all(bytes, |b| b >= 48 and b <= 57) {
        List.fold(bytes, 0, |n, b| n * 10 + (b - 48).to_u64())
    } else {
        bad_number
    }
}

# --- character classes and the word list ---------------------------------------------

Class : { name : Str, word : Str, size : U64 }

classes : List(Class)
classes = [
    { name: "lowercase", word: "lower", size: 26 },
    { name: "uppercase", word: "upper", size: 26 },
    { name: "digits", word: "digits", size: 10 },
    { name: "symbols", word: "symbols", size: 32 },
    { name: "space", word: "space", size: 1 },
]

has_class : U64, U64 -> Bool
has_class = |mask, i| U64.bitwise_and(shr(mask, i), 1) == 1

pool : U64 -> U64
pool = |mask| List.fold(List.map_with_index(classes, |c, i| if has_class(mask, i) { c.size } else { 0 }), 0, |sum, n| sum + n)

class_list : U64, (Class -> Str) -> List(Str)
class_list = |mask, pick| List.join(List.map_with_index(classes, |c, i| {
    named = [pick(c)]
    none = []
    if has_class(mask, i) { named } else { none }
}))

class_bit : Str -> U64
class_bit = |word| match lower(word) {
    "lower" => 1
    "lowercase" => 1
    "upper" => 2
    "uppercase" => 2
    "digits" => 4
    "digit" => 4
    "symbols" => 8
    "symbol" => 8
    "space" => 16
    "all" => 15
    _ => 0
}

## The class bit of one printable ASCII byte.
byte_class : U8 -> U64
byte_class = |b| if b >= 97 and b <= 122 { 1 } else if b >= 65 and b <= 90 { 2 } else if b >= 48 and b <= 57 { 4 } else if b == 32 { 16 } else { 8 }

## The EFF large wordlist (CC BY 3.0 US, Electronic Frontier Foundation), in dice order.
eff_words : List(Str)
eff_words = List.join(List.map(eff_chunks, |chunk| Str.split_on(chunk, " ")))

## One word of the list by its dice-order index, found chunk by chunk so no
## shared copy of the whole list is needed.
word_at : U64 -> Str
word_at = |i| {
    found = List.fold(eff_chunks, { skip: i, pick: "?", seen: Bool.False }, |acc, chunk| {
        if acc.seen {
            acc
        } else {
            parts = Str.split_on(chunk, " ")
            if acc.skip < List.len(parts) { { skip: 0, pick: List.get(parts, acc.skip) ?? "?", seen: Bool.True } } else { { ..acc, skip: acc.skip - List.len(parts) } }
        }
    })
    found.pick
}

list_size : U64
list_size = 7776

## Five dice for a word number: 0 is 11111 and 7775 is 66666.
dice_text : U64 -> Str
dice_text = |i| {
    digits = List.map([1296, 216, 36, 6, 1], |place| ((i / place) % 6 + 1).to_str())
    Str.join_with(digits, "")
}

# --- the estimate ----------------------------------------------------------------

base_rates : List(U64)
base_rates = [1000, 10000000000]

Found : { bits : U64, head : List(Str) }

estimate_found : Model -> Found
estimate_found = |model| {
    p = pool(model.b)
    chars = if model.a == 1 { "1 character" } else { "${model.a.to_str()} characters" }
    symbols = if p == 1 { "1 symbol" } else { "${p.to_str()} symbols" }
    names = Str.join_with(class_list(model.b, |c| c.name), ", ")
    { bits: model.a * log2_fixed(p), head: ["${chars} from ${symbols}: ${names}"] }
}

phrase_found : Model -> Found
phrase_found = |model| {
    phrase = Str.join_with(List.map(model.words, word_at), " ")
    count = List.len(model.words)
    { bits: count * log2_fixed(list_size), head: ["Passphrase: ${phrase}", "${count.to_str()} words from the 7,776-word EFF list"] }
}

dice_found : Model -> Found
dice_found = |model| {
    { bits: log2_fixed(list_size), head: ["Dice ${dice_text(model.a)}: ${word_at(model.a)}", "One word from the 7,776-word EFF list"] }
}

found_bits : Model -> U64
found_bits = |model| if model.mode == 1 { estimate_found(model).bits } else if model.mode == 2 { phrase_found(model).bits } else { dice_found(model).bits }

lines : Model -> List(Str)
lines = |model| {
    if model.mode == 0 {
        if model.phase == 1 {
            lo = model.target
            owed = if model.debt > 0 { "  Debt: ${model.debt.to_str()}" } else { "" }
            ["Round ${model.round.to_str()}: land ${lo.to_str()}-${(lo + span_bits(model.round)).to_str()} bits", "Moves left: ${model.moves.to_str()}  Score: ${model.score.to_str()}  Best: ${model.best.to_str()}${owed}"]
        } else {
            []
        }
    } else {
        found = if model.mode == 1 { estimate_found(model) } else if model.mode == 2 { phrase_found(model) } else { dice_found(model) }
        if model.phase == 1 {
            lo = model.target
            hi = lo + span_bits(model.round)
            whole = shr(found.bits, frac)
            band = if whole < lo { "below" } else { "above" }
            owed = if model.debt > 0 { "  Debt: ${model.debt.to_str()}" } else { "" }
            List.join([found.head, ["Challenge: ${band} the ${lo.to_str()}-${hi.to_str()} bit window (exact entropy hidden until the round ends)", "Moves left: ${model.moves.to_str()}  Score: ${model.score.to_str()}  Best: ${model.best.to_str()}${owed}"]])
        } else {
            b = found.bits
            shown = bits_text(b)
            rates = if model.rate > 0 { List.append(base_rates, model.rate) } else { base_rates }
            entropy = "Entropy: ${shown} bits, about 2^${shown} guesses"
            timing = List.map(rates, |r| "At ${grouped(r)} guesses a second, trying every guess takes ${duration(b, r)}")
            List.join([found.head, [entropy], timing])
        }
    }
}

# --- challenge -------------------------------------------------------------------

## Escalation: the window climbs 15 bits a round to a 140-bit base (so it
## stays reachable: a 12-word passphrase is 155 bits), narrows to 5 bits,
## and the move budget shrinks, so later rounds are not the first replayed
## and no round is impossible. Each attempt also shifts the window by an
## offset from the attempt count, which reset and reseeding do not rewind,
## so a memorised command or a chosen seed does not fix the window; the
## window itself is always shown, since sizing to it is the game.
base_bits : U64 -> U64
base_bits = |round| 50 + 15 * (if round >= 7 { 6 } else if round >= 1 { round - 1 } else { 0 })

span_bits : U64 -> U64
span_bits = |round| if round <= 2 { 20 } else if round <= 4 { 15 } else if round <= 6 { 10 } else if round <= 8 { 8 } else { 5 }

move_budget : U64 -> U64
move_budget = |round| if round <= 2 { 6 } else if round <= 4 { 5 } else if round <= 6 { 4 } else { 3 }

## Loss/forfeit penalty: 30 in round 1, rising 5 a round to a 60 cap.
penalty_for : U64 -> U64
penalty_for = |round| if round >= 7 { 60 } else if round >= 1 { 30 + 5 * (round - 1) } else { 30 }

start_round : Model -> Model
start_round = |model| {
    tries = model.tries + 1
    lo = base_bits(model.round) + ((tries * 37 + model.round * 17) % 11)
    hi = lo + span_bits(model.round)
    budget = move_budget(model.round)
    owed = if model.debt > 0 { ", debt ${model.debt.to_str()} to repay" } else { "" }
    { ..model, mode: 0, a: 0, b: 0, words: [], phase: 1, moves: budget, target: lo, tries: tries, hinted: 0, ok: Bool.True, message: "Round ${model.round.to_str()}: land ${lo.to_str()}-${hi.to_str()} bits in ${budget.to_str()} moves. Estimate, check, phrase, dice, example and stronger each spend a move; exact entropy is hidden until the round ends. Score ${model.score.to_str()}${owed}." }
}

## Scores a result-producing command. Outside a live round it is a plain
## tool result; inside one it spends a move, wins inside the window, and
## loses when the budget runs out. Invalid results spend nothing.
finish_move : Model, Model -> Model
finish_move = |before, result| {
    if before.phase != 1 or !result.ok {
        result
    } else {
        left = if before.moves > 0 { before.moves - 1 } else { 0 }
        lo = before.target
        hi = lo + span_bits(before.round)
        whole = shr(found_bits(result), frac)
        if whole >= lo and whole <= hi {
            points = 100 + left * 20 + (hi - whole) * 2
            repaid = if before.debt >= points { points } else { before.debt }
            new_score = before.score + (points - repaid)
            new_debt = before.debt - repaid
            owed = if new_debt > 0 { ", debt ${new_debt.to_str()} still to repay" } else if repaid > 0 { " (${repaid.to_str()} repaid debt)" } else { "" }
            { ..result, score: new_score, debt: new_debt, best: if new_score > before.best { new_score } else { before.best }, round: before.round + 1, moves: left, phase: 2, hinted: 0, ok: Bool.True, message: "WIN! ${whole.to_str()} bits landed in the ${lo.to_str()}-${hi.to_str()} window. +${points.to_str()} points, score ${new_score.to_str()}${owed}. Press next for round ${(before.round + 1).to_str()}." }
        } else if left == 0 {
            penalty = penalty_for(before.round)
            charged = apply_penalty(before, penalty)
            band = if whole < lo { "below" } else { "above" }
            owed = if charged.debt > 0 { ", debt ${charged.debt.to_str()} to repay from future wins" } else { "" }
            { ..result, score: charged.score, debt: charged.debt, moves: 0, phase: 3, hinted: 0, ok: Bool.True, message: "LOSE: out of moves, last result ${band} the ${lo.to_str()}-${hi.to_str()} window (-${penalty.to_str()} points, score ${charged.score.to_str()}${owed}). Exact entropy is shown again. Press next to retry round ${before.round.to_str()}." }
        } else {
            band = if whole < lo { "Below" } else { "Above" }
            { ..result, moves: left, ok: Bool.True, message: "${band} the ${lo.to_str()}-${hi.to_str()} window. ${left.to_str()} moves left; exact entropy stays hidden until the round ends." }
        }
    }
}

# --- commands --------------------------------------------------------------------

## The line without its final LF or CRLF.
line_bytes : Str -> List(U8)
line_bytes = |raw| {
    bytes = Str.to_utf8(raw)
    if (List.last(bytes) ?? 0) == 10 {
        body = List.drop_last(bytes, 1)
        if (List.last(body) ?? 0) == 13 { List.drop_last(body, 1) } else { body }
    } else {
        bytes
    }
}

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

## Where the word check starts in the line, ignoring case.
check_at : List(U8), U64 -> U64
check_at = |bytes, i| {
    if i + 5 > List.len(bytes) {
        List.len(bytes)
    } else if List.map(List.take_first(List.drop_first(bytes, i), 5), lower_byte) == Str.to_utf8("check") {
        i
    } else {
        check_at(bytes, i + 1)
    }
}

## check reads the raw text after the word check and one space or tab. The
## password itself is never kept: only its length and character classes are.
check : Model, Str -> Model
check = |model, raw| {
    bytes = line_bytes(raw)
    rest = List.drop_first(bytes, check_at(bytes, 0) + 5)
    secret = List.drop_first(rest, 1)
    if List.is_empty(rest) or List.is_empty(secret) {
        refuse(model, "Give a password after check, such as check correct horse.")
    } else if !List.all(secret, |b| b >= 32 and b <= 126) {
        refuse(model, "Use printable ASCII letters, digits, symbols and spaces only.")
    } else if List.len(secret) > 128 {
        refuse(model, "Check at most 128 characters.")
    } else {
        estimate(model, List.len(secret), List.fold(secret, 0, |mask, b| U64.bitwise_or(mask, byte_class(b))))
    }
}

## Draws `count` words, each the generator's next value modulo 7,776.
draw : Model, U64 -> Model
draw = |model, count| {
    out = List.fold(List.repeat(0, count), { r: model.rng, picked: [] }, |acc, _k| {
        r1 = Rng.step(acc.r)
        next = { r: r1, picked: List.append(acc.picked, r1 % list_size) }
        next
    })
    { ..model, rng: out.r, drawn: List.append(model.drawn, count), mode: 2, words: out.picked, ok: Bool.True, message: note }
}

## Canonical command name for a typed word: case-insensitive, with aliases,
## so buttons, the text box and a terminal all drive the same commands.
canonical : Str -> Str
canonical = |word| match lower(word) {
    "passphrase" => "phrase"
    "up" => "stronger"
    "level" => "stronger"
    "play" => "challenge"
    "start" => "challenge"
    "continue" => "next"
    "clue" => "hint"
    "restart" => "reset"
    "clear" => "reset"
    "est" => "estimate"
    other => other
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = canonical(Commands.arg(words, 0))
    count = List.len(words)
    round_over = model.phase == 2 or model.phase == 3
    if count == 0 {
        refuse(model, "Type a command, such as challenge, phrase, or estimate 12 all. Enter help for the full list.")
    } else if command == "help" {
        if count == 1 { { ..model, ok: Bool.True, message: "${more} ${help}" } } else { refuse(model, "Use help on its own; extra words change nothing.") }
    } else if command == "reset" {
        if count == 1 { reset_model(model) } else { refuse(model, "Use reset on its own; extra words change nothing and nothing was wiped.") }
    } else if command == "example" {
        if count != 1 {
            refuse(model, "Use example on its own; extra words change nothing.")
        } else if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else {
            finish_move(model, estimate(model, 12, 15))
        }
    } else if command == "challenge" {
        if count != 1 {
            refuse(model, "Use challenge on its own; extra words change nothing.")
        } else if model.phase == 1 {
            refuse(model, "Round ${model.round.to_str()} is already live with ${model.moves.to_str()} moves left. Finish it, or reset to forfeit it.")
        } else if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else {
            start_round(model)
        }
    } else if command == "next" {
        if count != 1 {
            refuse(model, "Use next on its own; extra words change nothing.")
        } else if round_over {
            start_round(model)
        } else if model.phase == 1 {
            refuse(model, "Round ${model.round.to_str()} is still live with ${model.moves.to_str()} moves left; next unlocks when it ends.")
        } else {
            refuse(model, "No round to advance. Press challenge to start round ${model.round.to_str()}.")
        }
    } else if command == "hint" {
        if count != 1 {
            refuse(model, "Use hint on its own; extra words change nothing.")
        } else if model.phase != 1 {
            refuse(model, "Hints only work in a live round. Press challenge first.")
        } else if model.hinted == 1 {
            refuse(model, "This round's hint is already bought; a second one would say the same and charge again, so it is refused.")
        } else if model.score < 15 {
            refuse(model, "A hint costs 15 points and your score is ${model.score.to_str()}; hints are never free. Win a round first.")
        } else {
            lo = model.target
            { ..model, score: model.score - 15, hinted: 1, ok: Bool.True, message: "Hint (-15 points, score ${(model.score - 15).to_str()}): one passphrase word is about 12.9 bits, one all-class character about 6.6 bits, one lowercase character about 4.7 bits. Aim just past ${lo.to_str()} bits; overshooting wastes a move." }
        }
    } else if command == "estimate" {
        if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else if count < 3 {
            refuse(model, "Give estimate <length> <classes>, such as estimate 12 all.")
        } else {
            length = number(Commands.arg(words, 1))
            named = List.drop_first(words, 2)
            unknown = List.keep_if(named, |w| class_bit(w) == 0)
            mask = List.fold(named, 0, |m, w| U64.bitwise_or(m, class_bit(w)))
            if length < 1 or length > 200 {
                refuse(model, "Give a length from 1 to 200 characters.")
            } else if !List.is_empty(unknown) {
                bad = List.first(unknown) ?? ""
                refuse(model, "Classes are lower, upper, digits, symbols, space or all, not ${bad}.")
            } else {
                finish_move(model, estimate(model, length, mask))
            }
        }
    } else if command == "phrase" {
        if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else if count > 2 {
            refuse(model, "Use phrase or phrase <3-12> with no extra words.")
        } else {
            size = if count == 1 { 5 } else { number(Commands.arg(words, 1)) }
            if size < 3 or size > 12 {
                refuse(model, "Draw from 3 to 12 words.")
            } else {
                finish_move(model, draw(model, size))
            }
        }
    } else if command == "dice" {
        if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else if count != 2 {
            refuse(model, "Give dice <five dice 1-6> with no extra words, such as dice 16655.")
        } else {
            bytes = Str.to_utf8(Commands.arg(words, 1))
            if List.len(bytes) == 5 and List.all(bytes, |b| b >= 49 and b <= 54) {
                index = List.fold(bytes, 0, |n, b| n * 6 + (b - 49).to_u64())
                finish_move(model, { ..model, mode: 3, a: index, words: [], ok: Bool.True, message: "Roll five dice for each word to pick a passphrase nobody can reproduce." })
            } else {
                refuse(model, "Give five dice from 1 to 6, such as dice 16655.")
            }
        }
    } else if command == "stronger" {
        if count != 1 {
            refuse(model, "Use stronger on its own; extra words change nothing.")
        } else if round_over {
            refuse(model, "The round is over. Press next to play on, or reset to return to the tool.")
        } else if model.mode == 1 {
            if model.a >= 200 {
                refuse(model, "Already at the 200-character maximum.")
            } else {
                finish_move(model, estimate(model, if model.a + 4 > 200 { 200 } else { model.a + 4 }, model.b))
            }
        } else if model.mode == 2 {
            if List.len(model.words) >= 12 {
                refuse(model, "Already at the 12-word maximum.")
            } else {
                finish_move(model, draw(model, List.len(model.words) + 1))
            }
        } else if model.mode == 3 {
            finish_move(model, draw(model, 5))
        } else {
            finish_move(model, estimate(model, 16, 15))
        }
    } else if command == "seed" {
        if count != 2 {
            refuse(model, "Give seed <n> with no extra words.")
        } else if model.phase != 0 {
            refuse(model, "Seed is locked during a round, so a passphrase cannot be rerolled. Reset to return to the tool first.")
        } else {
            start = number(Commands.arg(words, 1))
            cleared = if model.mode == 2 { 0 } else { model.mode }
            if start == bad_number {
                refuse(model, "Give a seed from 0 to 9999999999999999 (up to 16 digits).")
            } else {
                { ..model, seed: start, rng: start, drawn: [], mode: cleared, words: [], ok: Bool.True, message: "Seeded the passphrase generator with ${start.to_str()}. Anyone with the seed can draw the same words." }
            }
        }
    } else if command == "rate" {
        if count != 2 {
            refuse(model, "Give rate <guesses a second> with no extra words.")
        } else if model.phase != 0 {
            refuse(model, "Rate is locked during a round, like seed, so setup cannot be changed mid-round for free. Reset to return to the tool first.")
        } else {
            rate = number(Commands.arg(words, 1))
            if rate < 1 or rate > 1000000000000000 {
                refuse(model, "Give a rate from 1 to 1,000,000,000,000,000 guesses a second.")
            } else {
                { ..model, rate: rate, ok: Bool.True, message: "Added ${grouped(rate)} guesses a second." }
            }
        }
    } else {
        refuse(model, "Unknown command '${command}'. ${more}")
    }
}

# --- snapshots -------------------------------------------------------------------

## Tamper-evident checksum over the snapshot body and every game field, so a
## hand-edited score line does not restore. Shift/xor only: no overflow.
## This is tamper-evidence, not a secret: restore also bounds every field to
## a reachable state (below), so even a recomputed checksum cannot mint a
## score no sequence of wins could have produced.
game_check : Str, Model -> U64
game_check = |body, m| {
    text = "${body}|${m.score.to_str()}|${m.best.to_str()}|${m.round.to_str()}|${m.phase.to_str()}|${m.moves.to_str()}|${m.target.to_str()}|${m.tries.to_str()}|${m.debt.to_str()}|${m.hinted.to_str()}"
    hashed = List.fold(Str.to_utf8(text), 1469598103934665603, |h, b| {
        turned = U64.bitwise_xor(shl(h, 7), shr(h, 57))
        U64.bitwise_xor(turned, b.to_u64() + 1)
    })
    hashed % 1000000000000
}

## The seed, any extra rate, each passphrase drawn since the seed, then the
## estimate or dice shown. Never a password: check is kept as an estimate.
## Legacy snapshots (tool mode, challenge never played) are byte-identical
## to before. Two additive lines only: `clear` when reset kept the generator
## history but cleared the result, and a checksummed `game` line once a
## challenge has been attempted (attempts/debt included, so forfeiting at
## score 0 cannot be snapshot-erased either).
snapshot : Model -> Str
snapshot = |model| {
    rate = if model.rate > 0 { ["rate ${model.rate.to_str()}"] } else { [] }
    phrases = List.map(model.drawn, |k| "phrase ${k.to_str()}")
    shown =
        if model.mode == 1 {
            canon = Str.join_with(class_list(model.b, |c| c.word), " ")
            ["estimate ${model.a.to_str()} ${canon}"]
        } else if model.mode == 3 {
            ["dice ${dice_text(model.a)}"]
        } else if model.mode == 2 {
            []
        } else if !List.is_empty(model.drawn) {
            ["clear"]
        } else {
            []
        }
    body = Str.join_with(List.join([["seed ${model.seed.to_str()}"], rate, phrases, shown]), "\n")
    if model.phase != 0 or model.score > 0 or model.best > 0 or model.round > 1 or model.tries > 0 or model.debt > 0 {
        check_sum = game_check(body, model)
        "${body}\ngame ${model.score.to_str()} ${model.best.to_str()} ${model.round.to_str()} ${model.phase.to_str()} ${model.moves.to_str()} ${model.target.to_str()} ${model.tries.to_str()} ${model.debt.to_str()} ${model.hinted.to_str()} ${check_sum.to_str()}"
    } else {
        body
    }
}

## Parses and verifies a trailing game line against the lines before it.
## Bounds are reachable-state invariants, not just sizes: a win pays at most
## 240 (100 + 5 spare moves * 20 + 20 span bits * 2) and advances the round,
## so score and best are at most 240 * (round - 1); moves fit the phase and
## that round's budget (a live round has at least 1, so it cannot be forged
## into a 0-move round that still wins); the target is a capped base plus
## its offset; debt only exists when the score is 0 and is at most one
## capped penalty per attempt; a hint flag only exists in a live round; a
## finished round still shows its result.
restore_game : Model, Str, Str -> { model : Model, good : Bool }
restore_game = |model, entry, body| {
    parts = Str.split_on(entry, " ")
    score = number(List.get(parts, 1) ?? "")
    best = number(List.get(parts, 2) ?? "")
    round = number(List.get(parts, 3) ?? "")
    phase = number(List.get(parts, 4) ?? "")
    moves = number(List.get(parts, 5) ?? "")
    target = number(List.get(parts, 6) ?? "")
    tries = number(List.get(parts, 7) ?? "")
    debt = number(List.get(parts, 8) ?? "")
    hinted = number(List.get(parts, 9) ?? "")
    check_sum = number(List.get(parts, 10) ?? "")
    candidate = { ..model, score: score, best: best, round: round, phase: phase, moves: moves, target: target, tries: tries, debt: debt, hinted: hinted }
    win_cap = if round >= 1 and round <= 10000 { 240 * (round - 1) } else { 0 }
    moves_ok =
        if phase == 0 or phase == 3 {
            moves == 0
        } else if phase == 1 {
            moves >= 1 and moves <= move_budget(round)
        } else if phase == 2 {
            round >= 2 and moves < move_budget(round - 1)
        } else {
            Bool.False
        }
    tries_ok = tries <= 100000 and (if phase == 1 or phase == 3 { tries >= round } else { tries + 1 >= round })
    fresh_ok = tries > 0 or (phase == 0 and round == 1 and score == 0 and best == 0 and debt == 0 and hinted == 0 and target == 50)
    valid = List.len(parts) == 11 and round >= 1 and round <= 10000 and phase <= 3 and score <= win_cap and best >= score and best <= win_cap and moves_ok and target >= 50 and target <= 150 and tries_ok and debt <= 60 * tries and (debt == 0 or score == 0) and hinted <= 1 and (hinted == 0 or phase == 1) and (phase < 2 or model.mode != 0) and fresh_ok and check_sum == game_check(body, candidate)
    if valid {
        owed = if debt > 0 { " Debt ${debt.to_str()} to repay." } else { "" }
        note_text =
            if phase == 1 {
                "Round ${round.to_str()} restored with ${moves.to_str()} moves left. Score ${score.to_str()}.${owed}"
            } else if phase == 2 {
                "Win restored. Score ${score.to_str()}.${owed} Press next for round ${round.to_str()}."
            } else if phase == 3 {
                "Loss restored. Score ${score.to_str()}.${owed} Press next to retry round ${round.to_str()}."
            } else {
                "Score ${score.to_str()} restored; next challenge is round ${round.to_str()}.${owed}"
            }
        { model: { ..candidate, ok: Bool.True, message: note_text }, good: Bool.True }
    } else {
        { model: model, good: Bool.False }
    }
}

## Replays a snapshot's commands; anything else restores the blank estimator.
## Legacy snapshots replay exactly as before: no game line, no clear line,
## tool mode throughout, so no moves are spent and no score appears. The
## entry cap keeps a forged snapshot from making restore replay unbounded
## passphrase draws; a real snapshot has one line per draw plus a few.
restore : Str -> Model
restore = |text| {
    entries = List.map_with_index(Str.split_on(text, "\n"), |entry, i| { entry: entry, i: i })
    total = List.len(entries)
    replayed = List.fold(entries, { model: init(0), good: Bool.True }, |st, item| {
        first = List.first(Str.split_on(item.entry, " ")) ?? ""
        allowed = if item.i == 0 { first == "seed" } else { first == "rate" or first == "phrase" or first == "estimate" or first == "dice" or first == "clear" or first == "game" }
        if !st.good or !allowed or total > 8192 {
            { model: st.model, good: Bool.False }
        } else if first == "game" {
            if item.i + 1 != total {
                { model: st.model, good: Bool.False }
            } else {
                body = Str.join_with(List.map(List.take_first(entries, item.i), |e| e.entry), "\n")
                restore_game(st.model, item.entry, body)
            }
        } else {
            next = update(st.model, 1, item.entry)
            if next.ok { { model: next, good: Bool.True } } else { { model: st.model, good: Bool.False } }
        }
    })
    if replayed.good { replayed.model } else { init(0) }
}

# --- tests -----------------------------------------------------------------------

run : List(Str) -> Model
run = |commands| List.fold(commands, init(0), |m, command| update(m, 1, command))

expect log2_fixed(94) == 7037936188
expect log2_fixed(7776) == 13877911752
expect log2_fixed(1) == 0

expect {
    m = run(["example"])
    lines(m) == ["12 characters from 94 symbols: lowercase, uppercase, digits, symbols", "Entropy: 78.7 bits, about 2^78.7 guesses", "At 1,000 guesses a second, trying every guess takes more than a trillion years", "At 10,000,000,000 guesses a second, trying every guess takes about 1.5 million years"] and m.message == note
}

expect {
    m = run(["phrase"])
    lines(m) == ["Passphrase: pluck banana absentee idealism prognosis", "5 words from the 7,776-word EFF list", "Entropy: 64.6 bits, about 2^64.6 guesses", "At 1,000 guesses a second, trying every guess takes about 900 million years", "At 10,000,000,000 guesses a second, trying every guess takes about 90 years"] and snapshot(m) == "seed 0\nphrase 5"
}

expect lines(run(["dice 16655"])) == ["Dice 16655: contusion", "One word from the 7,776-word EFF list", "Entropy: 12.9 bits, about 2^12.9 guesses", "At 1,000 guesses a second, trying every guess takes about 7 seconds", "At 10,000,000,000 guesses a second, trying every guess takes less than a second"]

expect lines(run(["estimate 8 lower"])) == ["8 characters from 26 symbols: lowercase", "Entropy: 37.6 bits, about 2^37.6 guesses", "At 1,000 guesses a second, trying every guess takes about 6 years", "At 10,000,000,000 guesses a second, trying every guess takes about 20 seconds"]

# check keeps only the length and the classes, never the password.
expect {
    m = run(["check Tr0ub4dor&3"])
    lines(m) == ["11 characters from 94 symbols: lowercase, uppercase, digits, symbols", "Entropy: 72.1 bits, about 2^72.1 guesses", "At 1,000 guesses a second, trying every guess takes about 160 billion years", "At 10,000,000,000 guesses a second, trying every guess takes about 16 thousand years"] and snapshot(m) == "seed 0\nestimate 11 lower upper digits symbols" and !Str.contains(records(m), "Tr0ub4dor")
}

expect {
    m = run(["CHECK  correct horse "])
    List.first(lines(m)) == Ok("15 characters from 27 symbols: lowercase, space") and snapshot(m) == "seed 0\nestimate 15 lower space"
}

expect List.first(lines(run(["seed 42", "phrase 6", "phrase 4"]))) == Ok("Passphrase: muscular clanking activist mute")

expect lines(run(["rate 1000000", "estimate 1 space"])) == ["1 character from 1 symbol: space", "Entropy: 0.0 bits, about 2^0.0 guesses", "At 1,000 guesses a second, trying every guess takes less than a second", "At 10,000,000,000 guesses a second, trying every guess takes less than a second", "At 1,000,000 guesses a second, trying every guess takes less than a second"]

expect run(["check"]).message == "Give a password after check, such as check correct horse."
expect run(["check "]).ok == Bool.False
expect run(["check café"]).message == "Use printable ASCII letters, digits, symbols and spaces only."
expect run(["estimate 0 lower"]).message == "Give a length from 1 to 200 characters."
expect run(["estimate 5 lower vowels"]).message == "Classes are lower, upper, digits, symbols, space or all, not vowels."
expect run(["phrase 2"]).message == "Draw from 3 to 12 words."
expect run(["dice 16675"]).message == "Give five dice from 1 to 6, such as dice 16655."
expect run(["rate 0"]).message == "Give a rate from 1 to 1,000,000,000,000,000 guesses a second."
expect run(["bogus"]).ok == Bool.False and Str.contains(run(["bogus"]).message, "Unknown command 'bogus'")

expect {
    text = snapshot(run(["seed 42", "rate 5000", "phrase 6", "phrase 4", "dice 66666"]))
    text == "seed 42\nrate 5000\nphrase 6\nphrase 4\ndice 66666" and lines(restore(text)) == ["Dice 66666: zoom", "One word from the 7,776-word EFF list", "Entropy: 12.9 bits, about 2^12.9 guesses", "At 1,000 guesses a second, trying every guess takes about 7 seconds", "At 10,000,000,000 guesses a second, trying every guess takes less than a second", "At 5,000 guesses a second, trying every guess takes about 1 second"]
}

expect snapshot(restore("phrase 5")) == "seed 0"
expect snapshot(restore("seed 3\ncheck hunter2")) == "seed 0"
expect List.len(eff_words) == 7776 and word_at(0) == "abacus" and word_at(7775) == "zoom"

# stronger levels up estimate/phrase/dice/blank; verdict grades; buttons declared.
expect {
    up = run(["estimate 8 lower", "stronger"])
    ph = run(["phrase 5", "stronger"])
    blank = run(["stronger"])
    weak = run(["check abc"])
    up.a == 12 and List.len(ph.words) == 6 and blank.mode == 1 and blank.a == 16 and
        Str.contains(view(weak), "DANGER weak") and
        Str.contains(view(up), "Buttons: [stronger]") and
        Str.contains(view(init(0)), "Goal: reach 80+ bits") and
        snapshot(restore(snapshot(up))) == snapshot(up)
}

# Challenge win to completion, then next round escalates and wins again.
# First attempt's window is 60-80, round 2's is 74-94: the offset varies
# per attempt, so the round-1 winning command does not win round 2.
expect {
    won = run(["challenge", "estimate 10 all"])
    round_two = run(["challenge", "estimate 10 all", "next"])
    won_again = run(["challenge", "estimate 10 all", "next", "estimate 12 all"])
    stale = run(["challenge", "estimate 10 all", "next", "estimate 10 all"])
    won.phase == 2 and won.round == 2 and won.score == 230 and won.best == won.score and
        Str.contains(view(won), "Buttons: [next] [help] [reset]") and
        Str.contains(view(won), "WIN") and
        round_two.phase == 1 and round_two.round == 2 and round_two.moves == 6 and
        Str.contains(view(round_two), "GOAL: land 74-94 bits") and
        Str.contains(view(round_two), "Buttons: [stronger] [phrase] [hint] [help] [reset]") and
        stale.phase == 1 and stale.moves == 5 and
        won_again.phase == 2 and won_again.round == 3 and won_again.score == 462
}

# Challenge loss to completion: budget spent below the window, next retries
# the same round, and the retry can still be won.
expect {
    lost = run(["challenge", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower"])
    retry = run(["challenge", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "next"])
    recovered = run(["challenge", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "estimate 1 lower", "next", "phrase"])
    lost.phase == 3 and lost.moves == 0 and lost.score == 0 and lost.debt == 30 and lost.round == 1 and
        Str.contains(view(lost), "LOSE") and
        Str.contains(view(lost), "debt 30 to repay") and
        Str.contains(view(lost), "Buttons: [next]") and
        retry.phase == 1 and retry.round == 1 and retry.moves == 6 and retry.target == 53 and
        recovered.phase == 2 and recovered.score == 188 and recovered.debt == 0
}

# Exact entropy is hidden in a live round and revealed when it ends;
# overshooting also spends a move without winning.
expect {
    live = run(["challenge", "estimate 1 lower"])
    over = run(["challenge", "estimate 200 all"])
    !Str.contains(view(live), "Entropy:") and Str.contains(view(live), "below the 60-80 bit window") and
        live.moves == 5 and over.phase == 1 and over.moves == 5 and
        Str.contains(view(over), "above the 60-80 bit window") and
        Str.contains(view(run(["estimate 1 lower"])), "Entropy:")
}

# Hint is never free: refused at score 0, charged once after a win, and a
# repeat in the same round is refused instead of charging again. The hint
# button is only declared when it can actually be bought.
expect {
    broke = run(["challenge", "hint"])
    won = run(["challenge", "estimate 10 all", "next"])
    hinted = run(["challenge", "estimate 10 all", "next", "hint"])
    again = run(["challenge", "estimate 10 all", "next", "hint", "hint"])
    broke.ok == Bool.False and broke.score == 0 and broke.moves == 6 and
        !Str.contains(view(run(["challenge"])), "[hint]") and
        hinted.ok and hinted.score == won.score - 15 and hinted.moves == won.moves and
        !again.ok and again.score == hinted.score and
        !Str.contains(view(hinted), "[hint]")
}

# Extra words never wipe or act; invalid input spends no move and says why.
expect {
    kept = run(["estimate 8 lower", "reset now"])
    live = run(["challenge", "phrase 5 extra", "stronger now", "seed 9", "dice 11111 extra"])
    kept.mode == 1 and kept.a == 8 and !kept.ok and
        live.phase == 1 and live.moves == 6 and live.mode == 0 and !live.ok and
        !run(["help now"]).ok and !run(["example now"]).ok and !run(["next"]).ok and
        Str.contains(run(["phrase 5 extra"]).message, "no extra words")
}

# Reset keeps setup and score and continues the generator, so the next
# phrase is not an identical replay; forfeiting a live round is penalised.
expect {
    first = run(["rate 5000", "phrase"])
    cleared = run(["rate 5000", "phrase", "reset"])
    second = run(["rate 5000", "phrase", "reset", "phrase"])
    forfeit = run(["challenge", "estimate 10 all", "next", "reset"])
    cleared.mode == 0 and cleared.rate == 5000 and List.len(cleared.drawn) == 1 and
        second.words != first.words and
        snapshot(restore(snapshot(cleared))) == snapshot(cleared) and
        restore(snapshot(cleared)).mode == 0 and
        forfeit.phase == 0 and forfeit.round == 2 and forfeit.score == 195 and
        Str.contains(forfeit.message, "forfeited")
}

# Case-insensitive aliases drive the same commands as the buttons.
expect {
    aliased = run(["PLAY", "Estimate 10 ALL"])
    upped = run(["challenge", "UP"])
    aliased.phase == 2 and upped.phase == 1 and upped.moves == 5 and
        run(["PassPhrase"]).mode == 2 and run(["RESTART"]).mode == 0 and
        Str.contains(view(init(0)), "Buttons: [example] [phrase] [challenge] [help] [reset]") and
        Str.contains(view(run(["challenge"])), "Buttons: [stronger] [phrase] [help] [reset]")
}

# Legacy snapshots restore byte-identically with no score invented; game
# snapshots round-trip, and a tampered score line restores the blank tool.
expect {
    legacy = "seed 42\nrate 5000\nphrase 6\nphrase 4\ndice 66666"
    restored_legacy = restore(legacy)
    won = run(["challenge", "estimate 10 all"])
    restored_won = restore(snapshot(won))
    restored_legacy.score == 0 and restored_legacy.phase == 0 and snapshot(restored_legacy) == legacy and
        restored_won.score == won.score and restored_won.phase == 2 and restored_won.round == 2 and
        snapshot(restored_won) == snapshot(won) and
        snapshot(restore("seed 0\ngame 999 999 9 2 0 74 9 0 0 123")) == "seed 0" and
        snapshot(restore("seed 0\ngame 999 999 9 2 0 74 9 0 0 123\nphrase 5")) == "seed 0"
}


# Window-shopping is not free: forfeiting at score 0 banks debt, the next
# attempt's window differs, reseeding does not rewind the attempt count,
# and the debt/attempts survive a snapshot instead of being erased by it.
expect {
    quit = run(["challenge", "reset"])
    again = run(["challenge", "reset", "challenge"])
    reseeded = run(["challenge", "reset", "seed 42", "challenge"])
    repaid = run(["challenge", "reset", "challenge", "phrase"])
    quit.phase == 0 and quit.score == 0 and quit.debt == 30 and quit.tries == 1 and
        again.target == 53 and again.debt == 30 and
        reseeded.target == again.target and reseeded.tries == 2 and
        repaid.phase == 2 and repaid.score == 188 and repaid.debt == 0 and
        restore(snapshot(quit)).debt == 30 and restore(snapshot(quit)).tries == 1 and
        snapshot(restore(snapshot(quit))) == snapshot(quit)
}

# No mid-round oracle or free setup change: rate and seed are locked,
# help and junk reveal no exact bits and spend no move, and the snapshot
# only restates the player's own estimate parameters.
expect {
    live = run(["challenge", "estimate 1 lower", "rate 5", "seed 9", "bogus", "help"])
    live.phase == 1 and live.moves == 5 and live.rate == 0 and live.seed == 0 and
        live.score == 0 and live.target == 60 and
        !Str.contains(view(live), "Entropy:") and
        Str.contains(snapshot(live), "estimate 1 lower")
}

# Buttons stay verbatim and state-valid at the stronger caps, in the tool
# and in a live round.
expect {
    capped_tool = run(["estimate 200 all"])
    capped_phrase = run(["phrase 12"])
    capped_live = run(["challenge", "estimate 200 all"])
    !Str.contains(view(capped_tool), "[stronger]") and
        Str.contains(view(capped_tool), "Buttons: [phrase] [example] [challenge] [help] [reset]") and
        !Str.contains(view(capped_phrase), "[stronger]") and
        capped_live.phase == 1 and !Str.contains(view(capped_live), "[stronger]") and
        Str.contains(view(capped_live), "Buttons: [phrase] [help] [reset]")
}

# Escalation caps out reachable instead of climbing past every result:
# base 140, span 5, budget 3, penalty 60, however high the round goes.
expect {
    late = start_round({ ..init(0), round: 9, tries: 8 })
    base_bits(100) == 140 and span_bits(100) == 5 and move_budget(100) == 3 and
        penalty_for(1) == 30 and penalty_for(100) == 60 and
        late.target >= 140 and late.target <= 150 and late.moves == 3
}

# Forged game lines fail on reachable-state bounds even with a correctly
# recomputed checksum: an impossible score, a live round with 0 moves
# (which would otherwise still win), a win in round 1, and debt alongside
# a positive score all restore the blank tool.
expect {
    rich = { ..init(0), mode: 1, a: 10, b: 15, score: 999, best: 999, round: 2, phase: 2, target: 74, tries: 1 }
    frozen = { ..init(0), score: 0, best: 0, round: 1, phase: 1, moves: 0, target: 60, tries: 1 }
    early_win = { ..init(0), mode: 1, a: 10, b: 15, score: 0, best: 0, round: 1, phase: 2, target: 60, tries: 1 }
    owing = { ..init(0), score: 10, best: 10, round: 2, phase: 0, target: 60, tries: 2, debt: 30 }
    forge = |m| "seed 0\nestimate 10 lower upper digits symbols\ngame ${m.score.to_str()} ${m.best.to_str()} ${m.round.to_str()} ${m.phase.to_str()} ${m.moves.to_str()} ${m.target.to_str()} ${m.tries.to_str()} ${m.debt.to_str()} ${m.hinted.to_str()} ${game_check("seed 0\nestimate 10 lower upper digits symbols", m).to_str()}"
    snapshot(restore(forge(rich))) == "seed 0" and
        snapshot(restore(forge(frozen))) == "seed 0" and
        snapshot(restore(forge(early_win))) == "seed 0" and
        snapshot(restore(forge(owing))) == "seed 0"
}


eff_chunks : List(Str)
eff_chunks = [
    "abacus abdomen abdominal abide abiding ability ablaze able abnormal abrasion abrasive abreast",
    "abridge abroad abruptly absence absentee absently absinthe absolute absolve abstain abstract",
    "absurd accent acclaim acclimate accompany account accuracy accurate accustom acetone achiness",
    "aching acid acorn acquaint acquire acre acrobat acronym acting action activate activator active",
    "activism activist activity actress acts acutely acuteness aeration aerobics aerosol aerospace",
    "afar affair affected affecting affection affidavit affiliate affirm affix afflicted affluent",
    "afford affront aflame afloat aflutter afoot afraid afterglow afterlife aftermath aftermost",
    "afternoon aged ageless agency agenda agent aggregate aghast agile agility aging agnostic agonize",
    "agonizing agony agreeable agreeably agreed agreeing agreement aground ahead ahoy aide aids aim",
    "ajar alabaster alarm albatross album alfalfa algebra algorithm alias alibi alienable alienate",
    "aliens alike alive alkaline alkalize almanac almighty almost aloe aloft aloha alone alongside",
    "aloof alphabet alright although altitude alto aluminum alumni always amaretto amaze amazingly",
    "amber ambiance ambiguity ambiguous ambition ambitious ambulance ambush amendable amendment",
    "amends amenity amiable amicably amid amigo amino amiss ammonia ammonium amnesty amniotic among",
    "amount amperage ample amplifier amplify amply amuck amulet amusable amused amusement amuser",
    "amusing anaconda anaerobic anagram anatomist anatomy anchor anchovy ancient android anemia",
    "anemic aneurism anew angelfish angelic anger angled angler angles angling angrily angriness",
    "anguished angular animal animate animating animation animator anime animosity ankle annex",
    "annotate announcer annoying annually annuity anointer another answering antacid antarctic",
    "anteater antelope antennae anthem anthill anthology antibody antics antidote antihero antiquely",
    "antiques antiquity antirust antitoxic antitrust antiviral antivirus antler antonym antsy anvil",
    "anybody anyhow anymore anyone anyplace anything anytime anyway anywhere aorta apache apostle",
    "appealing appear appease appeasing appendage appendix appetite appetizer applaud applause apple",
    "appliance applicant applied apply appointee appraisal appraiser apprehend approach approval",
    "approve apricot april apron aptitude aptly aqua aqueduct arbitrary arbitrate ardently area arena",
    "arguable arguably argue arise armadillo armband armchair armed armful armhole arming armless",
    "armoire armored armory armrest army aroma arose around arousal arrange array arrest arrival",
    "arrive arrogance arrogant arson art ascend ascension ascent ascertain ashamed ashen ashes ashy",
    "aside askew asleep asparagus aspect aspirate aspire aspirin astonish astound astride astrology",
    "astronaut astronomy astute atlantic atlas atom atonable atop atrium atrocious atrophy attach",
    "attain attempt attendant attendee attention attentive attest attic attire attitude attractor",
    "attribute atypical auction audacious audacity audible audibly audience audio audition augmented",
    "august authentic author autism autistic autograph automaker automated automatic autopilot",
    "available avalanche avatar avenge avenging avenue average aversion avert aviation aviator avid",
    "avoid await awaken award aware awhile awkward awning awoke awry axis babble babbling babied",
    "baboon backache backboard backboned backdrop backed backer backfield backfire backhand backing",
    "backlands backlash backless backlight backlit backlog backpack backpedal backrest backroom",
    "backshift backside backslid backspace backspin backstab backstage backtalk backtrack backup",
    "backward backwash backwater backyard bacon bacteria bacterium badass badge badland badly badness",
    "baffle baffling bagel bagful baggage bagged baggie bagginess bagging baggy bagpipe baguette",
    "baked bakery bakeshop baking balance balancing balcony balmy balsamic bamboo banana banish",
    "banister banjo bankable bankbook banked banker banking banknote bankroll banner bannister",
    "banshee banter barbecue barbed barbell barber barcode barge bargraph barista baritone barley",
    "barmaid barman barn barometer barrack barracuda barrel barrette barricade barrier barstool",
    "bartender barterer bash basically basics basil basin basis basket batboy batch bath baton bats",
    "battalion battered battering battery batting battle bauble bazooka blabber bladder blade blah",
    "blame blaming blanching blandness blank blaspheme blasphemy blast blatancy blatantly blazer",
    "blazing bleach bleak bleep blemish blend bless blighted blimp bling blinked blinker blinking",
    "blinks blip blissful blitz blizzard bloated bloating blob blog bloomers blooming blooper blot",
    "blouse blubber bluff bluish blunderer blunt blurb blurred blurry blurt blush blustery boaster",
    "boastful boasting boat bobbed bobbing bobble bobcat bobsled bobtail bodacious body bogged boggle",
    "bogus boil bok bolster bolt bonanza bonded bonding bondless boned bonehead boneless bonelike",
    "boney bonfire bonnet bonsai bonus bony boogeyman boogieman book boondocks booted booth bootie",
    "booting bootlace bootleg boots boozy borax boring borough borrower borrowing boss botanical",
    "botanist botany botch both bottle bottling bottom bounce bouncing bouncy bounding boundless",
    "bountiful bovine boxcar boxer boxing boxlike boxy breach breath breeches breeching breeder",
    "breeding breeze breezy brethren brewery brewing briar bribe brick bride bridged brigade bright",
    "brilliant brim bring brink brisket briskly briskness bristle brittle broadband broadcast broaden",
    "broadly broadness broadside broadways broiler broiling broken broker bronchial bronco bronze",
    "bronzing brook broom brought browbeat brownnose browse browsing bruising brunch brunette brunt",
    "brush brussels brute brutishly bubble bubbling bubbly buccaneer bucked bucket buckle buckshot",
    "buckskin bucktooth buckwheat buddhism buddhist budding buddy budget buffalo buffed buffer",
    "buffing buffoon buggy bulb bulge bulginess bulgur bulk bulldog bulldozer bullfight bullfrog",
    "bullhorn bullion bullish bullpen bullring bullseye bullwhip bully bunch bundle bungee bunion",
    "bunkbed bunkhouse bunkmate bunny bunt busboy bush busily busload bust busybody buzz cabana",
    "cabbage cabbie cabdriver cable caboose cache cackle cacti cactus caddie caddy cadet cadillac",
    "cadmium cage cahoots cake calamari calamity calcium calculate calculus caliber calibrate calm",
    "caloric calorie calzone camcorder cameo camera camisole camper campfire camping campsite campus",
    "canal canary cancel candied candle candy cane canine canister cannabis canned canning cannon",
    "cannot canola canon canopener canopy canteen canyon capable capably capacity cape capillary",
    "capital capitol capped capricorn capsize capsule caption captivate captive captivity capture",
    "caramel carat caravan carbon cardboard carded cardiac cardigan cardinal cardstock carefully",
    "caregiver careless caress caretaker cargo caring carless carload carmaker carnage carnation",
    "carnival carnivore carol carpenter carpentry carpool carport carried carrot carrousel carry",
    "cartel cartload carton cartoon cartridge cartwheel carve carving carwash cascade case cash",
    "casing casino casket cassette casually casualty catacomb catalog catalyst catalyze catapult",
    "cataract catatonic catcall catchable catcher catching catchy caterer catering catfight catfish",
    "cathedral cathouse catlike catnap catnip catsup cattail cattishly cattle catty catwalk caucasian",
    "caucus causal causation cause causing cauterize caution cautious cavalier cavalry caviar cavity",
    "cedar celery celestial celibacy celibate celtic cement census ceramics ceremony certainly",
    "certainty certified certify cesarean cesspool chafe chaffing chain chair chalice challenge",
    "chamber chamomile champion chance change channel chant chaos chaperone chaplain chapped chaps",
    "chapter character charbroil charcoal charger charging chariot charity charm charred charter",
    "charting chase chasing chaste chastise chastity chatroom chatter chatting chatty cheating",
    "cheddar cheek cheer cheese cheesy chef chemicals chemist chemo cherisher cherub chess chest",
    "chevron chevy chewable chewer chewing chewy chief chihuahua childcare childhood childish",
    "childless childlike chili chill chimp chip chirping chirpy chitchat chivalry chive chloride",
    "chlorine choice chokehold choking chomp chooser choosing choosy chop chosen chowder chowtime",
    "chrome chubby chuck chug chummy chump chunk churn chute cider cilantro cinch cinema cinnamon",
    "circle circling circular circulate circus citable citadel citation citizen citric citrus city",
    "civic civil clad claim clambake clammy clamor clamp clamshell clang clanking clapped clapper",
    "clapping clarify clarinet clarity clash clasp class clatter clause clavicle claw clay clean",
    "clear cleat cleaver cleft clench clergyman clerical clerk clever clicker client climate climatic",
    "cling clinic clinking clip clique cloak clobber clock clone cloning closable closure clothes",
    "clothing cloud clover clubbed clubbing clubhouse clump clumsily clumsy clunky clustered clutch",
    "clutter coach coagulant coastal coaster coasting coastland coastline coat coauthor cobalt",
    "cobbler cobweb cocoa coconut cod coeditor coerce coexist coffee cofounder cognition cognitive",
    "cogwheel coherence coherent cohesive coil coke cola cold coleslaw coliseum collage collapse",
    "collar collected collector collide collie collision colonial colonist colonize colony colossal",
    "colt coma come comfort comfy comic coming comma commence commend comment commerce commode",
    "commodity commodore common commotion commute commuting compacted compacter compactly compactor",
    "companion company compare compel compile comply component composed composer composite compost",
    "composure compound compress comprised computer computing comrade concave conceal conceded",
    "concept concerned concert conch concierge concise conclude concrete concur condense condiment",
    "condition condone conducive conductor conduit cone confess confetti confidant confident confider",
    "confiding configure confined confining confirm conflict conform confound confront confused",
    "confusing confusion congenial congested congrats congress conical conjoined conjure conjuror",
    "connected connector consensus consent console consoling consonant constable constant constrain",
    "constrict construct consult consumer consuming contact container contempt contend contented",
    "contently contents contest context contort contour contrite control contusion convene convent",
    "copartner cope copied copier copilot coping copious copper copy coral cork cornball cornbread",
    "corncob cornea corned corner cornfield cornflake cornhusk cornmeal cornstalk corny coronary",
    "coroner corporal corporate corral correct corridor corrode corroding corrosive corsage corset",
    "cortex cosigner cosmetics cosmic cosmos cosponsor cost cottage cotton couch cough could",
    "countable countdown counting countless country county courier covenant cover coveted coveting",
    "coyness cozily coziness cozy crabbing crabgrass crablike crabmeat cradle cradling crafter",
    "craftily craftsman craftwork crafty cramp cranberry crane cranial cranium crank crate crave",
    "craving crawfish crawlers crawling crayfish crayon crazed crazily craziness crazy creamed",
    "creamer creamlike crease creasing creatable create creation creative creature credible credibly",
    "credit creed creme creole crepe crept crescent crested cresting crestless crevice crewless",
    "crewman crewmate crib cricket cried crier crimp crimson cringe cringing crinkle crinkly crisped",
    "crisping crisply crispness crispy criteria critter croak crock crook croon crop cross crouch",
    "crouton crowbar crowd crown crucial crudely crudeness cruelly cruelness cruelty crumb crummiest",
    "crummy crumpet crumpled cruncher crunching crunchy crusader crushable crushed crusher crushing",
    "crust crux crying cryptic crystal cubbyhole cube cubical cubicle cucumber cuddle cuddly cufflink",
    "culinary culminate culpable culprit cultivate cultural culture cupbearer cupcake cupid cupped",
    "cupping curable curator curdle cure curfew curing curled curler curliness curling curly curry",
    "curse cursive cursor curtain curtly curtsy curvature curve curvy cushy cusp cussed custard",
    "custodian custody customary customer customize customs cut cycle cyclic cycling cyclist cylinder",
    "cymbal cytoplasm cytoplast dab dad daffodil dagger daily daintily dainty dairy daisy dallying",
    "dance dancing dandelion dander dandruff dandy danger dangle dangling daredevil dares daringly",
    "darkened darkening darkish darkness darkroom darling darn dart darwinism dash dastardly data",
    "datebook dating daughter daunting dawdler dawn daybed daybreak daycare daydream daylight daylong",
    "dayroom daytime dazzler dazzling deacon deafening deafness dealer dealing dealmaker dealt dean",
    "debatable debate debating debit debrief debtless debtor debug debunk decade decaf decal",
    "decathlon decay deceased deceit deceiver deceiving december decency decent deception deceptive",
    "decibel decidable decimal decimeter decipher deck declared decline decode decompose decorated",
    "decorator decoy decrease decree dedicate dedicator deduce deduct deed deem deepen deeply",
    "deepness deface defacing defame default defeat defection defective defendant defender defense",
    "defensive deferral deferred defiance defiant defile defiling define definite deflate deflation",
    "deflator deflected deflector defog deforest defraud defrost deftly defuse defy degraded",
    "degrading degrease degree dehydrate deity dejected delay delegate delegator delete deletion",
    "delicacy delicate delicious delighted delirious delirium deliverer delivery delouse delta deluge",
    "delusion deluxe demanding demeaning demeanor demise democracy democrat demote demotion demystify",
    "denatured deniable denial denim denote dense density dental dentist denture deny deodorant",
    "deodorize departed departure depict deplete depletion deplored deploy deport depose depraved",
    "depravity deprecate depress deprive depth deputize deputy derail deranged derby derived",
    "desecrate deserve deserving designate designed designer designing deskbound desktop deskwork",
    "desolate despair despise despite destiny destitute destruct detached detail detection detective",
    "detector detention detergent detest detonate detonator detoxify detract deuce devalue deviancy",
    "deviant deviate deviation deviator device devious devotedly devotee devotion devourer devouring",
    "devoutly dexterity dexterous diabetes diabetic diabolic diagnoses diagnosis diagram dial",
    "diameter diaper diaphragm diary dice dicing dictate dictation dictator difficult diffused",
    "diffuser diffusion diffusive dig dilation diligence diligent dill dilute dime diminish dimly",
    "dimmed dimmer dimness dimple diner dingbat dinghy dinginess dingo dingy dining dinner diocese",
    "dioxide diploma dipped dipper dipping directed direction directive directly directory direness",
    "dirtiness disabled disagree disallow disarm disarray disaster disband disbelief disburse discard",
    "discern discharge disclose discolor discount discourse discover discuss disdain disengage",
    "disfigure disgrace dish disinfect disjoin disk dislike disliking dislocate dislodge disloyal",
    "dismantle dismay dismiss dismount disobey disorder disown disparate disparity dispatch dispense",
    "dispersal dispersed disperser displace display displease disposal dispose disprove dispute",
    "disregard disrupt dissuade distance distant distaste distill distinct distort distract distress",
    "district distrust ditch ditto ditzy dividable divided dividend dividers dividing divinely diving",
    "divinity divisible divisibly division divisive divorcee dizziness dizzy doable docile dock",
    "doctrine document dodge dodgy doily doing dole dollar dollhouse dollop dolly dolphin domain",
    "domelike domestic dominion dominoes donated donation donator donor donut doodle doorbell",
    "doorframe doorknob doorman doormat doornail doorpost doorstep doorstop doorway doozy dork",
    "dormitory dorsal dosage dose dotted doubling douche dove down dowry doze drab dragging dragonfly",
    "dragonish dragster drainable drainage drained drainer drainpipe dramatic dramatize drank drapery",
    "drastic draw dreaded dreadful dreadlock dreamboat dreamily dreamland dreamless dreamlike dreamt",
    "dreamy drearily dreary drench dress drew dribble dried drier drift driller drilling drinkable",
    "drinking dripping drippy drivable driven driver driveway driving drizzle drizzly drone drool",
    "droop drop-down dropbox dropkick droplet dropout dropper drove drown drowsily drudge drum dry",
    "dubbed dubiously duchess duckbill ducking duckling ducktail ducky duct dude duffel dugout duh",
    "duke duller dullness duly dumping dumpling dumpster duo dupe duplex duplicate duplicity durable",
    "durably duration duress during dusk dust dutiful duty duvet dwarf dweeb dwelled dweller dwelling",
    "dwindle dwindling dynamic dynamite dynasty dyslexia dyslexic each eagle earache eardrum earflap",
    "earful earlobe early earmark earmuff earphone earpiece earplugs earring earshot earthen",
    "earthlike earthling earthly earthworm earthy earwig easeful easel easiest easily easiness easing",
    "eastbound eastcoast easter eastward eatable eaten eatery eating eats ebay ebony ebook ecard",
    "eccentric echo eclair eclipse ecologist ecology economic economist economy ecosphere ecosystem",
    "edge edginess edging edgy edition editor educated education educator eel effective effects",
    "efficient effort eggbeater egging eggnog eggplant eggshell egomaniac egotism egotistic either",
    "eject elaborate elastic elated elbow eldercare elderly eldest electable election elective",
    "elephant elevate elevating elevation elevator eleven elf eligible eligibly eliminate elite",
    "elitism elixir elk ellipse elliptic elm elongated elope eloquence eloquent elsewhere elude",
    "elusive elves email embargo embark embassy embattled embellish ember embezzle emblaze emblem",
    "embody embolism emboss embroider emcee emerald emergency emission emit emote emoticon emotion",
    "empathic empathy emperor emphases emphasis emphasize emphatic empirical employed employee",
    "employer emporium empower emptier emptiness empty emu enable enactment enamel enchanted",
    "enchilada encircle enclose enclosure encode encore encounter encourage encroach encrust encrypt",
    "endanger endeared endearing ended ending endless endnote endocrine endorphin endorse endowment",
    "endpoint endurable endurance enduring energetic energize energy enforced enforcer engaged",
    "engaging engine engorge engraved engraver engraving engross engulf enhance enigmatic enjoyable",
    "enjoyably enjoyer enjoying enjoyment enlarged enlarging enlighten enlisted enquirer enrage",
    "enrich enroll enslave ensnare ensure entail entangled entering entertain enticing entire entitle",
    "entity entomb entourage entrap entree entrench entrust entryway entwine enunciate envelope",
    "enviable enviably envious envision envoy envy enzyme epic epidemic epidermal epidermis epidural",
    "epilepsy epileptic epilogue epiphany episode equal equate equation equator equinox equipment",
    "equity equivocal eradicate erasable erased eraser erasure ergonomic errand errant erratic error",
    "erupt escalate escalator escapable escapade escapist escargot eskimo esophagus espionage",
    "espresso esquire essay essence essential establish estate esteemed estimate estimator estranged",
    "estrogen etching eternal eternity ethanol ether ethically ethics euphemism evacuate evacuee",
    "evade evaluate evaluator evaporate evasion evasive even everglade evergreen everybody everyday",
    "everyone evict evidence evident evil evoke evolution evolve exact exalted example excavate",
    "excavator exceeding exception excess exchange excitable exciting exclaim exclude excluding",
    "exclusion exclusive excretion excretory excursion excusable excusably excuse exemplary exemplify",
    "exemption exerciser exert exes exfoliate exhale exhaust exhume exile existing exit exodus",
    "exonerate exorcism exorcist expand expanse expansion expansive expectant expedited expediter",
    "expel expend expenses expensive expert expire expiring explain expletive explicit explode",
    "exploit explore exploring exponent exporter exposable expose exposure express expulsion",
    "exquisite extended extending extent extenuate exterior external extinct extortion extradite",
    "extras extrovert extrude extruding exuberant fable fabric fabulous facebook facecloth facedown",
    "faceless facelift faceplate faceted facial facility facing facsimile faction factoid factor",
    "factsheet factual faculty fade fading failing falcon fall false falsify fame familiar family",
    "famine famished fanatic fancied fanciness fancy fanfare fang fanning fantasize fantastic fantasy",
    "fascism fastball faster fasting fastness faucet favorable favorably favored favoring favorite",
    "fax feast federal fedora feeble feed feel feisty feline felt-tip feminine feminism feminist",
    "feminize femur fence fencing fender ferment fernlike ferocious ferocity ferret ferris ferry",
    "fervor fester festival festive festivity fetal fetch fever fiber fiction fiddle fiddling",
    "fidelity fidgeting fidgety fifteen fifth fiftieth fifty figment figure figurine filing filled",
    "filler filling film filter filth filtrate finale finalist finalize finally finance financial",
    "finch fineness finer finicky finished finisher finishing finite finless finlike fiscally fit",
    "five flaccid flagman flagpole flagship flagstick flagstone flail flakily flaky flame flammable",
    "flanked flanking flannels flap flaring flashback flashbulb flashcard flashily flashing flashy",
    "flask flatbed flatfoot flatly flatness flatten flattered flatterer flattery flattop flatware",
    "flatworm flavored flavorful flavoring flaxseed fled fleshed fleshy flick flier flight flinch",
    "fling flint flip flirt float flock flogging flop floral florist floss flounder flyable flyaway",
    "flyer flying flyover flypaper foam foe fog foil folic folk follicle follow fondling fondly",
    "fondness fondue font food fool footage football footbath footboard footer footgear foothill",
    "foothold footing footless footman footnote footpad footpath footprint footrest footsie footsore",
    "footwear footwork fossil foster founder founding fountain fox foyer fraction fracture fragile",
    "fragility fragment fragrance fragrant frail frame framing frantic fraternal frayed fraying frays",
    "freckled freckles freebase freebee freebie freedom freefall freehand freeing freeload freely",
    "freemason freeness freestyle freeware freeway freewill freezable freezing freight french",
    "frenzied frenzy frequency frequent fresh fretful fretted friction friday fridge fried friend",
    "frighten frightful frigidity frigidly frill fringe frisbee frisk fritter frivolous frolic from",
    "front frostbite frosted frostily frosting frostlike frosty froth frown frozen fructose frugality",
    "frugally fruit frustrate frying gab gaffe gag gainfully gaining gains gala gallantly galleria",
    "gallery galley gallon gallows gallstone galore galvanize gambling game gaming gamma gander",
    "gangly gangrene gangway gap garage garbage garden gargle garland garlic garment garnet garnish",
    "garter gas gatherer gathering gating gauging gauntlet gauze gave gawk gazing gear gecko geek",
    "geiger gem gender generic generous genetics genre gentile gentleman gently gents geography",
    "geologic geologist geology geometric geometry geranium gerbil geriatric germicide germinate",
    "germless germproof gestate gestation gesture getaway getting getup giant gibberish giblet",
    "giddily giddiness giddy gift gigabyte gigahertz gigantic giggle giggling giggly gigolo gilled",
    "gills gimmick girdle giveaway given giver giving gizmo gizzard glacial glacier glade gladiator",
    "gladly glamorous glamour glance glancing glandular glare glaring glass glaucoma glazing gleaming",
    "gleeful glider gliding glimmer glimpse glisten glitch glitter glitzy gloater gloating gloomily",
    "gloomy glorified glorifier glorify glorious glory gloss glove glowing glowworm glucose glue",
    "gluten glutinous glutton gnarly gnat goal goatskin goes goggles going goldfish goldmine",
    "goldsmith golf goliath gonad gondola gone gong good gooey goofball goofiness goofy google goon",
    "gopher gore gorged gorgeous gory gosling gossip gothic gotten gout gown grab graceful graceless",
    "gracious gradation graded grader gradient grading gradually graduate graffiti grafted grafting",
    "grain granddad grandkid grandly grandma grandpa grandson granite granny granola grant granular",
    "grape graph grapple grappling grasp grass gratified gratify grating gratitude gratuity gravel",
    "graveness graves graveyard gravitate gravity gravy gray grazing greasily greedily greedless",
    "greedy green greeter greeting grew greyhound grid grief grievance grieving grievous grill",
    "grimace grimacing grime griminess grimy grinch grinning grip gristle grit groggily groggy groin",
    "groom groove grooving groovy grope ground grouped grout grove grower growing growl grub grudge",
    "grudging grueling gruffly grumble grumbling grumbly grumpily grunge grunt guacamole guidable",
    "guidance guide guiding guileless guise gulf gullible gully gulp gumball gumdrop gumminess",
    "gumming gummy gurgle gurgling guru gush gusto gusty gutless guts gutter guy guzzler gyration",
    "habitable habitant habitat habitual hacked hacker hacking hacksaw had haggler haiku half halogen",
    "halt halved halves hamburger hamlet hammock hamper hamster hamstring handbag handball handbook",
    "handbrake handcart handclap handclasp handcraft handcuff handed handful handgrip handgun",
    "handheld handiness handiwork handlebar handled handler handling handmade handoff handpick",
    "handprint handrail handsaw handset handsfree handshake handstand handwash handwork handwoven",
    "handwrite handyman hangnail hangout hangover hangup hankering hankie hanky haphazard happening",
    "happier happiest happily happiness happy harbor hardcopy hardcore hardcover harddisk hardened",
    "hardener hardening hardhat hardhead hardiness hardly hardness hardship hardware hardwired",
    "hardwood hardy harmful harmless harmonica harmonics harmonize harmony harness harpist harsh",
    "harvest hash hassle haste hastily hastiness hasty hatbox hatchback hatchery hatchet hatching",
    "hatchling hate hatless hatred haunt haven hazard hazelnut hazily haziness hazing hazy headache",
    "headband headboard headcount headdress headed header headfirst headgear heading headlamp",
    "headless headlock headphone headpiece headrest headroom headscarf headset headsman headstand",
    "headstone headway headwear heap heat heave heavily heaviness heaving hedge hedging heftiness",
    "hefty helium helmet helper helpful helping helpless helpline hemlock hemstitch hence henchman",
    "henna herald herbal herbicide herbs heritage hermit heroics heroism herring herself hertz",
    "hesitancy hesitant hesitate hexagon hexagram hubcap huddle huddling huff hug hula hulk hull",
    "human humble humbling humbly humid humiliate humility humming hummus humongous humorist",
    "humorless humorous humpback humped humvee hunchback hundredth hunger hungrily hungry hunk hunter",
    "hunting huntress huntsman hurdle hurled hurler hurling hurray hurricane hurried hurry hurt",
    "husband hush husked huskiness hut hybrid hydrant hydrated hydration hydrogen hydroxide hyperlink",
    "hypertext hyphen hypnoses hypnosis hypnotic hypnotism hypnotist hypnotize hypocrisy hypocrite",
    "ibuprofen ice iciness icing icky icon icy idealism idealist idealize ideally idealness identical",
    "identify identity ideology idiocy idiom idly igloo ignition ignore iguana illicitly illusion",
    "illusive image imaginary imagines imaging imbecile imitate imitation immature immerse immersion",
    "imminent immobile immodest immorally immortal immovable immovably immunity immunize impaired",
    "impale impart impatient impeach impeding impending imperfect imperial impish implant implement",
    "implicate implicit implode implosion implosive imply impolite important importer impose imposing",
    "impotence impotency impotent impound imprecise imprint imprison impromptu improper improve",
    "improving improvise imprudent impulse impulsive impure impurity iodine iodize ion ipad iphone",
    "ipod irate irk iron irregular irrigate irritable irritably irritant irritate islamic islamist",
    "isolated isolating isolation isotope issue issuing italicize italics item itinerary itunes ivory",
    "ivy jab jackal jacket jackknife jackpot jailbird jailbreak jailer jailhouse jalapeno jam janitor",
    "january jargon jarring jasmine jaundice jaunt java jawed jawless jawline jaws jaybird jaywalker",
    "jazz jeep jeeringly jellied jelly jersey jester jet jiffy jigsaw jimmy jingle jingling jinx",
    "jitters jittery job jockey jockstrap jogger jogging john joining jokester jokingly jolliness",
    "jolly jolt jot jovial joyfully joylessly joyous joyride joystick jubilance jubilant judge",
    "judgingly judicial judiciary judo juggle juggling jugular juice juiciness juicy jujitsu jukebox",
    "july jumble jumbo jump junction juncture june junior juniper junkie junkman junkyard jurist",
    "juror jury justice justifier justify justly justness juvenile kabob kangaroo karaoke karate",
    "karma kebab keenly keenness keep keg kelp kennel kept kerchief kerosene kettle kick kiln",
    "kilobyte kilogram kilometer kilowatt kilt kimono kindle kindling kindly kindness kindred kinetic",
    "kinfolk king kinship kinsman kinswoman kissable kisser kissing kitchen kite kitten kitty kiwi",
    "kleenex knapsack knee knelt knickers knoll koala kooky kosher krypton kudos kung labored laborer",
    "laboring laborious labrador ladder ladies ladle ladybug ladylike lagged lagging lagoon lair lake",
    "lance landed landfall landfill landing landlady landless landline landlord landmark landmass",
    "landmine landowner landscape landside landslide language lankiness lanky lantern lapdog lapel",
    "lapped lapping laptop lard large lark lash lasso last latch late lather latitude latrine latter",
    "latticed launch launder laundry laurel lavender lavish laxative lazily laziness lazy lecturer",
    "left legacy legal legend legged leggings legible legibly legislate lego legroom legume legwarmer",
    "legwork lemon lend length lens lent leotard lesser letdown lethargic lethargy letter lettuce",
    "level leverage levers levitate levitator liability liable liberty librarian library licking",
    "licorice lid life lifter lifting liftoff ligament likely likeness likewise liking lilac lilly",
    "lily limb limeade limelight limes limit limping limpness line lingo linguini linguist lining",
    "linked linoleum linseed lint lion lip liquefy liqueur liquid lisp list litigate litigator litmus",
    "litter little livable lived lively liver livestock lividly living lizard lubricant lubricate",
    "lucid luckily luckiness luckless lucrative ludicrous lugged lukewarm lullaby lumber luminance",
    "luminous lumpiness lumping lumpish lunacy lunar lunchbox luncheon lunchroom lunchtime lung lurch",
    "lure luridness lurk lushly lushness luster lustfully lustily lustiness lustrous lusty luxurious",
    "luxury lying lyrically lyricism lyricist lyrics macarena macaroni macaw mace machine machinist",
    "magazine magenta maggot magical magician magma magnesium magnetic magnetism magnetize magnifier",
    "magnify magnitude magnolia mahogany maimed majestic majesty majorette majority makeover maker",
    "makeshift making malformed malt mama mammal mammary mammogram manager managing manatee mandarin",
    "mandate mandatory mandolin manger mangle mango mangy manhandle manhole manhood manhunt manicotti",
    "manicure manifesto manila mankind manlike manliness manly manmade manned mannish manor manpower",
    "mantis mantra manual many map marathon marauding marbled marbles marbling march mardi margarine",
    "margarita margin marigold marina marine marital maritime marlin marmalade maroon married marrow",
    "marry marshland marshy marsupial marvelous marxism mascot masculine mashed mashing massager",
    "masses massive mastiff matador matchbook matchbox matcher matching matchless material maternal",
    "maternity math mating matriarch matrimony matrix matron matted matter maturely maturing maturity",
    "mauve maverick maximize maximum maybe mayday mayflower moaner moaning mobile mobility mobilize",
    "mobster mocha mocker mockup modified modify modular modulator module moisten moistness moisture",
    "molar molasses mold molecular molecule molehill mollusk mom monastery monday monetary monetize",
    "moneybags moneyless moneywise mongoose mongrel monitor monkhood monogamy monogram monologue",
    "monopoly monorail monotone monotype monoxide monsieur monsoon monstrous monthly monument moocher",
    "moodiness moody mooing moonbeam mooned moonlight moonlike moonlit moonrise moonscape moonshine",
    "moonstone moonwalk mop morale morality morally morbidity morbidly morphine morphing morse",
    "mortality mortally mortician mortified mortify mortuary mosaic mossy most mothball mothproof",
    "motion motivate motivator motive motocross motor motto mountable mountain mounted mounting",
    "mourner mournful mouse mousiness moustache mousy mouth movable move movie moving mower mowing",
    "much muck mud mug mulberry mulch mule mulled mullets multiple multiply multitask multitude",
    "mumble mumbling mumbo mummified mummify mummy mumps munchkin mundane municipal muppet mural",
    "murkiness murky murmuring muscular museum mushily mushiness mushroom mushy music musket",
    "muskiness musky mustang mustard muster mustiness musty mutable mutate mutation mute mutilated",
    "mutilator mutiny mutt mutual muzzle myself myspace mystified mystify myth nacho nag nail name",
    "naming nanny nanometer nape napkin napped napping nappy narrow nastily nastiness national native",
    "nativity natural nature naturist nautical navigate navigator navy nearby nearest nearly nearness",
    "neatly neatness nebula nebulizer nectar negate negation negative neglector negligee negligent",
    "negotiate nemeses nemesis neon nephew nerd nervous nervy nest net neurology neuron neurosis",
    "neurotic neuter neutron never next nibble nickname nicotine niece nifty nimble nimbly nineteen",
    "ninetieth ninja nintendo ninth nuclear nuclei nucleus nugget nullify number numbing numbly",
    "numbness numeral numerate numerator numeric numerous nuptials nursery nursing nurture nutcase",
    "nutlike nutmeg nutrient nutshell nuttiness nutty nuzzle nylon oaf oak oasis oat obedience",
    "obedient obituary object obligate obliged oblivion oblivious oblong obnoxious oboe obscure",
    "obscurity observant observer observing obsessed obsession obsessive obsolete obstacle obstinate",
    "obstruct obtain obtrusive obtuse obvious occultist occupancy occupant occupier occupy ocean",
    "ocelot octagon octane october octopus ogle oil oink ointment okay old olive olympics omega omen",
    "ominous omission omit omnivore onboard oncoming ongoing onion online onlooker only onscreen",
    "onset onshore onslaught onstage onto onward onyx oops ooze oozy opacity opal open operable",
    "operate operating operation operative operator opium opossum opponent oppose opposing opposite",
    "oppressed oppressor opt opulently osmosis other otter ouch ought ounce outage outback outbid",
    "outboard outbound outbreak outburst outcast outclass outcome outdated outdoors outer outfield",
    "outfit outflank outgoing outgrow outhouse outing outlast outlet outline outlook outlying",
    "outmatch outmost outnumber outplayed outpost outpour output outrage outrank outreach outright",
    "outscore outsell outshine outshoot outsider outskirts outsmart outsource outspoken outtakes",
    "outthink outward outweigh outwit oval ovary oven overact overall overarch overbid overbill",
    "overbite overblown overboard overbook overbuilt overcast overcoat overcome overcook overcrowd",
    "overdraft overdrawn overdress overdrive overdue overeager overeater overexert overfed overfeed",
    "overfill overflow overfull overgrown overhand overhang overhaul overhead overhear overheat",
    "overhung overjoyed overkill overlabor overlaid overlap overlay overload overlook overlord",
    "overlying overnight overpass overpay overplant overplay overpower overprice overrate overreach",
    "overreact override overripe overrule overrun overshoot overshot oversight oversized oversleep",
    "oversold overspend overstate overstay overstep overstock overstuff oversweet overtake overthrow",
    "overtime overtly overtone overture overturn overuse overvalue overview overwrite owl oxford",
    "oxidant oxidation oxidize oxidizing oxygen oxymoron oyster ozone paced pacemaker pacific",
    "pacifier pacifism pacifist pacify padded padding paddle paddling padlock pagan pager paging",
    "pajamas palace palatable palm palpable palpitate paltry pampered pamperer pampers pamphlet",
    "panama pancake pancreas panda pandemic pang panhandle panic panning panorama panoramic panther",
    "pantomime pantry pants pantyhose paparazzi papaya paper paprika papyrus parabola parachute",
    "parade paradox paragraph parakeet paralegal paralyses paralysis paralyze paramedic parameter",
    "paramount parasail parasite parasitic parcel parched parchment pardon parish parka parking",
    "parkway parlor parmesan parole parrot parsley parsnip partake parted parting partition partly",
    "partner partridge party passable passably passage passcode passenger passerby passing passion",
    "passive passivism passover passport password pasta pasted pastel pastime pastor pastrami pasture",
    "pasty patchwork patchy paternal paternity path patience patient patio patriarch patriot patrol",
    "patronage patronize pauper pavement paver pavestone pavilion paving pawing payable payback",
    "paycheck payday payee payer paying payment payphone payroll pebble pebbly pecan pectin peculiar",
    "peddling pediatric pedicure pedigree pedometer pegboard pelican pellet pelt pelvis penalize",
    "penalty pencil pendant pending penholder penknife pennant penniless penny penpal pension",
    "pentagon pentagram pep perceive percent perch percolate perennial perfected perfectly perfume",
    "periscope perish perjurer perjury perkiness perky perm peroxide perpetual perplexed persecute",
    "persevere persuaded persuader pesky peso pessimism pessimist pester pesticide petal petite",
    "petition petri petroleum petted petticoat pettiness petty petunia phantom phobia phoenix",
    "phonebook phoney phonics phoniness phony phosphate photo phrase phrasing placard placate",
    "placidly plank planner plant plasma plaster plastic plated platform plating platinum platonic",
    "platter platypus plausible plausibly playable playback player playful playgroup playhouse",
    "playing playlist playmaker playmate playoff playpen playroom playset plaything playtime plaza",
    "pleading pleat pledge plentiful plenty plethora plexiglas pliable plod plop plot plow ploy pluck",
    "plug plunder plunging plural plus plutonium plywood poach pod poem poet pogo pointed pointer",
    "pointing pointless pointy poise poison poker poking polar police policy polio polish politely",
    "polka polo polyester polygon polygraph polymer poncho pond pony popcorn pope poplar popper poppy",
    "popsicle populace popular populate porcupine pork porous porridge portable portal portfolio",
    "porthole portion portly portside poser posh posing possible possibly possum postage postal",
    "postbox postcard posted poster posting postnasal posture postwar pouch pounce pouncing pound",
    "pouring pout powdered powdering powdery power powwow pox praising prance prancing pranker",
    "prankish prankster prayer praying preacher preaching preachy preamble precinct precise precision",
    "precook precut predator predefine predict preface prefix preflight preformed pregame pregnancy",
    "pregnant preheated prelaunch prelaw prelude premiere premises premium prenatal preoccupy",
    "preorder prepaid prepay preplan preppy preschool prescribe preseason preset preshow president",
    "presoak press presume presuming preteen pretended pretender pretense pretext pretty pretzel",
    "prevail prevalent prevent preview previous prewar prewashed prideful pried primal primarily",
    "primary primate primer primp princess print prior prism prison prissy pristine privacy private",
    "privatize prize proactive probable probably probation probe probing probiotic problem procedure",
    "process proclaim procreate procurer prodigal prodigy produce product profane profanity professed",
    "professor profile profound profusely progeny prognosis program progress projector prologue",
    "prolonged promenade prominent promoter promotion prompter promptly prone prong pronounce pronto",
    "proofing proofread proofs propeller properly property proponent proposal propose props prorate",
    "protector protegee proton prototype protozoan protract protrude proud provable proved proven",
    "provided provider providing province proving provoke provoking provolone prowess prowler",
    "prowling proximity proxy prozac prude prudishly prune pruning pry psychic public publisher",
    "pucker pueblo pug pull pulmonary pulp pulsate pulse pulverize puma pumice pummel punch punctual",
    "punctuate punctured pungent punisher punk pupil puppet puppy purchase pureblood purebred purely",
    "pureness purgatory purge purging purifier purify purist puritan purity purple purplish purposely",
    "purr purse pursuable pursuant pursuit purveyor pushcart pushchair pusher pushiness pushing",
    "pushover pushpin pushup pushy putdown putt puzzle puzzling pyramid pyromania python quack",
    "quadrant quail quaintly quake quaking qualified qualifier qualify quality qualm quantum quarrel",
    "quarry quartered quarterly quarters quartet quench query quicken quickly quickness quicksand",
    "quickstep quiet quill quilt quintet quintuple quirk quit quiver quizzical quotable quotation",
    "quote rabid race racing racism rack racoon radar radial radiance radiantly radiated radiation",
    "radiator radio radish raffle raft rage ragged raging ragweed raider railcar railing railroad",
    "railway raisin rake raking rally ramble rambling ramp ramrod ranch rancidity random ranged",
    "ranger ranging ranked ranking ransack ranting rants rare rarity rascal rash rasping ravage raven",
    "ravine raving ravioli ravishing reabsorb reach reacquire reaction reactive reactor reaffirm ream",
    "reanalyze reappear reapply reappoint reapprove rearrange rearview reason reassign reassure",
    "reattach reawake rebalance rebate rebel rebirth reboot reborn rebound rebuff rebuild rebuilt",
    "reburial rebuttal recall recant recapture recast recede recent recess recharger recipient",
    "recital recite reckless reclaim recliner reclining recluse reclusive recognize recoil recollect",
    "recolor reconcile reconfirm reconvene recopy record recount recoup recovery recreate rectal",
    "rectangle rectified rectify recycled recycler recycling reemerge reenact reenter reentry",
    "reexamine referable referee reference refill refinance refined refinery refining refinish",
    "reflected reflector reflex reflux refocus refold reforest reformat reformed reformer reformist",
    "refract refrain refreeze refresh refried refueling refund refurbish refurnish refusal refuse",
    "refusing refutable refute regain regalia regally reggae regime region register registrar",
    "registry regress regretful regroup regular regulate regulator rehab reheat rehire rehydrate",
    "reimburse reissue reiterate rejoice rejoicing rejoin rekindle relapse relapsing relatable",
    "related relation relative relax relay relearn release relenting reliable reliably reliance",
    "reliant relic relieve relieving relight relish relive reload relocate relock reluctant rely",
    "remake remark remarry rematch remedial remedy remember reminder remindful remission remix",
    "remnant remodeler remold remorse remote removable removal removed remover removing rename",
    "renderer rendering rendition renegade renewable renewably renewal renewed renounce renovate",
    "renovator rentable rental rented renter reoccupy reoccur reopen reorder repackage repacking",
    "repaint repair repave repaying repayment repeal repeated repeater repent rephrase replace replay",
    "replica reply reporter repose repossess repost repressed reprimand reprint reprise reproach",
    "reprocess reproduce reprogram reps reptile reptilian repugnant repulsion repulsive repurpose",
    "reputable reputably request require requisite reroute rerun resale resample rescuer reseal",
    "research reselect reseller resemble resend resent reset reshape reshoot reshuffle residence",
    "residency resident residual residue resigned resilient resistant resisting resize resolute",
    "resolved resonant resonate resort resource respect resubmit result resume resupply resurface",
    "resurrect retail retainer retaining retake retaliate retention rethink retinal retired retiree",
    "retiring retold retool retorted retouch retrace retract retrain retread retreat retrial",
    "retrieval retriever retry return retying retype reunion reunite reusable reuse reveal reveler",
    "revenge revenue reverb revered reverence reverend reversal reverse reversing reversion revert",
    "revisable revise revision revisit revivable revival reviver reviving revocable revoke revolt",
    "revolver revolving reward rewash rewind rewire reword rework rewrap rewrite rhyme ribbon ribcage",
    "rice riches richly richness rickety ricotta riddance ridden ride riding rifling rift rigging",
    "rigid rigor rimless rimmed rind rink rinse rinsing riot ripcord ripeness ripening ripping ripple",
    "rippling riptide rise rising risk risotto ritalin ritzy rival riverbank riverbed riverboat",
    "riverside riveter riveting roamer roaming roast robbing robe robin robotics robust rockband",
    "rocker rocket rockfish rockiness rocking rocklike rockslide rockstar rocky rogue roman romp rope",
    "roping roster rosy rotten rotting rotunda roulette rounding roundish roundness roundup roundworm",
    "routine routing rover roving royal rubbed rubber rubbing rubble rubdown ruby ruckus rudder rug",
    "ruined rule rumble rumbling rummage rumor runaround rundown runner running runny runt runway",
    "rupture rural ruse rush rust rut sabbath sabotage sacrament sacred sacrifice sadden saddlebag",
    "saddled saddling sadly sadness safari safeguard safehouse safely safeness saffron saga sage",
    "sagging saggy said saint sake salad salami salaried salary saline salon saloon salsa salt",
    "salutary salute salvage salvaging salvation same sample sampling sanction sanctity sanctuary",
    "sandal sandbag sandbank sandbar sandblast sandbox sanded sandfish sanding sandlot sandpaper",
    "sandpit sandstone sandstorm sandworm sandy sanitary sanitizer sank santa sapling sappiness sappy",
    "sarcasm sarcastic sardine sash sasquatch sassy satchel satiable satin satirical satisfied",
    "satisfy saturate saturday sauciness saucy sauna savage savanna saved savings savior savor",
    "saxophone say scabbed scabby scalded scalding scale scaling scallion scallop scalping scam",
    "scandal scanner scanning scant scapegoat scarce scarcity scarecrow scared scarf scarily",
    "scariness scarring scary scavenger scenic schedule schematic scheme scheming schilling schnapps",
    "scholar science scientist scion scoff scolding scone scoop scooter scope scorch scorebook",
    "scorecard scored scoreless scorer scoring scorn scorpion scotch scoundrel scoured scouring",
    "scouting scouts scowling scrabble scraggly scrambled scrambler scrap scratch scrawny screen",
    "scribble scribe scribing scrimmage script scroll scrooge scrounger scrubbed scrubber scruffy",
    "scrunch scrutiny scuba scuff sculptor sculpture scurvy scuttle secluded secluding seclusion",
    "second secrecy secret sectional sector secular securely security sedan sedate sedation sedative",
    "sediment seduce seducing segment seismic seizing seldom selected selection selective selector",
    "self seltzer semantic semester semicolon semifinal seminar semisoft semisweet senate senator",
    "send senior senorita sensation sensitive sensitize sensually sensuous sepia september septic",
    "septum sequel sequence sequester series sermon serotonin serpent serrated serve service serving",
    "sesame sessions setback setting settle settling setup sevenfold seventeen seventh seventy",
    "severity shabby shack shaded shadily shadiness shading shadow shady shaft shakable shakily",
    "shakiness shaking shaky shale shallot shallow shame shampoo shamrock shank shanty shape shaping",
    "share sharpener sharper sharpie sharply sharpness shawl sheath shed sheep sheet shelf shell",
    "shelter shelve shelving sherry shield shifter shifting shiftless shifty shimmer shimmy shindig",
    "shine shingle shininess shining shiny ship shirt shivering shock shone shoplift shopper shopping",
    "shoptalk shore shortage shortcake shortcut shorten shorter shorthand shortlist shortly shortness",
    "shorts shortwave shorty shout shove showbiz showcase showdown shower showgirl showing showman",
    "shown showoff showpiece showplace showroom showy shrank shrapnel shredder shredding shrewdly",
    "shriek shrill shrimp shrine shrink shrivel shrouded shrubbery shrubs shrug shrunk shucking",
    "shudder shuffle shuffling shun shush shut shy siamese siberian sibling siding sierra siesta sift",
    "sighing silenced silencer silent silica silicon silk silliness silly silo silt silver similarly",
    "simile simmering simple simplify simply sincere sincerity singer singing single singular",
    "sinister sinless sinner sinuous sip siren sister sitcom sitter sitting situated situation",
    "sixfold sixteen sixth sixties sixtieth sixtyfold sizable sizably size sizing sizzle sizzling",
    "skater skating skedaddle skeletal skeleton skeptic sketch skewed skewer skid skied skier skies",
    "skiing skilled skillet skillful skimmed skimmer skimming skimpily skincare skinhead skinless",
    "skinning skinny skintight skipper skipping skirmish skirt skittle skydiver skylight skyline",
    "skype skyrocket skyward slab slacked slacker slacking slackness slacks slain slam slander slang",
    "slapping slapstick slashed slashing slate slather slaw sled sleek sleep sleet sleeve slept",
    "sliceable sliced slicer slicing slick slider slideshow sliding slighted slighting slightly",
    "slimness slimy slinging slingshot slinky slip slit sliver slobbery slogan sloped sloping",
    "sloppily sloppy slot slouching slouchy sludge slug slum slurp slush sly small smartly smartness",
    "smasher smashing smashup smell smelting smile smilingly smirk smite smith smitten smock smog",
    "smoked smokeless smokiness smoking smoky smolder smooth smother smudge smudgy smuggler smuggling",
    "smugly smugness snack snagged snaking snap snare snarl snazzy sneak sneer sneeze sneezing snide",
    "sniff snippet snipping snitch snooper snooze snore snoring snorkel snort snout snowbird",
    "snowboard snowbound snowcap snowdrift snowdrop snowfall snowfield snowflake snowiness snowless",
    "snowman snowplow snowshoe snowstorm snowsuit snowy snub snuff snuggle snugly snugness speak",
    "spearfish spearhead spearman spearmint species specimen specked speckled specks spectacle",
    "spectator spectrum speculate speech speed spellbind speller spelling spendable spender spending",
    "spent spew sphere spherical sphinx spider spied spiffy spill spilt spinach spinal spindle",
    "spinner spinning spinout spinster spiny spiral spirited spiritism spirits spiritual splashed",
    "splashing splashy splatter spleen splendid splendor splice splicing splinter splotchy splurge",
    "spoilage spoiled spoiler spoiling spoils spoken spokesman sponge spongy sponsor spoof spookily",
    "spooky spool spoon spore sporting sports sporty spotless spotlight spotted spotter spotting",
    "spotty spousal spouse spout sprain sprang sprawl spray spree sprig spring sprinkled sprinkler",
    "sprint sprite sprout spruce sprung spry spud spur sputter spyglass squabble squad squall",
    "squander squash squatted squatter squatting squeak squealer squealing squeamish squeegee squeeze",
    "squeezing squid squiggle squiggly squint squire squirt squishier squishy stability stabilize",
    "stable stack stadium staff stage staging stagnant stagnate stainable stained staining stainless",
    "stalemate staleness stalling stallion stamina stammer stamp stand stank staple stapling",
    "starboard starch stardom stardust starfish stargazer staring stark starless starlet starlight",
    "starlit starring starry starship starter starting startle startling startup starved starving",
    "stash state static statistic statue stature status statute statutory staunch stays steadfast",
    "steadier steadily steadying steam steed steep steerable steering steersman stegosaur stellar",
    "stem stench stencil step stereo sterile sterility sterilize sterling sternness sternum stew",
    "stick stiffen stiffly stiffness stifle stifling stillness stilt stimulant stimulate stimuli",
    "stimulus stinger stingily stinging stingray stingy stinking stinky stipend stipulate stir stitch",
    "stock stoic stoke stole stomp stonewall stoneware stonework stoning stony stood stooge stool",
    "stoop stoplight stoppable stoppage stopped stopper stopping stopwatch storable storage storeroom",
    "storewide storm stout stove stowaway stowing straddle straggler strained strainer straining",
    "strangely stranger strangle strategic strategy stratus straw stray streak stream street strength",
    "strenuous strep stress stretch strewn stricken strict stride strife strike striking strive",
    "striving strobe strode stroller strongbox strongly strongman struck structure strudel struggle",
    "strum strung strut stubbed stubble stubbly stubborn stucco stuck student studied studio study",
    "stuffed stuffing stuffy stumble stumbling stump stung stunned stunner stunning stunt stupor",
    "sturdily sturdy styling stylishly stylist stylized stylus suave subarctic subatomic subdivide",
    "subdued subduing subfloor subgroup subheader subject sublease sublet sublevel sublime submarine",
    "submerge submersed submitter subpanel subpar subplot subprime subscribe subscript subsector",
    "subside subsiding subsidize subsidy subsoil subsonic substance subsystem subtext subtitle subtly",
    "subtotal subtract subtype suburb subway subwoofer subzero succulent such suction sudden sudoku",
    "suds sufferer suffering suffice suffix suffocate suffrage sugar suggest suing suitable suitably",
    "suitcase suitor sulfate sulfide sulfite sulfur sulk sullen sulphate sulphuric sultry superbowl",
    "superglue superhero superior superjet superman supermom supernova supervise supper supplier",
    "supply support supremacy supreme surcharge surely sureness surface surfacing surfboard surfer",
    "surgery surgical surging surname surpass surplus surprise surreal surrender surrogate surround",
    "survey survival survive surviving survivor sushi suspect suspend suspense sustained sustainer",
    "swab swaddling swagger swampland swan swapping swarm sway swear sweat sweep swell swept swerve",
    "swifter swiftly swiftness swimmable swimmer swimming swimsuit swimwear swinger swinging swipe",
    "swirl switch swivel swizzle swooned swoop swoosh swore sworn swung sycamore sympathy symphonic",
    "symphony symptom synapse syndrome synergy synopses synopsis synthesis synthetic syrup system",
    "t-shirt tabasco tabby tableful tables tablet tableware tabloid tackiness tacking tackle tackling",
    "tacky taco tactful tactical tactics tactile tactless tadpole taekwondo tag tainted take taking",
    "talcum talisman tall talon tamale tameness tamer tamper tank tanned tannery tanning tantrum",
    "tapeless tapered tapering tapestry tapioca tapping taps tarantula target tarmac tarnish tarot",
    "tartar tartly tartness task tassel taste tastiness tasting tasty tattered tattle tattling tattoo",
    "taunt tavern thank that thaw theater theatrics thee theft theme theology theorize thermal",
    "thermos thesaurus these thesis thespian thicken thicket thickness thieving thievish thigh",
    "thimble thing think thinly thinner thinness thinning thirstily thirsting thirsty thirteen thirty",
    "thong thorn those thousand thrash thread threaten threefold thrift thrill thrive thriving throat",
    "throbbing throng throttle throwaway throwback thrower throwing thud thumb thumping thursday thus",
    "thwarting thyself tiara tibia tidal tidbit tidiness tidings tidy tiger tighten tightly tightness",
    "tightrope tightwad tigress tile tiling till tilt timid timing timothy tinderbox tinfoil tingle",
    "tingling tingly tinker tinkling tinsel tinsmith tint tinwork tiny tipoff tipped tipper tipping",
    "tiptoeing tiptop tiring tissue trace tracing track traction tractor trade trading tradition",
    "traffic tragedy trailing trailside train traitor trance tranquil transfer transform translate",
    "transpire transport transpose trapdoor trapeze trapezoid trapped trapper trapping traps trash",
    "travel traverse travesty tray treachery treading treadmill treason treat treble tree trekker",
    "tremble trembling tremor trench trend trespass triage trial triangle tribesman tribunal tribune",
    "tributary tribute triceps trickery trickily tricking trickle trickster tricky tricolor tricycle",
    "trident tried trifle trifocals trillion trilogy trimester trimmer trimming trimness trinity trio",
    "tripod tripping triumph trivial trodden trolling trombone trophy tropical tropics trouble",
    "troubling trough trousers trout trowel truce truck truffle trump trunks trustable trustee",
    "trustful trusting trustless truth try tubby tubeless tubular tucking tuesday tug tuition tulip",
    "tumble tumbling tummy turban turbine turbofan turbojet turbulent turf turkey turmoil turret",
    "turtle tusk tutor tutu tux tweak tweed tweet tweezers twelve twentieth twenty twerp twice",
    "twiddle twiddling twig twilight twine twins twirl twistable twisted twister twisting twisty",
    "twitch twitter tycoon tying tyke udder ultimate ultimatum ultra umbilical umbrella umpire",
    "unabashed unable unadorned unadvised unafraid unaired unaligned unaltered unarmored unashamed",
    "unaudited unawake unaware unbaked unbalance unbeaten unbend unbent unbiased unbitten unblended",
    "unblessed unblock unbolted unbounded unboxed unbraided unbridle unbroken unbuckled unbundle",
    "unburned unbutton uncanny uncapped uncaring uncertain unchain unchanged uncharted uncheck",
    "uncivil unclad unclaimed unclamped unclasp uncle unclip uncloak unclog unclothed uncoated",
    "uncoiled uncolored uncombed uncommon uncooked uncork uncorrupt uncounted uncouple uncouth",
    "uncover uncross uncrown uncrushed uncured uncurious uncurled uncut undamaged undated undaunted",
    "undead undecided undefined underage underarm undercoat undercook undercut underdog underdone",
    "underfed underfeed underfoot undergo undergrad underhand underline underling undermine undermost",
    "underpaid underpass underpay underrate undertake undertone undertook undertow underuse underwear",
    "underwent underwire undesired undiluted undivided undocked undoing undone undrafted undress",
    "undrilled undusted undying unearned unearth unease uneasily uneasy uneatable uneaten unedited",
    "unelected unending unengaged unenvied unequal unethical uneven unexpired unexposed unfailing",
    "unfair unfasten unfazed unfeeling unfiled unfilled unfitted unfitting unfixable unfixed unflawed",
    "unfocused unfold unfounded unframed unfreeze unfrosted unfrozen unfunded unglazed ungloved",
    "unglue ungodly ungraded ungreased unguarded unguided unhappily unhappy unharmed unhealthy",
    "unheard unhearing unheated unhelpful unhidden unhinge unhitched unholy unhook unicorn unicycle",
    "unified unifier uniformed uniformly unify unimpeded uninjured uninstall uninsured uninvited",
    "union uniquely unisexual unison unissued unit universal universe unjustly unkempt unkind",
    "unknotted unknowing unknown unlaced unlatch unlawful unleaded unlearned unleash unless unleveled",
    "unlighted unlikable unlimited unlined unlinked unlisted unlit unlivable unloaded unloader",
    "unlocked unlocking unlovable unloved unlovely unloving unluckily unlucky unmade unmanaged",
    "unmanned unmapped unmarked unmasked unmasking unmatched unmindful unmixable unmixed unmolded",
    "unmoral unmovable unmoved unmoving unnamable unnamed unnatural unneeded unnerve unnerving",
    "unnoticed unopened unopposed unpack unpadded unpaid unpainted unpaired unpaved unpeeled unpicked",
    "unpiloted unpinned unplanned unplanted unpleased unpledged unplowed unplug unpopular unproven",
    "unquote unranked unrated unraveled unreached unread unreal unreeling unrefined unrelated",
    "unrented unrest unretired unrevised unrigged unripe unrivaled unroasted unrobed unroll unruffled",
    "unruly unrushed unsaddle unsafe unsaid unsalted unsaved unsavory unscathed unscented unscrew",
    "unsealed unseated unsecured unseeing unseemly unseen unselect unselfish unsent unsettled",
    "unshackle unshaken unshaved unshaven unsheathe unshipped unsightly unsigned unskilled unsliced",
    "unsmooth unsnap unsocial unsoiled unsold unsolved unsorted unspoiled unspoken unstable unstaffed",
    "unstamped unsteady unsterile unstirred unstitch unstopped unstuck unstuffed unstylish unsubtle",
    "unsubtly unsuited unsure unsworn untagged untainted untaken untamed untangled untapped untaxed",
    "unthawed unthread untidy untie until untimed untimely untitled untoasted untold untouched",
    "untracked untrained untreated untried untrimmed untrue untruth unturned untwist untying unusable",
    "unused unusual unvalued unvaried unvarying unveiled unveiling unvented unviable unvisited",
    "unvocal unwanted unwarlike unwary unwashed unwatched unweave unwed unwelcome unwell unwieldy",
    "unwilling unwind unwired unwitting unwomanly unworldly unworn unworried unworthy unwound unwoven",
    "unwrapped unwritten unzip upbeat upchuck upcoming upcountry update upfront upgrade upheaval",
    "upheld uphill uphold uplifted uplifting upload upon upper upright uprising upriver uproar uproot",
    "upscale upside upstage upstairs upstart upstate upstream upstroke upswing uptake uptight uptown",
    "upturned upward upwind uranium urban urchin urethane urgency urgent urging urologist urology",
    "usable usage useable used uselessly user usher usual utensil utility utilize utmost utopia utter",
    "vacancy vacant vacate vacation vagabond vagrancy vagrantly vaguely vagueness valiant valid",
    "valium valley valuables value vanilla vanish vanity vanquish vantage vaporizer variable variably",
    "varied variety various varmint varnish varsity varying vascular vaseline vastly vastness veal",
    "vegan veggie vehicular velcro velocity velvet vendetta vending vendor veneering vengeful",
    "venomous ventricle venture venue venus verbalize verbally verbose verdict verify verse version",
    "versus vertebrae vertical vertigo very vessel vest veteran veto vexingly viability viable vibes",
    "vice vicinity victory video viewable viewer viewing viewless viewpoint vigorous village villain",
    "vindicate vineyard vintage violate violation violator violet violin viper viral virtual virtuous",
    "virus visa viscosity viscous viselike visible visibly vision visiting visitor visor vista",
    "vitality vitalize vitally vitamins vivacious vividly vividness vixen vocalist vocalize vocally",
    "vocation voice voicing void volatile volley voltage volumes voter voting voucher vowed vowel",
    "voyage wackiness wad wafer waffle waged wager wages waggle wagon wake waking walk walmart walnut",
    "walrus waltz wand wannabe wanted wanting wasabi washable washbasin washboard washbowl washcloth",
    "washday washed washer washhouse washing washout washroom washstand washtub wasp wasting watch",
    "water waviness waving wavy whacking whacky wham wharf wheat whenever whiff whimsical whinny",
    "whiny whisking whoever whole whomever whoopee whooping whoops why wick widely widen widget widow",
    "width wieldable wielder wife wifi wikipedia wildcard wildcat wilder wildfire wildfowl wildland",
    "wildlife wildly wildness willed willfully willing willow willpower wilt wimp wince wincing wind",
    "wing winking winner winnings winter wipe wired wireless wiring wiry wisdom wise wish wisplike",
    "wispy wistful wizard wobble wobbling wobbly wok wolf wolverine womanhood womankind womanless",
    "womanlike womanly womb woof wooing wool woozy word work worried worrier worrisome worry",
    "worsening worshiper worst wound woven wow wrangle wrath wreath wreckage wrecker wrecking wrench",
    "wriggle wriggly wrinkle wrinkly wrist writing written wrongdoer wronged wrongful wrongly",
    "wrongness wrought xbox xerox yahoo yam yanking yapping yard yarn yeah yearbook yearling yearly",
    "yearning yeast yelling yelp yen yesterday yiddish yield yin yippee yo-yo yodel yoga yogurt",
    "yonder yoyo yummy zap zealous zebra zen zeppelin zero zestfully zesty zigzagged zipfile zipping",
    "zippy zips zit zodiac zombie zone zoning zookeeper zoologist zoology zoom",
]
