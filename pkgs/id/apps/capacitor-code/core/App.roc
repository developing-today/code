import kit.Commands
import kit.Panel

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Game: play, then answer <code> (or a bare code) for the target value and tolerance. hint costs 15 award points; undo takes back one move; next restarts after a win or loss; quit leaves the game. Decoder: cap 104K or ind 221. ${help}", { reset: init, example, apply })

## The decoded base value is picofarads for a capacitor and microhenries
## for an inductor; both are exact integers for a three-digit code. The
## game fields sit alongside the decoder fields so a legacy decoding and
## a campaign can be snapshotted together. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The prev_* fields are the one-step undo state.
Model : {
    is_ind : Bool,
    code : Str,
    base : U64,
    tol : Str,
    has_value : Bool,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Capacitor and Inductor Code Decoder"
app_id = "capacitor-code"
help = "Play the 8-round code challenge with play, or decode: cap 104K / ind 221."

init : U64 -> Model
init = |_seed| {
    is_ind: Bool.False,
    code: "",
    base: 0,
    tol: "",
    has_value: Bool.False,
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| {
    if model.game_status == 1 {
        paused(model)
    } else {
        apply(model, ["cap", "104K"])
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, message: "Decoder paused in round ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Tolerance letters per the EIA code: F/G/J/K/M are percent values,
## Z is the asymmetric +80/-20 percent marking.
tolerance : Str -> Str
tolerance = |letter| match letter {
    "F" => "+/-1%"
    "G" => "+/-2%"
    "J" => "+/-5%"
    "K" => "+/-10%"
    "M" => "+/-20%"
    "Z" => "+80%/-20%"
    _ => ""
}

## Parse exactly three digits plus one optional tolerance letter.
parse_code : Str -> Try({ mantissa : U64, mult : U64, tol : Str }, Str)
parse_code = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len != 3 and len != 4 {
        Err("BAD")
    } else if !List.all(List.take_first(bytes, 3), |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        digits = List.take_first(bytes, 3)
        first = ((List.get(digits, 0) ?? 48) - 48).to_u64()
        second = ((List.get(digits, 1) ?? 48) - 48).to_u64()
        mult = ((List.get(digits, 2) ?? 48) - 48).to_u64()
        tol = if len == 4 {
            letter = Str.from_utf8_lossy([(List.get(bytes, 3) ?? 0)])
            tolerance(letter)
        } else {
            ""
        }
        if len == 4 and tol == "" {
            Err("BAD")
        } else {
            Ok({ mantissa: first * 10 + second, mult, tol })
        }
    }
}

is_code : Str -> Bool
is_code = |text| match parse_code(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

cap_unit : U64 -> Str
cap_unit = |pf| {
    if pf >= 1000000 and pf % 1000000 == 0 {
        "${(pf / 1000000).to_str()} uF"
    } else if pf >= 1000 and pf % 1000 == 0 {
        "${(pf / 1000).to_str()} nF"
    } else {
        "${pf.to_str()} pF"
    }
}

ind_unit : U64 -> Str
ind_unit = |uh| {
    if uh >= 1000 and uh % 1000 == 0 {
        "${(uh / 1000).to_str()} mH"
    } else {
        "${uh.to_str()} uH"
    }
}

## Word aliases canonicalise to the same game moves, so the legacy
## "cap ..." / "ind ..." snapshot never changes. The decoder itself is
## paused mid-round so trial decodings cannot spend the player's tries
## for free; a bare word mid-round is read as an answer code.
apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "undo" => handle_undo(model, words)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    "cap" => if model.game_status == 1 { paused(model) } else { decode(model, words, Bool.False) }
    "ind" => if model.game_status == 1 { paused(model) } else { decode(model, words, Bool.True) }
    _ => if model.game_status == 1 and List.len(words) == 1 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if List.len(words) == 1 and is_code(Commands.arg(words, 0)) {
        { ..model, ok: Bool.False, message: "Type play to answer codes in the game, or cap ${Commands.arg(words, 0)} to decode." }
    } else {
        { ..model, ok: Bool.False, message: "Try cap 104K or ind 221, or play for the game." }
    }
}

decode : Model, List(Str), Bool -> Model
decode = |model, words, is_ind| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Try cap 104K or ind 221." }
    } else {
        code = Commands.arg(words, 1)
        match parse_code(code) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter exactly three digits plus an optional tolerance letter (F, G, J, K, M or Z), e.g. cap 104K." }
            Ok(parsed) => {
                base = parsed.mantissa * pow10(parsed.mult)
                label = if is_ind { "Inductor ${code}" } else { "Capacitor ${code}" }
                value = if is_ind { ind_unit(base) } else { cap_unit(base) }
                { ..model, is_ind, code, base, tol: parsed.tol, has_value: Bool.True, ok: Bool.True, message: "${label} is ${value}." }
            }
        }
    }
}

