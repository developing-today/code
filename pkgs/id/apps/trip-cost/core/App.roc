import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceView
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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    actions = if model.game_status == 1 {
        [
            { id: "answer", action: "answer", label: "answer" },
            { id: "plus1000", action: "++", label: "++" },
            { id: "plus", action: "+", label: "+" },
            { id: "plus5", action: "+5", label: "+5" },
            { id: "minus5", action: "-5", label: "-5" },
            { id: "minus", action: "-", label: "-" },
            { id: "minus1000", action: "--", label: "--" },
            { id: "hint", action: "hint", label: "hint" },
            { id: "undo", action: "undo", label: "undo" },
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "help", action: "help", label: "help" },
        ]
    } else if model.game_status == 2 or model.game_status == 3 {
        [
            { id: "next", action: "next", label: "next" },
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "reset", action: "reset", label: "reset" },
            { id: "help", action: "help", label: "help" },
        ]
    } else {
        [
            { id: "play", action: "play", label: "play" },
            { id: "example", action: "example", label: "example" },
            { id: "reset", action: "reset", label: "reset" },
            { id: "help", action: "help", label: "help" },
        ]
    }
    Panel.with_actions(panel(model), "Buttons", actions)
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    canon = canon_input(raw)
    words = Str.split_on(canon, " ")
    if Commands.arg(words, 0) == "reset" {
        handle_reset(model, words)
    } else {
        Commands.dispatch(model, canon, 160, "Include return miles for a round trip and use the fuel price per gallon. ${help} ${ws_help}", { reset: init, example, apply: run_words })
    }
}

## Reset clears the calculator/workspace like init, but hint debt, the
## attempt salt and the tier stand: resetting mid-job forfeits that
## attempt (salt re-rolls, tier eases) instead of erasing the debt or
## replaying identical questions for free.
handle_reset : Model, List(Str) -> Model
handle_reset = |model, words| if List.len(words) != 1 {
    { ..model, ok: Bool.False, message: "ERROR: type reset on its own. Nothing changed." }
} else {
    salt = if model.game_status == 1 { model.game_salt + 1 } else { model.game_salt }
    next_tier = if model.game_status == 1 { ease_tier(model.game_tier) } else { model.game_next_tier }
    fresh = init(0)
    { ..fresh,
        game_debt: model.game_debt,
        game_salt: salt,
        game_tier: next_tier,
        game_next_tier: next_tier,
        message: if model.game_status == 1 {
            "Forfeited job ${model.game_level.to_str()}/8 (grade F) and reset. Hint debt ${model.game_debt.to_str()} stands; the next attempt re-rolls its trips. Type play or use the calculator."
        } else if model.game_debt == 0 and salt == 0 and next_tier == 0 {
            help
        } else {
            "Reset. Hint debt ${model.game_debt.to_str()} and tier ${next_tier.to_str()} stand. Type play or use the calculator."
        },
    }
}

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
        Handled({ ..model, ok: Bool.False, message: "ERROR: type score on its own. Nothing changed." })
    }
    "quit" => Handled(quit_game(model, words))
    "stop" => Handled(quit_game(model, words))
    "undo" => if model.game_status == 1 {
        if model.has_prev and model.prev_level == model.game_level and List.len(words) == 1 {
            Handled(game_undo(model))
        } else {
            Handled({ ..model, ok: Bool.False, message: "ERROR: nothing to undo on this job; undo only restores the pick. Nothing changed." })
        }
    } else if model.game_status == 2 or model.game_status == 3 {
        Handled({ ..model, ok: Bool.False, message: "ERROR: that campaign is finished and cannot be undone. Type next to play again or reset to clear. Nothing changed." })
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Commands.arg(words, 0) == "0" {
        Handled({ ..model, ok: Bool.False, message: "ERROR: answer 1 to 99999 cents. That try was not used; nothing changed." })
    } else if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "ERROR: unknown command - the calculator is paused during job ${model.game_level.to_str()}/8. Answer, hint, undo, or quit first. Nothing changed." })
    } else if (model.game_status == 2 or model.game_status == 3) and !calc_starter(Commands.arg(words, 0)) {
        Handled({ ..model, ok: Bool.False, message: "ERROR: unknown command - that campaign is finished. Type next to play again, reset to clear, or trip ... for the calculator. Nothing changed." })
    } else if model.game_status == 0 and !calc_starter(Commands.arg(words, 0)) {
        Handled({ ..model, ok: Bool.False, message: "ERROR: unknown command. Type play, trip <miles> <mpg> <price> <people>, example, or help. Nothing changed." })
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
    game_debt : U64,
    game_salt : U64,
    game_tier : U64,
    game_next_tier : U64,
}

