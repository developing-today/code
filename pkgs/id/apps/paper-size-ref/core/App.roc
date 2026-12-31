import kit.Commands
import kit.Panel
import shared.Portions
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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${game_goal}\n${game_idle_status(model)}${game_buttons(model)}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${game_goal}\n${game_idle_status(model)}${game_buttons(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if Str.trim(raw) == "reset" {
        game_reset(model)
    } else {
        ## The dispatch reset step must not be init: sanitized input can
        ## reach it, and a bare init would wipe campaign and debt free.
        result = Commands.dispatch(model, raw, 400, "Use paper, photo or ring to look up a size. ${help}", { reset: |_seed| game_reset(model), example, apply })
        if !result.ok and (Str.starts_with(result.message, "Use at most") or result.message == "Enter one command at a time.") {
            { ..result, message: "ERROR: ${result.message}" }
        } else {
            result
        }
    }
}

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    game_phase : U64,
    game_round : U64,
    game_score : U64,
    game_streak : U64,
    game_lives : U64,
    game_campaign : U64,
    game_hint : Bool,
    game_has_prev : Bool,
    game_prev_phase : U64,
    game_prev_round : U64,
    game_prev_score : U64,
    game_prev_streak : U64,
    game_prev_lives : U64,
    game_prev_hint : Bool,
    game_prev_ok : Bool,
    game_prev_message : Str,
    game_seed : U64,
    game_attempt : U64,
    game_debt : U64,
    game_losses : U64,
    game_hint_bought : Bool,
}

title = "Paper, Photo & Ring Size Reference"
app_id = "paper-size-ref"
help = "Enter paper A4, photo 4x6, or ring 7. Or play the size quiz: play, then answer 1-4. GOAL: answer round 6 correctly with a life to spare."

init : U64 -> Model
init = |seed| {
    words: [],
    message: help,
    ok: Bool.True,
    game_phase: 0,
    game_round: 0,
    game_score: 0,
    game_streak: 0,
    game_lives: 0,
    game_campaign: 0,
    game_hint: Bool.False,
    game_has_prev: Bool.False,
    game_prev_phase: 0,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_streak: 0,
    game_prev_lives: 0,
    game_prev_hint: Bool.False,
    game_prev_ok: Bool.True,
    game_prev_message: "",
    game_seed: seed % 12,
    game_attempt: 0,
    game_debt: 0,
    game_losses: 0,
    game_hint_bought: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["paper", "A4"])

## Commands and size names are case-insensitive in any mixture of
## cases: Play, pLaY and play are the same verb.
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

canonical_cmd : Str -> Str
canonical_cmd = |cmd| lower_ascii(cmd)

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = canonical_cmd(Commands.arg(words, 0))
    if cmd == "" {
        { ..model, ok: Bool.False, message: "ERROR: Enter a command: paper A4, photo 4x6, ring 7, play, or help." }
    } else if cmd == "play" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Enter play on its own to start the quiz." }
        } else if model.game_phase == 1 {
            { ..model, ok: Bool.False, message: "ERROR: Quiz already running. Answer 1-4, hint, or quit." }
        } else if model.game_campaign >= 1 {
            game_start(game_bump_attempt(model), model.game_campaign)
        } else {
            game_start(model, 1)
        }
    } else if cmd == "answer" {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "ERROR: Enter answer, then 1, 2, 3, or 4." }
        } else {
            game_answer(model, game_choice(Commands.arg(words, 1)))
        }
    } else if cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Enter just 1, 2, 3, or 4." }
        } else if model.game_phase != 1 {
            { ..model, ok: Bool.False, message: "ERROR: No quiz running, so ${cmd} answers nothing. Enter play first, or paper A4 for the reference." }
        } else {
            game_answer(model, game_choice(cmd))
        }
    } else if cmd == "hint" {
        game_hint_cmd(model, words)
    } else if cmd == "undo" {
        game_undo_cmd(model, words)
    } else if cmd == "next" {
        game_next_cmd(model, words)
    } else if cmd == "quit" {
        game_quit_cmd(model, words)
    } else if cmd == "reset" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Enter reset on its own. Reset keeps your reference lookup and campaign." }
        } else {
            game_reset(model)
        }
    } else if cmd == "example" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Enter example on its own." }
        } else {
            example(model)
        }
    } else if cmd == "help" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Enter help on its own." }
        } else {
            { ..model, ok: Bool.True, message: help }
        }
    } else if cmd == "paper" {
        apply_lookup(model, words, paper_w(lower_ascii(Commands.arg(words, 1))))
    } else if cmd == "photo" {
        apply_lookup(model, words, photo_w(lower_ascii(Commands.arg(words, 1))))
    } else if cmd == "ring" {
        apply_ring(model, words)
    } else {
        { ..model, ok: Bool.False, message: "ERROR: \"${cmd}\" is not a command. Try paper A4, photo 4x6, ring 7, play, or help." }
    }
}

apply_lookup : Model, List(Str), U64 -> Model
apply_lookup = |model, words, width| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "ERROR: Enter the command and one size name, like paper A4." }
    } else if model.game_phase == 1 {
        { ..model, ok: Bool.False, message: "ERROR: Reference locked during the quiz - it would give answers away. Answer 1-4, hint, or quit first." }
    } else if width == 0 {
        { ..model, ok: Bool.False, message: "ERROR: Unknown size \"${Commands.arg(words, 1)}\" - nothing changed. Paper: A0, A1, A2, A3, A4, A5, A6, letter, legal, tabloid. Photo: 4x6, 5x7, 8x10." }
    } else {
        { ..model, words: [canonical_cmd(Commands.arg(words, 0)), Commands.arg(words, 1)], ok: Bool.True, message: "Size found." }
    }
}

apply_ring : Model, List(Str) -> Model
apply_ring = |model, words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "ERROR: Enter ring, then the US ring size, like ring 7." }
    } else if model.game_phase == 1 {
        { ..model, ok: Bool.False, message: "ERROR: Reference locked during the quiz - it would give answers away. Answer 1-4, hint, or quit first." }
    } else if us == Portions.invalid or us % 5 != 0 or us < 30 or us > 130 {
        { ..model, ok: Bool.False, message: "ERROR: \"${Commands.arg(words, 1)}\" is not a US ring size from 3 to 13 in half-size steps - nothing changed." }
    } else {
        { ..model, words: ["ring", Commands.arg(words, 1)], ok: Bool.True, message: "Ring size converted." }
    }
}

## Paper dimensions in tenths of a millimetre (the ISO 216 A series and
## the North American sheet sizes at their exact inch definitions).
paper_w : Str -> U64
paper_w = |name| match name {
    "A0" => 8410
    "a0" => 8410
    "A1" => 5940
    "a1" => 5940
    "A2" => 4200
    "a2" => 4200
    "A3" => 2970
    "a3" => 2970
    "A4" => 2100
    "a4" => 2100
    "A5" => 1480
    "a5" => 1480
    "A6" => 1050
    "a6" => 1050
    "letter" => 2159
    "Letter" => 2159
    "LETTER" => 2159
    "legal" => 2159
    "Legal" => 2159
    "LEGAL" => 2159
    "tabloid" => 2794
    "Tabloid" => 2794
    "TABLOID" => 2794
    _ => 0
}