## --- Code challenge -------------------------------------------------------
## Eight escalating rounds: name the three-digit code (plus tolerance
## letter when marked) for the target value. Capacitor rounds grow the
## multiplier and tighten the tolerance, the last two rounds switch to
## inductors. Three tries per round, three lives per campaign, and
## each of the three stepwise hints shaves 15 points off the award.

round_is_ind : U64 -> Bool
round_is_ind = |level| level >= 7

round_mantissa : U64 -> U64
round_mantissa = |level| if level == 1 { 10 } else if level == 2 { 47 } else if level == 3 { 22 } else if level == 4 { 10 } else if level == 5 { 68 } else if level == 6 { 22 } else if level == 7 { 22 } else { 10 }

round_mult : U64 -> U64
round_mult = |level| if level == 1 { 3 } else if level == 2 { 2 } else if level == 3 { 4 } else if level == 4 { 5 } else if level == 5 { 3 } else if level == 6 { 6 } else if level == 7 { 1 } else { 3 }

round_tol_letter : U64 -> Str
round_tol_letter = |level| if level == 1 { "" } else if level == 2 { "J" } else if level == 3 { "K" } else if level == 4 { "M" } else if level == 5 { "F" } else if level == 6 { "Z" } else if level == 7 { "" } else { "K" }

round_base : U64 -> U64
round_base = |level| round_mantissa(level) * pow10(round_mult(level))

round_tol : U64 -> Str
round_tol = |level| tolerance(round_tol_letter(level))

round_code : U64 -> Str
round_code = |level| "${round_mantissa(level).to_str()}${round_mult(level).to_str()}${round_tol_letter(level)}"

unit_for : U64, U64 -> Str
unit_for = |level, base| if round_is_ind(level) { ind_unit(base) } else { cap_unit(base) }

target_text : U64 -> Str
target_text = |level| {
    kind = if round_is_ind(level) { "inductor" } else { "capacitor" }
    base_unit = if round_is_ind(level) { "uH" } else { "pF" }
    tol = if round_tol(level) == "" { "not marked" } else { round_tol(level) }
    "${kind} ${unit_for(level, round_base(level))} (${round_base(level).to_str()} ${base_unit}), tolerance ${tol}"
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-round challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type undo on its own to take back one move." }
    } else if !model.has_prev or model.game_status == 0 {
        { ..model, ok: Bool.False, message: "Nothing to undo. Type play to start the 8-round challenge." }
    } else {
        back = { ..model,
            game_level: model.prev_level,
            game_score: model.prev_score,
            game_lives: model.prev_lives,
            game_tries: model.prev_tries,
            game_hints: model.prev_hints,
            game_streak: model.prev_streak,
            game_status: model.prev_status,
            has_prev: Bool.False,
            ok: Bool.True,
        }
        { ..back, message: "Undid last move. ${score_text(back)}" }
    }
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Round 1/8: answer with the code for the target. Hint costs 15.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Left the game at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to restart.",
    }
}

## Hints reveal the code stepwise: mantissa, multiplier, tolerance.
hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    if which == 1 {
        "Hint 1/3: mantissa is ${round_mantissa(level).to_str()}, so first two digits are ${round_mantissa(level).to_str()}. (-15 pts)"
    } else if which == 2 {
        base_unit = if round_is_ind(level) { "uH" } else { "pF" }
        "Hint 2/3: multiplier digit is ${round_mult(level).to_str()}, meaning x10^${round_mult(level).to_str()} ${base_unit}. (-15 pts)"
    } else if round_tol_letter(level) == "" {
        "Hint 3/3: no tolerance letter - three digits only. (-15 pts)"
    } else {
        "Hint 3/3: tolerance letter is ${round_tol_letter(level)} (${round_tol(level)}). (-15 pts)"
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running round." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "${hint_text(model, 3)} No hints left." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base, game_hints: hints, ok: Bool.True, message: hint_text(model, hints) }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a round, then answer with its code." }
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Answer with one code: answer 104K or bare 104K. Try not used." }
    } else {
        code = Commands.arg(words, 1)
        match parse_code(code) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter three digits plus optional F/G/J/K/M/Z. Try not used." }
            Ok(parsed) => settle_answer(save_prev(model), code, parsed)
        }
    }
}