title = "Trip Cost"
app_id = "trip-cost"
history_cap = 32
help = "Play the 8-job challenge with play (answer <n>, ++/+/+5 and --/-/-5 set the pick, hint adds 15 hint debt, undo restores the pick, next, quit forfeits), or use the calculator. Enter total miles, miles per gallon, fuel price and travelers. Try trip 300 30 3.5 2"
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
    game_debt: 0,
    game_salt: 0,
    game_tier: 0,
    game_next_tier: 0,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, miles: 0, mpg: 0, mills: 0, people: 0 }

example : Model -> Model
example = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "ERROR: the calculator (and its example) is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first. Nothing changed." }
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
        { ..model, ok: Bool.False, message: "ERROR: use trip <miles> <mpg> <price> <people>. Nothing changed." }
    } else if miles == 0 or miles > 9999999 {
        { ..model, ok: Bool.False, message: "ERROR: enter the total trip distance from 0.01 to 99999.99 miles." }
    } else if mpg == 0 or mpg > 999999 {
        { ..model, ok: Bool.False, message: "ERROR: enter fuel economy from 0.01 to 9999.99 miles per gallon." }
    } else if mills > 999999 {
        { ..model, ok: Bool.False, message: "ERROR: enter a gallon price from 0 to 999.999 with up to three decimals." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "ERROR: enter a whole number of travelers from 1 to 100." }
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
        loaded = parse_calc(base, Str.split_on(strip_arcade(input), " "))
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
## lives per campaign, staged hints add capped hint debt paid out of
## awards (kept through quit/reset/restore), undo restores only the
## pick, next restarts after a win/loss, quit/reset mid-job forfeits
## (grade F). Wins raise the tier, losses/forfeits ease it, and the
## attempt salt re-rolls the trips so no attempt replays identical
## questions. Status: 0 idle, 1 playing, 2 won, 3 lost. The
## calculator/workspace is paused mid-job so it cannot leak an answer;
## using it after a win/loss clears the campaign. The state-aware
## Buttons row and Panel actions carry verbatim lowercase commands.

## Attempt salt + tier re-roll every trip: salt 0 / tier 0 is the
## original table; each later attempt (and each life lost) shifts the
## gallons, and a higher tier shifts them further, so quitting,
## resetting or burning a life never replays an identical question.
## Answers stay multiples of 5 cents, reachable with the pick buttons.
hint_price = 15
debt_cap = 360

ease_tier : U64 -> U64
ease_tier = |tier| if tier == 0 { 0 } else { tier - 1 }

raise_tier : U64 -> U64
raise_tier = |tier| if tier >= 3 { 3 } else { tier + 1 }

job_mpg : U64 -> U64
job_mpg = |level| if level == 1 { 30 } else if level == 2 { 40 } else if level == 3 { 25 } else if level == 4 { 50 } else if level == 5 { 20 } else if level == 6 { 15 } else if level == 7 { 35 } else { 45 }

base_gallons : U64 -> U64
base_gallons = |level| if level == 1 { 8 } else if level == 2 { 3 } else if level == 3 { 18 } else if level == 4 { 20 } else if level == 5 { 13 } else if level == 6 { 5 } else { 20 }

base_price : U64 -> U64
base_price = |level| if level == 1 { 360 } else if level == 2 { 400 } else if level == 3 { 320 } else if level == 4 { 450 } else if level == 5 { 375 } else if level == 6 { 420 } else if level == 7 { 385 } else { 499 }

job_gallons : U64, U64, U64 -> U64
job_gallons = |level, salt, tier| base_gallons(level) + salt % 9 + 2 * tier

job_miles : U64, U64, U64 -> U64
job_miles = |level, salt, tier| if level == 7 {
    600 + 35 * (salt % 9 + 2 * tier)
} else {
    job_gallons(level, salt, tier) * job_mpg(level)
}

job_price : U64, U64 -> U64
job_price = |level, salt| if level == 7 { 385 } else { base_price(level) + 5 * ((salt / 9) % 4) }

job_prompt : U64, U64, U64 -> Str
job_prompt = |level, salt, tier| "Job ${level.to_str()}: ${job_miles(level, salt, tier).to_str()} miles at ${job_mpg(level).to_str()} mpg, fuel $${fixed(job_price(level, salt), 100)}/gal. Cost in cents?"

job_answer : U64, U64, U64 -> U64
job_answer = |level, salt, tier| if level == 7 {
    job_miles(level, salt, tier) * 11
} else {
    job_gallons(level, salt, tier) * job_price(level, salt)
}

job_unit : U64 -> Str
job_unit = |_level| "cents"

job_hint : U64, U64, U64, U64 -> Str
job_hint = |level, which, salt, tier| if which == 1 {
    "Gallons = miles / mpg, then multiply by the price in cents."
} else if which == 2 {
    if level == 7 {
        "That is about ${fixed((job_miles(level, salt, tier) * 1000 + job_mpg(level) / 2) / job_mpg(level), 1000)} gallons."
    } else {
        "That is ${job_gallons(level, salt, tier).to_str()} gallons."
    }
} else {
    "${job_miles(level, salt, tier).to_str()}/${job_mpg(level).to_str()} x ${job_price(level, salt).to_str()} cents."
}

grade_for : U64, U64 -> Str
grade_for = |score, tier| if score >= 1700 + 80 * tier { "S" } else if score >= 1400 + 80 * tier { "A" } else if score >= 1000 + 80 * tier { "B" } else if score >= 600 + 80 * tier { "C" } else { "D" }

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "SCORE: ${m.game_score.to_str()}  GOAL: clear 8/8 at tier ${m.game_tier.to_str()} (S at ${(1700 + 80 * m.game_tier).to_str()})  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hint debt: ${m.game_debt.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! SCORE: ${m.game_score.to_str()}  GRADE: ${grade_for(m.game_score, m.game_tier)}  Hint debt: ${m.game_debt.to_str()}. Type next for tier ${m.game_next_tier.to_str()}."
} else if m.game_status == 3 {
    "GAME OVER. SCORE: ${m.game_score.to_str()}  GRADE: F  Hint debt: ${m.game_debt.to_str()}. Type next to retry at tier ${m.game_next_tier.to_str()}."
} else {
    "No game running. Type play to start the 8-job challenge. Hint debt: ${m.game_debt.to_str()}  Tier: ${m.game_next_tier.to_str()}."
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
        game_tier: m.game_next_tier,
        ok: Bool.True,
        message: "Job 1/8 at tier ${m.game_next_tier.to_str()}: answer exactly - no shortage, no overshoot. ++/+/+5 and --/-/-5 set your pick, answer commits it (or answer <n>). Hint debt ${m.game_debt.to_str()} is paid out of awards.",
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play or next on its own to start a campaign. Nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit (quit forfeits). Next restarts after a win or loss. Nothing changed." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    { ..m, ok: Bool.False, message: "ERROR: type quit on its own. Nothing changed." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "ERROR: no game running. Type play to start the 8-job challenge. Nothing changed." }
} else if m.game_status == 1 {
    { ..m,
        game_lives: 0,
        game_tries: 0,
        game_streak: 0,
        game_status: 3,
        game_salt: m.game_salt + 1,
        game_next_tier: ease_tier(m.game_tier),
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Forfeited job ${m.game_level.to_str()}/8. GAME OVER. SCORE: ${m.game_score.to_str()}  GRADE: F  Hint debt ${m.game_debt.to_str()} stands. Type next to retry at tier ${ease_tier(m.game_tier).to_str()} with re-rolled trips, reset to clear, or trip ... for the calculator.",
    }
} else {
    cleared = Campaign.cleared(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the finished campaign. Hint debt ${m.game_debt.to_str()} and tier ${m.game_next_tier.to_str()} stand. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), U64, Bool -> Model
adjust_pick = |model, words, amount, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type ++, +, +5, -5, - or -- on its own to set the pick. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play first, then ++/+/+5 and --/-/-5 set your pick. Nothing changed." }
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
            { ..model, ok: Bool.False, message: "ERROR: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999. Nothing changed." }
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
    { ..model, ok: Bool.False, message: "ERROR: type go on its own to commit the pick, or answer <n>. Nothing changed." }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type hint on its own. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play first; hints belong to a running job. Nothing changed." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.False, message: "ERROR: no hints left on this job (3/3 used). Nothing changed." }
    } else if model.game_debt + hint_price > debt_cap {
        { ..model, ok: Bool.False, message: "ERROR: hint debt is capped at ${debt_cap.to_str()}; pay it down with awards first. Nothing changed." }
    } else {
        hints = model.game_hints + 1
        debt = model.game_debt + hint_price
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            game_debt: debt,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints, model.game_salt, model.game_tier)} +${hint_price.to_str()} hint debt (now ${debt.to_str()}), paid out of awards and kept through quit, reset and restore.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play to start a job, then answer the exact count. Nothing changed." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "ERROR: answer 1 to 99999: answer <n>, or + / - then answer. Nothing changed." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "ERROR: answer 1 to 99999: answer <n>, or + / - then answer. That try was not used; nothing changed." }
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_salt, model.game_tier)
    if pick == exact {
        gross = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak + 10 * model.game_tier
        pay = if model.game_debt < gross { model.game_debt } else { gross }
        award = gross - pay
        debt = model.game_debt - pay
        score = model.game_score + award
        debt_note = if pay > 0 { " (${pay.to_str()} paid hint debt, ${debt.to_str()} left)" } else { "" }
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_debt: debt,
                game_streak: model.game_streak + 1,
                game_status: 2,
                game_salt: model.game_salt + 1,
                game_next_tier: raise_tier(model.game_tier),
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. YOU WIN! SCORE: ${score.to_str()}  GRADE: ${grade_for(score, model.game_tier)}  GOAL: tier ${raise_tier(model.game_tier).to_str()} next. Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_debt: debt,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. Job ${(level + 1).to_str()}/8 is harder.",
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
                game_salt: model.game_salt + 1,
                ok: Bool.True,
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. The answer is not revealed: job ${level.to_str()}/8 re-rolls with new numbers, and hint debt ${model.game_debt.to_str()} stands.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                game_salt: model.game_salt + 1,
                game_next_tier: ease_tier(model.game_tier),
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER. SCORE: ${score.to_str()}  GRADE: F  Hint debt ${model.game_debt.to_str()} stands. Type next to retry at tier ${ease_tier(model.game_tier).to_str()} or reset to clear.",
            }
        }
    }
}