paper_h : Str -> U64
paper_h = |name| match name {
    "A0" => 11890
    "a0" => 11890
    "A1" => 8410
    "a1" => 8410
    "A2" => 5940
    "a2" => 5940
    "A3" => 4200
    "a3" => 4200
    "A4" => 2970
    "a4" => 2970
    "A5" => 2100
    "a5" => 2100
    "A6" => 1480
    "a6" => 1480
    "letter" => 2794
    "Letter" => 2794
    "LETTER" => 2794
    "legal" => 3556
    "Legal" => 3556
    "LEGAL" => 3556
    "tabloid" => 4318
    "Tabloid" => 4318
    "TABLOID" => 4318
    _ => 0
}

## Photo print widths in tenths of an inch.
photo_w : Str -> U64
photo_w = |name| match name {
    "4x6" => 40
    "4X6" => 40
    "5x7" => 50
    "5X7" => 50
    "8x10" => 80
    "8X10" => 80
    _ => 0
}

photo_h : Str -> U64
photo_h = |name| match name {
    "4x6" => 60
    "4X6" => 60
    "5x7" => 70
    "5X7" => 70
    "8x10" => 100
    "8X10" => 100
    _ => 0
}

lines : Model -> List(Str)
lines = |model| {
    if model.game_phase == 1 {
        game_lines(model)
    } else if model.game_phase != 0 {
        List.concat(game_lines(model), utility_lines(model))
    } else {
        utility_lines(model)
    }
}

utility_lines : Model -> List(Str)
utility_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "paper" {
        paper_lines(model.words)
    } else if Commands.arg(model.words, 0) == "photo" {
        photo_lines(model.words)
    } else {
        ring_lines(model.words)
    }
}

paper_lines : List(Str) -> List(Str)
paper_lines = |words| {
    name = Commands.arg(words, 1)
    w = paper_w(lower_ascii(name))
    h = paper_h(lower_ascii(name))
    [
        "${name}: ${dim(w)} x ${dim(h)} mm",
        "${inch(w)} x ${inch(h)} in",
    ]
}

photo_lines : List(Str) -> List(Str)
photo_lines = |words| {
    name = Commands.arg(words, 1)
    w_in = photo_w(lower_ascii(name))
    h_in = photo_h(lower_ascii(name))
    [
        "Photo ${name}: ${decimal1(w_in)} x ${decimal1(h_in)} in",
        "${dim(w_in * 254 / 10)} x ${dim(h_in * 254 / 10)} mm",
    ]
}

ring_lines : List(Str) -> List(Str)
ring_lines = |words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    circ = (us * 255 + 36550) / 100
    diameter = (circ * 10000 + 15708) / 31416
    eu = (circ + 5) / 10
    [
        "US ring size ${decimal1(us)}",
        "Circumference: ${decimal1(circ)} mm",
        "Inside diameter: ${decimal1(diameter)} mm",
        "EU size: ${eu.to_str()}",
    ]
}

## Tenths of a millimetre, shown whole when exact.
dim : U64 -> Str
dim = |tenths| if tenths % 10 == 0 { (tenths / 10).to_str() } else { decimal1(tenths) }

## Hundredths of an inch from tenths of a millimetre:
## inches = mm / 25.4, computed exactly and rounded once.
inch : U64 -> Str
inch = |mm_tenths| decimal2((mm_tenths * 100 + 127) / 254)

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

## --- Size Quiz (arcade layer; utility commands above are unchanged) ---
game_goal = "GOAL: answer round 6 correctly with a life to spare; wrong answers cost a life."

## Declared controls are exact command strings, and only ones that do
## something in the current state.
game_buttons : Model -> Str
game_buttons = |model| {
    if model.game_phase == 1 {
        cost = 30 * model.game_campaign
        cap = game_debt_cap(model.game_campaign)
        room = if model.game_debt >= cap { 0 } else { cap - model.game_debt }
        shortfall = if model.game_score >= cost { 0 } else { cost - model.game_score }
        hint_part = if model.game_hint {
            ""
        } else if model.game_hint_bought or shortfall <= room {
            " [hint]"
        } else {
            ""
        }
        undo_part = if model.game_hint and model.game_has_prev { " [undo]" } else { "" }
        "Buttons: [1] [2] [3] [4]${hint_part}${undo_part} [quit]"
    } else if model.game_phase == 2 or model.game_phase == 3 {
        "Buttons: [next] [play] [quit] [help]"
    } else {
        "Buttons: [play] [paper A4] [photo 4x6] [ring 7] [help]"
    }
}

game_status : Model -> Str
game_status = |model| "SCORE: ${model.game_score.to_str()}  GRADE: ${game_grade(model)}  Streak: ${model.game_streak.to_str()}  Lives: ${model.game_lives.to_str()}  Debt: ${model.game_debt.to_str()}  Attempt: ${(model.game_attempt + 1).to_str()}"

game_idle_status : Model -> Str
game_idle_status = |model| if model.game_phase == 0 { "${game_status(model)}\n" } else { "" }

game_bump_attempt : Model -> Model
game_bump_attempt = |model| { ..model, game_attempt: if model.game_attempt >= 999 { 999 } else { model.game_attempt + 1 } }

game_record_loss : Model -> Model
game_record_loss = |model| { ..model, game_losses: if model.game_losses >= 999 { 999 } else { model.game_losses + 1 } }

## Debt is capped, survives quit/reset/restore, and is paid off by
## points earned before they reach the score.
game_debt_cap : U64 -> U64
game_debt_cap = |campaign| 300 * (if campaign < 1 { 1 } else if campaign > 9 { 9 } else { campaign })

game_add_debt : Model, U64 -> Model
game_add_debt = |model, amount| {
    cap = game_debt_cap(model.game_campaign)
    debt = if model.game_debt >= cap {
        cap
    } else if amount >= cap - model.game_debt {
        cap
    } else {
        model.game_debt + amount
    }
    { ..model, game_debt: debt }
}

## Reset restarts the current campaign (or clears the quiz when idle)
## without wiping the reference lookup, campaign, seed, or debt.
## Resetting a running quiz forfeits it: a recorded loss plus debt,
## and the restart runs on a rotated attempt.
game_reset : Model -> Model
game_reset = |model| {
    if model.game_phase == 1 {
        forfeited = game_add_debt(game_record_loss(game_bump_attempt(model)), 100 * model.game_campaign)
        started = game_start(forfeited, model.game_campaign)
        { ..started, message: "Reset forfeits the running quiz: recorded as a loss, forfeit debt added (debt now ${started.game_debt.to_str()}). ${started.message}" }
    } else if model.game_campaign >= 1 {
        started = game_start(game_bump_attempt(model), model.game_campaign)
        { ..started, message: "Reset. ${started.message}" }
    } else {
        {
            ..init(model.game_seed),
            words: model.words,
            game_attempt: model.game_attempt,
            game_debt: model.game_debt,
            game_losses: model.game_losses,
            message: "Reset. Your last reference lookup is kept; enter play for the quiz.",
        }
    }
}

game_choice : Str -> U64
game_choice = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