settle_answer : Model, Str, { mantissa : U64, mult : U64, tol : Str } -> Model
settle_answer = |model, code, parsed| {
    level = model.game_level
    value = parsed.mantissa * pow10(parsed.mult)
    if value == round_base(level) and parsed.tol == round_tol(level) {
        award = 100 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${code} is ${unit_for(level, value)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points!",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${code} is ${unit_for(level, value)}! +${award.to_str()} points. Round ${(level + 1).to_str()}/8 is next.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if value == round_base(level) {
            "Value exact, but tolerance is wrong."
        } else if value > round_base(level) {
            "Too high: ${code} is ${unit_for(level, value)}; target is ${unit_for(level, round_base(level))}."
        } else {
            "Too low: ${code} is ${unit_for(level, value)}; target is ${unit_for(level, round_base(level))}."
        }
        short_miss = if value == round_base(level) { "Wrong tolerance" } else if value > round_base(level) { "Too high" } else { "Too low" }
        if tries > 0 {
            danger = if tries == 1 { " DANGER: last try!" } else { "" }
            tries_word = if tries == 1 { "try" } else { "tries" }
            { ..model,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 pts, ${tries.to_str()} ${tries_word} left.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${short_miss}. Out of tries - code was ${round_code(level)}. ${lives.to_str()} lives left; retry round ${level.to_str()}/8.",
            }
        } else {
            { ..model,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${short_miss}. Out of tries and lives - code was ${round_code(level)}. GAME OVER with ${score.to_str()} points.",
            }
        }
    }
}

button_row = "[Play] [Hint] [Undo] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        head = [
            "Round ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Target: ${target_text(level)}.",
            "Answer with a code: answer <code> or bare <code>. Hint costs 15.",
        ]
        with_hint = if m.game_hints > 0 { List.append(head, hint_text(m, m.game_hints)) } else { head }
        if m.game_tries == 1 {
            List.append(with_hint, "DANGER: last try on this round - a miss costs a life.")
        } else {
            with_hint
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 rounds. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the decoder.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on round ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 rounds - turn each target value into its code.",
            "Type play to start. Decoder: cap 104K or ind 221.",
        ]
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else {
        value_line = if model.is_ind {
            "Inductance: ${ind_unit(model.base)} (${model.base.to_str()} uH)"
        } else {
            "Capacitance: ${cap_unit(model.base)} (${model.base.to_str()} pF)"
        }
        tol_line = if model.tol == "" { "Tolerance: not marked" } else { "Tolerance: ${model.tol}" }
        kind_line = if model.is_ind { "Kind: inductor" } else { "Kind: capacitor" }
        [kind_line, "Code: ${model.code}", value_line, tol_line]
    }
}

## What every host shows: game status, then decoder rows (suppressed
## mid-round so a stale decoding cannot answer it), then the button row.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

## Legacy snapshots stay exactly "cap <code>" / "ind <code>" (or ""
## with no decoding). A running/finished campaign appends one
## "game ..." record carrying score, lives, tries, hints, streak,
## status and the one-step undo state, so saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

is_nat : Str -> Bool
is_nat = |word| {
    bytes = Str.to_utf8(word)
    List.len(bytes) >= 1 and List.len(bytes) <= 6 and List.all(bytes, |b| b >= 48 and b <= 57)
}

nat : Str -> U64
nat = |word| List.fold(Str.to_utf8(word), 0, |acc, b| if b >= 48 and b <= 57 and acc <= 1000000 { acc * 10 + b.to_u64() - 48 } else { acc })

