import kit.Commands
import kit.Panel
import shared.Portions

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
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Board sizes are nominal inches and feet, so a 2x6 is 2 by 6. Deck sizes are metres, and board width and gap are whole millimetres. ${help}", { reset: init, example, apply: dispatch_submit })

## `lines` holds the last result and `command` the input that made it.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Lumber Board-Foot"
app_id = "lumber-boardfoot"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter board thickness and width in inches, length in feet, and optionally a count and price per board foot, like board 2 6 8 10 4.50. For a deck, enter its length and width in metres, then board width and gap in millimetres, like deck 4 3 140 5"

init : U64 -> Model
init = |_seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| apply(clear_game(model), ["board", "2", "6", "8"])

done : Model, List(Str), List(Str), Str -> Model
done = |model, words, result, message| { ..clear_game(model), lines: result, command: Str.join_with(words, " "), ok: Bool.True, message }

## A whole number of at most six digits, or `Portions.invalid`.
whole : Str -> U64
whole = |text| Portions.amount(text, 0)

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, ["answer"])
    "go" => handle_answer(model, ["answer"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True)
    "up" => adjust_pick(model, Bool.True)
    "right" => adjust_pick(model, Bool.True)
    "more" => adjust_pick(model, Bool.True)
    "w" => adjust_pick(model, Bool.True)
    "d" => adjust_pick(model, Bool.True)
    "-" => adjust_pick(model, Bool.False)
    "down" => adjust_pick(model, Bool.False)
    "left" => adjust_pick(model, Bool.False)
    "less" => adjust_pick(model, Bool.False)
    "s" => adjust_pick(model, Bool.False)
    "a" => adjust_pick(model, Bool.False)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { Commands.fail(model, "Nothing to undo.") }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    Commands.fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")
} else match Commands.arg(words, 0) {
    "board" => board(model, words)
    "deck" => deck(model, words)
    _ => Commands.fail(model, help)
}

board : Model, List(Str) -> Model
board = |model, words| {
    count = List.len(words)
    thick = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    long = Portions.amount(Commands.arg(words, 3), 2)
    pieces = if count >= 5 { whole(Commands.arg(words, 4)) } else { 1 }
    price = if count == 6 { Portions.amount(Commands.arg(words, 5), 2) } else { 0 }
    if count < 4 or count > 6 {
        Commands.fail(model, help)
    } else if !within(thick, 1, 2400) {
        Commands.fail(model, "Use a thickness from 0.01 to 24 inches.")
    } else if !within(wide, 1, 4800) {
        Commands.fail(model, "Use a width from 0.01 to 48 inches.")
    } else if !within(long, 1, 10000) {
        Commands.fail(model, "Use a length from 0.01 to 100 feet.")
    } else if !within(pieces, 1, 10000) {
        Commands.fail(model, "Use a whole count of boards from 1 to 10000.")
    } else if count == 6 and !within(price, 1, 100000) {
        Commands.fail(model, "Use a price from 0.01 to 1000 per board foot.")
    } else {
        product = thick * wide * long
        each = rounded(product, 120000)
        total = rounded(product * pieces, 120000)
        first = "${scaled(each, 2)} ${plural(each, "board foot", "board feet")} per board"
        totals = if count >= 5 { ["${pieces.to_str()} ${plural(pieces * 100, "board", "boards")}: ${scaled(total, 2)} ${plural(total, "board foot", "board feet")}"] } else { [] }
        costs = if count == 6 { ["At ${money(price)} per board foot: ${money(rounded(total * price, 100))}"] } else { [] }
        done(model, words, List.concat(List.concat([first], totals), costs), "Board feet are thickness times width in inches times length in feet, over 12. Use nominal sizes, as yards price them.")
    }
}