game_grade : Model -> Str
game_grade = |model| {
    scale = if model.game_campaign == 0 { 1 } else { model.game_campaign }
    effective = if model.game_score > model.game_debt { model.game_score - model.game_debt } else { 0 }
    if effective >= 900 * scale + 100 {
        "S"
    } else if effective >= 750 * scale + 50 {
        "A"
    } else if effective >= 550 * scale + 50 {
        "B"
    } else if effective >= 350 * scale + 50 {
        "C"
    } else if effective >= 150 * scale + 50 {
        "D"
    } else {
        "F"
    }
}

game_start : Model, U64 -> Model
game_start = |model, campaign| {
    level = if campaign < 1 { 1 } else if campaign > 9 { 9 } else { campaign }
    lives = game_max_lives(level)
    debt_note = if model.game_debt > 0 {
        " Debt ${model.game_debt.to_str()} points: earnings pay debt first, and debt survives quit and reset."
    } else {
        ""
    }
    {
        ..model,
        ok: Bool.True,
        message: "Size Quiz campaign ${level.to_str()} attempt ${(model.game_attempt + 1).to_str()}: 6 rounds, answer 1-4. GOAL: answer round 6 correctly with a life to spare. Later rounds pay more; wrong answers cost one of your ${lives.to_str()} lives.${debt_note}",
        game_phase: 1,
        game_round: 1,
        game_score: 0,
        game_streak: 0,
        game_lives: lives,
        game_campaign: level,
        game_hint: Bool.False,
        game_hint_bought: Bool.False,
        game_has_prev: Bool.False,
        game_prev_phase: 0,
        game_prev_round: 0,
        game_prev_score: 0,
        game_prev_streak: 0,
        game_prev_lives: 0,
        game_prev_hint: Bool.False,
        game_prev_ok: Bool.True,
        game_prev_message: "",
    }
}

game_max_lives : U64 -> U64
game_max_lives = |campaign| if campaign >= 3 { 2 } else { 3 }

game_save_prev : Model -> Model
game_save_prev = |model| {
    ..model,
    game_has_prev: Bool.True,
    game_prev_phase: model.game_phase,
    game_prev_round: model.game_round,
    game_prev_score: model.game_score,
    game_prev_streak: model.game_streak,
    game_prev_lives: model.game_lives,
    game_prev_hint: model.game_hint,
    game_prev_ok: model.ok,
    game_prev_message: model.message,
}

game_answer : Model, U64 -> Model
game_answer = |model, choice| {
    if model.game_phase != 1 {
        { ..model, ok: Bool.False, message: "ERROR: No quiz running. Enter play to start, or next after a finish." }
    } else if choice == 0 {
        { ..model, ok: Bool.False, message: "ERROR: Answer with 1, 2, 3, or 4." }
    } else {
        card = game_card(model.game_seed, model.game_campaign, model.game_round, model.game_attempt)
        saved = game_save_prev(model)
        points = (100 + 25 * (model.game_round - 1)) * model.game_campaign + model.game_streak * 10
        correct = choice == card.correct
        debt_paid = if correct and points < model.game_debt { points } else if correct { model.game_debt } else { 0 }
        debt = model.game_debt - debt_paid
        score = if correct { model.game_score + (points - debt_paid) } else { model.game_score }
        streak = if correct { model.game_streak + 1 } else { 0 }
        lives = if correct or model.game_lives == 0 { model.game_lives } else { model.game_lives - 1 }
        feedback = if correct and debt_paid > 0 {
            "Correct! +${points.to_str()} points (${debt_paid.to_str()} paid debt, debt now ${debt.to_str()}). ${card.explain}"
        } else if correct {
            "Correct! +${points.to_str()} points. ${card.explain}"
        } else {
            "Wrong - correct was ${card.correct.to_str()}. ${card.explain}"
        }
        moved = {
            ..saved,
            game_score: score,
            game_streak: streak,
            game_lives: lives,
            game_debt: debt,
            game_hint: Bool.False,
            game_hint_bought: Bool.False,
        }
        moved_loss = game_record_loss(moved)
        if lives == 0 {
            {
                ..moved_loss,
                ok: Bool.False,
                game_phase: 3,
                message: "${feedback} Out of lives - quiz lost. Score ${score.to_str()}, grade ${game_grade(moved_loss)}. Enter next or play to retry campaign ${model.game_campaign.to_str()}.",
            }
        } else if model.game_round >= 6 and correct {
            {
                ..moved,
                ok: Bool.True,
                game_phase: 2,
                message: "${feedback} Quiz won! Score ${score.to_str()}, grade ${game_grade(moved)}. Enter next for a harder campaign, or play to replay this one.",
            }
        } else if model.game_round >= 6 {
            {
                ..moved_loss,
                ok: Bool.False,
                game_phase: 3,
                message: "${feedback} Final round missed - quiz lost. Score ${score.to_str()}, grade ${game_grade(moved_loss)}. Enter next or play to retry campaign ${model.game_campaign.to_str()}.",
            }
        } else {
            danger = if lives == 1 { " DANGER: only one life left!" } else { "" }
            {
                ..moved,
                ok: correct,
                game_round: model.game_round + 1,
                game_hint: Bool.False,
                message: "${feedback}${danger}",
            }
        }
    }
}

## A hint costs 30 points per campaign level, once per round. Points
## pay first; any shortfall becomes debt (capped), so a round-1 hint
## is buyable on credit but never free. Re-showing a paid hint after
## undo is free - it was already bought this round.
game_hint_cmd : Model, List(Str) -> Model
game_hint_cmd = |model, words| {
    cost = 30 * model.game_campaign
    cap = game_debt_cap(model.game_campaign)
    room = if model.game_debt >= cap { 0 } else { cap - model.game_debt }
    paid = if model.game_score < cost { model.game_score } else { cost }
    shortfall = cost - paid
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: Enter hint on its own." }
    } else if model.game_phase != 1 {
        { ..model, ok: Bool.False, message: "ERROR: No quiz running. Enter play first." }
    } else if model.game_hint {
        card = game_card(model.game_seed, model.game_campaign, model.game_round, model.game_attempt)
        { ..model, ok: Bool.True, message: "Hint (already paid, no second charge): ${card.hint}" }
    } else if model.game_hint_bought {
        card = game_card(model.game_seed, model.game_campaign, model.game_round, model.game_attempt)
        saved = game_save_prev(model)
        { ..saved, ok: Bool.True, game_hint: Bool.True, message: "Hint (already paid, no second charge): ${card.hint}" }
    } else if shortfall > room {
        { ..model, ok: Bool.False, message: "ERROR: Hint costs ${cost.to_str()} points, you have ${model.game_score.to_str()} and only ${room.to_str()} debt room left - no charge made." }
    } else {
        card = game_card(model.game_seed, model.game_campaign, model.game_round, model.game_attempt)
        saved = game_save_prev(model)
        charged = game_add_debt(saved, shortfall)
        message = if shortfall > 0 {
            "Hint (-${paid.to_str()} points, ${shortfall.to_str()} on debt; debt now ${charged.game_debt.to_str()}): ${card.hint}"
        } else {
            "Hint (-${cost.to_str()} points): ${card.hint}"
        }
        {
            ..charged,
            ok: Bool.True,
            game_hint: Bool.True,
            game_hint_bought: Bool.True,
            game_score: model.game_score - paid,
            message: message,
        }
    }
}

