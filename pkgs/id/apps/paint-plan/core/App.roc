import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import lib.RocText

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
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", [
    { id: "play", action: "play", label: "play" },
    { id: "answer", action: "answer", label: "answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "hint" },
    { id: "undo", action: "undo", label: "undo" },
    { id: "next", action: "next", label: "next" },
    { id: "quit", action: "quit", label: "quit" },
    { id: "reset", action: "reset", label: "reset" },
    { id: "help", action: "help", label: "help" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## example/reset/help are intercepted here (before the row dispatcher
## would run them sight-unseen) so extra words cannot wipe a setup or
## campaign (`reset now`), capitalized forms work, and `example`
## cannot act as a mid-job escape hatch to the calculator.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    trimmed = Str.trim(raw)
    first = lower_command(Commands.arg(Str.split_on(trimmed, " "), 0))
    if first == "example" or first == "reset" or first == "help" {
        dispatch_submit(model, Str.split_on(trimmed, " "))
    } else {
        Commands.dispatch_rows(model, raw, 160, "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })
    }
}

Model : {
    area : U64,
    coats : U64,
    coverage : U64,
    extra : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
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

title = "Paint Plan"
app_id = "paint-plan"
help = "Goal: clear 8 paint jobs buying the exact cans (S grade at 1750). Buttons: play answer + - hint undo next quit reset help. Jobs 7-8 allow 2 tries, the rest 3; hints cost 15 award points each and stay spent on a retry; undo only takes back a pick change. Or use the calculator: paint <area> <coats> <coverage> <extra>, e.g. paint 420 2 350 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    area: 0,
    coats: 0,
    coverage: 0,
    extra: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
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
example = |model| apply(Campaign.cleared(model), ["paint", "420", "2", "350", "10"])

## Capitalized / upper-case command words work too. Only the command
## word (and a workspace subcommand word) is folded; preset names and
## numbers keep their exact spelling.
lower_command : Str -> Str
lower_command = |w| if w == "Play" or w == "PLAY" { "play" } else if w == "Start" or w == "START" { "start" } else if w == "Begin" or w == "BEGIN" { "begin" } else if w == "Next" or w == "NEXT" { "next" } else if w == "Again" or w == "AGAIN" { "again" } else if w == "Answer" or w == "ANSWER" { "answer" } else if w == "Guess" or w == "GUESS" { "guess" } else if w == "Submit" or w == "SUBMIT" { "submit" } else if w == "Enter" or w == "ENTER" { "enter" } else if w == "Go" or w == "GO" { "go" } else if w == "Hint" or w == "HINT" { "hint" } else if w == "Clue" or w == "CLUE" { "clue" } else if w == "Up" or w == "UP" { "up" } else if w == "Right" or w == "RIGHT" { "right" } else if w == "More" or w == "MORE" { "more" } else if w == "Down" or w == "DOWN" { "down" } else if w == "Left" or w == "LEFT" { "left" } else if w == "Less" or w == "LESS" { "less" } else if w == "Score" or w == "SCORE" { "score" } else if w == "Quit" or w == "QUIT" { "quit" } else if w == "Stop" or w == "STOP" { "stop" } else if w == "Undo" or w == "UNDO" { "undo" } else if w == "Redo" or w == "REDO" { "redo" } else if w == "Preset" or w == "PRESET" { "preset" } else if w == "Presets" or w == "PRESETS" { "presets" } else if w == "History" or w == "HISTORY" { "history" } else if w == "Pin" or w == "PIN" { "pin" } else if w == "Compare" or w == "COMPARE" { "compare" } else if w == "Export" or w == "EXPORT" { "export" } else if w == "Paint" or w == "PAINT" { "paint" } else if w == "Example" or w == "EXAMPLE" { "example" } else if w == "Reset" or w == "RESET" { "reset" } else if w == "Help" or w == "HELP" { "help" } else if w == "Game" or w == "GAME" { "game" } else if w == "Save" or w == "SAVE" { "save" } else if w == "Load" or w == "LOAD" { "load" } else if w == "Del" or w == "DEL" { "del" } else if w == "Clear" or w == "CLEAR" { "clear" } else if w == "Csv" or w == "CSV" { "csv" } else if w == "Md" or w == "MD" { "md" } else if w == "Json" or w == "JSON" { "json" } else if w == "Graph" or w == "GRAPH" { "graph" } else if w == "W" { "w" } else if w == "D" { "d" } else if w == "S" { "s" } else if w == "A" { "a" } else if w == "B" { "b" } else { w }

normalized_words : List(Str) -> List(Str)
normalized_words = |words| {
    first = lower_command(Commands.arg(words, 0))
    List.map_with_index(words, |w, i| if i == 0 {
        first
    } else if i == 1 and (first == "preset" or first == "history" or first == "pin" or first == "export") {
        lower_command(w)
    } else {
        w
    })
}

## A workspace command after a win/loss clears the finished campaign
## only when it actually succeeds; a typo must not wipe the result.
workspace_command : Model, List(Str), (Model, List(Str) -> Model) -> Model
workspace_command = |model, words, handler| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: paused_text(model) }
    } else {
        result = handler(Campaign.cleared(model), words)
        if result.ok {
            result
        } else {
            { ..model, ok: Bool.False, message: result.message }
        }
    }
}

