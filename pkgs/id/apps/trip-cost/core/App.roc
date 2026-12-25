import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceView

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
    { id: "plus1000", action: "++", label: "++" },
    { id: "plus", action: "+", label: "+" },
    { id: "plus5", action: "+5", label: "+5" },
    { id: "minus5", action: "-5", label: "-5" },
    { id: "minus", action: "-", label: "-" },
    { id: "minus1000", action: "--", label: "--" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, canon_input(raw), 160, "Include return miles for a round trip and use the fuel price per gallon. ${help} ${ws_help}", { reset: init, example, apply: run_words })

## Lowercase the command word and strip its brackets: [Play], Play and
## PLAY are one command, and an unknown word stays whole (never split
## into per-letter keys). Later words (preset names) keep their case.
canon_word : Str -> Str
canon_word = |word| Str.from_utf8_lossy(List.fold(Str.to_utf8(word), [], |acc, byte|
    if byte == 91 or byte == 93 {
        acc
    } else if byte >= 65 and byte <= 90 {
        List.append(acc, byte + 32)
    } else {
        List.append(acc, byte)
    }
))

canon_input : Str -> Str
canon_input = |raw| {
    tokens = List.fold(Str.split_on(raw, " "), [], |acc, token| if token == "" { acc } else { List.append(acc, token) })
    match List.first(tokens) {
        Ok(first) => Str.join_with(List.concat([canon_word(first)], List.drop_first(tokens, 1)), " ")
        Err(_) => ""
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => match handle_workspace(Campaign.cleared(model), words) {
        Handled(next) => next
        NotWorkspace => apply(Campaign.cleared(model), words)
    }
}
## Game commands first; calculator/workspace paused mid-job, and using
## them after a win/loss clears the campaign (lane UA).
dispatch_game : Model, List(Str) -> [Handled(Model), NotGame]
dispatch_game = |model, words| match Commands.arg(words, 0) {
    "play" => Handled(handle_next(model, words))
    "start" => Handled(handle_next(model, words))
    "begin" => Handled(handle_next(model, words))
    "next" => Handled(handle_next(model, words))
    "again" => Handled(handle_next(model, words))
    "answer" => Handled(handle_answer(model, words))
    "guess" => Handled(handle_answer(model, words))
    "submit" => Handled(handle_answer(model, words))
    "enter" => Handled(handle_commit(model, words))
    "go" => Handled(handle_commit(model, words))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "++" => Handled(adjust_pick(model, words, 1000, Bool.True))
    "+" => Handled(adjust_pick(model, words, 100, Bool.True))
    "+5" => Handled(adjust_pick(model, words, 5, Bool.True))
    "up" => Handled(adjust_pick(model, words, 100, Bool.True))
    "right" => Handled(adjust_pick(model, words, 100, Bool.True))
    "more" => Handled(adjust_pick(model, words, 100, Bool.True))
    "w" => Handled(adjust_pick(model, words, 100, Bool.True))
    "d" => Handled(adjust_pick(model, words, 100, Bool.True))
    "--" => Handled(adjust_pick(model, words, 1000, Bool.False))
    "-" => Handled(adjust_pick(model, words, 100, Bool.False))
    "-5" => Handled(adjust_pick(model, words, 5, Bool.False))
    "down" => Handled(adjust_pick(model, words, 100, Bool.False))
    "left" => Handled(adjust_pick(model, words, 100, Bool.False))
    "less" => Handled(adjust_pick(model, words, 100, Bool.False))
    "s" => Handled(adjust_pick(model, words, 100, Bool.False))
    "a" => Handled(adjust_pick(model, words, 100, Bool.False))
    "score" => if List.len(words) == 1 {
        Handled({ ..model, ok: Bool.True, message: score_text(model) })
    } else {
        Handled({ ..model, ok: Bool.False, message: "Type score on its own." })
    }
    "quit" => Handled(quit_game(model, words))
    "stop" => Handled(quit_game(model, words))
    "undo" => if model.game_status == 1 {
        if model.has_prev and model.prev_level == model.game_level and List.len(words) == 1 {
            Handled(game_undo(model))
        } else {
            Handled({ ..model, ok: Bool.False, message: "Nothing to undo on this job; undo only restores the pick." })
        }
    } else if model.game_status == 2 or model.game_status == 3 {
        Handled({ ..model, ok: Bool.False, message: "That campaign is finished and cannot be undone. Type next to play again or reset to clear." })
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Commands.arg(words, 0) == "0" {
        Handled({ ..model, ok: Bool.False, message: "Answer 1 to 99999 cents. That try was not used." })
    } else if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "Unknown command - the calculator is paused during job ${model.game_level.to_str()}/8. Answer, hint, undo, or quit first." })
    } else if (model.game_status == 2 or model.game_status == 3) and !calc_starter(Commands.arg(words, 0)) {
        Handled({ ..model, ok: Bool.False, message: "Unknown command - that campaign is finished. Type next to play again, reset to clear, or trip ... for the calculator." })
    } else {
        NotGame
    }
}


