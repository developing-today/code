import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes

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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

PowerParams : {
    watts : U64,
    hours : U64,
    days : U64,
    rate : U64,
}

Model : {
    watts : U64,
    hours : U64,
    days : U64,
    rate : U64,
    workspace : Workspace.State,
    mode : ViewMode,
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
    game_set : U64,
    game_banked : U64,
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

title = "Power Cost"
app_id = "power-cost"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter watts, hours per day, days and cents per kWh. Try power 1500 4 30 16.5"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
button_row = "[Challenge] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Help]"

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    body = Panel.with_actions(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)", [
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "answer", action: "answer", label: "Answer" },
        { id: "hint", action: "hint", label: "Hint" },
        { id: "next", action: "next", label: "Next" },
        { id: "help", action: "help", label: "How to use" },
    ])
    "${body}\nGoal: clear 8 power jobs - exact cost in cents, no underpay, no overpay. Enter challenge to play.\n${button_row}"
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Use cents for the rate, so $0.165 per kWh becomes 16.5. ${help} ${workspace_help}", { reset: init, example, apply })

init : U64 -> Model
init = |_seed| {
    watts: 0,
    hours: 0,
    days: 0,
    rate: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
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
    game_set: 0,
    game_banked: 0,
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
example = |model| apply(clear_game(model), ["power", "1500", "4", "30", "16.5"])

apply : Model, List(Str) -> Model
apply = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => match try_workspace(clear_game(model), words) {
        Ok(next) => next
        Err(NotWorkspace) => apply_calc(clear_game(model), words)
    }
}
## Game commands first; calculator/workspace paused mid-job, and using
## them after a win/loss clears the campaign (lane UA).
dispatch_game : Model, List(Str) -> [Handled(Model), NotGame]
dispatch_game = |model, words| match Commands.arg(words, 0) {
    "challenge" => Handled(handle_start(model, words))
    "play" => Handled(handle_start(model, words))
    "start" => Handled(handle_start(model, words))
    "begin" => Handled(handle_start(model, words))
    "next" => Handled(handle_next(model, words))
    "again" => Handled(handle_next(model, words))
    "answer" => Handled(handle_answer(model, words))
    "guess" => Handled(handle_answer(model, words))
    "submit" => Handled(handle_answer(model, words))
    "enter" => Handled(handle_answer(model, ["answer"]))
    "go" => Handled(handle_answer(model, ["answer"]))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "+" => Handled(adjust_pick(model, Bool.True))
    "up" => Handled(adjust_pick(model, Bool.True))
    "right" => Handled(adjust_pick(model, Bool.True))
    "more" => Handled(adjust_pick(model, Bool.True))
    "w" => Handled(adjust_pick(model, Bool.True))
    "d" => Handled(adjust_pick(model, Bool.True))
    "-" => Handled(adjust_pick(model, Bool.False))
    "down" => Handled(adjust_pick(model, Bool.False))
    "left" => Handled(adjust_pick(model, Bool.False))
    "less" => Handled(adjust_pick(model, Bool.False))
    "s" => Handled(adjust_pick(model, Bool.False))
    "a" => Handled(adjust_pick(model, Bool.False))
    "score" => Handled({ ..model, ok: Bool.True, message: score_text(model) })
    "quit" => Handled(quit_game(model))
    "off" => Handled(quit_game(model))
    "stop" => Handled(quit_game(model))
    "undo" => if model.game_status != 0 {
        if model.has_prev and List.len(words) == 1 { Handled(game_undo(model)) } else { Handled({ ..model, ok: Bool.False, message: "Nothing to undo." }) }
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." })
    } else {
        NotGame
    }
}


