import lib.RocNum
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
## - `play`             6-round conversion challenge (guess/hint/undo/next/
##                      quit/score; the calculator and tape pause/hide during
##                      a round; the seed picks one of eight quantity
##                      variants, winning raises the difficulty for the
##                      next campaign and losing eases it by one step;
##                      hints add escalating score debt (15, then 30) that
##                      survives quit/reset/restore until a correct guess
##                      pays it; add1/add10/add100/add1000 and the
##                      matching sub* commands build a button guess that a
##                      bare `guess` submits, so the declared Buttons row
##                      alone can play a whole game)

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
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    seed : U64,
    game_campaign : U64,
    game_difficulty : U64,
    game_misses : U64,
    game_pending : U64,
    game_debt : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    prev_campaign : U64,
    prev_difficulty : U64,
    prev_misses : U64,
    prev_debt : U64,
    has_prev : Bool,
}

## One challenge round: guess a whole number within `tol` of `answer`.
Round : { prompt : Str, answer : U64, tol : U64, hint1 : Str, hint2 : Str, reveal : Str }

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
init = |seed| {
    table: pinned_rates,
    supplied: [],
    tape: [],
    steps: 0,
    last_msg: "READY calc-units-fx",
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    seed,
    game_campaign: 0,
    game_difficulty: 0,
    game_misses: 0,
    game_pending: 0,
    game_debt: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 3,
    prev_tries: 3,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    prev_campaign: 0,
    prev_difficulty: 0,
    prev_misses: 0,
    prev_debt: 0,
    has_prev: Bool.False,
}

## The declared Buttons row is state-aware: every label shown parses
## verbatim as a command that is valid in that state. Idle offers no
## guess/hint/quit, a live round offers the button-guess builders plus
## guess (hint/undo only while they can still do something), and a
## finished game offers next instead of the dead round commands.
buttons_text : Str
buttons_text = "Buttons: [play] [score] [help] [reset] [rates] [units] [clear]"

buttons_of : Model -> Str
buttons_of = |model| {
    if model.game_status == 1 {
        hint_part = if model.game_hints < 2 { " [hint]" } else { "" }
        undo_part = if model.has_prev { " [undo]" } else { "" }
        "Buttons: [add1] [add10] [add100] [add1000] [sub1] [sub10] [sub100] [sub1000] [guess]${hint_part}${undo_part} [quit] [score] [help] [reset]"
    } else if model.game_status == 2 or model.game_status == 3 {
        "Buttons: [next] [score] [help] [reset] [rates] [units] [clear]"
    } else if model.has_prev {
        "Buttons: [play] [undo] [score] [help] [reset] [rates] [units] [clear]"
    } else {
        buttons_text
    }
}

help_text : Str
help_text = "COMMANDS: convert <expr> | <expr> | rates | pinned | units | rate <code> <per-eur> | clear | reset | help | usage | play | guess [<n>] | add1/add10/add100/add1000/sub1/sub10/sub100/sub1000 (build a button guess) | hint (debt 15, then 30) | undo | next | quit | score."

## Command verbs match case-insensitively, so a button label or a typed
## `Play`/`HINT`/`Reset` is never a dead command. Expressions and unit
## names keep their case (only the known command verbs are folded).
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper_ascii : Str -> Str
upper_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

## Tabs are whitespace too: a pasted `guess\t16` or `1 mi\tto\tkm` must
## not be a dead/silent line just because it used tabs instead of spaces.
tabs_to_spaces : Str -> Str
tabs_to_spaces = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b == 9 { 32 } else { b }))

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| RocNum.min_u64(RocNum.max_u64(v, lo), hi)

arity_msg : Model, Str -> Model
arity_msg = |model, usage| with_msg(model, "ERROR usage: ${usage} - nothing changed")

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(tabs_to_spaces(Line.format_line(raw_ev)))
    words = List.keep_if(Str.split_on(line, " "), |w| w != "")
    verb = lower_ascii(List.get(words, 0) ?? "")
    arg = List.get(words, 1) ?? ""
    argc = List.len(words)
    if verb == "" {
        if model.game_status == 1 {
            with_msg(model, prompt_text(model))
        } else {
            with_msg(model, "READY calc-units-fx - type help, play, or an expression like 1 mi to km. ${buttons_of(model)}")
        }
    } else if verb == "play" or verb == "start" or verb == "begin" or verb == "next" or verb == "again" {
        if argc == 1 { game_start(model) } else { arity_msg(model, "play") }
    } else if verb == "guess" {
        if argc == 1 { game_guess_pending(model) } else if argc == 2 { game_guess(model, arg) } else { arity_msg(model, "guess [<n>]") }
    } else if verb == "add1" or verb == "add10" or verb == "add100" or verb == "add1000" or verb == "sub1" or verb == "sub10" or verb == "sub100" or verb == "sub1000" {
        if argc == 1 { game_adjust(model, verb) } else { arity_msg(model, "add1|add10|add100|add1000|sub1|sub10|sub100|sub1000") }
    } else if verb == "hint" or verb == "clue" {
        if argc == 1 { game_hint(model) } else { arity_msg(model, "hint") }
    } else if verb == "undo" {
        if argc == 1 { game_undo(model) } else { arity_msg(model, "undo") }
    } else if verb == "quit" {
        if argc == 1 { game_quit(model) } else { arity_msg(model, "quit") }
    } else if verb == "score" {
        if argc == 1 { with_msg(model, game_status_text(model)) } else { arity_msg(model, "score") }
    } else if model.game_status == 1 and verb != "" and verb != "reset" and verb != "help" and verb != "usage" {
        if argc == 1 and guess_ok(verb) {
            game_guess(model, verb)
        } else {
            with_msg(model, "ERROR GAME PAUSED calculator during round ${model.game_level.to_str()}/6 - guess, hint, undo or quit first")
        }
    } else {
        match verb {
            "" => model
            "reset" => if argc == 1 { reset_model(model) } else { arity_msg(model, "reset") }
            "help" => if argc == 1 { with_msg(model, help_msg(model)) } else { arity_msg(model, "help") }
            "usage" => if argc == 1 { with_msg(model, help_msg(model)) } else { arity_msg(model, "usage") }
            "clear" => if argc == 1 { { ..model, tape: [], has_prev: Bool.False, steps: model.steps + 1, last_msg: "CLEARED" } } else { arity_msg(model, "clear") }
            "rates" => if argc == 1 { { ..with_msg(model, "RATES ${banner(model)}; ${U64.to_str(List.len(model.table))} currencies plus EUR"), has_prev: Bool.False } } else { arity_msg(model, "rates") }
            "pinned" => if argc == 1 { { ..model, table: pinned_rates, supplied: [], has_prev: Bool.False, steps: model.steps + 1, last_msg: "RATES ${banner(init(0))}" } } else { arity_msg(model, "pinned") }
            "units" => if argc == 1 { { ..with_msg(model, "UNITS ${unit_names}"), has_prev: Bool.False } } else { arity_msg(model, "units") }
            "rate" => if argc == 3 { supply_rate(model, arg, List.get(words, 2) ?? "") } else { arity_msg(model, "rate <code> <per-eur>") }
            "convert" => calculate(model, Str.trim(rest_after_command(line)))
            _ => calculate(model, line)
        }
    }
}

## Help during a round re-shows the prompt (and any paid-for hints) so
## asking for help never loses the round's revealed information.
help_msg : Model -> Str
help_msg = |model| if model.game_status == 1 { "${help_text} ${buttons_of(model)} ${prompt_text(model)}" } else { "${help_text} ${buttons_of(model)}" }