ViewMode : [Calc, Lines(List(Str))]

Model : {
    miles : U64,
    mpg : U64,
    mills : U64,
    people : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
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

title = "Trip Cost"
app_id = "trip-cost"
history_cap = 32
help = "Play the 8-job challenge with play (answer <n>, ++/+/+5 and --/-/-5 set the pick, hint, undo restores the pick, next, quit), or use the calculator. Enter total miles, miles per gallon, fuel price and travelers. Try trip 300 30 3.5 2"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    miles: 0,
    mpg: 0,
    mills: 0,
    people: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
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

reset_fields : Model -> Model
reset_fields = |model| { ..model, miles: 0, mpg: 0, mills: 0, people: 0 }

example : Model -> Model
example = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "The calculator (and its example) is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
} else {
    apply(Campaign.cleared(model), ["trip", "300", "30", "3.5", "2"])
}

## Commands that legitimately leave a finished campaign for the
## calculator/workspace; anything else is unknown and changes nothing.
calc_starter : Str -> Bool
calc_starter = |word| word == "trip" or word == "preset" or word == "presets" or word == "history" or word == "pin" or word == "compare" or word == "redo" or word == "export"

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    miles = Portions.amount(Commands.arg(words, 1), 2)
    mpg = Portions.amount(Commands.arg(words, 2), 2)
    mills = Portions.amount(Commands.arg(words, 3), 3)
    people = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "trip" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "Enter the total trip distance from 0.01 to 99999.99 miles." }
    } else if mpg == 0 or mpg > 999999 {
        { ..model, ok: Bool.False, message: "Enter fuel economy from 0.01 to 9999.99 miles per gallon." }
    } else if mills > 999999 {
        { ..model, ok: Bool.False, message: "Enter a gallon price from 0 to 999.999 with up to three decimals." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole number of travelers from 1 to 100." }
    } else {
        { ..model, miles, mpg, mills, people, ok: Bool.True, message: "Estimate for fuel only. Include return miles for a round trip." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

## Pad the fraction to exactly the width of the divisor minus one digit.
fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${fixed(cents, 100)}" } else { "${count.to_str()} people pay $${fixed(cents, 100)}" }
}

fuel : U64 -> Str
fuel = |thousandths| {
    if thousandths == 0 {
        "under 0.001 gallons"
    } else if thousandths == 1000 {
        "1.000 gallon"
    } else {
        "${fixed(thousandths, 1000)} gallons"
    }
}

## Distance and efficiency are both in hundredths. Cancel those scales,
## then convert mills to cents using the unrounded ratio. The largest
## numerator is below 10^13. Round once and distribute every extra cent.
calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.people == 0 or !model.ok {
        []
    } else {
        gallons = (model.miles * 1000 + model.mpg / 2) / model.mpg
        total = (model.miles * model.mills + model.mpg * 5) / (model.mpg * 10)
        base = total / model.people
        extra = total % model.people
        header = ["Fuel cost: $${fixed(total, 100)}", "Fuel needed: ${fuel(gallons)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => calc_lines(model)
        }
    }
}

## Recompute the estimate from canonical inputs, never from displayed gallons.
snapshot_base : Model -> Str
snapshot_base = |m| if m.people == 0 { "" } else {
    "trip ${fixed(m.miles, 100)} ${fixed(m.mpg, 100)} ${fixed(m.mills, 1000)} ${m.people.to_str()}"
}

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "trip ") { update(init(0), 1, text) } else { init(0) }


