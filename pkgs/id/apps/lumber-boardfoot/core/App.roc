import kit.Campaign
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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "plusplus", action: "++", label: "++" },
    { id: "minusminus", action: "--", label: "--" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, lower_ascii(raw), 160, "Board sizes are nominal inches and feet, so a 2x6 is 2 by 6. Deck sizes are metres, and board width and gap are whole millimetres. ${help}", { reset: reset_model, example, apply: dispatch_submit })

## Commands are case-insensitive: canonicalize before dispatch so the
## text box, terminal and buttons all drive the same lowercase tape.
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? text

reset_model : U64 -> Model
reset_model = |seed| { ..init(seed), message: "Reset - calculator and campaign cleared. ${help}" }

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
help = "Goal: clear 8 escalating lumber jobs with exact answers (awards grow each job; a flawless run scores 1980). Buttons: [Play] [Answer] [+] [-] [++] [--] [Hint] [Undo] [Next] [Quit] [Reset]. Play starts; answer <n> commits (or +/-/++/-- set a pick, then answer); hint costs 15 off the award and stays spent; undo only takes back a pick change. Or use the calculator: board thickness and width in inches, length in feet, optionally count and price per board foot, like board 2 6 8 10 4.50. For a deck, length and width in metres, then board width and gap in millimetres, like deck 4 3 140 5"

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
example = |model| if model.game_status == 1 {
    Commands.fail(model, "Example is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")
} else {
    apply(Campaign.cleared(model), ["board", "2", "6", "8"])
}

done : Model, List(Str), List(Str), Str -> Model
done = |model, words, result, message| {
    note = if model.game_status == 2 or model.game_status == 3 {
        " Campaign cleared (final score was ${model.game_score.to_str()}); type play to start again."
    } else {
        ""
    }
    { ..Campaign.cleared(model), lines: result, command: Str.join_with(words, " "), ok: Bool.True, message: "${message}${note}" }
}

## A whole number of at most six digits, or `Portions.invalid`.
whole : Str -> U64
whole = |text| Portions.amount(text, 0)

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "" {
        Commands.fail(model, "Type a command: play, board 2 6 8, deck 4 3 140 5, or help.")
    } else if is_single(verb) and List.len(words) != 1 {
        Commands.fail(model, "'${verb}' takes no extra words - type it on its own.")
    } else match verb {
        "play" => handle_next(model, words)
        "start" => handle_next(model, words)
        "begin" => handle_next(model, words)
        "next" => handle_next(model, words)
        "again" => handle_next(model, words)
        "answer" => handle_answer(model, words)
        "guess" => handle_answer(model, words)
        "submit" => handle_answer(model, words)
        "enter" => handle_answer(model, words)
        "go" => handle_answer(model, words)
        "hint" => handle_hint(model, words)
        "clue" => handle_hint(model, words)
        "+" => adjust_pick(model, 1, Bool.True)
        "++" => adjust_pick(model, 10, Bool.True)
        "up" => adjust_pick(model, 1, Bool.True)
        "right" => adjust_pick(model, 1, Bool.True)
        "more" => adjust_pick(model, 1, Bool.True)
        "w" => adjust_pick(model, 1, Bool.True)
        "d" => adjust_pick(model, 1, Bool.True)
        "-" => adjust_pick(model, 1, Bool.False)
        "--" => adjust_pick(model, 10, Bool.False)
        "down" => adjust_pick(model, 1, Bool.False)
        "left" => adjust_pick(model, 1, Bool.False)
        "less" => adjust_pick(model, 1, Bool.False)
        "s" => adjust_pick(model, 1, Bool.False)
        "a" => adjust_pick(model, 1, Bool.False)
        "score" => { ..model, ok: Bool.True, message: Campaign.score_text(model) }
        "quit" => quit_game(model)
        "stop" => quit_game(model)
        "undo" => handle_undo(model)
        _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(verb, 0) >= 1 and Portions.amount(verb, 0) <= 999 {
            handle_answer(model, ["answer", verb])
        } else {
            apply(model, words)
        }
    }
}

