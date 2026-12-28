import kit.Campaign
import kit.Commands
import kit.Panel
import lib.RocJson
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
    game_seed : U64,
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
help = "GOAL: clear 8 power jobs at the exact cost in cents (challenge, then answer <n> or +/+10/+100/-/-10/-100 then answer; hint costs points, undo only takes back a pick change, quit leaves). Or use the calculator: watts, hours per day, days, cents per kWh. Try power 1500 4 30 16.5"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    data = Panel.append_line(panel(model), goal_line(model))
    Panel.with_actions(data, "Try an example", panel_actions(model))
}

## State-aware deck: every token in the Buttons row (and every Panel
## action) is an exact command accepted in that state, and nothing
## listed is dead. Undo is listed only while a pick change can be
## taken back. Aliases (play, guess, bare numbers, ...) still work in
## the text box but are not buttons.
buttons_row : Model -> Str
buttons_row = |m| if m.game_status == 1 and m.has_prev {
    "Buttons: + | +10 | +100 | - | -10 | -100 | answer | hint | undo | score | quit"
} else if m.game_status == 1 {
    "Buttons: + | +10 | +100 | - | -10 | -100 | answer | hint | score | quit"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: next | challenge | score | quit | example | help"
} else {
    "Buttons: challenge | example | presets | history | help"
}

goal_line : Model -> Str
goal_line = |m| if m.game_status == 1 {
    "GOAL: exact cost in cents for job ${m.game_level.to_str()}/8 - no underpay, no overpay. DANGER: a miss burns a try; three misses burn a life; three lives lost ends the campaign."
} else if m.game_status == 2 {
    "GOAL CLEARED: 8/8 jobs exact. Next banks the score into a harder set."
} else if m.game_status == 3 {
    "GOAL MISSED: out of lives. Next retries this set from the banked score."
} else {
    "Goal: clear 8 power jobs - exact cost in cents, no underpay, no overpay. Enter challenge to play."
}

panel_actions : Model -> List({ id : Str, action : Str, label : Str })
panel_actions = |m| if m.game_status == 1 and m.has_prev {
    [
        { id: "plus", action: "+", label: "+" },
        { id: "plus10", action: "+10", label: "+10" },
        { id: "plus100", action: "+100", label: "+100" },
        { id: "minus", action: "-", label: "-" },
        { id: "minus10", action: "-10", label: "-10" },
        { id: "minus100", action: "-100", label: "-100" },
        { id: "answer", action: "answer", label: "Answer" },
        { id: "hint", action: "hint", label: "Hint" },
        { id: "undo", action: "undo", label: "Undo pick" },
        { id: "score", action: "score", label: "Score" },
        { id: "quit", action: "quit", label: "Quit" },
    ]
} else if m.game_status == 1 {
    [
        { id: "plus", action: "+", label: "+" },
        { id: "plus10", action: "+10", label: "+10" },
        { id: "plus100", action: "+100", label: "+100" },
        { id: "minus", action: "-", label: "-" },
        { id: "minus10", action: "-10", label: "-10" },
        { id: "minus100", action: "-100", label: "-100" },
        { id: "answer", action: "answer", label: "Answer" },
        { id: "hint", action: "hint", label: "Hint" },
        { id: "score", action: "score", label: "Score" },
        { id: "quit", action: "quit", label: "Quit" },
    ]
} else if m.game_status == 2 or m.game_status == 3 {
    [
        { id: "next", action: "next", label: "Next" },
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "score", action: "score", label: "Score" },
        { id: "quit", action: "quit", label: "Quit" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "How to use" },
    ]
} else {
    [
        { id: "challenge", action: "challenge", label: "Challenge" },
        { id: "example", action: "example", label: "Example" },
        { id: "presets", action: "presets", label: "Presets" },
        { id: "history", action: "history", label: "History" },
        { id: "help", action: "help", label: "How to use" },
    ]
}


stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${goal_line(model)}\n${buttons_row(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Use cents for the rate, so $0.165 per kWh becomes 16.5. ${help} ${workspace_help}", { reset: init, example, apply })

init : U64 -> Model
init = |seed| {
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
    game_seed: seed % 1000,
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
    { ..model, ok: Bool.False, message: "ERROR: the calculator (and its worked example) is paused during job ${model.game_level.to_str()}/8 - answer, hint, or quit first. Nothing changed." }
} else {
    apply(model, ["power", "1500", "4", "30", "16.5"])
}

## A successful calculator/workspace command after a win/loss clears
## the campaign; a refused one (ERROR) changes no game or calculator
## state at all, so a typo can never wipe a finished campaign.
apply : Model, List(Str) -> Model
apply = |model, words| match dispatch_game(model, words) {
    Handled(next) => next
    NotGame => match try_workspace(model, words) {
        Ok(next) => if next.ok { clear_game(next) } else { keep_game(next, model) }
        Err(NotWorkspace) => apply_calc(model, words)
    }
}

keep_game : Model, Model -> Model
keep_game = |next, model| { ..next,
    game_level: model.game_level,
    game_score: model.game_score,
    game_lives: model.game_lives,
    game_tries: model.game_tries,
    game_pick: model.game_pick,
    game_hints: model.game_hints,
    game_streak: model.game_streak,
    game_status: model.game_status,
    game_set: model.game_set,
    game_banked: model.game_banked,
    game_seed: model.game_seed,
    prev_level: model.prev_level,
    prev_score: model.prev_score,
    prev_lives: model.prev_lives,
    prev_tries: model.prev_tries,
    prev_pick: model.prev_pick,
    prev_hints: model.prev_hints,
    prev_streak: model.prev_streak,
    prev_status: model.prev_status,
    has_prev: model.has_prev,
}

## Answers and hints are final: they clear the one-step undo, so undo
## can only ever take back a pick change - never refund a miss, a
## hint, a life, or a finished campaign (no oracle farming).
clear_prev : Model -> Model
clear_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.False,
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
    "enter" => Handled(handle_answer(model, answer_words(words)))
    "go" => Handled(handle_answer(model, answer_words(words)))
    "hint" => Handled(handle_hint(model, words))
    "clue" => Handled(handle_hint(model, words))
    "+" => Handled(adjust_pick(model, words, 1, Bool.True))
    "+1" => Handled(adjust_pick(model, words, 1, Bool.True))
    "+10" => Handled(adjust_pick(model, words, 10, Bool.True))
    "+100" => Handled(adjust_pick(model, words, 100, Bool.True))
    "up" => Handled(adjust_pick(model, words, 1, Bool.True))
    "right" => Handled(adjust_pick(model, words, 1, Bool.True))
    "more" => Handled(adjust_pick(model, words, 1, Bool.True))
    "w" => Handled(adjust_pick(model, words, 1, Bool.True))
    "d" => Handled(adjust_pick(model, words, 1, Bool.True))
    "-" => Handled(adjust_pick(model, words, 1, Bool.False))
    "-1" => Handled(adjust_pick(model, words, 1, Bool.False))
    "-10" => Handled(adjust_pick(model, words, 10, Bool.False))
    "-100" => Handled(adjust_pick(model, words, 100, Bool.False))
    "down" => Handled(adjust_pick(model, words, 1, Bool.False))
    "left" => Handled(adjust_pick(model, words, 1, Bool.False))
    "less" => Handled(adjust_pick(model, words, 1, Bool.False))
    "s" => Handled(adjust_pick(model, words, 1, Bool.False))
    "a" => Handled(adjust_pick(model, words, 1, Bool.False))
    "score" => if List.len(words) == 1 {
        Handled({ ..model, ok: Bool.True, message: score_text(model) })
    } else {
        Handled({ ..model, ok: Bool.False, message: "ERROR: type score on its own. Nothing changed." })
    }
    "quit" => Handled(quit_game(model, words))
    "off" => Handled(quit_game(model, words))
    "stop" => Handled(quit_game(model, words))
    "undo" => if model.game_status != 0 {
        if model.has_prev and List.len(words) == 1 {
            Handled(game_undo(model))
        } else {
            Handled({ ..model, ok: Bool.False, message: "ERROR: nothing to undo - undo only takes back the last pick change; answers and hints are final. Nothing changed." })
        }
    } else { NotGame }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 99999 {
        Handled(handle_answer(model, ["answer", Commands.arg(words, 0)]))
    } else if model.game_status == 1 {
        Handled({ ..model, ok: Bool.False, message: "ERROR: the calculator is paused during job ${model.game_level.to_str()}/8 - answer <n>, +/+10/+100/-/-10/-100, hint, score, or quit first. Nothing changed." })
    } else {
        NotGame
    }
}

## enter/go keep their argument: "enter 10" answers 10, it does not
## silently commit the current pick and burn a try.
answer_words : List(Str) -> List(Str)
answer_words = |words| if List.len(words) == 2 {
    ["answer", Commands.arg(words, 1)]
} else if List.len(words) == 1 {
    ["answer"]
} else {
    words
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
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: "ERROR: ${msg} Nothing changed." }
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
            game_seed: model.game_seed,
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
        clear_game({ ..model, watts: 0, hours: 0, days: 0, rate: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg })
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
                game_seed: model.game_seed,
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
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "ERROR: stored snapshot could not be parsed. Nothing changed." }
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
restore_base = |text| {
    initial = init(0)
    if !Str.starts_with(text, "power ") {
        initial
    } else {
        # A persisted base is one calculation, not an interactive command.
        # Use the same bounded parser and errors, then only the calculator.
        # Keeping game and workspace dispatch out of this second entry point
        # lets the pinned Wasm optimizer avoid cloning that entire path.
        match Commands.read(text, 160) {
            Submit(words) => apply_calc(initial, words)
            TooLong => Commands.fail(initial, "Use at most 160 UTF-8 bytes. Enter help for an example.")
            Multiline => Commands.fail(initial, Commands.multiline_message)
            _ => initial
        }
    }
}