parse_power : List(Str) -> Try(PowerParams, Str)
parse_power = |words| {
    watts = Portions.amount(Commands.arg(words, 1), 1)
    hours = Portions.amount(Commands.arg(words, 2), 2)
    days = Portions.amount(Commands.arg(words, 3), 0)
    rate = Portions.amount(Commands.arg(words, 4), 3)
    if Commands.arg(words, 0) != "power" or List.len(words) != 5 {
        Err(help)
    } else if watts == 0 or watts > 999999 {
        Err("Enter power from 0.1 to 99999.9 watts.")
    } else if hours > 2400 {
        Err("Enter 0 to 24 hours per day with up to two decimal places.")
    } else if days == 0 or days > 366 {
        Err("Choose 1 to 366 whole days.")
    } else if rate > 999999 {
        Err("Use a rate from 0 to 999.999 cents per kWh.")
    } else {
        Ok({ watts, hours, days, rate })
    }
}

format_power_cmd : PowerParams -> Str
format_power_cmd = |p|
    "power ${fixed(p.watts, 10)} ${fixed(p.hours, 100)} ${p.days.to_str()} ${fixed(p.rate, 1000)}"

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_power(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_power_cmd(p)
        summary = Str.join_with(calc_lines_for(p), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "power", input, summary)
        {
            watts: p.watts,
            hours: p.hours,
            days: p.days,
            rate: p.rate,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Uses a flat energy rate. Fixed charges and taxes are separate.",
            game_level: 0,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_pick: 1,
            game_hints: 0,
            game_streak: 0,
            game_status: 0,
            game_set: 0,
            game_banked: 0,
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
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, watts: 0, hours: 0, days: 0, rate: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_power(Str.split_on(ws.active.input, " ")) {
            Ok(p) => {
                watts: p.watts,
                hours: p.hours,
                days: p.days,
                rate: p.rate,
                workspace: ws,
                mode: Calc,
                ok: Bool.True,
                message: msg,
                game_level: 0,
                game_score: 0,
                game_lives: 3,
                game_tries: 3,
                game_pick: 1,
                game_hints: 0,
                game_streak: 0,
                game_status: 0,
                game_set: 0,
                game_banked: 0,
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
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceModes.preset(model, words, "Run a power cost calculation", load_active_fields)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Run a power cost calculation")

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

cost_cents_for : PowerParams -> U64
cost_cents_for = |p| {
    daily = p.watts * p.hours
    total = daily * p.days
    (total * p.rate + 500000000) / 1000000000
}

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_power(Str.split_on(a.input, " ")), parse_power(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    total_a = pa.watts * pa.hours * pa.days
                    total_b = pb.watts * pb.hours * pb.days
                    cost_a = cost_cents_for(pa)
                    cost_b = cost_cents_for(pb)
                    [
                        slot_a_line,
                        slot_b_line,
                        "Cost: A=$${fixed(cost_a, 100)}, B=$${fixed(cost_b, 100)} | Energy: A=${energy(total_a)}, B=${energy(total_b)}",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

energy : U64 -> Str
energy = |units| if units > 0 and units < 500 {
    "under 0.001 kWh"
} else {
    "${fixed((units + 500) / 1000, 1000)} kWh"
}

calc_lines_for : PowerParams -> List(Str)
calc_lines_for = |p| {
    daily = p.watts * p.hours
    total = daily * p.days
    cost = (total * p.rate + 500000000) / 1000000000
    [
        "Cost: $${fixed(cost, 100)}",
        "Energy: ${energy(total)}",
        "Daily use: ${energy(daily)}",
    ]
}

## Tenths of watts times hundredths of hours yield millionths of a
## kWh. Rate is thousandths of a cent. Keep both scales until the
## final cent calculation. The largest product stays below 9e17.
lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc =>
        if m.days == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ watts: m.watts, hours: m.hours, days: m.days, rate: m.rate })
        }
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

snapshot_base : Model -> Str
snapshot_base = |m| if m.days == 0 { "" } else {
    format_power_cmd({ watts: m.watts, hours: m.hours, days: m.days, rate: m.rate })
}

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "power ") { update(init(0), 1, text) } else { init(0) }


## --- Challenge campaign (lane UA, tranche CX) --------------------------
## Eight escalating exact-answer jobs over the calculator's own maths:
## too low falls short, too high overshoots. Three tries per job, three
## lives per campaign, staged hints shave the award, undo takes back one
## move, challenge/play starts fresh, next after a win banks the score
## into a harder set (retrying the same set after a loss), quit/off
## returns to the calculator.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator/workspace is
## paused mid-job so a stale result can never answer a job; using it
## after a win/loss clears the campaign. The declared button row and
## Panel actions drive the same commands as the text box / terminal.

## Base job inputs in calculator scales (tenths of watts, hundredths of
## hours, whole days, thousandths of a cent). Harder sets lift watts and
## rate a little per set, capped at set 4; answers always come from
## cost_cents_for, the calculator's own formula.
job_params : U64, U64 -> PowerParams
job_params = |level, set_no| {
    base = if level == 1 { { watts: 1000, hours: 1000, days: 1, rate: 10000 } } else if level == 2 { { watts: 5000, hours: 200, days: 7, rate: 20000 } } else if level == 3 { { watts: 15000, hours: 400, days: 30, rate: 16500 } } else if level == 4 { { watts: 1000, hours: 2400, days: 30, rate: 20000 } } else if level == 5 { { watts: 7500, hours: 800, days: 30, rate: 16500 } } else if level == 6 { { watts: 600, hours: 500, days: 365, rate: 15000 } } else if level == 7 { { watts: 20000, hours: 300, days: 14, rate: 25000 } } else if level == 8 { { watts: 12000, hours: 650, days: 31, rate: 18500 } } else { { watts: 0, hours: 0, days: 0, rate: 0 } }
    lift = if set_no > 4 { 4 } else { set_no }
    { ..base, watts: base.watts + lift * 500, rate: base.rate + lift * 1000 }
}

job_prompt : U64, U64 -> Str
job_prompt = |level, set_no| if set_no == 0 {
    if level == 1 { "Job 1: 100 W, 10 h/day, 1 day, 10 cents/kWh. Cost in cents?" } else if level == 2 { "Job 2: 500 W, 2 h/day, 7 days, 20 cents/kWh. Cost in cents?" } else if level == 3 { "Job 3: 1500 W, 4 h/day, 30 days, 16.5 cents/kWh. Cost in cents?" } else if level == 4 { "Job 4: 100 W, 24 h/day, 30 days, 20 cents/kWh. Cost in cents?" } else if level == 5 { "Job 5: 750 W, 8 h/day, 30 days, 16.5 cents/kWh. Cost in cents?" } else if level == 6 { "Job 6: 60 W, 5 h/day, 365 days, 15 cents/kWh. Cost in cents?" } else if level == 7 { "Job 7: 2000 W, 3 h/day, 14 days, 25 cents/kWh. Cost in cents?" } else if level == 8 { "Job 8: 1200 W, 6.5 h/day, 31 days, 18.5 cents/kWh. Cost in cents?" } else { "" }
} else {
    p = job_params(level, set_no)
    "Job ${level.to_str()} (set ${(set_no + 1).to_str()}): ${fixed(p.watts, 10)} W, ${fixed(p.hours, 100)} h/day, ${p.days.to_str()} day(s), ${fixed(p.rate, 1000)} cents/kWh. Cost in cents?"
}

job_answer : U64, U64 -> U64
job_answer = |level, set_no| cost_cents_for(job_params(level, set_no))

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "cents" } else if level == 2 { "cents" } else if level == 3 { "cents" } else if level == 4 { "cents" } else if level == 5 { "cents" } else if level == 6 { "cents" } else if level == 7 { "cents" } else if level == 8 { "cents" } else { "" }

job_step : U64 -> U64
job_step = |level| if level == 1 { 1 } else if level == 2 { 10 } else if level == 3 { 100 } else if level == 4 { 100 } else if level == 5 { 100 } else if level == 6 { 100 } else if level == 7 { 100 } else if level == 8 { 100 } else { 1 }

job_hint : U64, U64, U64 -> Str
job_hint = |level, set_no, which| {
    p = job_params(level, set_no)
    if which == 1 {
        "Energy kWh = watts x hours x days / 1000."
    } else if which == 2 {
        "That is ${energy(p.watts * p.hours * p.days)} in total."
    } else {
        "Multiply kWh by ${fixed(p.rate, 1000)} cents; round half up once."
    }
}

grade_for : U64, U64 -> Str
grade_for = |score, banked| {
    earned = if score > banked { score - banked } else { 0 }
    if earned >= 1700 { "S" } else if earned >= 1400 { "A" } else if earned >= 1000 { "B" } else { "C" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}). Type next for a harder set with the score banked, or challenge to restart."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}). Type next to retry this set, or challenge to restart."
} else {
    "No game running. Type challenge to start the 8-job challenge."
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
    game_set: 0,
    game_banked: 0,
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

start_campaign : Model, U64, U64 -> Model
start_campaign = |m, set_no, banked| {
    next = { ..m,
        game_level: 1,
        game_score: banked,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 1,
        game_set: set_no,
        game_banked: banked,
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
    }
    if set_no == 0 {
        { ..next, message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>)." }
    } else {
        { ..next, message: "Set ${(set_no + 1).to_str()} (banked score ${banked.to_str()}): Job 1/8, harder loads. Answer exactly - answer <n>, or + / - then answer." }
    }
}

handle_start : Model, List(Str) -> Model
handle_start = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type challenge or play on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Challenge restarts after a win or loss." }
    } else {
        start_campaign(model, 0, 0)
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type next on its own after a win or loss." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next banks the score into a harder set after a win, or retries after a loss." }
    } else if model.game_status == 2 {
        start_campaign(model, model.game_set + 1, model.game_score)
    } else if model.game_status == 3 {
        start_campaign(model, model.game_set, model.game_banked)
    } else {
        start_campaign(model, 0, 0)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type challenge to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type challenge to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type challenge first, then + / - sets your pick." }
    } else {
        step = job_step(model.game_level)
        pick = if up { model.game_pick + step } else if model.game_pick > step { model.game_pick - step } else { 1 }
        if pick == model.game_pick or pick > 99999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999." }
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
        { ..model, ok: Bool.False, message: "Type challenge first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, model.game_set, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_set, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type challenge to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_set)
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score, model.game_banked)})! Type next for a harder set (score banked), challenge to restart, or reset to clear.",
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
        score = if model.game_score >= model.game_banked + 10 { model.game_score - 10 } else { model.game_banked }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        life_danger = if model.game_lives == 2 { " DANGER: last life." } else { "" }
        danger = if tries == 1 and model.game_lives == 1 {
            " DANGER: last life and last try - a miss ends the campaign."
        } else if tries == 1 {
            " DANGER: last try on this job - a miss costs a life."
        } else if model.game_lives == 1 {
            " DANGER: last life - three misses end the campaign."
        } else {
            ""
        }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.${danger}",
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
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left.${life_danger} Retry job ${level.to_str()}/8.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points (grade ${grade_for(score, model.game_banked)}). Type next to retry this set, challenge to restart, or reset to clear.",
            }
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        set_part = if m.game_set == 0 { "" } else { " (set ${(m.game_set + 1).to_str()})" }
        head = [
            "Job ${m.game_level.to_str()}/8${set_part}  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, m.game_set),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last life and last try - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}).",
            "Type next for a harder set (score banked), challenge to restart, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked)}).",
            "Type next to retry this set, challenge to restart, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 power jobs - exact cost in cents, no underpay, no overpay.",
            "Type challenge to start the 8-job challenge.",
        ]
    }
}