## Reset clears only the game. The tape and supplied rates are the
## person's calculator setup and survive (`clear` and `pinned` remove
## those explicitly); the seed, campaign rotation and unpaid hint debt
## also survive, so resetting cannot farm the easy first variant again
## or erase what revealed hints cost. A game that had been started
## rotates the variant, a won game raises difficulty and a lost game
## eases it by one step, exactly as starting the next campaign would.
reset_model : Model -> Model
reset_model = |model| {
    campaign = if model.game_level > 0 { RocNum.min_u64(model.game_campaign + 1, 1000000) } else { model.game_campaign }
    difficulty = next_difficulty(model)
    shown_campaign = campaign + 1
    {
        ..model,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        game_campaign: campaign,
        game_difficulty: difficulty,
        game_misses: 0,
        game_pending: 0,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 3,
        prev_tries: 3,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        prev_campaign: campaign,
        prev_difficulty: difficulty,
        prev_misses: 0,
        prev_debt: model.game_debt,
        has_prev: Bool.False,
        steps: model.steps + 1,
        last_msg: "RESET game cleared; tape and supplied rates kept (clear/pinned remove those); campaign ${shown_campaign.to_str()}, difficulty ${difficulty.to_str()}${debt_text(model)} - type play for the next challenge",
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { ..model, steps: model.steps + 1, last_msg: msg }

banner : Model -> Str
banner = |model| {
    base = "pinned ECB ${pinned_date} (offline)"
    if List.is_empty(model.supplied) { base } else { "${base}; supplied ${Str.join_with(model.supplied, ", ")}" }
}

## Using the calculator (or rate/unit information) after quitting a
## round clears the one-step undo, so quit -> calculate the answer ->
## undo back into the round cannot bypass the paused calculator.
supply_rate : Model, Str, Str -> Model
supply_rate = |model, raw_code, amount| {
    code = upper_ascii(raw_code)
    if !(is_currency_code(code)) or code == "EUR" {
        { ..with_msg(model, "ERROR rate needs a three-letter code other than EUR, e.g. rate USD 1.09"), has_prev: Bool.False }
    } else {
        match Dec.from_str(amount) {
            Ok(per_eur) => {
                if per_eur <= 0.0 or per_eur > max_rate {
                    { ..with_msg(model, "ERROR rate must be above 0 and at most 10^9 units per EUR"), has_prev: Bool.False }
                } else if !(List.any(model.supplied, |c| c == code)) and List.len(model.supplied) >= 64 {
                    { ..with_msg(model, "ERROR at most 64 supplied rates - pinned clears them"), has_prev: Bool.False }
                } else {
                    table = List.append(List.keep_if(model.table, |r| r.code != code), { code, per_eur })
                    supplied = List.append(List.keep_if(model.supplied, |c| c != code), code)
                    {
                        ..model,
                        table,
                        supplied,
                        has_prev: Bool.False,
                        steps: model.steps + 1,
                        last_msg: "RATE ${code} ${fmt_dec(per_eur)} per EUR (supplied)",
                    }
                }
            }
            Err(_) => { ..with_msg(model, "ERROR rate needs a number of units per EUR, e.g. rate USD 1.09"), has_prev: Bool.False }
        }
    }
}

calculate : Model, Str -> Model
calculate = |model, input| match evaluate(input, model.table) {
    Ok(result) => {
        {
            ..model,
            tape: List.take_last(List.append(model.tape, { input, result }), max_tape),
            has_prev: Bool.False,
            steps: model.steps + 1,
            last_msg: "RESULT ${result}",
        }
    }
    Err(msg) => { ..with_msg(model, msg), has_prev: Bool.False }
}

## ---- conversion challenge --------------------------------------------------
##
## `play` starts a 6-round arcade challenge: GOAL clear all 6 rounds by
## guessing each conversion as a whole number within the round's
## tolerance. 3 lives, 3 tries per life, up to 2 hints per round
## (escalating hint debt, below), and losing a life costs 50 score. A
## correct guess awards 100*level + tries bonus (50/25/0 for 0/1/2+
## misses this round, so a life-loss tries reset cannot re-earn it -
## important when the -50 penalty floors at a score of 0) + 10*streak
## + 25*difficulty, minus unpaid hint debt. Hints cost escalating
## debt (first 15, second 30) that is only paid by a correct guess:
## quit, reset, calculator use and snapshot restore all keep it, so
## learning the conversion rule from a hint and bailing out cannot
## make the next campaign free. The seed picks one of eight quantity
## variants per round, so a fresh
## seat does not replay the identical game; starting again after a game
## that was begun rotates the variant, winning raises the difficulty
## (tolerances tighten, awards grow) for the next campaign and losing
## eases it by one step (never below 0), so a hard campaign is a
## ladder, not a wall. Grades run S/A/B/C/D for a win by score against
## the best reachable total; any loss is F, however deep. While a
## round is live (game_status 1) the calculator is paused; status 0 is
## no game (the plain calculator), 2 is won, 3 is lost.
##
## Every game move snapshots the prior game fields into prev_* for
## one-step `undo`, but undo is monotonic: it can step back a move, yet
## revealed hints, spent tries/lives, a lost streak and score penalties
## stay spent, and a finished game cannot be resurrected after its
## answer was revealed. Using the calculator after quitting clears the
## undo, so quit -> calculate -> undo cannot bypass the pause.

## Quantity variant for this campaign: seed and campaign both rotate
## it. Seeds 0-7 keep their legacy variant (seed 0 is the original
## layout); higher seed bits fold in too, so seed 8 is not a replay of
## seed 0 and the whole seed actually varies the job set.
variant_of : Model -> U64
variant_of = |model| (model.seed % 8 + (model.seed / 8) % 8 + (model.seed / 64) % 8 + (model.seed / 512) % 8 + model.game_campaign % 8) % 8

## Difficulty for the next campaign: a win raises it, a loss eases it
## by one step (floor 0), anything else keeps it.
next_difficulty : Model -> U64
next_difficulty = |model| {
    if model.game_status == 2 {
        RocNum.min_u64(model.game_difficulty + 1, 1000000)
    } else if model.game_status == 3 and model.game_difficulty > 0 {
        model.game_difficulty - 1
    } else {
        model.game_difficulty
    }
}

## Unpaid hint debt, named wherever the score is shown.
debt_text : Model -> Str
debt_text = |model| if model.game_debt > 0 { ", hint debt ${model.game_debt.to_str()} owed on the next correct guess" } else { "" }

difficulty_step : Model -> U64
difficulty_step = |model| RocNum.min_u64(model.game_difficulty, 3)

round_of : U64, U64 -> Round
round_of = |level, variant| match level {
    1 => match variant {
        1 => { prompt: "Round 1/6: 20 mi to km - guess whole km", answer: 32, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 20 by 1.6", hint2: "Between 30 and 34 km", reveal: "20 mi = 32.18688 km" }
        2 => { prompt: "Round 1/6: 5 mi to km - guess whole km", answer: 8, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 5 by 1.6", hint2: "Between 6 and 10 km", reveal: "5 mi = 8.04672 km" }
        3 => { prompt: "Round 1/6: 30 mi to km - guess whole km", answer: 48, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 30 by 1.6", hint2: "Between 46 and 50 km", reveal: "30 mi = 48.28032 km" }
        4 => { prompt: "Round 1/6: 15 mi to km - guess whole km", answer: 24, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 15 by 1.6", hint2: "Between 22 and 26 km", reveal: "15 mi = 24.14016 km" }
        5 => { prompt: "Round 1/6: 25 mi to km - guess whole km", answer: 40, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 25 by 1.6", hint2: "Between 38 and 42 km", reveal: "25 mi = 40.2336 km" }
        6 => { prompt: "Round 1/6: 40 mi to km - guess whole km", answer: 64, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 40 by 1.6", hint2: "Between 62 and 66 km", reveal: "40 mi = 64.37376 km" }
        7 => { prompt: "Round 1/6: 50 mi to km - guess whole km", answer: 80, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 50 by 1.6", hint2: "Between 78 and 82 km", reveal: "50 mi = 80.4672 km" }
        _ => { prompt: "Round 1/6: 10 mi to km - guess whole km", answer: 16, tol: 1, hint1: "1 mi is about 1.6 km, so multiply 10 by 1.6", hint2: "Between 14 and 18 km", reveal: "10 mi = 16.09344 km" }
    }
    2 => match variant {
        1 => { prompt: "Round 2/6: 50 degC to degF - guess whole degF", answer: 122, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 112 and 132 degF", reveal: "50 degC = 122 degF" }
        2 => { prompt: "Round 2/6: 0 degC to degF - guess whole degF", answer: 32, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 22 and 42 degF", reveal: "0 degC = 32 degF" }
        3 => { prompt: "Round 2/6: 20 degC to degF - guess whole degF", answer: 68, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 58 and 78 degF", reveal: "20 degC = 68 degF" }
        4 => { prompt: "Round 2/6: 10 degC to degF - guess whole degF", answer: 50, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 40 and 60 degF", reveal: "10 degC = 50 degF" }
        5 => { prompt: "Round 2/6: 30 degC to degF - guess whole degF", answer: 86, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 76 and 96 degF", reveal: "30 degC = 86 degF" }
        6 => { prompt: "Round 2/6: 60 degC to degF - guess whole degF", answer: 140, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 130 and 150 degF", reveal: "60 degC = 140 degF" }
        7 => { prompt: "Round 2/6: 80 degC to degF - guess whole degF", answer: 176, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 166 and 186 degF", reveal: "80 degC = 176 degF" }
        _ => { prompt: "Round 2/6: 100 degC to degF - guess whole degF", answer: 212, tol: 5, hint1: "degF = degC * 9/5 + 32", hint2: "Between 202 and 222 degF", reveal: "100 degC = 212 degF" }
    }
    3 => match variant {
        1 => { prompt: "Round 3/6: 6 ft to cm - guess whole cm", answer: 183, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 173 and 193 cm", reveal: "6 ft = 182.88 cm" }
        2 => { prompt: "Round 3/6: 3 ft to cm - guess whole cm", answer: 91, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 81 and 101 cm", reveal: "3 ft = 91.44 cm" }
        3 => { prompt: "Round 3/6: 10 ft to cm - guess whole cm", answer: 305, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 295 and 315 cm", reveal: "10 ft = 304.8 cm" }
        4 => { prompt: "Round 3/6: 4 ft to cm - guess whole cm", answer: 122, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 112 and 132 cm", reveal: "4 ft = 121.92 cm" }
        5 => { prompt: "Round 3/6: 7 ft to cm - guess whole cm", answer: 213, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 203 and 223 cm", reveal: "7 ft = 213.36 cm" }
        6 => { prompt: "Round 3/6: 8 ft to cm - guess whole cm", answer: 244, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 234 and 254 cm", reveal: "8 ft = 243.84 cm" }
        7 => { prompt: "Round 3/6: 12 ft to cm - guess whole cm", answer: 366, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 356 and 376 cm", reveal: "12 ft = 365.76 cm" }
        _ => { prompt: "Round 3/6: 5 ft to cm - guess whole cm", answer: 152, tol: 5, hint1: "1 ft = 30.48 cm exactly", hint2: "Between 142 and 162 cm", reveal: "5 ft = 152.4 cm" }
    }
    4 => match variant {
        1 => { prompt: "Round 4/6: 50 USD to EUR (pinned rate) - guess whole EUR", answer: 46, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 50 by 1.088", hint2: "Between 40 and 52 EUR", reveal: "50 USD = 45.96 EUR at the pinned rate" }
        2 => { prompt: "Round 4/6: 200 USD to EUR (pinned rate) - guess whole EUR", answer: 184, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 200 by 1.088", hint2: "Between 178 and 190 EUR", reveal: "200 USD = 183.82 EUR at the pinned rate" }
        3 => { prompt: "Round 4/6: 25 USD to EUR (pinned rate) - guess whole EUR", answer: 23, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 25 by 1.088", hint2: "Between 17 and 29 EUR", reveal: "25 USD = 22.98 EUR at the pinned rate" }
        4 => { prompt: "Round 4/6: 75 USD to EUR (pinned rate) - guess whole EUR", answer: 69, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 75 by 1.088", hint2: "Between 63 and 75 EUR", reveal: "75 USD = 68.93 EUR at the pinned rate" }
        5 => { prompt: "Round 4/6: 150 USD to EUR (pinned rate) - guess whole EUR", answer: 138, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 150 by 1.088", hint2: "Between 132 and 144 EUR", reveal: "150 USD = 137.87 EUR at the pinned rate" }
        6 => { prompt: "Round 4/6: 300 USD to EUR (pinned rate) - guess whole EUR", answer: 276, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 300 by 1.088", hint2: "Between 270 and 282 EUR", reveal: "300 USD = 275.74 EUR at the pinned rate" }
        7 => { prompt: "Round 4/6: 500 USD to EUR (pinned rate) - guess whole EUR", answer: 460, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 500 by 1.088", hint2: "Between 454 and 466 EUR", reveal: "500 USD = 459.56 EUR at the pinned rate" }
        _ => { prompt: "Round 4/6: 100 USD to EUR (pinned rate) - guess whole EUR", answer: 92, tol: 3, hint1: "Pinned rate is 1.088 USD per EUR, so divide 100 by 1.088", hint2: "Between 86 and 98 EUR", reveal: "100 USD = 91.91 EUR at the pinned rate" }
    }
    5 => match variant {
        1 => { prompt: "Round 5/6: 30 mi/h to km/h - guess whole km/h", answer: 48, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 44 and 52 km/h", reveal: "30 mi/h = 48.28032 km/h" }
        2 => { prompt: "Round 5/6: 45 mi/h to km/h - guess whole km/h", answer: 72, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 68 and 76 km/h", reveal: "45 mi/h = 72.42048 km/h" }
        3 => { prompt: "Round 5/6: 70 mi/h to km/h - guess whole km/h", answer: 113, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 109 and 117 km/h", reveal: "70 mi/h = 112.65408 km/h" }
        4 => { prompt: "Round 5/6: 20 mi/h to km/h - guess whole km/h", answer: 32, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 28 and 36 km/h", reveal: "20 mi/h = 32.18688 km/h" }
        5 => { prompt: "Round 5/6: 40 mi/h to km/h - guess whole km/h", answer: 64, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 60 and 68 km/h", reveal: "40 mi/h = 64.37376 km/h" }
        6 => { prompt: "Round 5/6: 55 mi/h to km/h - guess whole km/h", answer: 89, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 85 and 93 km/h", reveal: "55 mi/h = 88.51392 km/h" }
        7 => { prompt: "Round 5/6: 65 mi/h to km/h - guess whole km/h", answer: 105, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 101 and 109 km/h", reveal: "65 mi/h = 104.60736 km/h" }
        _ => { prompt: "Round 5/6: 60 mi/h to km/h - guess whole km/h", answer: 97, tol: 2, hint1: "Multiply mi/h by about 1.609 to get km/h", hint2: "Between 93 and 101 km/h", reveal: "60 mi/h = 96.56064 km/h" }
    }
    _ => match variant {
        1 => { prompt: "Round 6/6: 1 kWh to kJ - guess whole kJ", answer: 3600, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 3400 and 3800 kJ", reveal: "1 kWh = 3600 kJ" }
        2 => { prompt: "Round 6/6: 3 kWh to kJ - guess whole kJ", answer: 10800, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 10600 and 11000 kJ", reveal: "3 kWh = 10800 kJ" }
        3 => { prompt: "Round 6/6: 5 kWh to kJ - guess whole kJ", answer: 18000, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 17800 and 18200 kJ", reveal: "5 kWh = 18000 kJ" }
        4 => { prompt: "Round 6/6: 4 kWh to kJ - guess whole kJ", answer: 14400, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 14200 and 14600 kJ", reveal: "4 kWh = 14400 kJ" }
        5 => { prompt: "Round 6/6: 6 kWh to kJ - guess whole kJ", answer: 21600, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 21400 and 21800 kJ", reveal: "6 kWh = 21600 kJ" }
        6 => { prompt: "Round 6/6: 8 kWh to kJ - guess whole kJ", answer: 28800, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 28600 and 29000 kJ", reveal: "8 kWh = 28800 kJ" }
        7 => { prompt: "Round 6/6: 10 kWh to kJ - guess whole kJ", answer: 36000, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 35800 and 36200 kJ", reveal: "10 kWh = 36000 kJ" }
        _ => { prompt: "Round 6/6: 2 kWh to kJ - guess whole kJ", answer: 7200, tol: 100, hint1: "1 kWh = 3600 kJ", hint2: "Between 7000 and 7400 kJ", reveal: "2 kWh = 7200 kJ" }
    }
}

current_round : Model -> Round
current_round = |model| round_of(model.game_level, variant_of(model))

## Difficulty tightens the tolerance (never below 1).
tol_of : Model, Round -> U64
tol_of = |model, round| RocNum.max_u64(round.tol / (1 + difficulty_step(model)), 1)

## Hints already paid for stay visible in every prompt/status, so a
## score/help/restore round-trip never loses revealed information.
hints_text : Model, Round -> Str
hints_text = |model, round| {
    if model.game_hints >= 2 {
        " Hints revealed: ${round.hint1}; ${round.hint2}."
    } else if model.game_hints == 1 {
        " Hint revealed: ${round.hint1}."
    } else {
        ""
    }
}

prompt_text : Model -> Str
prompt_text = |model| {
    round = current_round(model)
    tol = tol_of(model, round)
    danger = if model.game_lives <= 1 { " DANGER last life." } else if model.game_tries <= 1 { " DANGER last try on this life." } else { "" }
    revealed = hints_text(model, round)
    "GAME GOAL clear all 6 rounds. ${round.prompt} (within +/-${tol.to_str()}). SCORE ${model.game_score.to_str()}${debt_text(model)}. Tries ${model.game_tries.to_str()}, lives ${model.game_lives.to_str()}, misses this round ${model.game_misses.to_str()}. Button guess ${model.game_pending.to_str()} (add1/add10/add100/add1000/sub1/sub10/sub100/sub1000, then guess), or guess <n> / just <n>, hint, undo or quit.${danger}${revealed}"
}

## S-F grade: a win grades by score against the best reachable total
## at this difficulty step (S also needs every life intact); any loss
## is F, however deep the run got, so progress alone cannot buy a
## passing grade.
grade_text : Model -> Str
grade_text = |model| {
    if model.game_status == 2 {
        best = 2550 + 150 * difficulty_step(model)
        if model.game_lives >= 3 and model.game_score + 100 >= best {
            "S"
        } else if model.game_score * 10 >= best * 9 {
            "A"
        } else if model.game_score * 5 >= best * 4 {
            "B"
        } else if model.game_score * 20 >= best * 13 {
            "C"
        } else {
            "D"
        }
    } else {
        "F"
    }
}

game_status_text : Model -> Str
game_status_text = |model| {
    if model.game_status == 1 {
        round = current_round(model)
        tol = tol_of(model, round)
        revealed = hints_text(model, round)
        danger = if model.game_lives <= 1 { " DANGER last life." } else if model.game_tries <= 1 { " DANGER last try on this life." } else { "" }
        campaign = model.game_campaign + 1
        "GAME GOAL clear all 6 rounds. Round ${model.game_level.to_str()}/6 campaign ${campaign.to_str()} difficulty ${model.game_difficulty.to_str()} score ${model.game_score.to_str()} lives ${model.game_lives.to_str()} tries ${model.game_tries.to_str()} streak ${model.game_streak.to_str()} hints ${model.game_hints.to_str()}/2 misses ${model.game_misses.to_str()} button guess ${model.game_pending.to_str()} within +/-${tol.to_str()} - ${round.prompt}.${debt_text(model)}${danger}${revealed}"
    } else if model.game_status == 2 {
        grade = grade_text(model)
        "GAME WON GOAL cleared. SCORE ${model.game_score.to_str()} final, lives ${model.game_lives.to_str()} streak ${model.game_streak.to_str()} grade ${grade}${debt_text(model)} - type play or next for a harder campaign, or use the calculator"
    } else if model.game_status == 3 {
        grade = grade_text(model)
        "GAME OVER DANGER spent: out of lives at round ${model.game_level.to_str()}/6. SCORE ${model.game_score.to_str()} final, grade ${grade}${debt_text(model)} - type play or next for an eased retry, or use the calculator"
    } else if model.game_level > 0 {
        "GAME GOAL clear all 6 rounds. Left at round ${model.game_level.to_str()}/6, SCORE ${model.game_score.to_str()}${debt_text(model)} - type play for a fresh 6-round challenge, or use the calculator"
    } else {
        "GAME GOAL clear all 6 rounds. SCORE ${model.game_score.to_str()}${debt_text(model)}, no challenge yet - type play for the 6-round conversion challenge, or use the calculator"
    }
}

## Remember the current game fields so `undo` can step back once.
save_prev : Model -> Model
save_prev = |model| {
    ..model,
    prev_level: model.game_level,
    prev_score: model.game_score,
    prev_lives: model.game_lives,
    prev_tries: model.game_tries,
    prev_hints: model.game_hints,
    prev_streak: model.game_streak,
    prev_status: model.game_status,
    prev_campaign: model.game_campaign,
    prev_difficulty: model.game_difficulty,
    prev_misses: model.game_misses,
    prev_debt: model.game_debt,
    has_prev: Bool.True,
}

game_start : Model -> Model
game_start = |model| {
    if model.game_status == 1 {
        with_msg(model, "ERROR GAME already playing round ${model.game_level.to_str()}/6 - guess, hint, undo or quit first")
    } else {
        campaign = if model.game_level > 0 { RocNum.min_u64(model.game_campaign + 1, 1000000) } else { model.game_campaign }
        difficulty = next_difficulty(model)
        next = {
            ..save_prev(model),
            game_level: 1,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_hints: 0,
            game_streak: 0,
            game_status: 1,
            game_campaign: campaign,
            game_difficulty: difficulty,
            game_misses: 0,
            game_pending: 0,
            steps: model.steps + 1,
            last_msg: "",
        }
        shown_campaign = campaign + 1
        escalation = if difficulty > model.game_difficulty {
            "GAME campaign ${shown_campaign.to_str()}, difficulty up to ${difficulty.to_str()}: tighter tolerances, +25 award per difficulty step up to step 3. "
        } else if difficulty < model.game_difficulty {
            "GAME campaign ${shown_campaign.to_str()}, difficulty eased to ${difficulty.to_str()} after the loss: wider tolerances, smaller awards. "
        } else if campaign > 0 {
            "GAME campaign ${shown_campaign.to_str()}, difficulty ${difficulty.to_str()}. "
        } else {
            ""
        }
        { ..next, last_msg: "${escalation}${prompt_text(next)}" }
    }
}

## A guess is whole-number digits, optionally with a leading '-'.
guess_ok : Str -> Bool
guess_ok = |text| {
    bytes = Str.to_utf8(text)
    digits = if (List.get(bytes, 0) ?? 0) == 45 { List.drop_first(bytes, 1) } else { bytes }
    !(List.is_empty(digits)) and List.all(digits, |b| b >= 48 and b <= 57)
}

guess_neg : Str -> Bool
guess_neg = |text| (List.get(Str.to_utf8(text), 0) ?? 0) == 45

## Magnitude of a guess, capped so a huge digit string cannot overflow.
guess_mag : Str -> U64
guess_mag = |text| List.fold(Str.to_utf8(text), 0, |acc, b| {
    if b >= 48 and b <= 57 and acc <= 100000000 {
        acc * 10 + (b - 48).to_u64()
    } else {
        acc
    }
})

game_guess : Model, Str -> Model
game_guess = |model, text| {
    if model.game_status != 1 {
        with_msg(model, "ERROR GAME no round in progress - type play for the 6-round conversion challenge")
    } else if !(guess_ok(text)) {
        with_msg(model, "ERROR GAME guess a whole number, e.g. guess 16 - no try used. ${prompt_text(model)}")
    } else {
        round = current_round(model)
        tol = tol_of(model, round)
        mag = guess_mag(text)
        correct = !(guess_neg(text)) and mag + tol >= round.answer and round.answer + tol >= mag
        if correct {
            game_correct(model, round)
        } else {
            game_wrong(model, round, guess_neg(text) or mag < round.answer)
        }
    }
}

## A bare `guess` (the Buttons label, verbatim) submits the button
## guess built with add*/sub*; it starts at 0 each round, so pressing
## it untouched is a real (usually wrong) guess of 0, never a dead
## arity error. Building a guess is not a game move: it does not
## overwrite the one-step undo, and undo clears the built guess.
game_guess_pending : Model -> Model
game_guess_pending = |model| {
    if model.game_status != 1 {
        with_msg(model, "ERROR GAME no round in progress - type play for the 6-round conversion challenge")
    } else {
        game_guess(model, model.game_pending.to_str())
    }
}

game_adjust : Model, Str -> Model
game_adjust = |model, verb| {
    if model.game_status != 1 {
        with_msg(model, "ERROR GAME no round in progress - type play for the 6-round conversion challenge")
    } else {
        amount = if verb == "add1" or verb == "sub1" {
            1
        } else if verb == "add10" or verb == "sub10" {
            10
        } else if verb == "add100" or verb == "sub100" {
            100
        } else {
            1000
        }
        pending = if Str.starts_with(verb, "add") {
            RocNum.min_u64(model.game_pending + amount, 99999)
        } else if model.game_pending >= amount {
            model.game_pending - amount
        } else {
            0
        }
        next = { ..model, game_pending: pending, steps: model.steps + 1, last_msg: "" }
        { ..next, last_msg: "GAME button guess ${pending.to_str()}. ${prompt_text(next)}" }
    }
}

game_correct : Model, Round -> Model
game_correct = |model, round| {
    tries_bonus = if model.game_misses == 0 { 50 } else if model.game_misses == 1 { 25 } else { 0 }
    base = 100 * model.game_level + tries_bonus + 10 * model.game_streak + 25 * difficulty_step(model)
    award = if base > model.game_debt { base - model.game_debt } else { 0 }
    debt_left = if model.game_debt > base { model.game_debt - base } else { 0 }
    score = model.game_score + award
    if model.game_level >= 6 {
        next = {
            ..save_prev(model),
            game_score: score,
            game_streak: model.game_streak + 1,
            game_status: 2,
            game_misses: 0,
            game_pending: 0,
            game_debt: debt_left,
            steps: model.steps + 1,
            last_msg: "",
        }
        grade = grade_text(next)
        { ..next, last_msg: "GAME WON correct, +${award.to_str()} (${round.reveal}). Final score ${score.to_str()}, lives ${model.game_lives.to_str()}, grade ${grade}. Type play or next for a harder campaign, or use the calculator." }
    } else {
        next = {
            ..save_prev(model),
            game_level: model.game_level + 1,
            game_score: score,
            game_tries: 3,
            game_hints: 0,
            game_streak: model.game_streak + 1,
            game_misses: 0,
            game_pending: 0,
            game_debt: debt_left,
            steps: model.steps + 1,
            last_msg: "",
        }
        { ..next, last_msg: "GAME CORRECT +${award.to_str()} (${round.reveal}). ${prompt_text(next)}" }
    }
}

game_wrong : Model, Round, Bool -> Model
game_wrong = |model, round, too_low| {
    direction = if too_low { "higher" } else { "lower" }
    tries_left = if model.game_tries == 0 { 0 } else { model.game_tries - 1 }
    if tries_left > 0 {
        next = {
            ..save_prev(model),
            game_tries: tries_left,
            game_streak: 0,
            game_misses: model.game_misses + 1,
            game_pending: 0,
            steps: model.steps + 1,
            last_msg: "",
        }
        { ..next, last_msg: "GAME WRONG - guess ${direction}. DANGER tries left ${tries_left.to_str()}, lives ${model.game_lives.to_str()}, score ${model.game_score.to_str()}. ${prompt_text(next)}" }
    } else {
        lives_left = if model.game_lives == 0 { 0 } else { model.game_lives - 1 }
        if lives_left == 0 {
            next = {
                ..save_prev(model),
                game_lives: 0,
                game_tries: 0,
                game_streak: 0,
                game_status: 3,
                game_misses: model.game_misses + 1,
                game_pending: 0,
                steps: model.steps + 1,
                last_msg: "",
            }
            grade = grade_text(next)
            { ..next, last_msg: "GAME OVER - guess ${direction} was needed; the answer: ${round.reveal}. Final score ${model.game_score.to_str()}, grade ${grade}. Type play or next to try again, or use the calculator." }
        } else {
            score = if model.game_score >= 50 { model.game_score - 50 } else { 0 }
            next = {
                ..save_prev(model),
                game_lives: lives_left,
                game_tries: 3,
                game_score: score,
                game_streak: 0,
                game_misses: model.game_misses + 1,
                game_pending: 0,
                steps: model.steps + 1,
                last_msg: "",
            }
            { ..next, last_msg: "GAME WRONG - guess ${direction}. DANGER life lost (-50 score), lives left ${lives_left.to_str()}, tries reset to 3, score ${score.to_str()}. ${prompt_text(next)}" }
        }
    }
}

game_hint : Model -> Model
game_hint = |model| {
    if model.game_status != 1 {
        with_msg(model, "ERROR GAME no round in progress - type play for the 6-round conversion challenge")
    } else if model.game_hints >= 2 {
        with_msg(model, "ERROR GAME no hints left this round (2 used). ${prompt_text(model)}")
    } else {
        round = current_round(model)
        hint = if model.game_hints == 0 { round.hint1 } else { round.hint2 }
        hints = model.game_hints + 1
        cost = if model.game_hints == 0 { 15 } else { 30 }
        debt = RocNum.min_u64(model.game_debt + cost, 1000000)
        {
            ..save_prev(model),
            game_hints: hints,
            game_debt: debt,
            steps: model.steps + 1,
            last_msg: "GAME HINT ${hints.to_str()}/2 (+${cost.to_str()} hint debt, ${debt.to_str()} owed on the next correct guess; debt survives quit/reset/restore): ${hint}. Tries ${model.game_tries.to_str()}, lives ${model.game_lives.to_str()}, SCORE ${model.game_score.to_str()}.",
        }
    }
}

## Undo steps back one move but never refunds what the move revealed or
## spent: within a live game the restored state keeps the worse of the
## two states' tries/lives/score/streak and the larger hint count and
## hint debt, so
## hint -> undo -> correct still pays for the hint and wrong -> undo
## still costs the try. A won/lost game cannot be undone at all (its
## answer has been revealed). Undoing a quit or a campaign start, which
## revealed nothing new, restores the prior state as it was.
game_undo : Model -> Model
game_undo = |model| {
    if !(model.has_prev) {
        with_msg(model, "ERROR GAME nothing to undo")
    } else if model.game_status == 2 or model.game_status == 3 {
        with_msg(model, "ERROR GAME finished - undo cannot resurrect a won or lost challenge. Type play or next for another campaign, or use the calculator.")
    } else {
        live = model.game_status == 1 and model.prev_status == 1
        lives = if live { RocNum.min_u64(model.prev_lives, model.game_lives) } else { model.prev_lives }
        tries = if live and model.game_lives < model.prev_lives {
            model.game_tries
        } else if live and model.prev_level == model.game_level {
            RocNum.min_u64(model.prev_tries, model.game_tries)
        } else {
            model.prev_tries
        }
        hints = if live { RocNum.max_u64(model.prev_hints, model.game_hints) } else { model.prev_hints }
        score = if live { RocNum.min_u64(model.prev_score, model.game_score) } else { model.prev_score }
        streak = if live { RocNum.min_u64(model.prev_streak, model.game_streak) } else { model.prev_streak }
        misses = if live { RocNum.max_u64(model.prev_misses, model.game_misses) } else { model.prev_misses }
        debt = if live { RocNum.max_u64(model.prev_debt, model.game_debt) } else { model.prev_debt }
        next = {
            ..model,
            game_level: model.prev_level,
            game_score: score,
            game_lives: lives,
            game_tries: tries,
            game_hints: hints,
            game_streak: streak,
            game_status: model.prev_status,
            game_campaign: model.prev_campaign,
            game_difficulty: model.prev_difficulty,
            game_misses: misses,
            game_pending: 0,
            game_debt: debt,
            has_prev: Bool.False,
            steps: model.steps + 1,
            last_msg: "",
        }
        msg = if next.game_status == 1 {
            "UNDO back a step (revealed hints and spent tries/lives stay spent). ${prompt_text(next)}"
        } else if next.game_status == 2 {
            "UNDO back a step. ${game_status_text(next)}"
        } else if next.game_status == 3 {
            "UNDO back a step. ${game_status_text(next)}"
        } else {
            "UNDO back a step - no challenge in progress, calculator ready. Type play for the 6-round conversion challenge."
        }
        { ..next, last_msg: msg }
    }
}

game_quit : Model -> Model
game_quit = |model| {
    if model.game_status != 1 {
        with_msg(model, "ERROR GAME no round in progress - type play for the 6-round conversion challenge")
    } else {
        {
            ..save_prev(model),
            game_status: 0,
            game_pending: 0,
            steps: model.steps + 1,
            last_msg: "GAME LEFT round ${model.game_level.to_str()}/6, SCORE ${model.game_score.to_str()}${debt_text(model)} - calculator ready. Type play to start again (variant rotates, debt stays), or undo to resume this round.",
        }
    }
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

## The `to` keyword folds case (`1 mi TO km` works); unit names do not.
find_to : List(U8), U64, U64 -> Try(U64, Str)
find_to = |bytes, idx, len| {
    first = List.get(bytes, idx + 1) ?? 0
    second = List.get(bytes, idx + 2) ?? 0
    if idx + 4 > len {
        Err("NONE")
    } else if (List.get(bytes, idx) ?? 0) == 32 and (first == 116 or first == 84) and (second == 111 or second == 79) and (List.get(bytes, idx + 3) ?? 0) == 32 {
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
    items = if model.game_status == 1 {
        [Ui.item_text("(tape hidden during the challenge)")]
    } else if List.is_empty(model.tape) {
        [Ui.item_text("(no conversions yet)")]
    } else {
        List.map(model.tape, |e| Ui.item_text("${e.input} = ${e.result}"))
    }
    root = Ui.document([
        Ui.page("Units and currency", [
            Ui.heading(1, "Units and currency"),
            Ui.note("Rates: ${banner(model)}"),
            Ui.text(game_status_text(model)),
            Ui.text(buttons_of(model)),
            Ui.list("ordered", items),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Units and currency", root, actions_of(model)))
}

## Semantic actions mirror the Buttons row: no calculator actions
## while a round is live (they would only be refused as paused), no
## round actions when no round is live, and a bare `guess` action
## that submits the button guess built with add*/sub*.
actions_of = |model| {
    if model.game_status == 1 {
        List.concat(
            [
                Ui.action("add1", "add1", "Button guess +1"),
                Ui.action("add10", "add10", "Button guess +10"),
                Ui.action("add100", "add100", "Button guess +100"),
                Ui.action("add1000", "add1000", "Button guess +1000"),
                Ui.action("sub1", "sub1", "Button guess -1"),
                Ui.action("sub10", "sub10", "Button guess -10"),
                Ui.action("sub100", "sub100", "Button guess -100"),
                Ui.action("sub1000", "sub1000", "Button guess -1000"),
                Ui.action("guess", "guess", "Submit the button guess"),
            ],
            List.concat(
                if model.game_hints < 2 { [Ui.action("hint", "hint", "Hint (+15/+30 hint debt on the next correct guess)")] } else { [] },
                List.concat(
                    if model.has_prev { [Ui.action("undo", "undo", "Undo the last game move")] } else { [] },
                    [
                        Ui.action("quit", "quit", "Quit the challenge"),
                        Ui.action("score", "score", "Show challenge score"),
                        Ui.action("help", "help", "Help"),
                        Ui.action("reset", "reset", "Reset the game (tape and rates kept)"),
                    ],
                ),
            ),
        )
    } else {
        List.concat(
            [
                Ui.action("convert", "convert 1 mi to km", "Convert a quantity"),
                Ui.action("fx", "convert 100 USD to EUR", "Convert currency"),
                Ui.action("rates", "rates", "Show where the rates come from"),
                Ui.action("units", "units", "List unit names"),
                Ui.action("clear", "clear", "Clear the tape"),
            ],
            List.concat(
                if model.game_status == 2 or model.game_status == 3 {
                    [Ui.action("next", "next", "Next challenge")]
                } else {
                    [Ui.action("play", "play", "Play the 6-round conversion challenge")]
                },
                List.concat(
                    if model.has_prev { [Ui.action("undo", "undo", "Resume the quit round")] } else { [] },
                    [
                        Ui.action("score", "score", "Show challenge score"),
                        Ui.action("help", "help", "Help"),
                        Ui.action("reset", "reset", "Reset the game (tape and rates kept)"),
                    ],
                ),
            ),
        )
    }
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "UNITS rates: ${banner(model)}"
    lines = if model.game_status == 1 { [] } else { List.map(model.tape, |e| "${e.input} = ${e.result}") }
    Line.format_lines(List.concat(List.concat(game_lines(model), List.concat([header], lines)), [model.last_msg, buttons_of(model)]))
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_status == 1 {
        [game_status_text(model), current_round(model).prompt]
    } else if model.game_status == 2 or model.game_status == 3 {
        [game_status_text(model)]
    } else if model.game_level > 0 {
        [game_status_text(model), "Type play for the 6-round conversion challenge."]
    } else {
        ["Type play for the 6-round conversion challenge."]
    }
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
        { key: "tape", value: tape_json(visible_tape(model)) },
        { key: "game", value: game_json(model) },
    ]),
)

## The tape can contain the very conversion a round is asking about,
## so it is hidden from every player-facing surface (layout, stdio,
## records) while a round is live; the snapshot still carries it.
visible_tape : Model -> List(Entry)
visible_tape = |model| if model.game_status == 1 { [] } else { model.tape }

game_json : Model -> RocJson
game_json = |model| RocJson.Object([
    { key: "level", value: RocJson.Number(model.game_level.to_str()) },
    { key: "score", value: RocJson.Number(model.game_score.to_str()) },
    { key: "lives", value: RocJson.Number(model.game_lives.to_str()) },
    { key: "tries", value: RocJson.Number(model.game_tries.to_str()) },
    { key: "streak", value: RocJson.Number(model.game_streak.to_str()) },
    { key: "status", value: RocJson.Number(model.game_status.to_str()) },
    { key: "hints", value: RocJson.Number(model.game_hints.to_str()) },
    { key: "campaign", value: RocJson.Number(model.game_campaign.to_str()) },
    { key: "difficulty", value: RocJson.Number(model.game_difficulty.to_str()) },
    { key: "misses", value: RocJson.Number(model.game_misses.to_str()) },
    { key: "pending", value: RocJson.Number(model.game_pending.to_str()) },
    { key: "debt", value: RocJson.Number(model.game_debt.to_str()) },
])

rates_mode : Model -> Str
rates_mode = |model| if List.is_empty(model.supplied) { "pinned" } else { "pinned+supplied" }

## Pure app today: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## Debt fields are an additive suffix, omitted while both are zero so
## a debt-free snapshot encodes byte-identically to the previous form;
## legacy snapshots without them restore with zero debt (sanitize then
## derives the minimum debt the recorded hints must have cost).
snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object(List.concat([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "supplied", value: supplied_json(model) },
        { key: "tape", value: tape_json(model.tape) },
        { key: "game_level", value: RocJson.Number(model.game_level.to_str()) },
        { key: "game_score", value: RocJson.Number(model.game_score.to_str()) },
        { key: "game_lives", value: RocJson.Number(model.game_lives.to_str()) },
        { key: "game_tries", value: RocJson.Number(model.game_tries.to_str()) },
        { key: "game_hints", value: RocJson.Number(model.game_hints.to_str()) },
        { key: "game_streak", value: RocJson.Number(model.game_streak.to_str()) },
        { key: "game_status", value: RocJson.Number(model.game_status.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "game_campaign", value: RocJson.Number(model.game_campaign.to_str()) },
        { key: "game_difficulty", value: RocJson.Number(model.game_difficulty.to_str()) },
        { key: "game_prev_level", value: RocJson.Number(model.prev_level.to_str()) },
        { key: "game_prev_score", value: RocJson.Number(model.prev_score.to_str()) },
        { key: "game_prev_lives", value: RocJson.Number(model.prev_lives.to_str()) },
        { key: "game_prev_tries", value: RocJson.Number(model.prev_tries.to_str()) },
        { key: "game_prev_hints", value: RocJson.Number(model.prev_hints.to_str()) },
        { key: "game_prev_streak", value: RocJson.Number(model.prev_streak.to_str()) },
        { key: "game_prev_status", value: RocJson.Number(model.prev_status.to_str()) },
        { key: "game_prev_campaign", value: RocJson.Number(model.prev_campaign.to_str()) },
        { key: "game_prev_difficulty", value: RocJson.Number(model.prev_difficulty.to_str()) },
        { key: "game_has_prev", value: RocJson.Number(if model.has_prev { "1" } else { "0" }) },
        { key: "game_misses", value: RocJson.Number(model.game_misses.to_str()) },
        { key: "game_pending", value: RocJson.Number(model.game_pending.to_str()) },
        { key: "game_prev_misses", value: RocJson.Number(model.prev_misses.to_str()) },
    ], if model.game_debt > 0 or model.prev_debt > 0 {
        [
            { key: "game_debt", value: RocJson.Number(model.game_debt.to_str()) },
            { key: "game_prev_debt", value: RocJson.Number(model.prev_debt.to_str()) },
        ]
    } else {
        []
    })),
)

## One game's fields, sanitized on restore: a tampered snapshot cannot
## mint lives/tries/score, resurrect an impossible state, or overflow
## the award arithmetic. Score is capped at the best total actually
## reachable with that many rounds completed at that difficulty (a
## forged round-1 score of 9999 becomes 0, not 10000), streak at the
## rounds completed, difficulty at the campaign count (difficulty only
## ever rises together with the campaign), a lost game's streak
## at 0, misses covering the tries/lives already spent this round,
## streak 0 beside any miss, and hint debt at least what the recorded
## hints cost. Legit snapshots pass through unchanged, and legacy snapshots
## without game keys sanitize to the plain calculator. A legacy
## mid-round snapshot has no misses field: misses are then derived
## from the tries left (the best a legacy state can be reconstructed;
## a life already lost in that round is not visible in it).
GameFields : { level : U64, score : U64, lives : U64, tries : U64, hints : U64, streak : U64, status : U64, campaign : U64, difficulty : U64, misses : U64, debt : U64 }

## Best score with `completed` rounds cleared first-try, no hints, at
## difficulty step `step`: sum of 110*i + 40 + 25*step for i in 1..n.
max_completed_score : U64, U64 -> U64
max_completed_score = |completed, step| 55 * completed * (completed + 1) + 40 * completed + 25 * step * completed

sanitize_game : GameFields -> GameFields
sanitize_game = |g| {
    status = if g.status > 3 { 0 } else { g.status }
    level = if status == 2 { 6 } else if status == 1 or status == 3 { clamp_u64(g.level, 1, 6) } else { clamp_u64(g.level, 0, 6) }
    lives = if status == 3 { 0 } else if status == 1 or status == 2 { clamp_u64(g.lives, 1, 3) } else if level == 0 { 3 } else { clamp_u64(g.lives, 0, 3) }
    tries = if status == 3 { 0 } else if status == 1 or status == 2 { clamp_u64(g.tries, 1, 3) } else if level == 0 { 3 } else { clamp_u64(g.tries, 0, 3) }
    campaign = clamp_u64(g.campaign, 0, 1000000)
    difficulty = RocNum.min_u64(clamp_u64(g.difficulty, 0, 1000000), campaign)
    completed = if status == 2 { 6 } else if level == 0 { 0 } else { level - 1 }
    streak_cap = if status == 3 { 0 } else if status == 2 { 6 } else { completed }
    raw_misses = if level == 0 {
        0
    } else if g.misses > 9 {
        if tries >= 3 { 0 } else { 3 - tries }
    } else {
        g.misses
    }
    hints = if level == 0 { 0 } else { clamp_u64(g.hints, 0, 2) }
    ## Reachable-state tightening: tries only fall on a wrong guess, so
    ## this round's misses cover the tries spent; at round 1 lost lives
    ## were lost in this round too. A forged misses=0 beside spent
    ## tries/lives would otherwise re-earn the tries bonus. Any miss
    ## this round also zeroes the streak, so a forged streak beside
    ## misses cannot mint the streak bonus either.
    spent_tries = if status == 1 and tries < 3 { 3 - tries } else { 0 }
    spent_lives = if status == 1 and level == 1 and lives < 3 { (3 - lives) * 3 } else { 0 }
    misses = RocNum.max_u64(raw_misses, spent_tries + spent_lives)
    streak = if status == 1 and misses > 0 { 0 } else { RocNum.min_u64(g.streak, streak_cap) }
    ## Mid-round (or quit mid-round) the recorded hints must already
    ## have cost their escalating debt; a snapshot claiming hints for
    ## free is raised to the minimum owed. Carryover debt from earlier
    ## rounds/campaigns (level 0 after reset, or a finished game) is
    ## kept as recorded, clamped overflow-safe.
    hint_floor = if hints == 2 { 45 } else if hints == 1 { 15 } else { 0 }
    debt = if status == 1 or (status == 0 and level > 0) {
        RocNum.max_u64(clamp_u64(g.debt, 0, 1000000), hint_floor)
    } else {
        clamp_u64(g.debt, 0, 1000000)
    }
    {
        level,
        score: RocNum.min_u64(g.score, max_completed_score(completed, RocNum.min_u64(difficulty, 3))),
        lives,
        tries,
        hints,
        streak,
        status,
        campaign,
        difficulty,
        misses,
        debt,
    }
}

## The undo state must be a plausible predecessor of the current state
## (a move within the round, the previous round before a correct
## guess, a quit, or the state before a campaign start), with campaign
## and difficulty at most one step behind. A forged prev_* that would
## resurrect a won game mid-round, or jump campaigns, drops the undo
## instead of being honoured.
prev_coherent : GameFields, GameFields -> Bool
prev_coherent = |game, prev| {
    campaign_ok = prev.campaign == game.campaign or prev.campaign + 1 == game.campaign
    difficulty_ok = prev.difficulty == game.difficulty or prev.difficulty + 1 == game.difficulty or game.difficulty + 1 == prev.difficulty
    transition_ok = if prev.status == 1 and game.status == 1 {
        prev.level == game.level or prev.level + 1 == game.level
    } else if prev.status == 1 and (game.status == 0 or game.status == 2 or game.status == 3) {
        game.level > 0 and prev.level == game.level
    } else if prev.status != 1 and game.status == 1 {
        game.level == 1
    } else {
        Bool.False
    }
    campaign_ok and difficulty_ok and transition_ok
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        tape = List.fold(List.take_last(RocJson.get_array_or(doc, "tape", []), 64), [], |acc, v| {
            input = str_field(v, "input")
            result = str_field(v, "result")
            if input == "" or result == "" or List.len(Str.to_utf8(input)) > 320 or List.len(Str.to_utf8(result)) > 320 { acc } else { List.append(acc, { input, result }) }
        })
        game = sanitize_game({
            level: RocJson.get_number_u64_or(doc, "game_level", 0),
            score: RocJson.get_number_u64_or(doc, "game_score", 0),
            lives: RocJson.get_number_u64_or(doc, "game_lives", 0),
            tries: RocJson.get_number_u64_or(doc, "game_tries", 0),
            hints: RocJson.get_number_u64_or(doc, "game_hints", 0),
            streak: RocJson.get_number_u64_or(doc, "game_streak", 0),
            status: RocJson.get_number_u64_or(doc, "game_status", 0),
            campaign: RocJson.get_number_u64_or(doc, "game_campaign", 0),
            difficulty: RocJson.get_number_u64_or(doc, "game_difficulty", 0),
            misses: RocJson.get_number_u64_or(doc, "game_misses", 999),
            debt: RocJson.get_number_u64_or(doc, "game_debt", 0),
        })
        prev = sanitize_game({
            level: RocJson.get_number_u64_or(doc, "game_prev_level", 0),
            score: RocJson.get_number_u64_or(doc, "game_prev_score", 0),
            lives: RocJson.get_number_u64_or(doc, "game_prev_lives", 0),
            tries: RocJson.get_number_u64_or(doc, "game_prev_tries", 0),
            hints: RocJson.get_number_u64_or(doc, "game_prev_hints", 0),
            streak: RocJson.get_number_u64_or(doc, "game_prev_streak", 0),
            status: RocJson.get_number_u64_or(doc, "game_prev_status", 0),
            campaign: RocJson.get_number_u64_or(doc, "game_prev_campaign", 0),
            difficulty: RocJson.get_number_u64_or(doc, "game_prev_difficulty", 0),
            misses: RocJson.get_number_u64_or(doc, "game_prev_misses", 999),
            debt: RocJson.get_number_u64_or(doc, "game_prev_debt", 0),
        })
        keep_prev = RocJson.get_number_u64_or(doc, "game_has_prev", 0) == 1 and prev_coherent(game, prev)
        pending = if game.status == 1 { clamp_u64(RocJson.get_number_u64_or(doc, "game_pending", 0), 0, 99999) } else { 0 }
        start = {
            table: pinned_rates,
            supplied: [],
            tape: List.take_last(tape, max_tape),
            steps: clamp_u64(RocJson.get_number_u64_or(doc, "steps", 0), 0, 1000000000),
            last_msg: "RESTORED",
            game_level: game.level,
            game_score: game.score,
            game_lives: game.lives,
            game_tries: game.tries,
            game_hints: game.hints,
            game_streak: game.streak,
            game_status: game.status,
            seed: RocJson.get_number_u64_or(doc, "seed", 0),
            game_campaign: game.campaign,
            game_difficulty: game.difficulty,
            game_misses: game.misses,
            game_pending: pending,
            game_debt: game.debt,
            prev_level: prev.level,
            prev_score: prev.score,
            prev_lives: prev.lives,
            prev_tries: prev.tries,
            prev_hints: prev.hints,
            prev_streak: prev.streak,
            prev_status: prev.status,
            prev_campaign: prev.campaign,
            prev_difficulty: prev.difficulty,
            prev_misses: prev.misses,
            prev_debt: prev.debt,
            has_prev: keep_prev,
        }
        restored_msg = if start.game_status == 1 {
            prompt_text(start)
        } else if start.game_status == 2 or start.game_status == 3 {
            game_status_text(start)
        } else {
            "RESTORED"
        }
        rated = List.fold(List.take_first(RocJson.get_array_or(doc, "supplied", []), 128), { ..start, last_msg: restored_msg }, |m, v| {
            next = supply_rate(m, str_field(v, "code"), str_field(v, "per_eur"))
            if next.table != m.table {
                { ..m, table: next.table, supplied: next.supplied }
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

# Interactive help/usage enumerate real commands, reset clears only the
# game (tape and supplied rates are setup and survive), invalid input
# reports error. (Reset used to return init(0), wiping that setup.)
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
    and update(m, 1, "reset").supplied == m.supplied
    and update(m, 1, "reset").tape == m.tape
    and update(m, 1, "reset").game_status == 0
    and Str.starts_with(bad.last_msg, "ERROR")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# Conversion challenge: play starts round 1, a perfect run wins. Award per
# round is 100*level + tries bonus + 10*streak - hint debt, so first-try
# guesses throughout score 150+260+370+480+590+700 = 2550.
expect {
    m = run(["play"])
    m.game_status == 1 and m.game_level == 1 and m.game_lives == 3 and m.game_tries == 3 and m.game_score == 0
    and Str.contains(m.last_msg, "10 mi to km")
}
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200"])
    m.game_status == 2 and m.game_level == 6 and m.game_score == 2550 and m.game_streak == 6
    and Str.contains(m.last_msg, "GAME WON")
}
# Bare numbers guess too, and tolerance accepts near misses.
expect run(["play", "17"]).game_level == 2
expect run(["play", "guess 15"]).game_level == 2
# Wrong guesses cost a try, say higher/lower, and warn DANGER.
expect {
    m = run(["play", "guess 1"])
    m.game_tries == 2 and m.game_level == 1 and Str.contains(m.last_msg, "higher") and Str.contains(m.last_msg, "DANGER")
}
expect {
    m = run(["play", "guess 100"])
    m.game_tries == 2 and Str.contains(m.last_msg, "lower")
}
# Non-numeric guesses are refused without consuming a try. A bare
# `guess` is the Buttons label verbatim: it submits the button guess
# (0 until built up with add*/sub*), so it is a real wrong guess here,
# not the old dead arity error.
expect run(["play", "guess abc"]).game_tries == 3
expect run(["play", "guess 16.5"]).game_tries == 3
expect run(["play", "guess"]).game_tries == 2
# Two wrong guesses (tries 1, no tries bonus), one hint (-15), then correct:
# award is 100 - 15 = 85.
expect {
    m = run(["play", "guess 1", "guess 2", "hint", "guess 16"])
    m.game_level == 2 and m.game_score == 85 and m.game_hints == 0
}
expect {
    m = run(["play", "hint", "clue", "hint"])
    m.game_hints == 2 and Str.contains(m.last_msg, "no hints left")
}
# Undo steps back one game move but never refunds a spent try (the old
# expect of tries == 3 here encoded the free-probing exploit); undoing
# play leaves the challenge.
expect {
    m = run(["play", "guess 1", "undo"])
    m.game_status == 1 and m.game_level == 1 and m.game_tries == 2 and m.game_score == 0
}
expect run(["play", "undo"]).game_status == 0
expect Str.contains(run(["undo"]).last_msg, "nothing to undo")
# The calculator is paused during a round, then works again after quit.
expect {
    m = run(["play", "1 mi to km"])
    m.game_status == 1 and m.game_level == 1 and List.is_empty(m.tape) and Str.contains(m.last_msg, "GAME PAUSED")
}
expect run(["play", "quit", "1 mi to km"]).last_msg == "RESULT 1.609344 km"
expect {
    m = run(["play", "guess 16", "quit"])
    m.game_status == 0 and m.game_score == 150 and Str.contains(m.last_msg, "GAME LEFT")
}
# Play/next refuse mid-round; next after a win starts a fresh campaign.
expect run(["play", "next"]).game_level == 1
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "next"])
    m.game_status == 1 and m.game_level == 1 and m.game_score == 0 and m.game_lives == 3
}
# Nine wrong guesses burn 3 lives x 3 tries and lose, revealing the answer.
expect {
    m = run(["play", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    m.game_status == 3 and m.game_lives == 0 and m.game_tries == 0 and Str.contains(m.last_msg, "GAME OVER")
    and Str.contains(m.last_msg, "16.09344")
}
expect {
    m = run(["play", "guess 1", "guess 1", "guess 1"])
    m.game_lives == 2 and m.game_tries == 3 and Str.contains(m.last_msg, "life lost")
}
# Score and help name the challenge; the plain calculator is untouched.
expect Str.contains(run(["play", "guess 16", "score"]).last_msg, "score 150")
expect Str.contains(result_of("help"), "play")
expect result_of("5") == "RESULT 5"
# Snapshot/restore carry the game (including undo state); legacy snapshots
# without game keys restore as the plain calculator.
expect {
    m = run(["play", "guess 16", "hint"])
    r = restore(snapshot(m))
    r.game_level == m.game_level and r.game_score == m.game_score and r.game_status == m.game_status
    and r.game_hints == m.game_hints and r.has_prev == m.has_prev and r.prev_level == m.prev_level
    and r.steps == m.steps and snapshot(r) == snapshot(m)
    and Str.contains(r.last_msg, "100 degC to degF")
}
expect {
    r = restore("{\"steps\":2,\"supplied\":[],\"tape\":[]}")
    r.game_status == 0 and r.game_level == 0 and r.steps == 2 and r.last_msg == "RESTORED"
}
# Display: invite + button row in stdio, game actions/status in the layout,
# game object in records.
expect Str.contains(stdio_view(init(0)), "Type play for the 6-round conversion challenge.")
expect Str.contains(stdio_view(init(0)), "Buttons: [play] [score] [help] [reset] [rates] [units] [clear]")
expect Str.contains(stdio_view(run(["play"])), "Round 1/6")
expect Str.contains(view(run(["play"])), "\"guess\"") and Str.contains(view(run(["play"])), "Round 1/6")
expect Str.contains(records(run(["play"])), "\"game\"") and Str.contains(records(run(["play"])), "\"level\":1")

# --- arcade-quality regressions -------------------------------------------
# Win to completion, then next escalates: variant rotates, difficulty
# rises, tolerances tighten and awards grow (+25/round = 2700 perfect).
expect {
    won = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200"])
    nxt = update(won, 1, "next")
    again = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "next", "guess 32", "guess 122", "guess 183", "guess 46", "guess 48", "guess 3600"])
    Str.contains(won.last_msg, "grade S")
    and nxt.game_campaign == 1 and nxt.game_difficulty == 1 and nxt.game_status == 1
    and Str.contains(nxt.last_msg, "difficulty up") and Str.contains(nxt.last_msg, "20 mi to km")
    and again.game_status == 2 and again.game_score == 2700 and Str.contains(again.last_msg, "grade S")
}
# Difficulty tolerance actually bites: 127 is within the old +/-5 of 122
# but outside campaign 2's +/-2.
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "next", "guess 32"])
    wrong = update(m, 1, "guess 127")
    Str.contains(m.last_msg, "within +/-2") and wrong.game_level == 2 and wrong.game_tries == 2
}
# Lose to completion: grade F, next rotates the variant but does not
# raise difficulty for losing.
expect {
    lost = run(["play", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    nxt = update(lost, 1, "next")
    lost.game_status == 3 and Str.contains(lost.last_msg, "grade F")
    and nxt.game_campaign == 1 and nxt.game_difficulty == 0 and Str.contains(nxt.last_msg, "20 mi to km")
}
# Undo cannot refund hints: both hints, undo, correct still pays the
# escalating debt 15+30=45 (was flat -15 each, score 120, before the
# third arcade pass made the second hint cost more).
expect {
    m = run(["play", "hint", "hint", "undo"])
    done = update(m, 1, "guess 16")
    m.game_hints == 2 and m.game_debt == 45 and done.game_level == 2 and done.game_score == 105 and done.game_debt == 0
}
# Undo cannot refund a wrong guess's try or its tries bonus.
expect run(["play", "guess 1", "undo", "guess 16"]).game_score == 125
# Losing a life costs 50 score, and undo keeps the lost life and penalty.
expect {
    m = run(["play", "guess 16", "guess 1", "guess 1", "guess 1"])
    undone = update(m, 1, "undo")
    m.game_lives == 2 and m.game_score == 100 and Str.contains(m.last_msg, "-50 score")
    and undone.game_lives == 2 and undone.game_tries == 3 and undone.game_score == 100
}
# A finished game cannot be resurrected by undo after the reveal.
expect {
    lost = run(["play", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "undo"])
    won = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "undo"])
    lost.game_status == 3 and lost.game_lives == 0 and Str.contains(lost.last_msg, "cannot resurrect")
    and won.game_status == 2 and won.game_score == 2550
}
# Undoing a correct guess replays the round at the same award (hints and
# tries as they were), so the reveal cannot improve the score.
expect {
    m = run(["play", "hint", "guess 16", "undo"])
    done = update(m, 1, "guess 16")
    m.game_level == 1 and m.game_hints == 1 and m.game_score == 0 and m.game_tries == 3
    and done.game_level == 2 and done.game_score == 135
}
# Quit -> calculate the answer -> undo cannot bypass the paused
# calculator; quit -> undo with no calculator use still resumes.
expect {
    bypass = run(["play", "quit", "10 mi to km", "undo"])
    resume = run(["play", "guess 1", "quit", "undo"])
    bypass.game_status == 0 and Str.contains(bypass.last_msg, "nothing to undo") and List.len(bypass.tape) == 1
    and resume.game_status == 1 and resume.game_tries == 2
}
# Declared button row is present on both views and every label parses
# verbatim; capitalised commands are not dead either.
expect {
    Str.contains(stdio_view(init(0)), buttons_text) and Str.contains(view(init(0)), "Buttons: [play]")
    and run(["PLAY"]).game_status == 1
    and run(["Play", "HINT"]).game_hints == 1
    and run(["play", "Guess 16"]).game_level == 2
    and run(["play", "QUIT"]).game_status == 0
    and run(["play", "hint", "undo", "score", "quit", "next"]).game_status == 1
    and Str.contains(result_of("Help"), "Buttons:")
    and run(["Reset"]).game_status == 0 and run(["Reset"]).game_level == 0
    and List.is_empty(run(["1 m to cm", "Clear"]).tape)
    and result_of("Convert 1 mi to km") == "RESULT 1.609344 km"
    and run(["rate usd 1.25"]).supplied == ["USD"]
}
# Trailing junk on a command is refused loudly and changes nothing,
# instead of being silently ignored.
expect {
    run(["play now"]).game_status == 0
    and run(["play", "hint now"]).game_hints == 0
    and run(["play", "guess 16 now"]).game_tries == 3
    and List.len(run(["1 m to cm", "clear now"]).tape) == 1
    and List.is_empty(run(["rate USD 1.25 extra"]).supplied)
    and Str.contains(run(["play now"]).last_msg, "ERROR usage: play")
}
# The seed picks the quantity variant, and snapshots carry the seed.
expect {
    Str.contains(update(init(1), 1, "play").last_msg, "20 mi to km")
    and Str.contains(update(init(2), 1, "play").last_msg, "5 mi to km")
    and Str.contains(update(init(3), 1, "play").last_msg, "30 mi to km")
    and restore(snapshot(update(init(1), 1, "play"))).seed == 1
    and Str.contains(restore(snapshot(update(init(1), 1, "play"))).last_msg, "20 mi to km")
}
# Reset clears only the game: tape and supplied rates survive, as do
# seed/campaign/difficulty, and a begun game rotates on reset instead
# of farming the first variant.
expect {
    won_reset = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "reset"])
    replay = update(won_reset, 1, "play")
    mid = run(["rate USD 1.25", "play", "guess 16", "reset", "play"])
    won_reset.game_status == 0 and won_reset.game_level == 0
    and won_reset.game_campaign == 1 and won_reset.game_difficulty == 1
    and Str.contains(replay.last_msg, "20 mi to km") and replay.game_difficulty == 1
    and mid.game_campaign == 1 and mid.supplied == ["USD"] and Str.contains(mid.last_msg, "20 mi to km")
}
# Tampered snapshots are clamped to a coherent, overflow-safe game:
# score at the best total reachable with 5 rounds completed at
# difficulty step 3 (1850 + 375), streak at the rounds completed.
# (The old clamp let a forged snapshot carry score 10000.)
expect {
    r = restore("{\"steps\":9999999999,\"supplied\":[],\"tape\":[],\"seed\":0,\"game_level\":999,\"game_score\":999999,\"game_lives\":999,\"game_tries\":999,\"game_hints\":999,\"game_streak\":999,\"game_status\":1,\"game_campaign\":999999999,\"game_difficulty\":999999999}")
    done = update(r, 1, "guess 7200")
    r.steps == 1000000000 and r.game_level == 6 and r.game_score == 2225
    and r.game_lives == 3 and r.game_tries == 3 and r.game_hints == 2 and r.game_streak == 5
    and r.game_campaign == 1000000 and r.game_difficulty == 1000000
    and done.game_status == 2 and done.game_score == 2970
    and restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_status\":999,\"game_level\":999}").game_status == 0
}
# Tampered undo state is clamped too (here a quit at round 6 whose
# prev_* is inflated), and an incoherent prev_* (a won game behind a
# mid-round state) drops the undo instead of resurrecting the win.
expect {
    r = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":6,\"game_status\":0,\"game_has_prev\":1,\"game_prev_status\":1,\"game_prev_level\":999,\"game_prev_score\":999999,\"game_prev_lives\":999,\"game_prev_tries\":999,\"game_prev_hints\":999,\"game_prev_streak\":999}")
    undone = update(r, 1, "undo")
    forged = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":3,\"game_status\":1,\"game_has_prev\":1,\"game_prev_status\":2,\"game_prev_level\":6,\"game_prev_score\":2550}")
    undone.game_status == 1 and undone.game_level == 6 and undone.game_score == 1850
    and undone.game_lives == 3 and undone.game_tries == 3 and undone.game_hints == 2 and undone.game_streak == 5
    and !(forged.has_prev) and update(forged, 1, "undo").game_level == 3
}
# Paid-for hints survive score, help and snapshot/restore.
expect {
    m = run(["play", "hint"])
    r = restore(snapshot(m))
    Str.contains(update(m, 1, "score").last_msg, "1 mi is about 1.6 km")
    and Str.contains(update(m, 1, "help").last_msg, "1 mi is about 1.6 km")
    and r.game_hints == 1 and Str.contains(r.last_msg, "1 mi is about 1.6 km")
}
# Last life is flagged DANGER in the prompt.
expect {
    m = run(["play", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    m.game_lives == 1 and Str.contains(m.last_msg, "DANGER last life")
}

# --- second arcade pass regressions ---------------------------------------
# Button-only win: every command below is a verbatim Buttons label in
# the state it is pressed in (add*/sub* build the guess, guess submits
# it). First-try button guesses score the perfect 2550.
expect {
    m = run(["play",
        "add10", "add1", "add1", "add1", "add1", "add1", "add1", "guess",
        "add100", "add100", "add10", "add1", "add1", "guess",
        "add100", "add10", "add10", "add10", "add10", "add10", "add1", "add1", "guess",
        "add100", "sub10", "add1", "add1", "guess",
        "add100", "sub1", "sub1", "sub1", "guess",
        "add1000", "add1000", "add1000", "add1000", "add1000", "add1000", "add1000", "add100", "add100", "guess"])
    m.game_status == 2 and m.game_score == 2550 and Str.contains(m.last_msg, "grade S")
    and Str.contains(m.last_msg, "GAME WON")
    and restore(snapshot(m)).has_prev == m.has_prev and snapshot(restore(snapshot(m))) == snapshot(m)
}
# Button-only lose: pressing guess untouched submits 0 nine times.
expect {
    m = run(["play", "guess", "guess", "guess", "guess", "guess", "guess", "guess", "guess", "guess"])
    m.game_status == 3 and m.game_lives == 0 and Str.contains(m.last_msg, "GAME OVER")
    and Str.contains(m.last_msg, "grade F")
}
# The Buttons row is state-aware on both views: no dead labels idle,
# mid-round, or after the game ends; hint/undo drop out when spent.
expect {
    idle = stdio_view(init(0))
    live = run(["play"])
    spent = run(["play", "hint", "hint", "undo"])
    won = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200"])
    Str.contains(idle, "[play]") and !(Str.contains(idle, "[guess]")) and !(Str.contains(idle, "[hint]"))
    and Str.contains(stdio_view(live), "[add1000]") and Str.contains(stdio_view(live), "[guess]")
    and !(Str.contains(stdio_view(live), "[play]")) and !(Str.contains(stdio_view(live), "[next]"))
    and !(Str.contains(buttons_of(spent), "[hint]")) and !(Str.contains(buttons_of(spent), "[undo]"))
    and Str.contains(stdio_view(won), "[next]") and !(Str.contains(stdio_view(won), "[hint]"))
    and Str.contains(view(live), buttons_of(live)) and Str.contains(view(won), buttons_of(won))
    and Str.contains(live.last_msg, "GOAL clear all 6 rounds")
}
# Losing a life at score 0 cannot re-earn the tries bonus: the -50
# floors at 0, tries reset to 3, but misses stay counted, so the
# round still awards only its base 100. Undo keeps the misses too.
expect {
    m = run(["play", "guess 1", "guess 1", "guess 1"])
    done = update(m, 1, "guess 16")
    undone = run(["play", "guess 1", "guess 1", "guess 1", "undo", "guess 16"])
    m.game_lives == 2 and m.game_tries == 3 and m.game_misses == 3 and m.game_score == 0
    and done.game_level == 2 and done.game_score == 100
    and undone.game_level == 2 and undone.game_score == 100 and undone.game_lives == 2
}
# The tape is an oracle if shown mid-round (it can hold the exact
# conversion being asked), so every player-facing surface hides it
# while a round is live and shows it again after quit; the snapshot
# still carries it.
expect {
    m = run(["10 mi to km", "play"])
    quit = update(m, 1, "quit")
    !(Str.contains(stdio_view(m), "16.09344")) and !(Str.contains(view(m), "16.09344"))
    and !(Str.contains(records(m), "16.09344"))
    and Str.contains(stdio_view(quit), "16.09344")
    and restore(snapshot(m)).tape == m.tape
}
# Eight quantity variants: seeds 4-7 ask new quantities (seed 8 folds
# its higher bits in and asks the 20 mi variant, not a seed-0 replay),
# and a seed-4
# perfect run wins (24, 50, 122, 69, 32, 14400).
expect {
    Str.contains(update(init(4), 1, "play").last_msg, "15 mi to km")
    and Str.contains(update(init(7), 1, "play").last_msg, "50 mi to km")
    and Str.contains(update(init(8), 1, "play").last_msg, "20 mi to km")
    and List.fold(["play", "guess 24", "guess 50", "guess 122", "guess 69", "guess 32", "guess 14400"], init(4), |acc, line| update(acc, 1, line)).game_score == 2550
}
# Forged score/difficulty coherence: no score is reachable before
# round 1 is cleared, and difficulty never exceeds the campaign.
expect {
    r = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":1,\"game_status\":1,\"game_lives\":3,\"game_tries\":3,\"game_score\":9999,\"game_streak\":6,\"game_campaign\":0,\"game_difficulty\":5}")
    r.game_score == 0 and r.game_streak == 0 and r.game_difficulty == 0 and r.game_lives == 3
}
# The button guess and misses survive snapshot/restore; a legacy
# mid-round snapshot without them derives misses from tries left.
expect {
    m = run(["play", "add10", "add1"])
    r = restore(snapshot(m))
    legacy = restore("{\"steps\":3,\"supplied\":[],\"tape\":[],\"game_level\":1,\"game_status\":1,\"game_lives\":3,\"game_tries\":2}")
    r.game_pending == 11 and Str.contains(r.last_msg, "Button guess 11")
    and update(r, 1, "add1").game_pending == 12
    and update(update(r, 1, "add1"), 1, "add1").game_pending == 13
    and legacy.game_misses == 1 and update(legacy, 1, "guess 16").game_score == 125
}
# Empty lines, tabs and a capitalised TO are never silent/dead input.
expect {
    Str.contains(run(["play", ""]).last_msg, "Round 1/6")
    and run(["play", ""]).game_tries == 3
    and Str.contains(run([""]).last_msg, "READY")
    and result_of("1 mi TO km") == "RESULT 1.609344 km"
    and run(["play", "guess\t16"]).game_level == 2
    and run(["\tplay\t"]).game_status == 1
    and result_of("1 mi\tto\tkm") == "RESULT 1.609344 km"
}
# Reset preserves the tape as well as supplied rates, mid-game too.
expect {
    m = run(["rate USD 1.25", "1 mi to km", "play", "guess 16", "reset"])
    m.game_status == 0 and m.supplied == ["USD"] and List.len(m.tape) == 1
    and Str.contains(m.last_msg, "tape and supplied rates kept")
    and Str.contains(update(m, 1, "play").last_msg, "20 mi to km")
}

# --- third arcade pass regressions ----------------------------------------
# Any loss is grade F, however deep: four perfect rounds then nine
# misses in round 5 still grades F (was D at round 5+).
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92",
        "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    m.game_status == 3 and m.game_level == 5 and m.game_score == 1160
    and Str.contains(m.last_msg, "grade F") and Str.contains(m.last_msg, "SCORE 1160")
}
# Losing eases difficulty by one step on the next campaign (winning
# raised it to 1; the loss brings it back to 0) while the variant
# still rotates, and that eased start survives snapshot/restore with
# its undo state intact.
expect {
    lost = run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200", "next",
        "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    nxt = update(lost, 1, "next")
    lost.game_status == 3 and lost.game_difficulty == 1
    and nxt.game_campaign == 2 and nxt.game_difficulty == 0 and nxt.game_status == 1
    and Str.contains(nxt.last_msg, "difficulty eased") and Str.contains(nxt.last_msg, "5 mi to km")
    and snapshot(restore(snapshot(nxt))) == snapshot(nxt) and restore(snapshot(nxt)).has_prev == nxt.has_prev
}
# Hint debt is escalating (15 then 30) and survives quit, reset,
# calculator use and snapshot/restore: the variant rotates, the debt
# does not evaporate, and the next correct guess pays it.
expect {
    quit = run(["play", "hint", "hint", "quit", "play"])
    reset = run(["play", "hint", "reset", "play"])
    calc = run(["play", "hint", "quit", "10 mi to km", "play"])
    restored = restore(snapshot(run(["play", "hint"])))
    quit.game_debt == 45 and Str.contains(quit.last_msg, "20 mi to km")
    and Str.contains(quit.last_msg, "hint debt 45")
    and update(quit, 1, "guess 32").game_score == 105
    and reset.game_debt == 15 and update(reset, 1, "guess 32").game_score == 135
    and calc.game_debt == 15 and List.len(calc.tape) == 1 and update(calc, 1, "guess 32").game_score == 135
    and restored.game_debt == 15 and update(restored, 1, "guess 16").game_score == 135
    and Str.contains(snapshot(run(["play", "hint"])), "\"game_debt\":15")
    and !(Str.contains(snapshot(init(0)), "game_debt"))
    and !(Str.contains(snapshot(run(["play", "guess 16"])), "game_debt"))
}
# Debt larger than one round's award carries the remainder forward
# instead of vanishing at the floor: four hint-pair bail-outs owe 180,
# a perfect round 1 pays 150 of it and still owes 30.
expect {
    m = run(["play", "hint", "hint", "quit", "play", "hint", "hint", "quit",
        "play", "hint", "hint", "quit", "play", "hint", "hint", "quit", "play"])
    done = update(m, 1, "guess 24")
    m.game_debt == 180 and Str.contains(m.last_msg, "15 mi to km")
    and done.game_level == 2 and done.game_score == 0 and done.game_debt == 30
}
# A sloppy win (both hints and two misses every round) grades C, not
# the old floor of C-for-any-win at a far lower bar: 1830 of 2550.
expect {
    m = run(["play",
        "hint", "hint", "guess 1", "guess 2", "guess 16",
        "hint", "hint", "guess 1", "guess 2", "guess 212",
        "hint", "hint", "guess 1", "guess 2", "guess 152",
        "hint", "hint", "guess 1", "guess 2", "guess 92",
        "hint", "hint", "guess 1", "guess 2", "guess 97",
        "hint", "hint", "guess 1", "guess 2", "guess 7200"])
    m.game_status == 2 and m.game_score == 1830 and m.game_lives == 3
    and Str.contains(m.last_msg, "grade C")
}
# Snapshot forgery tightening: spent tries/lives imply the misses
# that spent them, any miss zeroes a forged streak, and recorded
# hints imply at least their escalating debt.
expect {
    a = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":3,\"game_status\":1,\"game_lives\":3,\"game_tries\":1,\"game_misses\":0,\"game_streak\":2,\"game_score\":370}")
    b = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":1,\"game_status\":1,\"game_lives\":1,\"game_tries\":3,\"game_misses\":0}")
    c = restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_level\":1,\"game_status\":1,\"game_lives\":3,\"game_tries\":3,\"game_hints\":2,\"game_debt\":0}")
    a.game_misses == 2 and a.game_streak == 0 and a.game_score == 370
    and b.game_misses == 6
    and c.game_debt == 45 and update(c, 1, "guess 16").game_score == 105
}
# Junk and out-of-state commands are loud ERRORs with zero game-state
# change (tries, score, debt, level and tape all untouched).
expect {
    bad_guess = run(["play", "guess abc"])
    junk = run(["play", "foobar"])
    clear_mid = run(["1 m to cm", "play", "clear"])
    bad_guess.game_tries == 3 and bad_guess.game_score == 0 and bad_guess.game_debt == 0
    and Str.contains(bad_guess.last_msg, "ERROR")
    and junk.game_tries == 3 and junk.game_level == 1 and Str.contains(junk.last_msg, "ERROR GAME PAUSED")
    and List.len(clear_mid.tape) == 1 and clear_mid.game_status == 1
    and Str.contains(run(["hint"]).last_msg, "ERROR") and run(["hint"]).game_status == 0
    and Str.contains(result_of("xyzzy"), "ERROR") and List.is_empty(run(["xyzzy"]).tape)
}
# Higher seed bits vary the job set too, and the idle/finished views
# carry explicit GOAL/SCORE lines.
expect {
    Str.contains(update(init(9), 1, "play").last_msg, "5 mi to km")
    and Str.contains(update(init(64), 1, "play").last_msg, "20 mi to km")
    and Str.contains(stdio_view(init(0)), "GOAL clear all 6 rounds")
    and Str.contains(stdio_view(init(0)), "SCORE 0")
    and Str.contains(stdio_view(run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200"])), "SCORE 2550")
}
expect {
    r = restore("{\"steps\":9999999999,\"supplied\":[],\"tape\":[],\"seed\":0,\"game_level\":999,\"game_score\":999999,\"game_lives\":999,\"game_tries\":999,\"game_hints\":999,\"game_streak\":999,\"game_status\":1,\"game_campaign\":999999999,\"game_difficulty\":999999999}")
    r.steps == 1000000000 and r.game_level == 6 and r.game_score == 2225
}
expect {
    r = restore("{\"steps\":9999999999,\"supplied\":[],\"tape\":[],\"seed\":0,\"game_level\":999,\"game_score\":999999,\"game_lives\":999,\"game_tries\":999,\"game_hints\":999,\"game_streak\":999,\"game_status\":1,\"game_campaign\":999999999,\"game_difficulty\":999999999}")
    r.game_lives == 3 and r.game_tries == 3 and r.game_hints == 2 and r.game_streak == 5
}
expect {
    r = restore("{\"steps\":9999999999,\"supplied\":[],\"tape\":[],\"seed\":0,\"game_level\":999,\"game_score\":999999,\"game_lives\":999,\"game_tries\":999,\"game_hints\":999,\"game_streak\":999,\"game_status\":1,\"game_campaign\":999999999,\"game_difficulty\":999999999}")
    r.game_campaign == 1000000 and r.game_difficulty == 1000000
}
expect {
    r = restore("{\"steps\":9999999999,\"supplied\":[],\"tape\":[],\"seed\":0,\"game_level\":999,\"game_score\":999999,\"game_lives\":999,\"game_tries\":999,\"game_hints\":999,\"game_streak\":999,\"game_status\":1,\"game_campaign\":999999999,\"game_difficulty\":999999999}")
    done = update(r, 1, "guess 7200")
    done.game_status == 2 and done.game_score == 2970
}
expect restore("{\"steps\":0,\"supplied\":[],\"tape\":[],\"game_status\":999,\"game_level\":999}").game_status == 0
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92",
        "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    m.game_status == 3 and m.game_level == 5 and m.game_score == 1160
}
expect {
    m = run(["play", "guess 16", "guess 212", "guess 152", "guess 92",
        "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1", "guess 1"])
    Str.contains(m.last_msg, "grade F") and Str.contains(m.last_msg, "SCORE 1160")
}
expect Str.contains(update(init(9), 1, "play").last_msg, "5 mi to km")
expect Str.contains(update(init(64), 1, "play").last_msg, "20 mi to km")
expect Str.contains(stdio_view(init(0)), "GOAL clear all 6 rounds") and Str.contains(stdio_view(init(0)), "SCORE 0")
expect Str.contains(stdio_view(run(["play", "guess 16", "guess 212", "guess 152", "guess 92", "guess 97", "guess 7200"])), "SCORE 2550")