nat_at : List(Str), U64 -> U64
nat_at = |words, index| nat(Commands.arg(words, index))

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = nat_at(words, start + 1)
    lives = nat_at(words, start + 3)
    tries = nat_at(words, start + 4)
    status = nat_at(words, start + 7)
    List.len(words) == start + 16
        and Commands.arg(words, start) == "game"
        and is_nat(Commands.arg(words, start + 1))
        and is_nat(Commands.arg(words, start + 2))
        and is_nat(Commands.arg(words, start + 3))
        and is_nat(Commands.arg(words, start + 4))
        and is_nat(Commands.arg(words, start + 5))
        and is_nat(Commands.arg(words, start + 6))
        and is_nat(Commands.arg(words, start + 7))
        and is_nat(Commands.arg(words, start + 8))
        and is_nat(Commands.arg(words, start + 9))
        and is_nat(Commands.arg(words, start + 10))
        and is_nat(Commands.arg(words, start + 11))
        and is_nat(Commands.arg(words, start + 12))
        and is_nat(Commands.arg(words, start + 13))
        and is_nat(Commands.arg(words, start + 14))
        and is_nat(Commands.arg(words, start + 15))
        and level >= 1 and level <= 8 and nat_at(words, start + 2) <= 100000
        and lives <= 3 and tries <= 3 and nat_at(words, start + 5) <= 3
        and nat_at(words, start + 6) <= 8 and status >= 1 and status <= 3
        and nat_at(words, start + 8) <= 8 and nat_at(words, start + 9) <= 100000
        and nat_at(words, start + 10) <= 3 and nat_at(words, start + 11) <= 3
        and nat_at(words, start + 12) <= 3 and nat_at(words, start + 13) <= 8
        and nat_at(words, start + 14) <= 3 and nat_at(words, start + 15) <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or level == 8)
        and (status != 3 or (lives == 0 and tries == 0))
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    applied = { ..m,
        game_level: nat_at(words, start + 1),
        game_score: nat_at(words, start + 2),
        game_lives: nat_at(words, start + 3),
        game_tries: nat_at(words, start + 4),
        game_hints: nat_at(words, start + 5),
        game_streak: nat_at(words, start + 6),
        game_status: nat_at(words, start + 7),
        prev_level: nat_at(words, start + 8),
        prev_score: nat_at(words, start + 9),
        prev_lives: nat_at(words, start + 10),
        prev_tries: nat_at(words, start + 11),
        prev_hints: nat_at(words, start + 12),
        prev_streak: nat_at(words, start + 13),
        prev_status: nat_at(words, start + 14),
        has_prev: nat_at(words, start + 15) == 1,
        ok: Bool.True,
    }
    { ..applied, message: score_text(applied) }
}

snapshot : Model -> Str
snapshot = |model| {
    base = if !model.has_value {
        ""
    } else if model.is_ind {
        "ind ${model.code}"
    } else {
        "cap ${model.code}"
    }
    if model.game_status == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else {
        "${base} ${game_text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    if Str.starts_with(text, "game ") and game_valid(words, 0) {
        with_game(init(0), words, 0)
    } else if (Str.starts_with(text, "cap ") or Str.starts_with(text, "ind ")) and game_valid(words, 2) {
        decoded = update(init(0), 1, "${Commands.arg(words, 0)} ${Commands.arg(words, 1)}")
        if decoded.has_value and decoded.ok {
            with_game(decoded, words, 2)
        } else {
            init(0)
        }
    } else if Str.starts_with(text, "cap ") or Str.starts_with(text, "ind ") {
        if List.len(words) == 2 {
            update(init(0), 1, text)
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples - 104 is 10 x 10^4 pF = 100 nF
## with K = +/-10%, and inductor 221 is 22 x 10^1 = 220 uH - plus typed
## errors and the snapshot round-trip.
expect lines(example(init(0))) == [
    "Kind: capacitor",
    "Code: 104K",
    "Capacitance: 100 nF (100000 pF)",
    "Tolerance: +/-10%",
]
expect lines(update(init(0), 1, "ind 221")) == [
    "Kind: inductor",
    "Code: 221",
    "Inductance: 220 uH (220 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 105")) == [
    "Kind: capacitor",
    "Code: 105",
    "Capacitance: 1 uF (1000000 pF)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "ind 100")) == [
    "Kind: inductor",
    "Code: 100",
    "Inductance: 10 uH (10 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 472J")) == [
    "Kind: capacitor",
    "Code: 472J",
    "Capacitance: 4700 pF (4700 pF)",
    "Tolerance: +/-5%",
]
expect !update(init(0), 1, "cap 10").ok
expect !update(init(0), 1, "cap 1044").ok
expect !update(init(0), 1, "cap 10A").ok
expect !update(init(0), 1, "cap abc").ok
expect !update(init(0), 1, "ind 2211").ok
expect update(example(init(0)), 1, "cap 99").base == 100000
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "ind 221"))) == update(init(0), 1, "ind 221")
expect restore("") == init(0)
expect restore("cap 104K") == example(init(0))
expect Str.contains(records(example(init(0))), "100 nF")
expect Str.contains(view(example(init(0))), "Capacitor and Inductor Code Decoder")
expect Str.contains(stdio_view(update(init(0), 1, "ind 221")), "Inductance: 220 uH")