## Calculator rows untouched while idle (records stay exact); game rows
## during/after a campaign. The goal and button row live in layout, so
## idle records and snapshots stay byte-identical.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    game_lines(m)
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status, the
## one-step undo state, and the set/banked score, so host saves restore
## the whole game. Older 18-word game records restore as set 1, banked 0.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_set.to_str()} ${m.game_banked.to_str()}"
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
    (List.len(words) == 18 or List.len(words) == 20)
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 9999999
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 9999999
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 99999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
        and (List.len(words) == 18 or (Portions.amount(Commands.arg(words, 18), 0) <= 9999 and Portions.amount(Commands.arg(words, 19), 0) <= 9999999))
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    set_no = if List.len(words) == 20 { Portions.amount(Commands.arg(words, 18), 0) } else { 0 }
    banked = if List.len(words) == 20 { Portions.amount(Commands.arg(words, 19), 0) } else { 0 }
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
        game_set: set_no,
        game_banked: banked,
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


## Oracles: round the whole period once, including half-cent and tiny loads.
expect lines(example(init(0))) == ["Cost: $29.70", "Energy: 180.000 kWh", "Daily use: 6.000 kWh"]
expect lines(restore_body("power 500 1 1 1")) == ["Cost: $0.01", "Energy: 0.500 kWh", "Daily use: 0.500 kWh"]
expect lines(restore_body("power 500 1 2 1")) == ["Cost: $0.01", "Energy: 1.000 kWh", "Daily use: 0.500 kWh"]
expect lines(restore_body("power 0.1 0.01 1 0")) == ["Cost: $0.00", "Energy: under 0.001 kWh", "Daily use: under 0.001 kWh"]
expect lines(restore_body("power 100 0 366 12")) == ["Cost: $0.00", "Energy: 0.000 kWh", "Daily use: 0.000 kWh"]
expect !restore_body("power 0 1 1 1").ok
expect !restore_body("power 100000 1 1 1").ok
expect !restore_body("power 0.01 1 1 1").ok
expect !restore_body("power 1 24.01 1 1").ok
expect !restore_body("power 1 1 0 1").ok
expect !restore_body("power 1 1 367 1").ok
expect !restore_body("power 1 1 1.1 1").ok
expect !restore_body("power 1 1 1 1000").ok
expect !restore_body("power 1 1 1 1.0001").ok
expect !restore_body("power 1 1 1").ok
expect snapshot_body(restore_body("power 1 2 3 4")) == "power 1.0 2.00 3 4.000"
expect snapshot_body(update(example(init(0)), 1, "power bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "power bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Power Cost")
expect Str.contains(records(example(init(0))), "$29.70")
expect Str.contains(stdio_view(example(init(0))), "6.000 kWh")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save heater")
    m2 = update(m1, 1, "power 750 8 30 16.5")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load heater")
    m5 = update(m4, 1, "preset del heater")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "heater: power 1500.0 4.00 30 16.500")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load heater").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save space")
    m4 = update(m3, 1, "power 100 24 30 20")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B compare shows cost and energy side-by-side.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "power 100 24 30 20")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Cost: A=$29.70, B=$14.40")) and
        List.any(cmp_lines, |l| Str.contains(l, "Energy: A=180.000 kWh, B=72.000 kWh"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "power 100 24 30 20")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot_body(m3) == "power 1500.0 4.00 30 16.500" and
        snapshot_body(m4) == "power 100.0 24.00 30 20.000" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save fridge")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "fridge") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:power-cost:preset:fridge")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore_body("power 1500 4 30 16.5")
    legacy.ok and legacy == example(init(0))
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 10"), 1, "answer 140"), 1, "answer 2970"), 1, "answer 1440"), 1, "answer 2970"), 1, "answer 1643"), 1, "answer 2100"), 1, "answer 4473")
    won.game_status == 2 and won.game_level == 8 and won.game_score > 0
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and Str.contains(view(m1), "[Answer]")
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and update(m1, 1, "quit").game_status == 0
        and !update(m1, 1, "power 1500 4 30 16.5").ok
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}