## Undo only hides a paid hint. Answers are final: undo never refunds
## points or lives, never un-reveals an answer, and never resurrects
## a finished quiz.
game_undo_cmd : Model, List(Str) -> Model
game_undo_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: Enter undo on its own." }
    } else if model.game_phase == 1 and model.game_hint and model.game_has_prev and model.game_prev_phase == 1 and model.game_prev_round == model.game_round {
        {
            ..model,
            ok: Bool.True,
            message: "Hint hidden. The hint charge is not refunded; enter hint to re-show it free this round. Answers are final.",
            game_hint: Bool.False,
            game_has_prev: Bool.False,
            game_prev_phase: 0,
            game_prev_round: 0,
            game_prev_score: 0,
            game_prev_streak: 0,
            game_prev_lives: 0,
            game_prev_hint: Bool.False,
            game_prev_ok: Bool.True,
            game_prev_message: "",
        }
    } else if model.game_phase == 2 or model.game_phase == 3 {
        { ..model, ok: Bool.False, message: "ERROR: Quiz is over - undo cannot resurrect it. Enter next or play." }
    } else if model.game_has_prev {
        { ..model, ok: Bool.False, message: "ERROR: Answers are final - undo only hides a paid hint, so it cannot refund points or lives or un-reveal an answer." }
    } else {
        { ..model, ok: Bool.False, message: "ERROR: Nothing to undo. Undo only hides a paid hint; answers are final." }
    }
}

game_next_cmd : Model, List(Str) -> Model
game_next_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: Enter next on its own." }
    } else if model.game_phase == 1 {
        { ..model, ok: Bool.False, message: "ERROR: Finish or quit this quiz before next." }
    } else if model.game_phase == 2 and model.game_campaign >= 9 {
        game_start(game_bump_attempt(model), 9)
    } else if model.game_phase == 2 {
        game_start({ ..model, game_attempt: 0 }, model.game_campaign + 1)
    } else if model.game_phase == 3 {
        game_start(game_bump_attempt(model), model.game_campaign)
    } else {
        { ..model, ok: Bool.False, message: "ERROR: No finished quiz to advance from. Enter play to start or resume a campaign." }
    }
}