## Game oracle: the eight rounds escalate and their codes are stable.
expect [round_code(1), round_code(2), round_code(3), round_code(4), round_code(5), round_code(6), round_code(7), round_code(8)] == ["103", "472J", "224K", "105M", "683F", "226Z", "221", "103K"]
expect [round_base(1), round_base(2), round_base(3), round_base(4), round_base(5), round_base(6), round_base(7), round_base(8)] == [10000, 4700, 220000, 1000000, 68000, 22000000, 220, 10000]

## Game oracle: a clean playthrough wins the campaign, then next
## restarts. Bare codes and the guess alias answer like answer does.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "103")
    m3 = update(m2, 1, "guess 472J")
    m4 = update(m3, 1, "answer 224K")
    m5 = update(m4, 1, "answer 105M")
    m6 = update(m5, 1, "answer 683F")
    m7 = update(m6, 1, "answer 226Z")
    m8 = update(m7, 1, "answer 221")
    won = update(m8, 1, "answer 103K")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(view(init(0)), "[Play] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Round 1/8")
        and Str.contains(stdio_view(m1), "Target: capacitor 10 nF (10000 pF), tolerance not marked.")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and again.game_lives == 3
}

## Game oracle: nine misses burn three lives and lose; next retries.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "answer 104")
    m2 = update(m1, 1, "answer 104")
    m3 = update(m2, 1, "answer 104")
    m4 = update(m3, 1, "answer 104")
    m5 = update(m4, 1, "answer 104")
    m6 = update(m5, 1, "answer 104")
    m7 = update(m6, 1, "answer 104")
    m8 = update(m7, 1, "answer 104")
    lost = update(m8, 1, "answer 104")
    retry = update(lost, 1, "next")
    Str.contains(m1.message, "Too high")
        and m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and Str.contains(m3.message, "code was 103")
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: too-low and wrong-tolerance feedback, the DANGER last
## try, stepwise hints capped at three shaving the award, one-step
## undo of a hint and of an answer, refused next, and invalid answers
## (or a paused decoder) that do not spend a try.
expect {
    m1 = update(init(0), 1, "play")
    low = update(m1, 1, "answer 102")
    danger = update(low, 1, "answer 103K")
    back = update(danger, 1, "undo")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "clue")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    h_undo = update(h4, 1, "undo")
    done = update(h3, 1, "answer 103")
    bad = update(m1, 1, "answer 99")
    bad2 = update(m1, 1, "xyz")
    paused_try = update(m1, 1, "cap 103")
    refused = update(m1, 1, "next")
    Str.contains(low.message, "Too low") and low.game_tries == 2
        and Str.contains(danger.message, "tolerance is wrong")
        and Str.contains(danger.message, "DANGER: last try")
        and danger.game_tries == 1 and Str.contains(view(danger), "DANGER: last try")
        and back.game_tries == 2 and !update(back, 1, "undo").ok
        and Str.contains(h1.message, "mantissa is 10")
        and Str.contains(h2.message, "multiplier digit is 3")
        and Str.contains(h3.message, "no tolerance letter")
        and h4.game_hints == 3 and Str.contains(h4.message, "No hints left")
        and h_undo.game_hints == 2
        and done.game_level == 2 and done.game_score == 105
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !paused_try.ok and paused_try.game_tries == 3
        and !refused.ok and refused.game_level == 1
}

## Game oracle: snapshot round-trips game-only and decoder+game states
## (undo state included); corrupt game records and quit fall back
## cleanly, and legacy snapshots restore exactly as before.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "answer 104")
    g_snap = snapshot(g2)
    g_back = restore(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "answer 104")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot(h3)
    h_back = restore(h_snap)
    h_undone = update(h_back, 1, "undo")
    quit = update(h1, 1, "quit")
    Str.starts_with(g_snap, "cap 104K game 1 ")
        and snapshot(g_back) == g_snap and g_back.game_tries == 2 and g_back.code == "104K"
        and Str.starts_with(h_snap, "game 1 ") and snapshot(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0 and h_undone.game_tries == 2
        and restore("game 9 0 3 3 0 0 1 0 0 3 3 0 0 1 1") == init(0)
        and restore("cap 104K game 9 0 3 3 0 0 1 0 0 3 3 0 0 1 1") == init(0)
        and quit.game_status == 0 and snapshot(quit) == ""
        and Str.contains(update(h1, 1, "score").message, "Round: 1/8")
        and Str.contains(update(quit, 1, "score").message, "No game running")
}