## --- Challenge campaign (lane UA, tranche CX) --------------------------
## Eight escalating exact-answer jobs over the calculator's own maths:
## too low falls short, too high overshoots. Three tries per job, three
## lives per campaign, staged hints shave the award, undo takes back one
## move, next restarts after a win/loss, quit returns to the calculator.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator/workspace is
## paused mid-job so a stale result can never answer a job; using it
## after a win/loss clears the campaign. The declared button row and
## Panel actions drive the same commands as the text box / terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: 240 miles at 30 mpg, fuel $3.60/gal. Cost in cents?" } else if level == 2 { "Job 2: 120 miles at 40 mpg, fuel $4.00/gal. Cost in cents?" } else if level == 3 { "Job 3: 450 miles at 25 mpg, fuel $3.20/gal. Cost in cents?" } else if level == 4 { "Job 4: 1000 miles at 50 mpg, fuel $4.50/gal. Cost in cents?" } else if level == 5 { "Job 5: 260 miles at 20 mpg, fuel $3.75/gal. Cost in cents?" } else if level == 6 { "Job 6: 75 miles at 15 mpg, fuel $4.20/gal. Cost in cents?" } else if level == 7 { "Job 7: 600 miles at 35 mpg, fuel $3.85/gal. Cost in cents?" } else if level == 8 { "Job 8: 900 miles at 45 mpg, fuel $4.99/gal. Cost in cents?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 2880 } else if level == 2 { 1200 } else if level == 3 { 5760 } else if level == 4 { 9000 } else if level == 5 { 4875 } else if level == 6 { 2100 } else if level == 7 { 6600 } else if level == 8 { 9980 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "cents" } else if level == 2 { "cents" } else if level == 3 { "cents" } else if level == 4 { "cents" } else if level == 5 { "cents" } else if level == 6 { "cents" } else if level == 7 { "cents" } else if level == 8 { "cents" } else { "" }


job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Gallons = miles / mpg." } else if level == 2 { "Gallons = miles / mpg." } else if level == 3 { "Gallons = miles / mpg." } else if level == 4 { "Gallons = miles / mpg." } else if level == 5 { "Gallons = miles / mpg." } else if level == 6 { "Gallons = miles / mpg." } else if level == 7 { "Gallons = miles / mpg." } else if level == 8 { "Gallons = miles / mpg." } else { "" }
} else if which == 2 {
    if level == 1 { "That is 8 gallons." } else if level == 2 { "That is 3 gallons." } else if level == 3 { "That is 18 gallons." } else if level == 4 { "That is 20 gallons." } else if level == 5 { "That is 13 gallons." } else if level == 6 { "That is 5 gallons." } else if level == 7 { "That is about 17.143 gallons." } else if level == 8 { "That is 20 gallons." } else { "" }
} else {
    if level == 1 { "8 x 360 cents." } else if level == 2 { "3 x 400 cents." } else if level == 3 { "18 x 320 cents." } else if level == 4 { "20 x 450 cents." } else if level == 5 { "13 x 375 cents." } else if level == 6 { "5 x 420 cents." } else if level == 7 { "600/35 x 385 cents is exact." } else if level == 8 { "20 x 499 cents." } else { "" }
}

grade_for : U64 -> Str
grade_for = |score| if score >= 1700 { "S" } else if score >= 1400 { "A" } else if score >= 1000 { "B" } else { "C" }

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}). Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

## Undo restores only the pick. Tries, hints, score and lives stand,
## so a hint or a miss can never be refunded and a finished campaign
## can never be resurrected (dispatch also blocks undo after win/loss).
game_undo : Model -> Model
game_undo = |m| { ..m,
    game_pick: m.prev_pick,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Pick restored to ${m.prev_pick.to_str()} cents. Tries, hints, score and lives stand - answers cannot be taken back.",
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    { ..started,
        ok: Bool.True,
        message: "Job 1/8: answer exactly - no shortage, no overshoot. ++/+/+5 and --/-/-5 set your pick, answer commits it (or answer <n>).",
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

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    { ..m, ok: Bool.False, message: "Type quit on its own to leave the game." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = Campaign.cleared(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), U64, Bool -> Model
adjust_pick = |model, words, amount, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type ++, +, +5, -5, - or -- on its own to set the pick." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then ++/+/+5 and --/-/-5 set your pick." }
    } else {
        ## Snap to a multiple of the step: from the starting pick of 1,
        ## + lands on 100 and +5 on 5, so every exact answer (all are
        ## multiples of 5) is reachable with the buttons alone.
        snapped = if up {
            (model.game_pick / amount + 1) * amount
        } else {
            (model.game_pick - 1) / amount * amount
        }
        pick = if snapped == 0 { 1 } else { snapped }
        if pick == model.game_pick or pick > 99999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_commit : Model, List(Str) -> Model
handle_commit = |model, words| if List.len(words) == 1 {
    handle_answer(model, ["answer"])
} else {
    { ..model, ok: Bool.False, message: "Type go on its own to commit the pick, or answer <n>." }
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
        base = Campaign.save_prev(model)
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
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer. That try was not used." }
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score)})! Type next to play again or reset to clear.",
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
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with ++/+/+5 or answer a new count.",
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