## Game commands route first. Mid-job the calculator and workspace are
## paused (game undo takes the `undo` word); after a win/loss, a
## successful calculator or workspace command clears the campaign.
## Every command checks its own arity: extra words never act.
dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, raw_words| {
    words = normalized_words(raw_words)
    match Commands.arg(words, 0) {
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
        "+" => adjust_pick(model, words, Bool.True)
        "up" => adjust_pick(model, words, Bool.True)
        "right" => adjust_pick(model, words, Bool.True)
        "more" => adjust_pick(model, words, Bool.True)
        "w" => adjust_pick(model, words, Bool.True)
        "d" => adjust_pick(model, words, Bool.True)
        "-" => adjust_pick(model, words, Bool.False)
        "down" => adjust_pick(model, words, Bool.False)
        "left" => adjust_pick(model, words, Bool.False)
        "less" => adjust_pick(model, words, Bool.False)
        "s" => adjust_pick(model, words, Bool.False)
        "a" => adjust_pick(model, words, Bool.False)
        "score" => if List.len(words) == 1 {
            { ..model, ok: Bool.True, message: Campaign.score_text(model) }
        } else {
            { ..model, ok: Bool.False, message: "Type score on its own." }
        }
        "quit" => quit_game(model, words)
        "stop" => quit_game(model, words)
        "undo" => if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type undo on its own." }
        } else if model.game_status != 0 and model.has_prev {
            game_undo(model)
        } else if model.game_status == 1 {
            { ..model, ok: Bool.False, message: "Nothing to undo. Undo only takes back a pick change (+ / -)." }
        } else {
            workspace_command(model, words, handle_undo)
        }
        "example" => if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type example on its own." }
        } else if model.game_status == 1 {
            { ..model, ok: Bool.False, message: paused_text(model) }
        } else {
            example(model)
        }
        "reset" => if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type reset on its own to clear everything; nothing was cleared." }
        } else {
            init(0)
        }
        "help" => if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type help on its own." }
        } else {
            { ..model, ok: Bool.True, message: "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}" }
        }
        "game" => { ..model, ok: Bool.False, message: "Snapshots are restored by the host, not typed as commands; nothing changed." }
        "preset" => workspace_command(model, words, handle_preset)
        "presets" => workspace_command(model, words, handle_presets)
        "history" => workspace_command(model, words, handle_history)
        "pin" => workspace_command(model, words, handle_pin)
        "compare" => workspace_command(model, words, handle_compare)
        "redo" => workspace_command(model, words, handle_redo)
        "export" => workspace_command(model, words, handle_export)
        _ => if model.game_status == 1 and List.len(words) == 1 and Commands.arg(words, 0) != "paint" {
            handle_answer(model, ["answer", Commands.arg(words, 0)])
        } else {
            apply(model, words)
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    area = Portions.amount(Commands.arg(words, 1), 2)
    coats = Portions.amount(Commands.arg(words, 2), 0)
    coverage = Portions.amount(Commands.arg(words, 3), 2)
    extra = Portions.amount(Commands.arg(words, 4), 0)
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: paused_text(model) }
    } else if List.any(words, |w| lower_command(w) == "game") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Snapshots are restored by the host, not typed as commands; nothing changed." }
    } else if Commands.arg(words, 0) != "paint" {
        { ..model, ok: Bool.False, extra_lines: [], message: "Unknown command '${Commands.arg(words, 0)}'. ${help}" }
    } else if List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use paint <area> <coats> <coverage> <extra>, e.g. paint 420 2 350 10. Nothing changed." }
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use an area and coverage from 0.01 to 999999.99." }
    } else if coats < 1 or coats > 10 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 10 whole coats." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole extra percentage from 0 to 100." }
    } else {
        next = { ..Campaign.cleared(model), area, coats, coverage, extra, ok: Bool.True, extra_lines: [], message: "Measure area and coverage in the same square units." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_base(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        area = Portions.amount(Commands.arg(words, 1), 2)
        coats = Portions.amount(Commands.arg(words, 2), 0)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        extra = Portions.amount(Commands.arg(words, 4), 0)
        if Commands.arg(words, 0) == "paint" and List.len(words) == 5 and area != 0 and area != Portions.invalid and coverage != 0 and coverage != Portions.invalid and coats >= 1 and coats <= 10 and extra <= 100 {
            { ..model, area, coats, coverage, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_base(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot_base(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${RocText.zero_pad(n % 100, 2)}" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.coverage == 0 {
        []
    } else {
        needed = m.area * m.coats * (100 + m.extra)
        per_can = m.coverage * 100
        cans = (needed + per_can - 1) / per_can
        left = cans * per_can - needed
        buy = if cans == 1 { "Buy 1 can" } else { "Buy ${cans.to_str()} cans" }
        [
            buy,
            "Area with extra: ${area_text(needed)}",
            "Coverage left: ${area_text(left)}",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Area and coverage enter as hundredths. Retain ten-thousandths through
## the percentage adjustment. The largest requirement is less than 2e11.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

snapshot_base : Model -> Str
snapshot_base = |m| if m.coverage == 0 { "" } else {
    "paint ${hundredths(m.area)} ${m.coats.to_str()} ${hundredths(m.coverage)} ${m.extra.to_str()}"
}

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "paint ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating paint jobs, exact answers only: too low leaves bare
## patches, too high wastes cans. Cans needed is area x coats x
## (1 + extra%) / coverage, rounded up. Three tries per job (two on
## jobs 7-8), three lives per campaign, hints shave the award and stay
## spent across a life-loss retry, and undo only takes back a pick
## change - never a hint, a miss, a life, or a result. Losing a life
## does not reveal the answer. Winning and pressing next replays with
## one fewer life; losing and pressing next restarts at score 0 (no
## banking, no extra punishment). The seed is not stored in snapshots,
## so the job set is fixed and deterministic by design.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator, example
## and workspace are paused mid-job (quit first) so they can never act
## as an exact-answer oracle; after a win/loss a successful calculator
## or workspace command clears the campaign, a failed one preserves it.
## The Buttons row and Panel actions carry verbatim commands, the same
## ones the text box and terminal drive.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: 120 sq units, 1 coat, cans cover 40 each, 0% extra. How many cans?" } else if level == 2 { "Job 2: 180 sq units, 2 coats, cans cover 90 each, 0% extra. How many cans?" } else if level == 3 { "Job 3: 250 sq units, 2 coats, cans cover 100 each, 10% extra. Cans?" } else if level == 4 { "Job 4: 300 sq units, 2 coats, cans cover 80 each, 10% extra. Cans?" } else if level == 5 { "Job 5: 84.5 sq units, 2 coats, cans cover 15.5 each, 20% extra. Cans?" } else if level == 6 { "Job 6: 500 sq units, 3 coats, cans cover 120 each, 20% extra. Cans?" } else if level == 7 { "Job 7: 900 sq units, 2 coats, cans cover 85 each, 15% extra. Cans?" } else if level == 8 { "Job 8: 3600 sq units, 3 coats, cans cover 350 each, 20% extra. How many cans?" } else { "" }

job_answer : U64 -> U64
job_answer = |level| if level == 1 { 3 } else if level == 2 { 4 } else if level == 3 { 6 } else if level == 4 { 9 } else if level == 5 { 14 } else if level == 6 { 15 } else if level == 7 { 25 } else if level == 8 { 38 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "cans" } else if level == 2 { "cans" } else if level == 3 { "cans" } else if level == 4 { "cans" } else if level == 5 { "cans" } else if level == 6 { "cans" } else if level == 7 { "cans" } else if level == 8 { "cans" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Coverage needed is area x coats: 120 x 1." } else if level == 2 { "Area x coats: 180 x 2." } else if level == 3 { "Area x coats first: 250 x 2." } else if level == 4 { "Area x coats first: 300 x 2." } else if level == 5 { "Area x coats first: 84.5 x 2." } else if level == 6 { "Area x coats first: 500 x 3." } else if level == 7 { "Area x coats first: 900 x 2." } else if level == 8 { "Area x coats first: 3600 x 3." } else { "" }
} else if which == 2 {
    if level == 1 { "No extra, so you need 120 sq units of coverage." } else if level == 2 { "No extra, so you need 360 sq units of coverage." } else if level == 3 { "Add 10% extra: 500 x 1.10 = 550 sq units." } else if level == 4 { "Add 10% extra: 600 x 1.10 = 660 sq units." } else if level == 5 { "Add 20% extra: 169 x 1.20 = 202.8 sq units." } else if level == 6 { "Add 20% extra: 1500 x 1.20 = 1800 sq units." } else if level == 7 { "Add 15% extra: 1800 x 1.15 = 2070 sq units." } else if level == 8 { "Add 20% extra: 10800 x 1.20 = 12960 sq units." } else { "" }
} else {
    if level == 1 { "Divide 120 by 40 per can; no rounding needed." } else if level == 2 { "Divide 360 by 90; no rounding needed." } else if level == 3 { "Divide 550 by 100 and round up - part cans still need a can." } else if level == 4 { "Divide 660 by 80 and round up." } else if level == 5 { "Divide 202.8 by 15.5 and round up." } else if level == 6 { "Divide 1800 by 120; it comes out exact." } else if level == 7 { "Divide 2070 by 85 and round up." } else if level == 8 { "Divide 12960 by 350 and round up - check the exact multiple." } else { "" }
}

paused_text : Model -> Str
paused_text = |m| "The calculator and workspace are paused during job ${m.game_level.to_str()}/8 - answer, hint, undo, or quit first."

tries_for : U64 -> U64
tries_for = |level| if level >= 7 { 2 } else { 3 }

grade_text : U64 -> Str
grade_text = |score| if score >= 1750 { "S" } else if score >= 1450 { "A" } else if score >= 1050 { "B" } else { "C" }

## Undo is for fat-fingered pick changes only. If anything else changed
## since the saved state (a hint was read, a try/life/score was spent,
## or the campaign ended), undo refuses: refunding any of those would
## make hints and misses free and resurrect wins and losses.
game_undo : Model -> Model
game_undo = |m| {
    if m.prev_level == m.game_level and m.prev_score == m.game_score and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak and m.prev_status == m.game_status {
        back = Campaign.undone(m)
        { ..back, ok: Bool.True, message: "Undid the pick change. Pick: ${back.game_pick.to_str()} ${job_unit(back.game_level)}. ${Campaign.score_text(back)}" }
    } else {
        { ..m, ok: Bool.False, message: "Undo only takes back a pick change (+ / -). Hints, tries, lives, score and results stand." }
    }
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    if m.game_status == 2 {
        lives = if m.game_lives > 1 { m.game_lives - 1 } else { 1 }
        tries = if m.game_lives > 1 { 3 } else { 2 }
        lives_word = if lives == 1 { "life" } else { "lives" }
        { ..started,
            game_lives: lives,
            game_tries: tries,
            ok: Bool.True,
            message: "Harder replay: same 8 jobs, only ${lives.to_str()} ${lives_word} this time, score reset to 0. Goal: clear 8/8, S grade at 1750. Job 1/8: + / - sets your pick, answer commits it (or answer <n>).",
        }
    } else if m.game_status == 3 {
        { ..started,
            ok: Bool.True,
            message: "Retry: score reset to 0 (nothing banked), 3 lives restored. Goal: clear 8/8, S grade at 1750. Job 1/8: + / - sets your pick, answer commits it (or answer <n>).",
        }
    } else {
        { ..started,
            ok: Bool.True,
            message: "Goal: clear 8/8 jobs, S grade at 1750. Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
        }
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
    { ..m, ok: Bool.False, message: "Type quit on its own; nothing was left." }
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = Campaign.cleared(m)
    outcome = if m.game_status == 2 {
        "Won 8/8 with ${m.game_score.to_str()} points, grade ${grade_text(m.game_score)}."
    } else if m.game_status == 3 {
        "Lost on job ${m.game_level.to_str()}/8 with ${m.game_score.to_str()} points."
    } else {
        "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}."
    }
    { ..cleared,
        ok: Bool.True,
        message: "${outcome} Your calculation and workspace are kept. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), Bool -> Model
adjust_pick = |model, words, up| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type + or - on its own to move the pick." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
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
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award, even at score 0, and stays spent if you lose a life and retry.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact count." }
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
        tries_note = if level + 1 >= 7 { " and allows only 2 tries" } else { "" }
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points, grade ${grade_text(score)}! Type next for a harder replay (one fewer life), quit to keep your calculation, or reset to clear everything.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(level + 1),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder${tries_note}.",
            }
        }
    } else {
        tries = model.game_tries - 1
        deducted = if model.game_score >= 10 { 10 } else { model.game_score }
        score = model.game_score - deducted
        deducted_text = if deducted == 0 { "No points to deduct" } else { "-${deducted.to_str()} points" }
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
                message: "${miss} ${deducted_text}, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(level),
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} ${deducted_text}. Out of tries - that costs a life; ${lives.to_str()} left. The exact answer stays hidden, spent hints stay spent, and the streak resets. Retry job ${level.to_str()}/8.",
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
                message: "${miss} ${deducted_text}. Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry (score resets, nothing banked) or reset to clear everything.",
            }
        }
    }
}

button_row = "Buttons: play answer + - hint undo next quit reset help"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Goal: clear 8/8 jobs buying the exact cans. Grade S at 1750, A at 1450, B at 1050.",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - running out of tries ends the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}. Grade: ${grade_text(m.game_score)} (S at 1750).",
            "Type next for a harder replay with one fewer life, quit to keep your calculation, or reset to clear everything.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Cleared ${(m.game_level - 1).to_str()}/8 jobs. Final score: ${m.game_score.to_str()}. Grade: incomplete.",
            "Type next to retry the campaign (score resets to 0, nothing banked), quit to keep your calculation, or reset to clear everything.",
        ]
    } else {
        [
            "Goal: clear 8 paint jobs - buy the exact cans, no shortage, no waste. Grade S at 1750.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator/workspace rows untouched while idle
## (records stay exact), game rows plus the button row during/after a
## campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

## Snapshot forgery guard, on top of the kit's shape check. A restored
## campaign must be a state play can actually reach: level 1-8, lives
## and tries within their caps, hints 0-3, pick 1-999, streak bounded
## by jobs cleared, status consistent with level/lives/tries, and
## score no more than the maximum awards for the jobs already cleared
## (legacy maxima, so snapshots from the earlier 3-try jobs 7-8 still
## restore). The saved undo state is checked the same way when present.
## A segment in an unrecognized shape defers to the kit check alone, so
## legacy restores keep working.
max_score_before : U64 -> U64
max_score_before = |level| if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else if level == 8 { 1610 } else { 0 }

game_state_ok : U64, U64, U64, U64, U64, U64, U64, U64 -> Bool
game_state_ok = |level, score, lives, tries, pick, hints, streak, status| {
    level >= 1 and level <= 8 and pick >= 1 and pick <= 999 and hints <= 3 and lives <= 3 and tries <= 3 and (
        if status == 1 {
            lives >= 1 and tries >= 1 and streak < level and score <= max_score_before(level)
        } else if status == 2 {
            level == 8 and lives >= 1 and tries >= 1 and streak >= 1 and streak <= 8 and score <= 1980
        } else if status == 3 {
            lives == 0 and tries == 0 and streak == 0 and score <= max_score_before(level)
        } else {
            Bool.False
        }
    )
}

game_field : List(Str), U64 -> U64
game_field = |words, idx| Portions.amount(Commands.arg(words, idx), 0)

game_valid : List(Str) -> Bool
game_valid = |words| {
    offset = if Commands.arg(words, 0) == "game" { 1 } else { 0 }
    len = List.len(words)
    if !Campaign.valid_words(words, 999) {
        Bool.False
    } else if len != offset + 16 and len != offset + 17 {
        Bool.True
    } else {
        current_ok = game_state_ok(game_field(words, offset), game_field(words, offset + 1), game_field(words, offset + 2), game_field(words, offset + 3), game_field(words, offset + 4), game_field(words, offset + 5), game_field(words, offset + 6), game_field(words, offset + 7))
            and game_field(words, offset) != Portions.invalid
            and game_field(words, offset + 1) != Portions.invalid
        prev_ok = if len == offset + 16 {
            Bool.True
        } else if game_field(words, offset + 16) == 0 {
            Bool.True
        } else if game_field(words, offset + 16) == 1 {
            game_field(words, offset + 15) == 1
                and game_state_ok(game_field(words, offset + 8), game_field(words, offset + 9), game_field(words, offset + 10), game_field(words, offset + 11), game_field(words, offset + 12), game_field(words, offset + 13), game_field(words, offset + 14), game_field(words, offset + 15))
        } else {
            Bool.False
        }
        current_ok and prev_ok
    }
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, message: Campaign.score_text(read) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))

## Oracles: exact multiples, the smallest positive excess and maximum inputs.
expect lines(example(init(0))) == ["Buy 3 cans", "Area with extra: 924.00", "Coverage left: 126.00"]
expect lines(restore("paint 350 1 350 0")) == ["Buy 1 can", "Area with extra: 350.00", "Coverage left: 0.00"]
expect lines(restore("paint 0.01 1 0.01 1")) == ["Buy 2 cans", "Area with extra: 0.0101", "Coverage left: 0.0099"]
expect lines(restore("paint 999999.99 10 0.01 100")) == ["Buy 1999999980 cans", "Area with extra: 19999999.80", "Coverage left: 0.00"]
expect !restore("paint 0 1 350 0").ok
expect !restore("paint 1 1 0 0").ok
expect !restore("paint 1 0 1 0").ok
expect !restore("paint 1 11 1 0").ok
expect !restore("paint 1 1 350 101").ok
expect !restore("paint 10.001 1 90 0").ok
expect !restore("paint 10 1.5 90 0").ok
expect !restore("paint 10 1 90 1.5").ok
expect !restore("paint 1000000 1 90 0").ok
expect snapshot(restore("paint 1.5 1 3 20")) == "paint 1.50 1 3.00 20"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Paint Plan")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "preset save bath")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load bath")
    m6 = update(m5, 1, "preset del bath")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "paint 350.00 1 350.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "bath:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load bath").ok
        and restore("paint 420 2 350 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 paint 420.00 2 350.00 10")
        and Str.contains(Commands.arg(lines(h), 1), "#1 paint 350.00 1 350.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "paint 350.00 1 350.00 0"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "paint 350.00 1 350.00 0"
        and r2.ok and snapshot(r2) == "paint 420.00 2 350.00 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save living")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:paint-plan:preset:living")
}

## Challenge campaign: exact answers clear all 8 jobs and win. Answers
## derive from ceil(area x coats x (1+extra%) / coverage) per job;
## perfect awards are 125+160+195+230+265+300+310+345 = 1930 (jobs
## 7-8 allow only 2 tries, so their unused-try bonus is 25, not 50).
## Misses cost tries then lives; next after a win is a harder replay,
## and failed commands after a win preserve the result.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 3"), 1, "answer 4"), 1, "answer 6"), 1, "answer 9"), 1, "answer 14"), 1, "answer 15"), 1, "answer 25"), 1, "answer 38")
    harder = update(won, 1, "next")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1930
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Grade: S")
        and harder.game_status == 1 and harder.game_level == 1 and harder.game_score == 0 and harder.game_lives == 2
        and Str.contains(harder.message, "Harder replay")
        and !update(won, 1, "undo").ok and update(won, 1, "undo").game_status == 2
        and !update(won, 1, "preset load nosuch").ok and update(won, 1, "preset load nosuch").game_status == 2
        and !update(won, 1, "paint 1 2").ok and update(won, 1, "paint 1 2").game_score == 1930
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and update(won, 1, "paint 420 2 350 10").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    picked = update(update(m1, 1, "+"), 1, "+")
    pick_undone = update(picked, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and Str.contains(m2.message, "No points to deduct")
        and picked.game_pick == 3 and update(picked, 1, "answer").game_level == 2
        and pick_undone.ok and pick_undone.game_pick == 2
        and update(m1, 1, "3").game_level == 2
        and Str.contains(view(m1), "Buttons: play answer + - hint undo next quit reset help")
        and Str.contains(view(m1), "Goal: clear 8/8")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    lost = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    retry = update(lost, 1, "next")
    Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and !Str.contains(m4.message, "exact answer was")
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade: incomplete")
        and !update(lost, 1, "undo").ok and update(lost, 1, "undo").game_status == 3
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}
expect {
    m1 = update(example(init(0)), 1, "play")
    paused = update(m1, 1, "paint 120 1 40 0")
    ws_paused = update(m1, 1, "history")
    example_paused = update(m1, 1, "example")
    !paused.ok and paused.game_status == 1 and paused.game_level == 1
        and !ws_paused.ok and ws_paused.game_status == 1
        and !example_paused.ok and example_paused.game_status == 1
        and !update(m1, 1, "reset now").ok and update(m1, 1, "reset now").game_status == 1
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "+ now").ok and update(m1, 1, "+ now").game_pick == 1
        and !update(m1, 1, "score now").ok and update(m1, 1, "score now").game_status == 1
        and Str.starts_with(snapshot(m1), "paint 420.00 2 350.00 10 game 1 0 3 3 1 0 0 1 ")
        and restore(snapshot(m1)).game_status == 1
        and snapshot(restore(snapshot(m1))) == snapshot(m1)
        and snapshot(example(init(0))) == "paint 420.00 2 350.00 10"
        and restore("paint 420 2 350 10") == example(init(0))
}