## Quitting a running quiz forfeits it: a recorded loss plus debt, so
## quit cannot escape a loss. Quitting a finished quiz returns to the
## reference utility, keeping campaign, attempt, and debt.
game_quit_cmd : Model, List(Str) -> Model
game_quit_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: Enter quit on its own." }
    } else if model.game_phase == 0 {
        { ..model, ok: Bool.False, message: "ERROR: No quiz to quit. Try paper A4." }
    } else if model.game_phase == 1 {
        forfeited = game_add_debt(game_record_loss(model), 100 * model.game_campaign)
        {
            ..forfeited,
            ok: Bool.False,
            game_phase: 3,
            game_hint: Bool.False,
            game_hint_bought: Bool.False,
            game_has_prev: Bool.False,
            game_prev_phase: 0,
            game_prev_round: 0,
            game_prev_score: 0,
            game_prev_streak: 0,
            game_prev_lives: 0,
            game_prev_hint: Bool.False,
            game_prev_ok: Bool.True,
            game_prev_message: "",
            message: "Quiz quit - forfeit recorded as a loss (quiz lost). Score ${model.game_score.to_str()}, grade ${game_grade(forfeited)}, debt now ${forfeited.game_debt.to_str()}. Enter next or play to retry campaign ${model.game_campaign.to_str()} on a rotated attempt, or quit again for the reference utility.",
        }
    } else {
        {
            ..model,
            ok: Bool.True,
            game_phase: 0,
            game_hint: Bool.False,
            game_hint_bought: Bool.False,
            game_has_prev: Bool.False,
            game_prev_phase: 0,
            game_prev_round: 0,
            game_prev_score: 0,
            game_prev_streak: 0,
            game_prev_lives: 0,
            game_prev_hint: Bool.False,
            game_prev_ok: Bool.True,
            game_prev_message: "",
            message: "Quiz quit. Score ${model.game_score.to_str()}, grade ${game_grade(model)}. Campaign ${model.game_campaign.to_str()} is kept - play resumes it on a rotated attempt. Utility still works: paper A4.",
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    header = "Size Quiz campaign ${model.game_campaign.to_str()} - round ${model.game_round.to_str()}/6"
    status = game_status(model)
    if model.game_phase == 1 {
        card = game_card(model.game_seed, model.game_campaign, model.game_round, model.game_attempt)
        base = [
            header,
            status,
            game_goal,
            card.question,
            "1) ${card.o1}",
            "2) ${card.o2}",
            "3) ${card.o3}",
            "4) ${card.o4}",
        ]
        with_hint = if model.game_hint { List.append(base, "Hint: ${card.hint}") } else { base }
        with_final = if model.game_round >= 6 { List.append(with_hint, "Final round: answer correctly to win.") } else { with_hint }
        if model.game_lives == 1 {
            List.append(with_final, "DANGER: only one life left!")
        } else {
            with_final
        }
    } else if model.game_phase == 2 {
        [header, status, game_goal, "Quiz won! GRADE: ${game_grade(model)}. Enter next for a harder campaign."]
    } else {
        [header, status, game_goal, "Quiz lost. GRADE: ${game_grade(model)}. Enter next or play to retry this campaign."]
    }
}

## Question table drawn from this app's own size data. The seed,
## campaign, and attempt rotate the question order and the seed plus
## attempt rotate the option order, so no single memorised answer
## sequence carries across seeds, campaigns, or retries. Attempt 0 is
## the legacy set. Campaign 2+ uses the harder table.
game_card = |seed, campaign, round, attempt| {
    level = if campaign < 1 { 1 } else if campaign > 9 { 9 } else { campaign }
    safe_round = if round < 1 { 1 } else if round > 6 { 6 } else { round }
    table_round = ((safe_round - 1) + (seed + level - 1 + attempt)) % 6 + 1
    base = if level <= 1 {
        match table_round {
            1 => { question: "What are A4 dimensions in mm?", o1: "210 x 297", o2: "148 x 210", o3: "297 x 420", o4: "215.9 x 279.4", correct: 1, hint: "The common office sheet outside North America.", explain: "A4 is 210 x 297 mm." }
            2 => { question: "Which is larger in area, Letter or A4?", o1: "A4", o2: "Letter", o3: "Exactly the same", o4: "Neither has an area", correct: 2, hint: "Letter is wider and shorter; multiply both.", explain: "Letter (215.9 x 279.4) beats A4 (210 x 297) on area." }
            3 => { question: "Folding A3 in half gives which size?", o1: "A2", o2: "A4", o3: "A5", o4: "Letter", correct: 2, hint: "Each A step halves the sheet.", explain: "Halving A3 gives A4." }
            4 => { question: "What are A5 dimensions in mm?", o1: "105 x 148", o2: "210 x 297", o3: "148 x 210", o4: "297 x 420", correct: 3, hint: "A5 is half of A4.", explain: "A5 is 148 x 210 mm." }
            5 => { question: "Which sheet is 297 x 420 mm?", o1: "A4", o2: "A2", o3: "Letter", o4: "A3", correct: 4, hint: "Its long side is A2's short side.", explain: "297 x 420 mm is A3." }
            _ => { question: "Which sheet fits inside A4 unfolded?", o1: "A3", o2: "Legal", o3: "A5", o4: "Tabloid", correct: 3, hint: "Only one option is smaller than A4.", explain: "A5 (148 x 210) fits inside A4." }
        }
    } else {
        match table_round {
            1 => { question: "What are A6 dimensions in mm?", o1: "148 x 210", o2: "105 x 148", o3: "210 x 297", o4: "74 x 105", correct: 2, hint: "A6 is half of A5.", explain: "A6 is 105 x 148 mm." }
            2 => { question: "How tall is Legal paper in mm?", o1: "279.4", o2: "431.8", o3: "355.6", o4: "297", correct: 3, hint: "Legal is 8.5 x 14 inches.", explain: "Legal is 215.9 x 355.6 mm." }
            3 => { question: "How many A6 sheets equal one A3 in area?", o1: "4", o2: "6", o3: "8", o4: "12", correct: 3, hint: "Count the halvings from A3 to A6.", explain: "Three halvings: 2 x 2 x 2 = 8 A6 sheets." }
            4 => { question: "Tabloid size in inches is what?", o1: "8.5 x 11", o2: "11 x 17", o3: "8.5 x 14", o4: "12 x 18", correct: 2, hint: "Tabloid is two Letter sheets.", explain: "Tabloid is 11 x 17 in (279.4 x 431.8 mm)." }
            5 => { question: "An 8x10 photo print in mm is about what?", o1: "203.2 x 254", o2: "101.6 x 152.4", o3: "127 x 177.8", o4: "210 x 297", correct: 1, hint: "One inch is 25.4 mm.", explain: "8x10 in is 203.2 x 254 mm." }
            _ => { question: "A0 paper has an area of about what?", o1: "0.5 square metres", o2: "1 square metre", o3: "2 square metres", o4: "4 square metres", correct: 2, hint: "841 x 1189 mm is the ISO starting point.", explain: "A0 (841 x 1189 mm) is about 1 square metre." }
        }
    }
    match (seed + attempt) % 4 {
        1 => { ..base, o1: base.o4, o2: base.o1, o3: base.o2, o4: base.o3, correct: base.correct % 4 + 1 }
        2 => { ..base, o1: base.o3, o2: base.o4, o3: base.o1, o4: base.o2, correct: (base.correct + 1) % 4 + 1 }
        3 => { ..base, o1: base.o2, o2: base.o3, o3: base.o4, o4: base.o1, correct: (base.correct + 2) % 4 + 1 }
        _ => base
    }
}

## Clean, debt-free, first-attempt models snapshot byte-identically to
## the legacy quiz3 record; attempt/debt/losses/hint-bought ride in
## additive quiz4 fields appended after the seed.
snapshot : Model -> Str
snapshot = |model| {
    clean = model.game_attempt == 0 and model.game_debt == 0 and model.game_losses == 0 and !model.game_hint_bought
    if clean and model.game_campaign == 0 and model.game_phase == 0 and model.game_seed == 0 {
        Str.join_with(model.words, " ")
    } else {
        head = if clean { "quiz3" } else { "quiz4" }
        parts = [
            head,
            Str.join_with(model.words, " "),
            model.game_phase.to_str(),
            model.game_round.to_str(),
            model.game_score.to_str(),
            model.game_streak.to_str(),
            model.game_lives.to_str(),
            model.game_campaign.to_str(),
            game_bool_str(model.game_hint),
            game_bool_str(model.game_has_prev),
            model.game_prev_phase.to_str(),
            model.game_prev_round.to_str(),
            model.game_prev_score.to_str(),
            model.game_prev_streak.to_str(),
            model.game_prev_lives.to_str(),
            game_bool_str(model.game_prev_hint),
            game_bool_str(model.game_prev_ok),
            game_bool_str(model.ok),
            model.message,
            model.game_prev_message,
            model.game_seed.to_str(),
        ]
        full = if clean {
            parts
        } else {
            List.concat(parts, [
                model.game_attempt.to_str(),
                model.game_debt.to_str(),
                model.game_losses.to_str(),
                game_bool_str(model.game_hint_bought),
            ])
        }
        Str.join_with(full, "|")
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "quiz4|") or Str.starts_with(text, "quiz3|") or Str.starts_with(text, "quiz2|") {
        game_restore(text)
    } else if Str.starts_with(text, "paper ") or Str.starts_with(text, "photo ") or Str.starts_with(text, "ring ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

game_bool_str : Bool -> Str
game_bool_str = |value| if value { "1" } else { "0" }

game_part : List(Str), U64 -> Str
game_part = |parts, index| List.get(parts, index) ?? ""

game_num : Str -> U64
game_num = |text| List.fold(Str.to_utf8(text), 0, |acc, byte| if byte >= 48 and byte <= 57 { acc * 10 + (byte - 48).to_u64() } else { acc })

## Restore validates the whole record before trusting it: exact part
## count, canonical numbers and booleans, a real reference lookup, and
## a game state reachable under the rules (phase/round/lives/score/
## streak bounds, undo state consistent with the current round).
## Legacy quiz2 records (no seed field) restore with seed 0 and legacy
## quiz3 records with attempt/debt/losses zero; anything forged or
## malformed falls back to a fresh model.
game_restore : Str -> Model
game_restore = |text| {
    parts = Str.split_on(text, "|")
    if !game_parts_valid(parts) {
        init(0)
    } else {
        words_text = game_part(parts, 1)
        candidate = {
            words: if words_text == "" { [] } else { Str.split_on(words_text, " ") },
            message: game_part(parts, 18),
            ok: game_part(parts, 17) == "1",
            game_phase: game_num(game_part(parts, 2)),
            game_round: game_num(game_part(parts, 3)),
            game_score: game_num(game_part(parts, 4)),
            game_streak: game_num(game_part(parts, 5)),
            game_lives: game_num(game_part(parts, 6)),
            game_campaign: game_num(game_part(parts, 7)),
            game_hint: game_part(parts, 8) == "1",
            game_has_prev: game_part(parts, 9) == "1",
            game_prev_phase: game_num(game_part(parts, 10)),
            game_prev_round: game_num(game_part(parts, 11)),
            game_prev_score: game_num(game_part(parts, 12)),
            game_prev_streak: game_num(game_part(parts, 13)),
            game_prev_lives: game_num(game_part(parts, 14)),
            game_prev_hint: game_part(parts, 15) == "1",
            game_prev_ok: game_part(parts, 16) == "1",
            game_prev_message: game_part(parts, 19),
            game_seed: if game_part(parts, 0) == "quiz2" { 0 } else { game_num(game_part(parts, 20)) },
            game_attempt: if game_part(parts, 0) == "quiz4" { game_num(game_part(parts, 21)) } else { 0 },
            game_debt: if game_part(parts, 0) == "quiz4" { game_num(game_part(parts, 22)) } else { 0 },
            game_losses: if game_part(parts, 0) == "quiz4" { game_num(game_part(parts, 23)) } else { 0 },
            game_hint_bought: if game_part(parts, 0) == "quiz4" { game_part(parts, 24) == "1" } else { game_part(parts, 8) == "1" },
        }
        if game_state_valid(candidate, game_part(parts, 0) != "quiz4") {
            candidate
        } else {
            init(0)
        }
    }
}

game_digits : Str -> Bool
game_digits = |text| {
    bytes = Str.to_utf8(text)
    List.len(bytes) >= 1 and List.len(bytes) <= 7 and (List.len(bytes) == 1 or !Str.starts_with(text, "0")) and List.all(bytes, |byte| byte >= 48 and byte <= 57)
}

game_bool_part : Str -> Bool
game_bool_part = |text| text == "0" or text == "1"

game_parts_valid : List(Str) -> Bool
game_parts_valid = |parts| {
    expected = if game_part(parts, 0) == "quiz4" { 25 } else if game_part(parts, 0) == "quiz3" { 21 } else { 20 }
    List.len(parts) == expected
        and List.all([2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14], |index| game_digits(game_part(parts, index)))
        and List.all([8, 9, 15, 16, 17], |index| game_bool_part(game_part(parts, index)))
        and (expected == 20 or (game_digits(game_part(parts, 20)) and List.len(Str.to_utf8(game_part(parts, 20))) <= 2))
        and (expected != 25 or (game_digits(game_part(parts, 21)) and game_digits(game_part(parts, 22)) and game_digits(game_part(parts, 23)) and game_bool_part(game_part(parts, 24))))
}

game_words_valid : List(Str) -> Bool
game_words_valid = |words| {
    if List.is_empty(words) {
        Bool.True
    } else if List.len(words) != 2 {
        Bool.False
    } else if Commands.arg(words, 0) == "paper" {
        paper_w(lower_ascii(Commands.arg(words, 1))) > 0
    } else if Commands.arg(words, 0) == "photo" {
        photo_w(lower_ascii(Commands.arg(words, 1))) > 0
    } else if Commands.arg(words, 0) == "ring" {
        us = Portions.amount(Commands.arg(words, 1), 1)
        us != Portions.invalid and us % 5 == 0 and us >= 30 and us <= 130
    } else {
        Bool.False
    }
}

## Most points earnable by the time a round is reached (round 1: none;
## round 7 means the finished total). Exact: perfect-play cumulative.
game_score_cap : U64, U64 -> U64
game_score_cap = |campaign, round| {
    if round <= 1 {
        0
    } else if round == 2 {
        100 * campaign
    } else if round == 3 {
        225 * campaign + 10
    } else if round == 4 {
        375 * campaign + 30
    } else if round == 5 {
        550 * campaign + 60
    } else if round == 6 {
        750 * campaign + 100
    } else {
        975 * campaign + 150
    }
}

## Bounds are checked before any subtraction that could underflow:
## wrongs/corrects use saturating sentinels when lives/round are out
## of range, and the phase checks then reject those states.
game_state_valid : Model, Bool -> Bool
game_state_valid = |model, legacy| {
    max_lives = game_max_lives(model.game_campaign)
    finished_cap = 975 * model.game_campaign + 150
    best_round = 225 * model.game_campaign + 50
    wrongs = if model.game_lives <= max_lives { max_lives - model.game_lives } else { 999 }
    answers_before = if model.game_round >= 1 { model.game_round - 1 } else { 0 }
    corrects_before = if wrongs <= answers_before { answers_before - wrongs } else { 0 }
    corrects_loose = if wrongs <= model.game_round { model.game_round - wrongs } else { 0 }
    corrects_total = if wrongs <= 6 { 6 - wrongs } else { 0 }
    phase_ok = if model.game_phase == 0 {
        !model.game_has_prev
            and !model.game_hint
            and !model.game_hint_bought
            and (if model.game_campaign == 0 {
                model.game_round == 0 and model.game_score == 0 and model.game_streak == 0 and model.game_lives == 0 and model.game_attempt == 0 and model.game_debt == 0 and model.game_losses == 0
            } else {
                model.game_round >= 1
                    and model.game_lives <= max_lives
                    and wrongs <= model.game_round
                    and model.game_streak <= model.game_round
                    and model.game_score <= (if model.game_round >= 6 { finished_cap } else { game_score_cap(model.game_campaign, model.game_round + 1) })
                    and model.game_score <= corrects_loose * best_round
            })
    } else if model.game_phase == 1 {
        model.game_campaign >= 1
            and model.game_round >= 1
            and model.game_lives >= 1
            and model.game_lives <= max_lives
            and model.game_streak < model.game_round
            and wrongs <= answers_before
            and model.game_streak <= corrects_before
            and model.game_score <= game_score_cap(model.game_campaign, model.game_round)
            and model.game_score <= corrects_before * best_round
            and (model.game_score == 0 or model.game_debt == 0)
    } else if model.game_phase == 2 {
        model.game_campaign >= 1
            and model.game_round == 6
            and model.game_lives >= 1
            and model.game_lives <= max_lives
            and model.game_has_prev
            and model.game_streak >= 1
            and model.game_streak <= 6
            and model.game_streak <= corrects_total
            and model.game_score <= finished_cap
            and model.game_score <= corrects_total * best_round
    } else if model.game_phase == 3 {
        model.game_campaign >= 1
            and model.game_round >= 1
            and model.game_lives <= max_lives
            and (model.game_lives == 0 or model.game_round == 6 or !model.game_has_prev)
            and wrongs <= model.game_round
            and model.game_streak <= 6
            and model.game_streak <= corrects_loose
            and model.game_score <= (if model.game_round >= 6 { finished_cap } else { game_score_cap(model.game_campaign, model.game_round + 1) })
            and model.game_score <= corrects_loose * best_round
    } else {
        Bool.False
    }
    prev_wrongs = if model.game_prev_lives <= max_lives { max_lives - model.game_prev_lives } else { 999 }
    prev_answers = if model.game_prev_round >= 1 { model.game_prev_round - 1 } else { 0 }
    prev_corrects = if prev_wrongs <= prev_answers { prev_answers - prev_wrongs } else { 0 }
    prev_ok = if model.game_has_prev {
        model.game_campaign >= 1
            and model.game_prev_phase == 1
            and model.game_prev_round >= 1
            and model.game_prev_round <= 6
            and (model.game_prev_round == model.game_round or model.game_prev_round + 1 == model.game_round)
            and model.game_prev_lives >= 1
            and model.game_prev_lives <= max_lives
            and model.game_prev_streak < model.game_prev_round
            and prev_wrongs <= prev_answers
            and model.game_prev_streak <= prev_corrects
            and model.game_prev_score <= game_score_cap(model.game_campaign, model.game_prev_round)
            and model.game_prev_score <= prev_corrects * best_round
    } else {
        model.game_prev_phase == 0
            and model.game_prev_round == 0
            and model.game_prev_score == 0
            and model.game_prev_streak == 0
            and model.game_prev_lives == 0
            and !model.game_prev_hint
            and model.game_prev_ok
            and model.game_prev_message == ""
    }
    hint_ok = if legacy {
        Bool.True
    } else {
        (!model.game_hint or (model.game_phase == 1 and model.game_hint_bought))
            and (!model.game_hint_bought or model.game_phase == 1)
    }
    message_ok = (!Str.contains(model.message, "Quiz won") or model.game_phase == 2)
        and (!Str.contains(model.message, "quiz lost") or model.game_phase == 3)
        and List.all(["S", "A", "B", "C", "D", "F"], |letter| !Str.contains(model.message, "grade ${letter}") or game_grade(model) == letter)
    game_words_valid(model.words)
        and model.game_campaign <= 9
        and model.game_round <= 6
        and model.game_seed <= 11
        and model.game_attempt <= 999
        and model.game_debt <= game_debt_cap(model.game_campaign)
        and model.game_losses <= 999
        and List.len(Str.to_utf8(model.message)) <= 512
        and List.len(Str.to_utf8(model.game_prev_message)) <= 512
        and phase_ok
        and prev_ok
        and hint_ok
        and message_ok
}

## Oracles: the filed fixtures — A4 is 210 x 297 mm (8.27 x 11.69 in)
## and US ring size 7 is 54.4 mm in circumference (EU 54, 17.3 mm
## inside diameter). Letter is exactly 8.50 x 11.00 in by definition.
expect lines(example(init(0))) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
expect lines(update(init(0), 1, "paper letter")) == ["letter: 215.9 x 279.4 mm", "8.50 x 11.00 in"]
expect lines(update(init(0), 1, "paper A3")) == ["A3: 297 x 420 mm", "11.69 x 16.54 in"]
expect lines(update(init(0), 1, "photo 4x6")) == ["Photo 4x6: 4.0 x 6.0 in", "101.6 x 152.4 mm"]
expect lines(update(init(0), 1, "photo 8x10")) == ["Photo 8x10: 8.0 x 10.0 in", "203.2 x 254 mm"]
expect lines(update(init(0), 1, "ring 7")) == ["US ring size 7.0", "Circumference: 54.4 mm", "Inside diameter: 17.3 mm", "EU size: 54"]
expect lines(update(init(0), 1, "ring 5")) == ["US ring size 5.0", "Circumference: 49.3 mm", "Inside diameter: 15.7 mm", "EU size: 49"]
expect !update(init(0), 1, "paper A7").ok
expect !update(init(0), 1, "photo 6x8").ok
expect !update(init(0), 1, "ring 7.3").ok
expect !update(init(0), 1, "ring 20").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "ring 7"))) == update(init(0), 1, "ring 7")
expect Str.contains(records(update(init(0), 1, "paper A4")), "8.27 x 11.69 in")
expect Str.contains(view(example(init(0))), "Paper, Photo & Ring Size Reference")