## --- Challenge campaign (lane UA tranche CX; lane ZI tranche IE) -----
## Eight escalating exact-answer jobs over the calculator's own maths:
## too low falls short, too high overshoots, with a proximity band.
## Three tries per job, three lives per campaign, staged hints and
## misses cost more on later jobs, streaks pay. Undo takes back only
## a pick change - answers and hints are final, so there is no oracle
## farming. Challenge starts fresh (score reset, no restart farm),
## next after a win banks the score into a harder set, next after a
## loss retries the same set from the banked score, quit leaves.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator/workspace
## and its worked example are paused mid-job so a stale or example
## result can never answer a job; using them after a win/loss clears
## the campaign, and a refused command changes nothing. The Buttons
## row and Panel actions drive the same commands as text/terminal.

## Base job inputs in calculator scales (tenths of watts, hundredths
## of hours, whole days, thousandths of a cent). The seed offsets the
## variation so memorised answers do not carry across seeds, and each
## harder set lifts watts/rate further; past set 4 the lifts keep
## cycling at different periods instead of freezing, so later sets
## never repeat an earlier set's answers. Every answer stays inside
## the 1..99999 pick range. Answers come from cost_cents_for, the
## calculator's own formula. Seed 0, set 0 is the original ladder.
job_params : U64, U64, U64 -> PowerParams
job_params = |level, set_no, seed| {
    base = if level == 1 { { watts: 1000, hours: 1000, days: 1, rate: 10000 } } else if level == 2 { { watts: 5000, hours: 200, days: 7, rate: 20000 } } else if level == 3 { { watts: 15000, hours: 400, days: 28, rate: 16500 } } else if level == 4 { { watts: 1000, hours: 2400, days: 30, rate: 20000 } } else if level == 5 { { watts: 7500, hours: 800, days: 30, rate: 16500 } } else if level == 6 { { watts: 600, hours: 500, days: 365, rate: 15000 } } else if level == 7 { { watts: 20000, hours: 300, days: 14, rate: 25000 } } else if level == 8 { { watts: 12000, hours: 650, days: 31, rate: 18500 } } else { { watts: 0, hours: 0, days: 0, rate: 0 } }
    total = set_no + seed % 7
    w_steps = if total <= 4 { total } else { 4 + (total - 4) * 3 % 9 }
    r_steps = if total <= 4 { total } else { 4 + (total - 4) * 5 % 11 }
    { ..base, watts: base.watts + w_steps * 500, rate: base.rate + r_steps * 1000 }
}

job_prompt : U64, U64, U64 -> Str
job_prompt = |level, set_no, seed| if set_no == 0 and seed % 7 == 0 {
    if level == 1 { "Job 1: 100 W, 10 h/day, 1 day, 10 cents/kWh. Cost in cents?" } else if level == 2 { "Job 2: 500 W, 2 h/day, 7 days, 20 cents/kWh. Cost in cents?" } else if level == 3 { "Job 3: 1500 W, 4 h/day, 28 days, 16.5 cents/kWh. Cost in cents?" } else if level == 4 { "Job 4: 100 W, 24 h/day, 30 days, 20 cents/kWh. Cost in cents?" } else if level == 5 { "Job 5: 750 W, 8 h/day, 30 days, 16.5 cents/kWh. Cost in cents?" } else if level == 6 { "Job 6: 60 W, 5 h/day, 365 days, 15 cents/kWh. Cost in cents?" } else if level == 7 { "Job 7: 2000 W, 3 h/day, 14 days, 25 cents/kWh. Cost in cents?" } else if level == 8 { "Job 8: 1200 W, 6.5 h/day, 31 days, 18.5 cents/kWh. Cost in cents?" } else { "" }
} else {
    p = job_params(level, set_no, seed)
    set_part = if set_no == 0 { "" } else { " (set ${(set_no + 1).to_str()})" }
    "Job ${level.to_str()}${set_part}: ${fixed(p.watts, 10)} W, ${fixed(p.hours, 100)} h/day, ${p.days.to_str()} day(s), ${fixed(p.rate, 1000)} cents/kWh. Cost in cents?"
}

job_answer : U64, U64, U64 -> U64
job_answer = |level, set_no, seed| cost_cents_for(job_params(level, set_no, seed))

job_unit : U64 -> Str
job_unit = |level| if level >= 1 and level <= 8 { "cents" } else { "" }

## Escalating costs: a hint or a miss hurts more on later jobs.
hint_cost : U64 -> U64
hint_cost = |level| 10 + 5 * level

miss_penalty : U64 -> U64
miss_penalty = |level| 10 + 5 * (level - 1)