## Regression: capitalized commands work, extra words never act,
## unknown/invalid input is explained and spends no try, enter/go
## commit the number they are given instead of ignoring it.
expect {
    m1 = update(init(0), 1, "Play")
    m2 = update(m1, 1, "ANSWER 3")
    calc = update(init(0), 1, "Paint 350 1 350 0")
    entered = update(update(init(0), 1, "play"), 1, "enter 3")
    went = update(update(init(0), 1, "play"), 1, "go")
    m1.game_status == 1 and m2.game_level == 2
        and snapshot(calc) == "paint 350.00 1 350.00 0"
        and entered.game_level == 2 and went.game_tries == 2
        and !update(calc, 1, "reset now").ok and snapshot(update(calc, 1, "reset now")) == "paint 350.00 1 350.00 0"
        and snapshot(update(calc, 1, "RESET")) == ""
        and update(m1, 1, "HELP").game_status == 1
        and !update(init(0), 1, "banana").ok and Str.contains(update(init(0), 1, "banana").message, "Unknown command")
        and !update(init(0), 1, "paint 1 2").ok
        and !update(m1, 1, "banana").ok and update(m1, 1, "banana").game_tries == 3
        and !update(m1, 1, "1000").ok and update(m1, 1, "1000").game_tries == 3
        and !update(m1, 1, "answer 3 extra").ok and update(m1, 1, "answer 3 extra").game_tries == 3
}