## Quiz oracles (seed 0). Winning and losing both play to completion,
## including a button-only path using just the declared Buttons row.
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "2"), 1, "answer 2"), 1, "3"), 1, "answer 4"), 1, "3")
    won.game_phase == 2 and won.game_score == 1125 and Str.contains(won.message, "Quiz won!") and Str.contains(won.message, "grade S")
}
expect {
    lost = update(update(update(update(init(0), 1, "play"), 1, "answer 2"), 1, "answer 1"), 1, "answer 1")
    lost.game_phase == 3 and lost.game_lives == 0 and Str.contains(lost.message, "quiz lost")
}
expect {
    lost = update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "1"), 1, "1")
    retry = update(lost, 1, "next")
    lost.game_phase == 3 and retry.game_phase == 1 and retry.game_campaign == 1 and retry.game_lives == 3
}
expect {
    missed = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "1")
    missed.game_phase == 3 and missed.game_lives == 2 and Str.contains(missed.message, "Final round missed")
}
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    hinted.ok and hinted.game_hint and hinted.game_score == 0 and hinted.game_debt == 30 and Str.contains(hinted.message, "on debt") and Str.contains(view(hinted), "[undo]") and !Str.contains(view(hinted), "[hint]")
}
expect {
    scored = update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "hint")
    scored.game_score == 70 and Str.contains(Str.join_with(lines(scored), "\n"), "Hint:")
}
expect {
    refused = update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "undo")
    !refused.ok and refused.game_round == 2 and refused.game_score == 100 and Str.contains(refused.message, "Answers are final")
}
expect {
    hinted = update(update(update(init(0), 1, "play"), 1, "1"), 1, "hint")
    hidden = update(hinted, 1, "undo")
    rebought = update(hidden, 1, "hint")
    hidden.game_hint == Bool.False and hidden.game_score == 70 and rebought.game_hint and rebought.game_score == 70 and Str.contains(rebought.message, "no second charge")
}
expect {
    mid = update(init(0), 1, "play")
    refused = update(mid, 1, "next")
    !refused.ok and refused.game_campaign == 1 and refused.game_phase == 1
}
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "3")
    harder = update(won, 1, "next")
    harder.game_campaign == 2 and harder.game_phase == 1 and harder.game_round == 1
}
expect {
    quit = update(update(init(0), 1, "play"), 1, "quit")
    back = update(update(quit, 1, "quit"), 1, "paper A4")
    quit.game_phase == 3 and quit.game_losses == 1 and quit.game_debt == 100 and Str.contains(quit.message, "forfeit recorded as a loss") and lines(back) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"] and back.game_debt == 100
}
expect {
    mid = update(update(update(init(0), 1, "paper A4"), 1, "play"), 1, "answer 1")
    restore(snapshot(mid)) == mid
}
expect restore("paper A4").game_phase == 0 and lines(restore("paper A4")) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
expect Str.contains(view(init(0)), "Buttons: [play] [paper A4] [photo 4x6] [ring 7] [help]")
expect Str.contains(view(update(init(0), 1, "play")), "Buttons: [1] [2] [3] [4] [hint] [quit]")
expect Str.contains(view(update(init(0), 1, "play")), "GOAL: answer round 6 correctly")
expect {
    bare = update(update(init(0), 1, "play"), 1, "1")
    bare.game_round == 2 and bare.game_score == 100 and bare.game_streak == 1
}
expect {
    danger = update(update(update(init(0), 1, "play"), 1, "answer 2"), 1, "answer 1")
    danger.game_lives == 1 and Str.contains(danger.message, "DANGER") and Str.contains(view(danger), "DANGER: only one life left!") and Str.contains(view(danger), "SCORE:") and Str.contains(view(danger), "GRADE:")
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "1")
    m3 = update(m2, 1, "2")
    m4 = update(m3, 1, "2")
    m5 = update(m4, 1, "3")
    m6 = update(m5, 1, "4")
    m7 = update(m6, 1, "3")
    m8 = update(m7, 1, "next")
    m9 = update(m8, 1, "3")
    m10 = update(m9, 1, "3")
    m11 = update(m10, 1, "2")
    m12 = update(m11, 1, "1")
    m13 = update(m12, 1, "2")
    m14 = update(m13, 1, "2")
    m14.game_phase == 2 and m14.game_campaign == 2 and m14.game_score == 2100
}
expect {
    m1 = update(init(1), 1, "play")
    m2 = update(m1, 1, "3")
    m3 = update(m2, 1, "3")
    m4 = update(m3, 1, "4")
    m5 = update(m4, 1, "1")
    m6 = update(m5, 1, "4")
    m7 = update(m6, 1, "2")
    m7.game_phase == 2 and m7.game_seed == 1 and restore(snapshot(m7)) == m7
}
expect lines(update(init(0), 1, "Paper a4")) == ["a4: 210 x 297 mm", "8.27 x 11.69 in"]
expect lines(update(init(0), 1, "PAPER Letter")) == ["Letter: 215.9 x 279.4 mm", "8.50 x 11.00 in"]
expect lines(update(init(0), 1, "Photo 4X6")) == ["Photo 4X6: 4.0 x 6.0 in", "101.6 x 152.4 mm"]
expect update(init(0), 1, "PLAY").game_phase == 1
expect {
    locked = update(update(init(0), 1, "play"), 1, "paper A4")
    example_locked = update(update(init(0), 1, "play"), 1, "example")
    !locked.ok and List.is_empty(locked.words) and Str.contains(locked.message, "Reference locked") and !example_locked.ok and List.is_empty(example_locked.words)
}
expect {
    shown = update(update(init(0), 1, "paper A4"), 1, "play")
    !Str.contains(Str.join_with(lines(shown), "\n"), "A4: 210 x 297 mm")
}
expect {
    idle_digit = update(init(0), 1, "2")
    unknown = update(init(0), 1, "banana")
    empty = update(init(0), 1, "")
    !idle_digit.ok and Str.contains(idle_digit.message, "No quiz running") and !unknown.ok and Str.contains(unknown.message, "is not a command") and !empty.ok and Str.contains(empty.message, "Enter a command")
}
expect {
    kept = update(update(init(0), 1, "paper A4"), 1, "reset")
    restarted = update(update(update(update(init(0), 1, "paper A4"), 1, "play"), 1, "1"), 1, "reset")
    kept.words == ["paper", "A4"] and restarted.words == ["paper", "A4"] and restarted.game_phase == 1 and restarted.game_round == 1 and restarted.game_score == 0 and restarted.game_attempt == 1 and restarted.game_debt == 100 and restarted.game_losses == 1
}
expect {
    seeded = update(init(5), 1, "paper A4")
    restore(snapshot(seeded)) == seeded
}
expect {
    legacy = restore("quiz2||1|2|100|1|3|1|0|1|1|1|0|0|3|0|1|1|Correct! +100 points. A4 is 210 x 297 mm.|Size Quiz campaign 1")
    legacy.game_phase == 1 and legacy.game_round == 2 and legacy.game_score == 100 and legacy.game_seed == 0
}
expect restore("quiz2|paper A4|1|99|999999|0|99|1|0|0|0|0|0|0|0|0|1|1|hi|") == init(0)
expect restore("quiz3||1|1|500|0|3|1|0|0|0|0|0|0|0|0|1|1|hi||0") == init(0)
expect restore("quiz3|bogus X|1|2|100|1|3|1|0|0|0|0|0|0|0|0|1|1|hi||0") == init(0)
expect restore("quiz3||1|2|10x|1|3|1|0|0|0|0|0|0|0|0|1|1|hi||0") == init(0)
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "3")
    resumed = update(update(update(won, 1, "next"), 1, "quit"), 1, "play")
    Str.contains(view(won), "Buttons: [next] [play] [quit] [help]") and resumed.game_campaign == 2 and resumed.game_phase == 1
}