## Arcade: challenge verb, bare-number answer, hint shaves the award,
## idle view declares goal + button row, legacy snapshot stays exact.
expect {
    m1 = update(init(0), 1, "challenge")
    bare = update(m1, 1, "10")
    hinted = update(update(m1, 1, "hint"), 1, "answer 10")
    legacy = restore_body("power 1500 4 30 16.5")
    m1.game_status == 1 and m1.game_level == 1
        and bare.game_level == 2 and bare.game_score == 125 and bare.game_streak == 1
        and hinted.game_level == 2 and hinted.game_score == 110
        and Str.contains(view(init(0)), "[Challenge] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Help]")
        and Str.contains(view(init(0)), "Goal: clear 8 power jobs")
        and snapshot_body(init(0)) == ""
        and legacy.game_status == 0 and legacy.game_set == 0
        and snapshot_body(legacy) == "power 1500.0 4.00 30 16.500"
        and update(m1, 1, "off").game_status == 0
}

## Arcade: nine misses lose all three lives to completion with DANGER
## on the last life/try; next retries the same set, challenge restarts.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "answer 1")
    m6 = update(m5, 1, "answer 1")
    m7 = update(m6, 1, "answer 1")
    m8 = update(m7, 1, "answer 1")
    m9 = update(m8, 1, "answer 1")
    lost = update(m9, 1, "answer 1")
    retried = update(lost, 1, "next")
    m4.game_lives == 2 and m7.game_lives == 1 and m7.game_tries == 3
        and m9.game_lives == 1 and m9.game_tries == 1
        and Str.contains(view(m9), "DANGER: last life and last try")
        and Str.contains(m9.message, "DANGER: last life and last try")
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "grade C")
        and retried.game_status == 1 and retried.game_level == 1
        and retried.game_lives == 3 and retried.game_score == 0 and retried.game_set == 0
        and update(lost, 1, "challenge").game_status == 1
        and snapshot_body(restore_body(snapshot_body(lost))) == snapshot_body(lost)
}