## Regression: hints are never free - three hints shave 45 off the
## award (125-45=80), a spent hint survives a life-loss retry, and
## undo cannot refund a miss.
expect {
    hinted = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint")
    cleared = update(hinted, 1, "answer 3")
    retry = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "answer 1"), 1, "answer 1")
    retry2 = update(retry, 1, "answer 1")
    missed = update(update(init(0), 1, "play"), 1, "answer 1")
    cleared.game_level == 2 and cleared.game_score == 80 and cleared.game_hints == 0
        and retry2.game_lives == 2 and retry2.game_hints == 1 and retry2.game_tries == 3
        and Str.contains(retry2.message, "stay spent")
        and !update(missed, 1, "undo").ok and update(missed, 1, "undo").game_tries == 2
}

## Regression: jobs 7-8 allow only 2 tries, and each win makes the
## next replay harder (3 lives, then 2, then 1).
expect {
    job7 = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 3"), 1, "answer 4"), 1, "answer 6"), 1, "answer 9"), 1, "answer 14"), 1, "answer 15")
    won = update(update(job7, 1, "answer 25"), 1, "answer 38")
    harder = update(won, 1, "next")
    won2 = update(update(update(update(update(update(update(update(harder, 1, "answer 3"), 1, "answer 4"), 1, "answer 6"), 1, "answer 9"), 1, "answer 14"), 1, "answer 15"), 1, "answer 25"), 1, "answer 38")
    job7.game_level == 7 and job7.game_tries == 2
        and won.game_score == 1930 and harder.game_lives == 2
        and won2.game_status == 2 and update(won2, 1, "next").game_lives == 1
}