button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    "Buttons: [answer] [++] [+] [+5] [-5] [-] [--] [hint] [undo] [score] [quit] [help]"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [next] [score] [quit] [reset] [help]"
} else {
    "Buttons: [play] [example] [reset] [help]"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        danger = if m.game_lives == 1 and m.game_tries == 1 {
            "DANGER: last life, last try - a miss ends the campaign (grade F); quit forfeits."
        } else if m.game_lives == 1 {
            "DANGER: last life - three misses end the campaign (grade F); quit forfeits."
        } else if m.game_tries == 1 {
            "DANGER: last try on this job - a miss costs a life and re-rolls the job; quit forfeits."
        } else {
            "DANGER: ${m.game_lives.to_str()} lives, ${m.game_tries.to_str()} tries - misses cost 10 points; quit forfeits (grade F)."
        }
        head = [
            "Job ${m.game_level.to_str()}/8  Tier: ${m.game_tier.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, m.game_salt, m.game_tier),
            "GOAL: the exact fuel cost in cents - too low falls short, too high overshoots. Clear 8/8 (S-grade at ${(1700 + 80 * m.game_tier).to_str()}).",
            "SCORE: ${m.game_score.to_str()}  Hint debt: ${m.game_debt.to_str()}  GRADE: F until 8/8 are cleared",
            danger,
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_level == 8 {
            List.append(head, "FINAL JOB: clear it to win the campaign and raise the tier.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs at tier ${m.game_tier.to_str()}.",
            "SCORE: ${m.game_score.to_str()}  GRADE: ${grade_for(m.game_score, m.game_tier)}  Hint debt: ${m.game_debt.to_str()}",
            "GOAL: tier ${m.game_next_tier.to_str()} next, with re-rolled trips. Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8 at tier ${m.game_tier.to_str()}.",
            "SCORE: ${m.game_score.to_str()}  GRADE: F  Hint debt: ${m.game_debt.to_str()}",
            "GOAL: retry eased to tier ${m.game_next_tier.to_str()} with re-rolled trips. Type next to retry, reset to clear, or trip ... for the calculator.",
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
    List.append(game_lines(m), button_row(m))
}

game_valid : List(Str) -> Bool
game_valid = |words| Campaign.valid_words(words, 99999)

## Best possible score after clearing that many jobs (first-try,
## no hints, full streak): a restored campaign above the cap, or with
## impossible lives/tries/streak for its status, was forged.
max_score : U64, U64 -> U64
max_score = |cleared, tier| (if cleared == 1 { 125 } else if cleared == 2 { 285 } else if cleared == 3 { 480 } else if cleared == 4 { 710 } else if cleared == 5 { 975 } else if cleared == 6 { 1275 } else if cleared == 7 { 1610 } else if cleared >= 8 { 1980 } else { 0 }) + 10 * tier * cleared

reachable : Model -> Bool
reachable = |m| m.game_pick >= 1 and m.game_pick <= 99999 and m.game_hints <= 3 and m.game_debt <= debt_cap and m.game_debt % hint_price == 0 and m.game_salt <= 999999 and m.game_tier <= 3 and m.game_next_tier <= 3 and (
    if m.game_status == 1 {
        m.game_level >= 1 and m.game_level <= 8 and m.game_lives >= 1 and m.game_lives <= 3
            and m.game_tries >= 1 and m.game_tries <= 3 and m.game_streak <= m.game_level - 1
            and m.game_score <= max_score(m.game_level - 1, m.game_tier)
    } else if m.game_status == 2 {
        m.game_level == 8 and m.game_lives >= 1 and m.game_lives <= 3
            and m.game_tries >= 1 and m.game_tries <= 3 and m.game_streak <= 8
            and m.game_score <= max_score(8, m.game_tier)
    } else if m.game_status == 3 {
        m.game_level >= 1 and m.game_level <= 8 and m.game_lives == 0 and m.game_tries == 0
            and m.game_streak == 0 and m.game_score <= max_score(m.game_level - 1, m.game_tier)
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

## Additive arcade record: hint debt, attempt salt and tiers ride as a
## trailing "arcade <debt> <salt> <tier> <next-tier>" record so they
## survive quit/reset/restore. A fresh model (all zero) snapshots
## byte-identically to the legacy form, and legacy snapshots without
## the record restore with zero debt/salt/tier.
arcade_record : Model -> Str
arcade_record = |m| if m.game_debt == 0 and m.game_salt == 0 and m.game_tier == 0 and m.game_next_tier == 0 {
    ""
} else {
    "arcade ${m.game_debt.to_str()} ${m.game_salt.to_str()} ${m.game_tier.to_str()} ${m.game_next_tier.to_str()}"
}

strip_arcade : Str -> Str
strip_arcade = |text| if Str.starts_with(text, "arcade ") {
    ""
} else {
    Commands.arg(Str.split_on(text, " arcade "), 0)
}

arcade_fields : Str -> { debt : U64, salt : U64, tier : U64, next_tier : U64 }
arcade_fields = |text| {
    words = Str.split_on(text, " ")
    count = List.len(words)
    if count < 5 {
        { debt: 0, salt: 0, tier: 0, next_tier: 0 }
    } else if Commands.arg(words, count - 5) == "arcade" {
        debt = Portions.amount(Commands.arg(words, count - 4), 0)
        salt = Portions.amount(Commands.arg(words, count - 3), 0)
        tier = Portions.amount(Commands.arg(words, count - 2), 0)
        next_tier = Portions.amount(Commands.arg(words, count - 1), 0)
        if debt <= debt_cap and debt % hint_price == 0 and salt <= 999999 and tier <= 3 and next_tier <= 3 {
            { debt, salt, tier, next_tier }
        } else {
            { debt: 0, salt: 0, tier: 0, next_tier: 0 }
        }
    } else {
        { debt: 0, salt: 0, tier: 0, next_tier: 0 }
    }
}

with_arcade : Model, { debt : U64, salt : U64, tier : U64, next_tier : U64 } -> Model
with_arcade = |m, fields| { ..m, game_debt: fields.debt, game_salt: fields.salt, game_tier: fields.tier, game_next_tier: fields.next_tier }

snapshot : Model -> Str
snapshot = |model| {
    base = Campaign.attach(snapshot_base(model), model)
    record = arcade_record(model)
    if base == "" {
        record
    } else if record == "" {
        base
    } else {
        "${base} ${record}"
    }
}

restore : Str -> Model
restore = |text| {
    fields = arcade_fields(text)
    Campaign.restore(strip_arcade(text), |base| with_arcade(restore_base(base), fields), game_valid, with_game, with_arcade(init(0), fields))
}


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
        and Str.contains(view(m1), "Buttons: [answer] [++] [+] [+5] [-5] [-] [--] [hint] [undo] [score] [quit] [help]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 3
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

## Capitalised/bracketed input is canonicalised whole (the button
## row itself is verbatim lowercase);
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
    m1.game_status == 1 and m2.game_hints == 1 and m2.game_debt == 15
        and m3.game_level == 2 and m3.game_score == 110
        and m4.game_status == 1 and !m4.ok
        and m5.game_status == 1 and !m5.ok and m5.game_tries == 3
        and m6.game_status == 1 and !m6.ok
        and m7.game_status == 1 and !m7.ok and m7.game_tries == 3
}

## The pick buttons snap to their step, so exact answers are reachable
## with buttons alone; three hints add 45 hint debt paid from the award.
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

## Buttons are verbatim lowercase commands, state-aware; junk is a loud
## ERROR with zero game-state change in every state.
expect {
    m1 = update(init(0), 1, "play")
    junk = update(m1, 1, "banana split")
    idle_junk = update(example(init(0)), 1, "banana")
    forfeited = update(m1, 1, "quit")
    finished_junk = update(forfeited, 1, "banana")
    Str.contains(view(m1), "Buttons: [answer] [++] [+] [+5] [-5] [-] [--] [hint] [undo] [score] [quit] [help]")
        and !Str.contains(view(m1), "[Play]")
        and Str.contains(view(forfeited), "Buttons: [next] [score] [quit] [reset] [help]")
        and !junk.ok and Str.starts_with(junk.message, "ERROR:")
        and snapshot(junk) == snapshot(m1) and junk.game_tries == 3 and junk.game_debt == 0
        and !idle_junk.ok and Str.starts_with(idle_junk.message, "ERROR:")
        and snapshot(idle_junk) == snapshot(example(init(0)))
        and !finished_junk.ok and Str.starts_with(finished_junk.message, "ERROR:")
        and finished_junk.game_status == 3 and snapshot(finished_junk) == snapshot(forfeited)
}

## Hint debt survives quit (forfeit, grade F) and is paid out of the
## next attempt's award; the re-rolled job 1 is 270 miles / 3240 cents.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "hint")
    quit = update(m1, 1, "quit")
    again = update(quit, 1, "next")
    answered = update(again, 1, "answer 3240")
    m1.game_debt == 15 and quit.game_status == 3 and quit.game_debt == 15
        and Str.contains(view(quit), "GRADE: F")
        and Str.contains(view(again), "270 miles")
        and answered.game_level == 2 and answered.game_score == 110 and answered.game_debt == 0
}

## Hint debt survives reset and snapshot restore; a fresh snapshot is
## byte-identical to the legacy form and a forged arcade record with
## out-of-bounds fields is discarded.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "hint")
    reset = update(m1, 1, "reset")
    restored = restore(snapshot(reset))
    answered = update(update(restored, 1, "play"), 1, "answer 3240")
    reset.game_status == 0 and reset.game_debt == 15 and reset.game_salt == 1
        and restored.game_debt == 15 and restored.game_salt == 1
        and answered.game_score == 110 and answered.game_debt == 0
        and snapshot(init(0)) == ""
        and snapshot(example(init(0))) == "trip 300.00 30.00 3.500 2"
        and restore("arcade 9999 1 9 9").game_debt == 0
        and restore("arcade 15 1 0 0").game_debt == 15
}

## Hints are capped per job with no free repeat; burning a life does
## not reveal the answer, re-rolls the job, and keeps the hint debt.
expect {
    m1 = update(init(0), 1, "play")
    hinted = List.fold(List.repeat("hint", 3), m1, |m, cmd| update(m, 1, cmd))
    extra = update(hinted, 1, "hint")
    burned = List.fold(List.repeat("answer 1", 3), update(m1, 1, "hint"), |m, cmd| update(m, 1, cmd))
    answered = update(burned, 1, "answer 3240")
    hinted.game_debt == 45 and !extra.ok and extra.game_debt == 45 and extra.game_hints == 3
        and Str.starts_with(extra.message, "ERROR:")
        and burned.game_lives == 2 and burned.game_hints == 0 and burned.game_debt == 15
        and Str.contains(view(burned), "270 miles")
        and answered.game_level == 2 and answered.game_score == 110 and answered.game_debt == 0
}

## A win escalates the tier (and goal) for the next campaign; a
## forfeit at that tier eases it back down.
expect {
    won = List.fold(["answer 2880", "answer 1200", "answer 5760", "answer 9000", "answer 4875", "answer 2100", "answer 6600", "answer 9980"], update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    harder = update(won, 1, "next")
    answered = update(harder, 1, "answer 3960")
    forfeited = update(harder, 1, "quit")
    eased = update(forfeited, 1, "next")
    won.game_status == 2 and won.game_next_tier == 1
        and harder.game_tier == 1 and Str.contains(view(harder), "330 miles")
        and answered.game_level == 2 and answered.game_score == 135
        and forfeited.game_status == 3 and forfeited.game_next_tier == 0
        and eased.game_tier == 0
}