## Arcade: perfect win scores 1980 (grade S); next banks it into the
## harder set 2, whose job 1 is 150 W, 10 h, 1 day, 11 cents = 17.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 10")
    m3 = update(m2, 1, "answer 140")
    m4 = update(m3, 1, "answer 2970")
    m5 = update(m4, 1, "answer 1440")
    m6 = update(m5, 1, "answer 2970")
    m7 = update(m6, 1, "answer 1643")
    m8 = update(m7, 1, "answer 2100")
    won = update(m8, 1, "answer 4473")
    harder = update(won, 1, "next")
    advanced = update(harder, 1, "answer 17")
    restored = restore_body(snapshot_body(advanced))
    won.game_status == 2 and won.game_score == 1980 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "grade S")
        and harder.game_status == 1 and harder.game_level == 1
        and harder.game_set == 1 and harder.game_banked == 1980 and harder.game_score == 1980
        and Str.contains(view(harder), "(set 2)")
        and Str.contains(view(harder), "150.0 W")
        and advanced.game_level == 2 and advanced.game_score == 2105
        and restored.game_set == 1 and restored.game_banked == 1980
        and restored.game_level == 2 and restored.game_score == 2105
        and snapshot_body(restored) == snapshot_body(advanced)
        and update(won, 1, "challenge").game_score == 0
}

## Arcade: older 18-word game snapshot restores as set 1, banked 0,
## and re-snapshots in the current 20-word form round-tripping exactly.
expect {
    old = restore_body("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1")
    old.game_status == 1 and old.game_level == 2 and old.game_score == 125
        and old.game_set == 0 and old.game_banked == 0
        and snapshot_body(restore_body(snapshot_body(old))) == snapshot_body(old)
}