## Regression: losing banks nothing on retry, and quit keeps the
## calculation and workspace while reporting the outcome.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "answer 3")
    lost = update(update(update(update(update(update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    retry = update(lost, 1, "next")
    quit = update(update(example(init(0)), 1, "play"), 1, "quit")
    lost.game_status == 3 and lost.game_score == 35
        and retry.game_status == 1 and retry.game_score == 0 and retry.game_lives == 3 and retry.game_level == 1
        and quit.game_status == 0 and snapshot(quit) == "paint 420.00 2 350.00 10"
}

## Regression: forged snapshot segments (impossible score, level,
## lives, status, streak) restore no campaign, a typed snapshot
## segment is not a command, and legacy game snapshots still restore.
expect {
    typed = update(init(0), 1, "paint 420 2 350 10 game 8 1585 3 2 38 0 7 1")
    restore("paint 420.00 2 350.00 10 game 8 999999 3 3 38 0 7 1 8 1585 3 2 1 0 7 1 1").game_status == 0
        and restore("paint 420.00 2 350.00 10 game 9 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("paint 420.00 2 350.00 10 game 1 0 99 3 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 0
        and restore("paint 420.00 2 350.00 10 game 1 0 3 3 3 0 0 2 1 0 3 3 1 0 0 1 1").game_status == 0
        and restore("paint 420.00 2 350.00 10 game 2 125 3 3 1 0 99 1 1 0 3 3 3 0 0 1 1").game_status == 0
        and restore("paint 420.00 2 350.00 10 game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0").game_status == 1
        and restore("paint 420.00 2 350.00 10 game 8 1980 3 3 38 0 8 2 8 1610 3 3 1 0 7 1 1").game_status == 2
        and !typed.ok and typed.game_status == 0 and snapshot(typed) == ""
}

## Regression: capitalized workspace subcommands work and preset
## names keep their case.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "preset SAVE Bath")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "preset LOAD Bath")
    m2.ok and m4.ok and snapshot(m4) == "paint 350.00 1 350.00 0"
        and update(m4, 1, "pin A").ok
        and update(m4, 1, "export CSV").ok
        and update(m4, 1, "History CLEAR").ok
}