button_row = "[Play] [Answer] [++] [+] [+5] [-5] [-] [--] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "GOAL: the exact fuel cost in cents - too low falls short, too high overshoots.",
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        with_tries = if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else {
            head
        }
        with_lives = if m.game_lives == 1 {
            List.append(with_tries, "DANGER: last life - three misses end the campaign.")
        } else {
            with_tries
        }
        if m.game_level == 8 {
            List.append(with_lives, "FINAL JOB: clear it to win the campaign.")
        } else {
            with_lives
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score)}).",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 road jobs - exact fuel cost in cents, split fair and square.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## Calculator rows untouched while idle (records stay exact); game rows
## plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

game_valid : List(Str) -> Bool
game_valid = |words| Campaign.valid_words(words, 99999)

## Best possible score after clearing that many jobs (first-try,
## no hints, full streak): a restored campaign above the cap, or with
## impossible lives/tries/streak for its status, was forged.
max_score : U64 -> U64
max_score = |cleared| if cleared == 1 { 125 } else if cleared == 2 { 285 } else if cleared == 3 { 480 } else if cleared == 4 { 710 } else if cleared == 5 { 975 } else if cleared == 6 { 1275 } else if cleared == 7 { 1610 } else if cleared >= 8 { 1980 } else { 0 }

reachable : Model -> Bool
reachable = |m| m.game_pick >= 1 and m.game_pick <= 99999 and m.game_hints <= 3 and (
    if m.game_status == 1 {
        m.game_level >= 1 and m.game_level <= 8 and m.game_lives >= 1 and m.game_lives <= 3
            and m.game_tries >= 1 and m.game_tries <= 3 and m.game_streak <= m.game_level - 1
            and m.game_score <= max_score(m.game_level - 1)
    } else if m.game_status == 2 {
        m.game_level == 8 and m.game_lives >= 1 and m.game_lives <= 3
            and m.game_tries >= 1 and m.game_tries <= 3 and m.game_streak <= 8
            and m.game_score >= 1 and m.game_score <= max_score(8)
    } else if m.game_status == 3 {
        m.game_level >= 1 and m.game_level <= 8 and m.game_lives == 0 and m.game_tries == 0
            and m.game_streak == 0 and m.game_score <= max_score(m.game_level - 1)
    } else {
        Bool.False
    }
)

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    if reachable(read) {
        { ..read, ok: Bool.True, message: score_text(read) }
    } else {
        { ..Campaign.cleared(read), ok: Bool.True, message: "That saved campaign was not a reachable state, so it was discarded. Type play to start the 8-job challenge." }
    }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))


## Oracles: exact fuel quantities, half cents, unrounded ratios and remainder conservation.
expect lines(example(init(0))) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
expect lines(update(init(0), 1, "trip 1 3 3.015 3")) == ["Fuel cost: $1.01", "Fuel needed: 0.333 gallons", "2 people pay $0.34", "1 person pays $0.33"]
expect lines(update(init(0), 1, "trip 1 2 0.01 2")) == ["Fuel cost: $0.01", "Fuel needed: 0.500 gallons", "1 person pays $0.01", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 9999.99 0 1")) == ["Fuel cost: $0.00", "Fuel needed: under 0.001 gallons", "1 person pays $0.00"]
expect lines(update(init(0), 1, "trip 0.01 0.01 0 100")) == ["Fuel cost: $0.00", "Fuel needed: 1.000 gallon", "100 people pay $0.00"]
expect !update(init(0), 1, "trip 0 30 2 2").ok
expect !update(init(0), 1, "trip 300 0 2 2").ok
expect !update(init(0), 1, "trip 300 30 2.1111 2").ok
expect !update(init(0), 1, "trip 300 30 2 0").ok
expect !update(init(0), 1, "trip 100000 30 2 2").ok
expect !update(init(0), 1, "trip 1 10000 2 2").ok
expect !update(init(0), 1, "trip 1 30 1000 2").ok
expect !update(init(0), 1, "trip 1 30 2 101").ok
expect !update(init(0), 1, "trip 1 30 2 1.5").ok
expect snapshot(update(example(init(0)), 1, "trip 0")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "trip 0")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Trip Cost")
expect Str.contains(records(example(init(0))), "$17.50")

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "preset save weekend")
    m3 = update(m2, 1, "trip 120 40 4.0 1")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load weekend")
    deleted = update(loaded, 1, "preset del weekend")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load weekend")
    m2.ok
    and Commands.arg(lines(listed), 0) == "weekend: trip 300.00 30.00 3.500 2 (Fuel cost: $35.00)"
    and loaded.ok
    and lines(loaded) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "trip 120 40 4.0 1")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 trip 120.00 40.00 4.000 1")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 trip 300.00 30.00 3.500 2")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "trip 120 40 4.0 1")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: trip 300.00 30.00 3.500 2 -> Fuel cost: $35.00"
    and Commands.arg(lines(cmp), 1) == "Slot B: trip 120.00 40.00 4.000 1 -> Fuel cost: $12.00"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "trip 120 40 4.0 1")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "trip 300 30 3.5 2")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore("trip 300 30 3.5 2")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:trip-cost:preset:base")
    and lines(legacy) == ["Fuel cost: $35.00", "Fuel needed: 10.000 gallons", "2 people pay $17.50"]
    and snapshot(legacy) == "trip 300.00 30.00 3.500 2"
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 2880"), 1, "answer 1200"), 1, "answer 5760"), 1, "answer 9000"), 1, "answer 4875"), 1, "answer 2100"), 1, "answer 6600"), 1, "answer 9980")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 1 and m4.game_tries == 2 and m4.game_score == 0
        and Str.contains(view(m1), "[Answer]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
        and !update(m1, 1, "trip 300 30 3.5 2").ok
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}