## Most points earnable above the banked score by this point: the
## perfect-run prefix (1980 for a full win). Snapshot validation uses
## it to reject forged scores.
max_earned : U64, U64 -> U64
max_earned = |level, status| if status == 2 {
    1980
} else if level <= 1 {
    0
} else if level == 2 {
    125
} else if level == 3 {
    285
} else if level == 4 {
    480
} else if level == 5 {
    710
} else if level == 6 {
    975
} else if level == 7 {
    1275
} else {
    1610
}

job_hint : U64, U64, U64, U64 -> Str
job_hint = |level, set_no, seed, which| {
    p = job_params(level, set_no, seed)
    if which == 1 {
        "Energy kWh = watts x hours x days / 1000."
    } else if which == 2 {
        "That is ${energy(p.watts * p.hours * p.days)} in total."
    } else {
        "Multiply kWh by ${fixed(p.rate, 1000)} cents; round half up once."
    }
}

## S-F on points earned this set; a loss is capped at D however far
## it got, and a scoreless loss is an F.
grade_for : U64, U64, U64 -> Str
grade_for = |score, banked, status| {
    earned = if score > banked { score - banked } else { 0 }
    if status == 3 {
        if earned >= 800 { "D" } else if earned >= 400 { "E" } else { "F" }
    } else if earned >= 1700 {
        "S"
    } else if earned >= 1400 {
        "A"
    } else if earned >= 1100 {
        "B"
    } else if earned >= 800 {
        "C"
    } else if earned >= 500 {
        "D"
    } else if earned >= 200 {
        "E"
    } else {
        "F"
    }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked, m.game_status)}). Type next for a harder set with the score banked, or challenge to restart."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked, m.game_status)}). Type next to retry this set, or challenge to restart."
} else {
    "No game running. Type challenge to start the 8-job challenge."
}

## Pick-only undo: every other field is untouched by construction, so
## even a hand-edited snapshot cannot use undo to move score, lives,
## tries, hints, or status.
game_undo : Model -> Model
game_undo = |m| {
    back = { ..m, game_pick: m.prev_pick, has_prev: Bool.False, ok: Bool.True }
    { ..back, message: "Undid the pick change; pick is ${back.game_pick.to_str()} ${job_unit(back.game_level)}. ${score_text(back)}" }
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
        { ..next, message: "Job 1/8: answer exactly - no shortage, no overshoot. Dial the pick with +/+10/+100/-/-10/-100 then answer, or answer <n>." }
    } else {
        { ..next, message: "Set ${(set_no + 1).to_str()} (banked score ${banked.to_str()}): Job 1/8, harder loads. Answer exactly - answer <n>, or dial the pick then answer." }
    }
}

handle_start : Model, List(Str) -> Model
handle_start = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type challenge or play on its own to start a campaign. Nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, score, or quit. Challenge restarts only after a win or loss, so it cannot dodge a miss. Nothing changed." }
    } else {
        start_campaign(model, 0, 0)
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type next on its own after a win or loss. Nothing changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, score, or quit. Next banks the score into a harder set after a win, or retries after a loss. Nothing changed." }
    } else if model.game_status == 2 and model.game_set >= 99 {
        started = start_campaign(model, 0, 0)
        { ..started, message: "CHAMPION: the final set is cleared, so the banked score retires and a fresh campaign starts at job 1/8. Answer exactly - answer <n>, or dial with +/+10/+100/-/-10/-100 then answer." }
    } else if model.game_status == 2 {
        start_campaign(model, model.game_set + 1, model.game_score)
    } else if model.game_status == 3 {
        start_campaign(model, model.game_set, model.game_banked)
    } else {
        start_campaign(model, 0, 0)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    { ..m, ok: Bool.False, message: "ERROR: type quit on its own to leave the game. Nothing changed." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "ERROR: no game running. Type challenge to start the 8-job challenge. Nothing changed." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}; that progress is gone. Type challenge to start again, or use the calculator.",
    }
}