deck : Model, List(Str) -> Model
deck = |model, words| {
    long = Portions.amount(Commands.arg(words, 1), 2)
    wide = Portions.amount(Commands.arg(words, 2), 2)
    face = whole(Commands.arg(words, 3))
    gap = whole(Commands.arg(words, 4))
    if List.len(words) != 5 {
        Commands.fail(model, help)
    } else if !within(long, 1, 99999) or !within(wide, 1, 99999) {
        Commands.fail(model, "Use a deck length and width from 0.01 to 999.99 metres.")
    } else if !within(face, 1, 1000) {
        Commands.fail(model, "Use a board width from 1 to 1000 millimetres.")
    } else if !within(gap, 0, 100) {
        Commands.fail(model, "Use a gap from 0 to 100 millimetres.")
    } else {
        span = wide * 10
        boards = (span + face + gap - 1) / (face + gap)
        covered = boards * face + (boards - 1) * gap
        last = if covered == span {
            "The boards fit the width exactly"
        } else if covered > span {
            "They cover ${scaled(covered, 3)} m, so trim ${(covered - span).to_str()} mm off the last board"
        } else {
            "They cover ${scaled(covered, 3)} m, leaving a ${(span - covered).to_str()} mm gap at the edge"
        }
        done(
            model,
            words,
            [
                "${boards.to_str()} ${plural(boards * 100, "board", "boards")} across ${scaled(wide, 2)} m, each ${scaled(long, 2)} m long",
                "${scaled(boards * long * 10, 3)} m of decking in total",
                last,
            ],
            "Boards run along the deck's length. Allow extra for waste and joins.",
        )
    }
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Picks a word for a quantity in hundredths.
plural : U64, Str, Str -> Str
plural = |hundredths, one, many| if hundredths == 100 { one } else { many }

money : U64 -> Str
money = |cents| {
    pennies = cents % 100
    padding = if pennies < 10 { "0" } else { "" }
    "$${commas((cents / 100).to_str())}.${padding}${pennies.to_str()}"
}

## Groups the digits of a whole number in threes.
commas : Str -> Str
commas = |number| {
    bytes = Str.to_utf8(number)
    size = List.len(bytes)
    grouped = List.fold_with_index(bytes, [], |acc, b, i| if i > 0 and (size - i) % 3 == 0 { List.concat(acc, [44, b]) } else { List.append(acc, b) })
    Str.from_utf8(grouped) ?? number
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = power(places)
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else {
        "${(n / unit).to_str()}.${digits(fraction, places)}"
    }
}

power : U64 -> U64
power = |places| match places {
    1 => 10
    2 => 100
    _ => 1000
}

## The fraction's digits, padded with leading zeros to `places`, trailing zeros dropped.
digits : U64, U64 -> Str
digits = |fraction, places| if fraction % 10 == 0 { digits(fraction / 10, places - 1) } else { pad(fraction.to_str(), places) }

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

lines : Model -> List(Str)
lines = |model| model.lines

snapshot_base : Model -> Str
snapshot_base = |model| model.command

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "board ") or Str.starts_with(text, "deck ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Button row + Panel actions drive the same commands as
## the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: one 2x6 board, 8 feet long. How many board feet?" } else if level == 2 { "Job 2: one 2x8 board, 12 feet long. How many board feet?" } else if level == 3 { "Job 3: 10 boards, each 2x6 and 8 feet long. Total board feet?" } else if level == 4 { "Job 4: 10 boards 2x6, 8 feet, at $4.50 per board foot. Cost in dollars?" } else if level == 5 { "Job 5: deck 4 m long, 3 m wide, 140 mm boards, 5 mm gaps. How many boards?" } else if level == 6 { "Job 6: deck 5 m long, 4.35 m wide, 140 mm boards, 5 mm gaps. Total metres of decking?" } else if level == 7 { "Job 7: 12 boards 4x6, 10 feet, at $3 per board foot. Cost in dollars?" } else if level == 8 { "Job 8: deck 6 m long, 5.9 m wide, 190 mm boards, 10 mm gaps. Total metres of decking?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 8 } else if level == 2 { 16 } else if level == 3 { 80 } else if level == 4 { 360 } else if level == 5 { 21 } else if level == 6 { 150 } else if level == 7 { 720 } else if level == 8 { 180 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "board feet" } else if level == 2 { "board feet" } else if level == 3 { "board feet" } else if level == 4 { "dollars" } else if level == 5 { "boards" } else if level == 6 { "metres" } else if level == 7 { "dollars" } else if level == 8 { "metres" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Board feet = thickness x width x length / 12." } else if level == 2 { "Same formula: thickness x width x length / 12." } else if level == 3 { "Work out one board first, then multiply by the count." } else if level == 4 { "Total board feet first, then multiply by the price." } else if level == 5 { "Each board plus its gap takes 140 + 5 mm across the 3 m width." } else if level == 6 { "Boards across first: width 4.35 m, pitch 140 + 5 mm." } else if level == 7 { "One board: 4 x 6 x 10 / 12 board feet." } else if level == 8 { "Pitch is 190 + 10 mm across a 5.9 m width; then total length." } else { "" }
} else if which == 2 {
    if level == 1 { "That is 2 x 6 x 8 / 12." } else if level == 2 { "That is 2 x 8 x 12 / 12." } else if level == 3 { "One board is 8 board feet; there are 10." } else if level == 4 { "The order is 80 board feet at $4.50 each." } else if level == 5 { "3000 mm / 145 mm is a bit over 20 - part boards still count." } else if level == 6 { "4350 / 145 = 30 boards, each 5 m long." } else if level == 7 { "That is 20 each, 240 board feet for 12, at $3 each." } else if level == 8 { "5900 / 200 = 29.5, so round up the board count; each is 6 m." } else { "" }
} else {
    if level == 1 { "96 / 12 - no rounding needed." } else if level == 2 { "192 / 12." } else if level == 3 { "Multiply 8 by 10." } else if level == 4 { "80 x 4.5 dollars." } else if level == 5 { "Round 3000 / 145 up to the next whole board." } else if level == 6 { "Multiply the board count by 5 m." } else if level == 7 { "Multiply 240 by 3 dollars." } else if level == 8 { "Board count rounded up, times 6 m." } else { "" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer exactly." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new number.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer exactly!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 lumber jobs - exact board feet, dollars, boards and metres.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str) -> Bool
game_valid = |words| {
    level = Portions.amount(Commands.arg(words, 1), 0)
    score = Portions.amount(Commands.arg(words, 2), 0)
    lives = Portions.amount(Commands.arg(words, 3), 0)
    tries = Portions.amount(Commands.arg(words, 4), 0)
    pick = Portions.amount(Commands.arg(words, 5), 0)
    hints = Portions.amount(Commands.arg(words, 6), 0)
    streak = Portions.amount(Commands.arg(words, 7), 0)
    status = Portions.amount(Commands.arg(words, 8), 0)
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    restored = { ..m,
        game_level: Portions.amount(Commands.arg(words, 1), 0),
        game_score: Portions.amount(Commands.arg(words, 2), 0),
        game_lives: Portions.amount(Commands.arg(words, 3), 0),
        game_tries: Portions.amount(Commands.arg(words, 4), 0),
        game_pick: Portions.amount(Commands.arg(words, 5), 0),
        game_hints: Portions.amount(Commands.arg(words, 6), 0),
        game_streak: Portions.amount(Commands.arg(words, 7), 0),
        game_status: Portions.amount(Commands.arg(words, 8), 0),
        prev_level: Portions.amount(Commands.arg(words, 9), 0),
        prev_score: Portions.amount(Commands.arg(words, 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, 15), 0),
        prev_status: Portions.amount(Commands.arg(words, 16), 0),
        has_prev: Portions.amount(Commands.arg(words, 17), 0) == 1,
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
}

split_game : Str -> { base : Str, game_words : List(Str) }
split_game = |text| {
    nl_parts = Str.split_on(text, "\ngame ")
    sp_parts = Str.split_on(text, " game ")
    if List.len(nl_parts) == 2 {
        { base: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }
    } else if Str.starts_with(text, "game ") {
        { base: "", game_words: Str.split_on(text, " ") }
    } else if List.len(sp_parts) == 2 {
        { base: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }
    } else {
        { base: text, game_words: [] }
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else if Str.contains(base, "\n") {
        "${base}\n${game_text(model)}"
    } else {
        "${base} ${game_text(model)}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}

## Hand-checked oracles: 2 x 6 x 8 / 12 = 8 board feet; ten of them at $4.50
## cost $360. A 3 m wide deck of 140 mm boards with 5 mm gaps takes
## ceil(3000 / 145) = 21 boards, covering 21 x 140 + 20 x 5 = 3040 mm.
expect lines(example(init(0))) == ["8 board feet per board"]
expect lines(update(init(0), 1, "board 2 6 8 10 4.50")) == ["8 board feet per board", "10 boards: 80 board feet", "At $4.50 per board foot: $360.00"]
expect lines(update(init(0), 1, "board 1 12 1")) == ["1 board foot per board"]
expect lines(update(init(0), 1, "board 1 12 1 1")) == ["1 board foot per board", "1 board: 1 board foot"]
expect lines(update(init(0), 1, "board 1.25 5.5 10")) == ["5.73 board feet per board"]
expect lines(update(init(0), 1, "board 1.25 5.5 10 3")) == ["5.73 board feet per board", "3 boards: 17.19 board feet"]
expect lines(update(init(0), 1, "board 24 48 100 10000 1000")) == ["9600 board feet per board", "10000 boards: 96000000 board feet", "At $1,000.00 per board foot: $96,000,000,000.00"]
expect lines(update(init(0), 1, "board 0.01 0.01 0.01")) == ["0 board feet per board"]
expect lines(update(init(0), 1, "deck 4 3 140 5")) == ["21 boards across 3 m, each 4 m long", "84 m of decking in total", "They cover 3.04 m, so trim 40 mm off the last board"]
expect lines(update(init(0), 1, "deck 2.5 1.45 140 5")) == ["10 boards across 1.45 m, each 2.5 m long", "25 m of decking in total", "They cover 1.445 m, leaving a 5 mm gap at the edge"]
expect lines(update(init(0), 1, "deck 2 0.7 140 0")) == ["5 boards across 0.7 m, each 2 m long", "10 m of decking in total", "The boards fit the width exactly"]
expect lines(update(init(0), 1, "deck 1 0.01 1000 100")) == ["1 board across 0.01 m, each 1 m long", "1 m of decking in total", "They cover 1 m, so trim 990 mm off the last board"]
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "board 0 6 8").ok
expect !update(init(0), 1, "board 2 48.01 8").ok
expect !update(init(0), 1, "board 2 6 100.01").ok
expect !update(init(0), 1, "board 2 6 8 0").ok
expect !update(init(0), 1, "board 2 6 8 1.5").ok
expect !update(init(0), 1, "board 2 6 8 1 0").ok
expect !update(init(0), 1, "board 2 6").ok
expect !update(init(0), 1, "board 2 6 8 1 1 1").ok
expect !update(init(0), 1, "deck 4 3 140").ok
expect !update(init(0), 1, "deck 4 3 0 5").ok
expect !update(init(0), 1, "deck 4 3 140 101").ok
expect !update(init(0), 1, "deck 4 3 14.5 5").ok
expect !update(init(0), 1, "deck 4 3,5 140 5").ok
expect !update(init(0), 1, "plank 2 6 8").ok
expect lines(update(example(init(0)), 1, "board 2 6 -8")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
expect commas("1") == "1" and commas("1000") == "1,000" and commas("123456789") == "123,456,789"
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "board 2 6 8"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "deck 4 3 140 5"))) == update(init(0), 1, "deck 4 3 140 5")
expect restore_body("") == init(0) and restore_body("plank 1") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body("board 2 6 8 10 4.50")) == view(update(init(0), 1, "board 2 6 8 10 4.50"))
expect Str.contains(view(example(init(0))), "Lumber Board-Foot") and Str.contains(records(example(init(0))), "8 board feet per board")

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 first-try, no hints); misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 16"), 1, "answer 80"), 1, "answer 360"), 1, "answer 21"), 1, "answer 150"), 1, "answer 720"), 1, "answer 180")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
        and update(won, 1, "board 2 6 8").game_status == 0
        and lines(update(won, 1, "board 2 6 8")) == ["8 board feet per board"]
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and Str.contains(view(m1), "[Answer]")
        and Str.contains(view(m1), "Job 1: one 2x6 board")
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and update(m1, 1, "quit").game_status == 0
        and !update(m1, 1, "board 2 6 8").ok
        and update(m1, 1, "board 2 6 8").game_status == 1
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    over = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and Str.contains(view(m3), "DANGER: last try")
        and over.game_status == 3 and over.game_lives == 0
        and Str.contains(view(over), "GAME OVER")
}
expect {
    m1 = update(init(0), 1, "play")
    picked = update(update(update(m1, 1, "+"), 1, "+"), 1, "-")
    picked.game_pick == 2
        and update(m1, 1, "8").game_level == 2
        and update(update(m1, 1, "+"), 1, "answer").game_tries == 2
        and snapshot_body(restore_body(snapshot_body(picked))) == snapshot_body(picked)
}