## Undo restores only the pick: it cannot refund a try, a hint or a
## life, take back a cleared job, or resurrect a finished campaign.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 2880")
    m3 = update(m2, 1, "undo")
    m2.game_level == 2 and m2.game_score == 125
        and m3.game_level == 2 and m3.game_score == 125 and !m3.ok
}

## Losing is reachable: nine misses burn three tries on each of three
## lives. A finished campaign survives unknown words and undo, leaves
## for the calculator on a real trip command, and next restarts fresh.
expect {
    lost = List.fold(List.repeat("answer 1", 9), update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    stray = update(lost, 1, "banana")
    calc = update(lost, 1, "trip 300 30 3.5 2")
    again = update(lost, 1, "next")
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and stray.game_status == 3 and !stray.ok
        and update(lost, 1, "undo").game_status == 3
        and calc.game_status == 0 and calc.ok
        and again.game_status == 1 and again.game_level == 1 and again.game_lives == 3 and again.game_score == 0
}

## Button labels and capitalised commands are canonicalised whole;
## unknown words and stray arguments change nothing mid-job, and the
## calculator example cannot leak an answer while a job is running.
expect {
    m1 = update(init(0), 1, "Play")
    m2 = update(m1, 1, "[Hint]")
    m3 = update(m2, 1, "ANSWER 2880")
    m4 = update(m1, 1, "example")
    m5 = update(m1, 1, "banana")
    m6 = update(m1, 1, "quit now")
    m7 = update(m1, 1, "go 2880")
    m1.game_status == 1 and m2.game_hints == 1
        and m3.game_level == 2 and m3.game_score == 110
        and m4.game_status == 1 and !m4.ok
        and m5.game_status == 1 and !m5.ok and m5.game_tries == 3
        and m6.game_status == 1 and !m6.ok
        and m7.game_status == 1 and !m7.ok and m7.game_tries == 3
}

## The pick buttons snap to their step, so exact answers are reachable
## with buttons alone; three hints shave 45 points off the award.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "+5")
    m4 = update(m3, 1, "++")
    m5 = update(m4, 1, "-")
    m6 = update(m5, 1, "-5")
    hinted = List.fold(List.repeat("hint", 3), m1, |m, cmd| update(m, 1, cmd))
    answered = update(hinted, 1, "answer 2880")
    m2.game_pick == 100 and m3.game_pick == 105 and m4.game_pick == 1000
        and m5.game_pick == 900 and m6.game_pick == 895
        and Str.contains(view(m1), "[+5]")
        and answered.game_score == 80 and answered.game_level == 2
}

## A forged campaign (score above the reachable cap, or a win with no
## lives) is rejected; a genuinely won campaign is reachable.
expect {
    won = List.fold(["answer 2880", "answer 1200", "answer 5760", "answer 9000", "answer 4875", "answer 2100", "answer 6600", "answer 9980"], update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    reachable(won)
        and !reachable({ ..won, game_score: 99999 })
        and !reachable({ ..won, game_lives: 0 })
        and !reachable({ ..won, game_status: 1, game_level: 1 })
}