## The pick dial: 1/10/100-cent steps reach every exact answer from
## the starting pick of 1, so the buttons alone can win every job.
adjust_pick : Model, List(Str), U64, Bool -> Model
adjust_pick = |model, words, amount, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type +, +10, +100, -, -10, or -100 on its own to move the pick. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type challenge first, then +/+10/+100/-/-10/-100 sets your pick. Nothing changed." }
    } else {
        raw_pick = if up { model.game_pick + amount } else if model.game_pick > amount { model.game_pick - amount } else { 1 }
        pick = if raw_pick > 99999 { 99999 } else { raw_pick }
        if pick == model.game_pick {
            { ..model, ok: Bool.False, message: "ERROR: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999. Nothing changed." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it, or undo to take this pick change back.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type hint on its own. Nothing changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type challenge first; hints belong to a running job. Nothing changed." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "NOTICE: hint 3/3: ${job_hint(model.game_level, model.game_set, model.game_seed, 3)} No hints left on this job; repeating it is free." }
    } else {
        hints = model.game_hints + 1
        base = clear_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_set, model.game_seed, hints)} Each hint on job ${model.game_level.to_str()} takes ${hint_cost(model.game_level).to_str()} points off its award, and hints cannot be undone.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type challenge to start a job, then answer the exact count. Nothing changed." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "ERROR: answer 1 to 99999: answer <n>, or dial the pick then answer. Nothing changed; that try was not used." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "ERROR: answer 1 to 99999: answer <n>, or dial the pick then answer. Nothing changed; that try was not used." }
        } else {
            settle_answer(clear_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_set, model.game_seed)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - hint_cost(level) * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points (grade ${grade_for(score, model.game_banked, 2)})! Type next for a harder set (score banked), challenge to restart, or reset to clear.",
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
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder: misses cost ${miss_penalty(level + 1).to_str()} and hints ${hint_cost(level + 1).to_str()}.",
            }
        }
    } else {
        tries = model.game_tries - 1
        penalty = miss_penalty(level)
        score = if model.game_score >= model.game_banked + penalty { model.game_score - penalty } else { model.game_banked }
        deducted = model.game_score - score
        diff = if pick < exact { exact - pick } else { pick - exact }
        band = if diff * 100 <= exact {
            " Agonizingly close - within 1%."
        } else if diff * 10 <= exact {
            " Close - within 10%."
        } else if pick * 2 < exact or pick > exact * 2 {
            " Way off - more than double or under half."
        } else {
            ""
        }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short.${band}"
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots.${band}"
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
                ok: Bool.False,
                message: "${miss} -${deducted.to_str()} points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Dial with +/+10/+100/-/-10/-100 or answer a new count; answers cannot be undone.${danger}",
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
                ok: Bool.False,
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
                ok: Bool.False,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points (grade ${grade_for(score, model.game_banked, 3)}). Type next to retry this set, challenge to restart, or reset to clear.",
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
            job_prompt(m.game_level, m.game_set, m.game_seed),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count! Misses cost ${miss_penalty(m.game_level).to_str()}, hints ${hint_cost(m.game_level).to_str()} each.",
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
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked, m.game_status)}).",
            "Type next for a harder set (score banked), challenge to restart, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} (grade ${grade_for(m.game_score, m.game_banked, m.game_status)}).",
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
## running/finished campaign appends one "game ..." record carrying
## the level, score, lives, tries, pick, hints, streak, status, the
## one-step pick-undo state, and the set/banked score, so host saves
## restore the whole game. Older 18-word game records restore as
## set 1, banked 0; a 21st seed word is appended only for a nonzero
## seed, so seed-0 snapshots stay byte-identical to the 20-word form.
## Validation rejects forged records: canonical numerals only, status
## consistent with level/lives/tries/streak, banked no more than a
## perfect 1980 per finished set, and score no more than the perfect
## prefix above banked. A prev record that is not exactly "same state,
## different pick" (as older saves wrote) is not rejected - its undo
## is simply dropped, preserving the campaign itself.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    seed_part = if m.game_seed == 0 { "" } else { " ${m.game_seed.to_str()}" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag} ${m.game_set.to_str()} ${m.game_banked.to_str()}${seed_part}"
}