## Second-pass oracles: debt, attempt rotation, forfeits, grades S-F,
## dead-button gating, junk zero-change, and snapshot forgery.
expect {
    lost = update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "1"), 1, "1")
    retry = update(lost, 1, "next")
    scored = update(retry, 1, "3")
    lost.game_debt == 0 and retry.game_attempt == 1 and retry.game_campaign == 1 and scored.game_round == 2 and scored.game_score == 100
}
expect {
    quit = update(update(update(init(0), 1, "play"), 1, "1"), 1, "quit")
    retry = update(quit, 1, "play")
    paid = update(retry, 1, "3")
    quit.game_phase == 3 and retry.game_attempt == 1 and retry.game_debt == 100 and paid.game_score == 0 and paid.game_debt == 0 and restore(snapshot(retry)) == retry
}
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    hidden = update(hinted, 1, "undo")
    reshown = update(hidden, 1, "hint")
    answered = update(reshown, 1, "1")
    hidden.game_debt == 30 and reshown.game_debt == 30 and answered.game_score == 70 and answered.game_debt == 0
}
expect {
    capped = restore("quiz4||1|1|0|0|3|1|0|0|0|0|0|0|0|0|1|1|Size Quiz campaign 1 attempt 2||0|1|300|1|0")
    refused = update(capped, 1, "hint")
    capped.game_debt == 300 and !Str.contains(view(capped), "[hint]") and !refused.ok and refused.game_debt == 300 and refused.game_score == 0 and Str.contains(refused.message, "ERROR:")
}
expect {
    a_grade = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "3")
    b_grade = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "1")
    c_grade = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "2"), 1, "1"), 1, "1"), 1, "1")
    d_grade = update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "1"), 1, "1"), 1, "1")
    f_grade = update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "1"), 1, "1")
    a_grade.game_phase == 2 and game_grade(a_grade) == "A" and game_grade(b_grade) == "B" and game_grade(c_grade) == "C" and game_grade(d_grade) == "D" and game_grade(f_grade) == "F"
}
expect {
    mid = update(update(init(0), 1, "play"), 1, "1")
    junk = update(mid, 1, "banana")
    junk2 = update(mid, 1, "answer 9")
    junk3 = update(mid, 1, "paper A4")
    !junk.ok and Str.contains(junk.message, "ERROR:") and junk.game_round == mid.game_round and junk.game_score == mid.game_score and junk.game_lives == mid.game_lives and junk.game_debt == mid.game_debt and !junk2.ok and junk2.game_round == mid.game_round and !junk3.ok and junk3.game_round == mid.game_round
}
expect update(init(0), 1, "pLaY").game_phase == 1 and lines(update(init(0), 1, "PaPeR lEtTeR")) == ["lEtTeR: 215.9 x 279.4 mm", "8.50 x 11.00 in"]
expect {
    mid = update(update(init(0), 1, "play"), 1, "1")
    snapshot(mid) == "quiz3||1|2|100|1|3|1|0|1|1|1|0|0|3|0|1|1|Correct! +100 points. A4 is 210 x 297 mm.|Size Quiz campaign 1 attempt 1: 6 rounds, answer 1-4. GOAL: answer round 6 correctly with a life to spare. Later rounds pay more; wrong answers cost one of your 3 lives.|0"
}
expect restore("quiz3||1|02|100|1|3|1|0|0|0|0|0|0|0|0|1|1|hi||0") == init(0)
expect restore("quiz3||1|6|1000|5|3|1|0|1|1|5|610|4|3|0|1|1|hi|prev|0") == init(0)
expect restore("quiz3||1|6|850|5|1|1|0|0|0|0|0|0|0|0|1|1|hi||0") == init(0)
expect restore("quiz3||1|2|100|1|3|1|0|0|1|1|50|0|3|0|1|1|hi|junk|0") == init(0)
expect restore("quiz3||1|2|100|1|3|1|0|0|0|0|0|0|0|0|1|1|Quiz won! grade S.||0") == init(0)
expect {
    legacy_hint = restore("quiz3||1|2|70|1|3|1|1|1|1|2|100|1|3|0|1|1|Hint (-30 points): half of A4.|Correct! +100 points.|0")
    legacy_hint.game_phase == 1 and legacy_hint.game_hint and legacy_hint.game_hint_bought and legacy_hint.game_score == 70
}
expect {
    top = restore("quiz4||2|6|8925|6|2|9|0|1|1|6|6850|5|2|0|1|1|Quiz won! Score 8925, grade S.|Final round.|0|0|0|0|0")
    top.game_phase == 2 and game_grade(top) == "S" and update(top, 1, "next").game_attempt == 1
}
expect {
    idle = view(init(0))
    Str.contains(idle, "GOAL:") and Str.contains(idle, "SCORE: 0") and Str.contains(idle, "GRADE:")
}