## Verbs that stand alone; extra words are refused, never silently acted on.
is_single : Str -> Bool
is_single = |verb| verb == "play" or verb == "start" or verb == "begin" or verb == "next" or verb == "again" or verb == "hint" or verb == "clue" or verb == "+" or verb == "++" or verb == "-" or verb == "--" or verb == "up" or verb == "down" or verb == "right" or verb == "left" or verb == "more" or verb == "less" or verb == "w" or verb == "s" or verb == "d" or verb == "a" or verb == "score" or verb == "quit" or verb == "stop" or verb == "undo"

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "board" => if model.game_status == 1 { Commands.fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.") } else { board(model, words) }
    "deck" => if model.game_status == 1 { Commands.fail(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.") } else { deck(model, words) }
    _ => Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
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
restore_base = |text| if Str.starts_with(lower_ascii(text), "board ") or Str.starts_with(lower_ascii(text), "deck ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award (and stay spent across a lost life), undo only takes
## back a pick change - answers, hints and finished campaigns stand.
## Status: 0 idle, 1 playing,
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

## Undo is pick-only: the undo slot must differ solely in the pick, so
## it can never refund a hint or a miss, or resurrect a win/loss.
handle_undo : Model -> Model
handle_undo = |m| {
    pick_only = m.has_prev and m.game_status == 1 and m.prev_status == 1
        and m.prev_level == m.game_level and m.prev_score == m.game_score
        and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries
        and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak
        and m.prev_pick != m.game_pick
    if pick_only {
        back = Campaign.undone(m)
        { ..back, ok: Bool.True, message: "Pick back to ${back.game_pick.to_str()} ${job_unit(back.game_level)}. ${Campaign.score_text(back)}" }
    } else if m.game_status == 2 or m.game_status == 3 {
        { ..m, ok: Bool.False, message: "That campaign is finished - undo cannot resurrect it. Type next to play again or reset to clear." }
    } else if m.has_prev {
        { ..m, ok: Bool.False, message: "Undo only takes back a pick change (+ / - / ++ / --); answers and hints stand." }
    } else {
        { ..m, ok: Bool.False, message: "Nothing to undo." }
    }
}

grade : U64 -> Str
grade = |score| if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1100 { "B" } else if score >= 700 { "C" } else { "D" }

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    { ..started,
        ok: Bool.True,
        message: "Job 1/8: answer exactly - no shortage, no overshoot. Jobs and awards grow from here. + / - / ++ / -- set your pick, answer commits it (or answer <n>).",
    }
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
} else if m.game_status == 2 or m.game_status == 3 {
    cleared = Campaign.cleared(m)
    { ..cleared,
        ok: Bool.True,
        message: "Cleared the finished campaign (final score ${m.game_score.to_str()}, grade ${grade(m.game_score)}). Type play to start again, or use the calculator.",
    }
} else {
    cleared = Campaign.cleared(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, U64, Bool -> Model
adjust_pick = |model, step, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - / ++ / -- set your pick." }
    } else {
        pick = if up {
            if model.game_pick + step > 999 { 999 } else { model.game_pick + step }
        } else if model.game_pick > step {
            model.game_pick - step
        } else {
            1
        }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it, undo to take the pick back.",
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
        { ..model, ok: Bool.False, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job - answer, or quit." }
    } else {
        hints = model.game_hints + 1
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award and stays spent, even if a life is lost.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer exactly." }
    } else if model.game_level < 1 or model.game_level > 8 or model.game_tries < 1 or model.game_tries > 3 or model.game_lives < 1 or model.game_lives > 3 {
        { ..model, ok: Bool.False, message: "That campaign state is not playable - type next to restart it or reset to clear." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(Campaign.save_prev(model), pick)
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points - grade ${grade(score)}! Type next to play again or reset to clear.",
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
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8 - hints already bought stay spent.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points - grade ${grade(score)}. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "Buttons: [Play] [Answer] [+] [-] [++] [--] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Goal: clear 8/8 exact answers - jobs and awards grow each round.",
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer exactly!",
        ]
        hinted = if m.game_hints > 0 {
            List.append(head, "Hint ${m.game_hints.to_str()}/3: ${job_hint(m.game_level, m.game_hints)}")
        } else {
            head
        }
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(hinted, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(hinted, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(hinted, "DANGER: last life - three misses end the campaign.")
        } else {
            hinted
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} - grade ${grade(m.game_score)}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} - grade ${grade(m.game_score)}.",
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

## Beyond the kit ranges, only states this campaign can actually reach:
## a playing job has lives/tries left, a win is at job 8, a loss has
## neither, scores cap at the flawless 1980, and a saved undo slot was
## taken mid-job. Tampered lines fall back to init instead of trusting
## e.g. tries 0, which would underflow the award arithmetic.
game_valid : List(Str) -> Bool
game_valid = |words| {
    n = |i| Portions.amount(Commands.arg(words, i), 0)
    status_ok = if n(8) == 1 {
        n(3) >= 1 and n(4) >= 1 and n(7) < n(1)
    } else if n(8) == 2 {
        n(1) == 8 and n(3) >= 1 and n(4) >= 1 and n(7) >= 1
    } else {
        n(3) == 0 and n(4) == 0 and n(7) == 0
    }
    prev_ok = if n(17) == 1 {
        n(9) >= 1 and n(11) >= 1 and n(12) >= 1 and n(16) == 1 and n(10) <= 1980 and n(15) < n(9)
    } else {
        Bool.True
    }
    Campaign.valid_words(words, 999) and n(2) <= 1980 and status_ok and prev_ok
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, message: Campaign.score_text(read) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(lower_ascii(text), restore_base, game_valid, with_game, init(0))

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
expect snapshot(example(init(0))) == "board 2 6 8"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "deck 4 3 140 5"))) == update(init(0), 1, "deck 4 3 140 5")
expect restore("") == init(0) and restore("plank 1") == init(0) and snapshot(init(0)) == ""
expect view(restore("board 2 6 8 10 4.50")) == view(update(init(0), 1, "board 2 6 8 10 4.50"))
expect Str.contains(view(example(init(0))), "Lumber Board-Foot") and Str.contains(records(example(init(0))), "8 board feet per board")

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 first-try, no hints); misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 8"), 1, "answer 16"), 1, "answer 80"), 1, "answer 360"), 1, "answer 21"), 1, "answer 150"), 1, "answer 720"), 1, "answer 180")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Buttons: [Play] [Answer] [+] [-] [++] [--] [Hint] [Undo] [Next] [Quit] [Reset]")
        and Str.contains(view(won), "grade S")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and update(won, 1, "board 2 6 8").game_status == 0
        and lines(update(won, 1, "board 2 6 8")) == ["8 board feet per board"]
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2 and !m4.ok
        and Str.contains(view(m1), "[Answer]")
        and Str.contains(view(m1), "Job 1: one 2x6 board")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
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
        and snapshot(restore(snapshot(picked))) == snapshot(picked)
}

## Second pass: case-insensitive tape, enter keeps its number, extra
## words and unknown/empty commands are refused with a notice, example
## cannot clear or answer a running job, ++/-- step the pick by ten.
expect {
    m1 = update(init(0), 1, "PLAY")
    m1.game_status == 1
        and update(m1, 1, "Answer 8").game_level == 2
        and lines(update(init(0), 1, "BOARD 2 6 8")) == ["8 board feet per board"]
        and update(m1, 1, "enter 8").game_level == 2
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "score please").ok
        and !update(m1, 1, "xyzzy").ok and !update(init(0), 1, "").ok
        and !update(m1, 1, "example").ok and update(m1, 1, "example").game_status == 1
        and update(m1, 1, "++").game_pick == 11
        and update(update(m1, 1, "++"), 1, "--").game_pick == 1
        and Str.contains(view(m1), "Goal: clear 8/8")
        and Str.contains(view(init(0)), "Buttons: [Play]")
}
## Undo is pick-only: a miss, a hint and a finished campaign all stand;
## hints stay spent when a life is lost; tampered saves are rejected
## while a legacy-shaped save still restores.
expect {
    m1 = update(init(0), 1, "play")
    picked = update(m1, 1, "++")
    missed = update(m1, 1, "answer 1")
    hinted = update(m1, 1, "hint")
    drained = update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    over = update(update(update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    over2 = update(update(update(over, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    update(picked, 1, "undo").game_pick == 1
        and !update(missed, 1, "undo").ok and update(missed, 1, "undo").game_tries == 2
        and !update(hinted, 1, "undo").ok and update(hinted, 1, "undo").game_hints == 1
        and drained.game_lives == 2 and drained.game_hints == 1
        and over2.game_status == 3 and !update(over2, 1, "undo").ok
        and update(over2, 1, "undo").game_status == 3
        and Str.contains(view(over2), "grade D")
        and restore("game 1 99999 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 0 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("board 2 6 8 game 2 125 3 3 1 0 1 1 1 0 3 3 8 0 0 1 1").game_level == 2
        and restore("BOARD 2 6 8") == update(init(0), 1, "board 2 6 8")
}