word_is : List(Str), U64, U64 -> Bool
word_is = |words, idx, value| Commands.arg(words, idx) == value.to_str()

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
    set_no = if List.len(words) >= 20 { Portions.amount(Commands.arg(words, 18), 0) } else { 0 }
    banked = if List.len(words) >= 20 { Portions.amount(Commands.arg(words, 19), 0) } else { 0 }
    seed = if List.len(words) == 21 { Portions.amount(Commands.arg(words, 20), 0) } else { 0 }
    canonical = word_is(words, 1, level) and word_is(words, 2, score)
        and word_is(words, 3, lives) and word_is(words, 4, tries)
        and word_is(words, 5, pick) and word_is(words, 6, hints)
        and word_is(words, 7, streak) and word_is(words, 8, status)
        and (List.len(words) == 18 or (word_is(words, 18, set_no) and word_is(words, 19, banked)))
        and (List.len(words) != 21 or word_is(words, 20, seed))
    status_ok = (status == 1 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak < level)
        or (status == 2 and level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak >= 1 and streak <= 8)
        or (status == 3 and lives == 0 and tries == 0 and streak == 0)
    (List.len(words) == 18 or List.len(words) == 20 or List.len(words) == 21)
        and Commands.arg(words, 0) == "game"
        and canonical
        and level >= 1 and level <= 8
        and pick >= 1 and pick <= 99999
        and hints <= 3 and status_ok
        and set_no <= 99 and seed <= 999
        and banked <= set_no * 1980
        and score >= banked
        and score <= banked + max_earned(level, status)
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
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    set_no = if List.len(words) >= 20 { Portions.amount(Commands.arg(words, 18), 0) } else { 0 }
    banked = if List.len(words) >= 20 { Portions.amount(Commands.arg(words, 19), 0) } else { 0 }
    seed = if List.len(words) == 21 { Portions.amount(Commands.arg(words, 20), 0) } else { 0 }
    prev_ok = Portions.amount(Commands.arg(words, 17), 0) == 1
        and Portions.amount(Commands.arg(words, 8), 0) == 1
        and Portions.amount(Commands.arg(words, 9), 0) == Portions.amount(Commands.arg(words, 1), 0)
        and Portions.amount(Commands.arg(words, 10), 0) == Portions.amount(Commands.arg(words, 2), 0)
        and Portions.amount(Commands.arg(words, 11), 0) == Portions.amount(Commands.arg(words, 3), 0)
        and Portions.amount(Commands.arg(words, 12), 0) == Portions.amount(Commands.arg(words, 4), 0)
        and Portions.amount(Commands.arg(words, 13), 0) != Portions.amount(Commands.arg(words, 5), 0)
        and Portions.amount(Commands.arg(words, 14), 0) == Portions.amount(Commands.arg(words, 6), 0)
        and Portions.amount(Commands.arg(words, 15), 0) == Portions.amount(Commands.arg(words, 7), 0)
        and Portions.amount(Commands.arg(words, 16), 0) == 1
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
        has_prev: prev_ok,
        game_set: set_no,
        game_banked: banked,
        game_seed: seed,
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
}
snapshot : Model -> Str
snapshot = |model| {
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

restore : Str -> Model
restore = |text| {
    parts = Campaign.split(text)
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
expect lines(restore("power 500 1 1 1")) == ["Cost: $0.01", "Energy: 0.500 kWh", "Daily use: 0.500 kWh"]
expect restore_base("power bad") == update(init(0), 1, "power bad")
expect restore_base("power 1 2 3 4\nchallenge") == update(init(0), 1, "power 1 2 3 4\nchallenge")
expect restore_base("challenge") == init(0)
expect lines(restore("power 500 1 2 1")) == ["Cost: $0.01", "Energy: 1.000 kWh", "Daily use: 0.500 kWh"]
expect lines(restore("power 0.1 0.01 1 0")) == ["Cost: $0.00", "Energy: under 0.001 kWh", "Daily use: under 0.001 kWh"]
expect lines(restore("power 100 0 366 12")) == ["Cost: $0.00", "Energy: 0.000 kWh", "Daily use: 0.000 kWh"]
expect !restore("power 0 1 1 1").ok
expect !restore("power 100000 1 1 1").ok
expect !restore("power 0.01 1 1 1").ok
expect !restore("power 1 24.01 1 1").ok
expect !restore("power 1 1 0 1").ok
expect !restore("power 1 1 367 1").ok
expect !restore("power 1 1 1.1 1").ok
expect !restore("power 1 1 1 1000").ok
expect !restore("power 1 1 1 1.0001").ok
expect !restore("power 1 1 1").ok
expect snapshot(restore("power 1 2 3 4")) == "power 1.0 2.00 3 4.000"
expect snapshot(update(example(init(0)), 1, "power bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "power bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
semantic_view_ok : Model, Str -> Bool
semantic_view_ok = |m, expected| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and Str.contains(rendered, expected) and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_view_ok(init(0), "Goal: clear 8 power jobs")
expect semantic_view_ok(example(init(0)), "kWh")
expect semantic_view_ok(update(init(0), 1, "challenge"), "GOAL: exact cost")
expect Str.contains(stdio_view(update(init(0), 1, "challenge")), "Buttons:")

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
        snapshot(m3) == "power 1500.0 4.00 30 16.500" and
        snapshot(m4) == "power 100.0 24.00 30 20.000" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit format markers.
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
    legacy = restore("power 1500 4 30 16.5")
    legacy.ok and legacy == example(init(0))
}

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hints are final (undo cannot refund them);
## next/quit and snapshot restore work; the calculator and example
## are paused mid-job and clear the campaign only on success after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 10"), 1, "answer 140"), 1, "answer 2772"), 1, "answer 1440"), 1, "answer 2970"), 1, "answer 1643"), 1, "answer 2100"), 1, "answer 4473")
    won.game_status == 2 and won.game_level == 8 and won.game_score > 0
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
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and snapshot(m4) == snapshot(m3)
        and Str.contains(stdio_view(m1), "Buttons: + | +10 | +100 | - | -10 | -100 | answer | hint | score | quit")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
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
    legacy = restore("power 1500 4 30 16.5")
    m1.game_status == 1 and m1.game_level == 1
        and bare.game_level == 2 and bare.game_score == 125 and bare.game_streak == 1
        and hinted.game_level == 2 and hinted.game_score == 110
        and Str.contains(stdio_view(init(0)), "Buttons: challenge | example | presets | history | help")
        and Str.contains(view(init(0)), "Goal: clear 8 power jobs")
        and snapshot(init(0)) == ""
        and legacy.game_status == 0 and legacy.game_set == 0
        and snapshot(legacy) == "power 1500.0 4.00 30 16.500"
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
        and Str.contains(view(lost), "grade F")
        and retried.game_status == 1 and retried.game_level == 1
        and retried.game_lives == 3 and retried.game_score == 0 and retried.game_set == 0
        and update(lost, 1, "challenge").game_status == 1
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Arcade: perfect win scores 1980 (grade S); next banks it into the
## harder set 2, whose job 1 is 150 W, 10 h, 1 day, 11 cents = 17.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 10")
    m3 = update(m2, 1, "answer 140")
    m4 = update(m3, 1, "answer 2772")
    m5 = update(m4, 1, "answer 1440")
    m6 = update(m5, 1, "answer 2970")
    m7 = update(m6, 1, "answer 1643")
    m8 = update(m7, 1, "answer 2100")
    won = update(m8, 1, "answer 4473")
    harder = update(won, 1, "next")
    advanced = update(harder, 1, "answer 17")
    restored = restore(snapshot(advanced))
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
        and snapshot(restored) == snapshot(advanced)
        and update(won, 1, "challenge").game_score == 0
}

## Arcade: older 18-word game snapshot restores as set 1, banked 0,
## and re-snapshots in the current 20-word form round-tripping exactly.
expect {
    old = restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 1 1")
    old.game_status == 1 and old.game_level == 2 and old.game_score == 125
        and old.game_set == 0 and old.game_banked == 0 and !old.has_prev
        and !update(old, 1, "undo").ok
        and snapshot(restore(snapshot(old))) == snapshot(old)
}

## Arcade (ZI): the pick dial alone can win - 1/10/100 steps land
## exact - and undo takes back one pick change, then is spent.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 10")
    dialed = update(update(update(update(m2, 1, "+100"), 1, "+10"), 1, "+10"), 1, "+10")
    nudged = update(update(update(update(update(update(update(update(update(dialed, 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+"), 1, "+")
    committed = update(nudged, 1, "answer")
    stepped = update(m2, 1, "+100")
    undone = update(stepped, 1, "undo")
    spent = update(undone, 1, "undo")
    dialed.game_pick == 131 and nudged.game_pick == 140
        and committed.game_level == 3 and committed.game_score == 285
        and stepped.game_pick == 101 and stepped.has_prev
        and Str.contains(stdio_view(stepped), "| undo |")
        and undone.game_pick == 1 and !undone.has_prev
        and !spent.ok and snapshot(spent) == snapshot(undone)
        and update(m2, 1, "-100").game_pick == 1
        and !update(m2, 1, "-").ok
}

## Arcade (ZI): no oracle farming - a miss or hint cannot be undone,
## challenge/next cannot dodge a running job, quit forfeits progress,
## and enter <n> answers <n> instead of committing the pick.
expect {
    m1 = update(init(0), 1, "challenge")
    missed = update(m1, 1, "answer 11")
    miss_undo = update(missed, 1, "undo")
    hinted = update(m1, 1, "hint")
    hint_undo = update(hinted, 1, "undo")
    entered = update(m1, 1, "enter 10")
    quit_then = update(update(missed, 1, "quit"), 1, "challenge")
    missed.game_tries == 2 and Str.contains(missed.message, "within 10%")
        and !miss_undo.ok and miss_undo.game_tries == 2
        and snapshot(miss_undo) == snapshot(missed)
        and !hint_undo.ok and hint_undo.game_hints == 1
        and snapshot(hint_undo) == snapshot(hinted)
        and entered.game_level == 2 and entered.game_score == 125
        and !update(m1, 1, "challenge").ok and !update(m1, 1, "next").ok
        and quit_then.game_level == 1 and quit_then.game_score == 0
        and quit_then.game_lives == 3 and quit_then.game_tries == 3
}

## Arcade (ZI): every refusal is an ERROR with zero state change -
## mid-job calculator/example/workspace, bad answers, stray arguments.
expect {
    m1 = update(init(0), 1, "challenge")
    snap = snapshot(m1)
    !update(m1, 1, "power 1500 4 30 16.5").ok
        and snapshot(update(m1, 1, "power 1500 4 30 16.5")) == snap
        and !update(m1, 1, "example").ok
        and snapshot(update(m1, 1, "example")) == snap
        and !update(m1, 1, "preset save x").ok
        and snapshot(update(m1, 1, "preset save x")) == snap
        and !update(m1, 1, "answer 0").ok
        and snapshot(update(m1, 1, "answer 0")) == snap
        and !update(m1, 1, "answer 100000").ok
        and !update(m1, 1, "answer 1 2").ok
        and snapshot(update(m1, 1, "answer 1 2")) == snap
        and !update(m1, 1, "hint now").ok and !update(m1, 1, "quit now").ok
        and !update(m1, 1, "score now").ok and !update(m1, 1, "+ now").ok
        and snapshot(update(m1, 1, "quit now")) == snap
        and Str.starts_with(update(m1, 1, "example").message, "ERROR:")
        and Str.starts_with(update(m1, 1, "answer 0").message, "ERROR:")
}

## Arcade (ZI): a refused command after a win keeps the campaign and
## its bankable score; answering/hinting after the end is refused.
expect {
    won = restore("game 8 1980 3 3 4473 0 8 2 8 1610 3 3 1 0 7 1 0 0 0")
    bad = update(won, 1, "power bad")
    won.game_status == 2 and !bad.ok and snapshot(bad) == snapshot(won)
        and !update(won, 1, "answer 4473").ok
        and snapshot(update(won, 1, "answer 4473")) == snapshot(won)
        and !update(won, 1, "hint").ok
        and update(won, 1, "next").game_banked == 1980
        and Str.contains(stdio_view(won), "Buttons: next | challenge | score | quit | example | help")
        and Str.contains(stdio_view(won), "Buttons: next | challenge")
}

## Arcade (ZI): forged snapshots are rejected or neutralised - score
## beyond the perfect prefix, banked beyond finished sets, impossible
## status/lives, non-canonical numerals, and a prev record that tries
## to smuggle score through undo (campaign kept, undo dropped).
expect {
    forged_score = restore("game 8 999999 3 3 4473 0 8 2 8 0 3 3 1 0 8 1 0 0 0")
    forged_banked = restore("game 1 1980 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 0 1980")
    forged_status = restore("game 1 0 3 3 1 0 0 3 0 0 0 0 1 0 0 0 0 0 0")
    forged_words = restore("game 01 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 0 0")
    smuggled = restore("game 2 125 3 3 11 0 1 1 2 9999 3 3 1 0 1 1 1 0 0")
    legit_pick = restore("game 2 125 3 3 11 0 1 1 2 125 3 3 1 0 1 1 1 0 0")
    forged_score.game_status == 0 and forged_score.game_score == 0
        and forged_banked.game_status == 0
        and forged_status.game_status == 0
        and forged_words.game_status == 0
        and smuggled.game_status == 1 and smuggled.game_score == 125
        and !smuggled.has_prev and !update(smuggled, 1, "undo").ok
        and legit_pick.has_prev and update(legit_pick, 1, "undo").game_pick == 1
        and update(legit_pick, 1, "undo").game_score == 125
}

## Arcade (ZI): the seed varies the ladder (seed 1 job 1 is the set-2
## load) and rides in the snapshot as an additive 21st word; seed 0
## snapshots keep the exact 20-word form.
expect {
    seeded = update(init(1), 1, "challenge")
    cleared = update(seeded, 1, "answer 17")
    restored = restore(snapshot(cleared))
    plain = update(init(0), 1, "challenge")
    Str.contains(view(seeded), "150.0 W")
        and cleared.game_level == 2 and cleared.game_score == 125
        and restored.game_seed == 1 and restored.game_level == 2
        and snapshot(restored) == snapshot(cleared)
        and snapshot(plain) == "game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0 0 0"
}

## Arcade (ZI): sets past 4 keep changing instead of repeating - a
## set-5 win banks into set 6, whose job 1 is 450 W at 19 cents = 86.
expect {
    won5 = restore("game 8 9900 3 3 4473 0 8 2 8 9530 3 3 1 0 7 1 0 4 7920")
    set6 = update(won5, 1, "next")
    cleared = update(set6, 1, "answer 86")
    won5.game_status == 2 and set6.game_set == 5 and set6.game_banked == 9900
        and Str.contains(view(set6), "(set 6)")
        and Str.contains(view(set6), "450.0 W")
        and cleared.game_level == 2 and cleared.game_score == 10025
        and snapshot(restore(snapshot(cleared))) == snapshot(cleared)
}

## Arcade (ZI): hint and miss costs escalate by job, with proximity
## feedback; S-F grades span the full range and a loss caps at D.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 10")
    hinted = update(m1, 1, "hint")
    hint_cleared = update(hinted, 1, "answer 140")
    missed = update(m1, 1, "answer 1")
    Str.contains(hinted.message, "20 points")
        and hint_cleared.game_score == 265
        and missed.game_score == 110 and missed.game_tries == 2
        and Str.contains(missed.message, "-15 points")
        and Str.contains(missed.message, "Way off")
        and grade_for(1980, 0, 2) == "S" and grade_for(1500, 0, 2) == "A"
        and grade_for(1200, 0, 2) == "B" and grade_for(900, 0, 2) == "C"
        and grade_for(600, 0, 2) == "D" and grade_for(300, 0, 2) == "E"
        and grade_for(100, 0, 2) == "F" and grade_for(1500, 0, 3) == "D"
        and grade_for(500, 0, 3) == "E" and grade_for(0, 0, 3) == "F"
        and grade_for(3960, 1980, 2) == "S"
}
