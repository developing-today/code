import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
import lib.RocText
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

## Panel actions mirror the text Buttons row exactly: only commands
## that are live in the current state, each action verbatim.
layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", button_actions(model))

button_actions : Model -> List({ id : Str, action : Str, label : Str })
button_actions = |model| {
    if model.game_status == 1 {
        plused = if model.game_pick < 999 {
            [{ id: "plus", action: "+", label: "+" }]
        } else {
            []
        }
        minused = if model.game_pick > 1 {
            List.append(plused, { id: "minus", action: "-", label: "-" })
        } else {
            plused
        }
        base = List.append(minused, { id: "answer", action: "answer", label: "answer" })
        hinted = if model.game_hints < 3 {
            List.append(base, { id: "hint", action: "hint", label: "hint" })
        } else {
            base
        }
        undone = if undoable(model) {
            List.append(hinted, { id: "undo", action: "undo", label: "undo" })
        } else {
            hinted
        }
        List.append(List.append(undone, { id: "quit", action: "quit", label: "quit" }), { id: "help", action: "help", label: "help" })
    } else if model.game_status == 2 or model.game_status == 3 {
        [
            { id: "next", action: "next", label: "next" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "reset", action: "reset", label: "reset" },
            { id: "help", action: "help", label: "help" },
        ]
    } else {
        [
            { id: "play", action: "play", label: "play" },
            { id: "example", action: "example", label: "example" },
            { id: "help", action: "help", label: "help" },
            { id: "reset", action: "reset", label: "reset" },
        ]
    }
}

## Undo is live only for a pure pick change (see game_undo).
undoable : Model -> Bool
undoable = |m| m.game_status == 1 and m.has_prev and m.prev_pick != m.game_pick and m.prev_level == m.game_level and m.prev_score == m.game_score and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak and m.prev_status == m.game_status

## Loud refusal: message and ok flag change, nothing else does.
refuse : Model, Str -> Model
refuse = |model, msg| { ..model, ok: Bool.False, message: "ERROR: ${msg}" }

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
    game_seed : U64,
    hint_debt : U64,
}

title = "Paint Plan"
app_id = "paint-plan"
help = "Goal: clear 8 paint jobs buying the exact cans (S grade at 1750, F below 400). The Buttons row lists the commands live right now, e.g. [play]. Jobs 7-8 allow 2 tries, the rest 3; hints cost 15 award points each, stay spent on a retry, and any unpaid hint cost becomes debt (capped at 90) that survives quit, reset and loss and is repaid from later awards; undo only takes back a pick change. Quitting, resetting or finishing a campaign deals a new job set next time. Or use the calculator: paint <area> <coats> <coverage> <extra>, e.g. paint 420 2 350 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

## Seed 0 is the legacy job set; other seeds pick one of four job-set
## variants (seed % 4), so answers are not one memorisable list.
init : U64 -> Model
init = |seed| {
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
    game_seed: seed % 4,
    hint_debt: 0,
}

example : Model -> Model
example = |model| apply(cleared_model(model), ["paint", "420", "2", "350", "10"])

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
        refuse(model, paused_text(model))
    } else {
        result = handler(cleared_model(model), words)
        if result.ok {
            result
        } else {
            refuse(model, result.message)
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
            refuse(model, "Type score on its own.")
        }
        "quit" => quit_game(model, words)
        "stop" => quit_game(model, words)
        "undo" => if List.len(words) != 1 {
            refuse(model, "Type undo on its own.")
        } else if model.game_status != 0 and model.has_prev {
            game_undo(model)
        } else if model.game_status == 1 {
            refuse(model, "Nothing to undo. Undo only takes back a pick change (+ / -).")
        } else {
            workspace_command(model, words, handle_undo)
        }
        "example" => if List.len(words) != 1 {
            refuse(model, "Type example on its own.")
        } else if model.game_status == 1 {
            refuse(model, paused_text(model))
        } else {
            example(model)
        }
        "reset" => if List.len(words) != 1 {
            refuse(model, "Type reset on its own to clear everything; nothing was cleared.")
        } else {
            reset_model(model)
        }
        "help" => if List.len(words) != 1 {
            refuse(model, "Type help on its own.")
        } else {
            { ..model, ok: Bool.True, message: "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}" }
        }
        "game" => refuse(model, "Snapshots are restored by the host, not typed as commands; nothing changed.")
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
        refuse(model, paused_text(model))
    } else if List.any(words, |w| lower_command(w) == "game" or lower_command(w) == "seed" or lower_command(w) == "debt") {
        refuse(model, "Snapshots are restored by the host, not typed as commands; nothing changed.")
    } else if Commands.arg(words, 0) != "paint" {
        refuse(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
    } else if List.len(words) != 5 {
        refuse(model, "Use paint <area> <coats> <coverage> <extra>, e.g. paint 420 2 350 10. Nothing changed.")
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        refuse(model, "Use an area and coverage from 0.01 to 999999.99.")
    } else if coats < 1 or coats > 10 {
        refuse(model, "Choose 1 to 10 whole coats.")
    } else if extra > 100 {
        refuse(model, "Choose a whole extra percentage from 0 to 100.")
    } else {
        next = { ..cleared_model(model), area, coats, coverage, extra, ok: Bool.True, extra_lines: [], message: "Measure area and coverage in the same square units." }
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
        { ..init(model.game_seed), hint_debt: model.hint_debt, workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        area = Portions.amount(Commands.arg(words, 1), 2)
        coats = Portions.amount(Commands.arg(words, 2), 0)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        extra = Portions.amount(Commands.arg(words, 4), 0)
        if Commands.arg(words, 0) == "paint" and List.len(words) == 5 and area != 0 and area != Portions.invalid and coverage != 0 and coverage != Portions.invalid and coats >= 1 and coats <= 10 and extra <= 100 {
            { ..model, area, coats, coverage, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(model.game_seed), hint_debt: model.hint_debt, workspace, ok: Bool.True, extra_lines: [], message: msg }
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
## does not reveal the answer. Seed 0 deals the legacy job set; seeds
## 1-3 scale every area by +10/+20/+30%, so no single memorised answer
## list works. Finishing, quitting or resetting a campaign advances
## the variant, so the next campaign is never the set just farmed.
## Unpaid hint cost (quit/reset/loss mid-job) becomes hint debt,
## capped at 90, repaid from later awards; it survives every exit.
## Winning and pressing next replays a new set with one fewer life;
## losing and pressing next retries a new set at score 0 with 3 lives.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator, example
## and workspace are paused mid-job (quit first) so they can never act
## as an exact-answer oracle; after a win/loss a successful calculator
## or workspace command clears the campaign, a failed one preserves it.
## The Buttons row and Panel actions are state-aware and carry verbatim
## bracketed commands, the same ones the text box and terminal drive.

cap_debt : U64 -> U64
cap_debt = |n| if n > 90 { 90 } else { n }

next_variant : U64 -> U64
next_variant = |variant| (variant + 1) % 4

## Clearing a finished campaign (calculator/workspace/example) deals a
## new job set next time; clearing while idle keeps the variant. Hint
## debt is never cleared here.
cleared_model : Model -> Model
cleared_model = |m| {
    cleared = Campaign.cleared(m)
    if m.game_status == 2 or m.game_status == 3 {
        { ..cleared, game_seed: next_variant(m.game_seed) }
    } else {
        cleared
    }
}

## Reset clears calculation, workspace and campaign, but unpaid hints
## become debt and a campaign in progress deals a new set next time,
## so reset is never a free hint/memorisation escape.
reset_model : Model -> Model
reset_model = |m| {
    debt = cap_debt(m.hint_debt + if m.game_status == 1 { 15 * m.game_hints } else { 0 })
    variant = if m.game_status == 0 { m.game_seed } else { next_variant(m.game_seed) }
    debt_note = if debt > 0 { " Hint debt of ${debt.to_str()} points carries over and is repaid from later awards." } else { "" }
    { ..init(variant), hint_debt: debt, message: "Reset. ${help}${debt_note}" }
}

## Job parameters in hundredths. Variant v scales the area by
## (10 + v) / 10; variant 0 is byte-for-byte the legacy prompts.
job_area_h : U64 -> U64
job_area_h = |level| if level == 1 { 12000 } else if level == 2 { 18000 } else if level == 3 { 25000 } else if level == 4 { 30000 } else if level == 5 { 8450 } else if level == 6 { 50000 } else if level == 7 { 90000 } else if level == 8 { 360000 } else { 0 }

job_coats : U64 -> U64
job_coats = |level| if level == 1 { 1 } else if level == 6 or level == 8 { 3 } else if level >= 2 and level <= 7 { 2 } else { 0 }

job_coverage_h : U64 -> U64
job_coverage_h = |level| if level == 1 { 4000 } else if level == 2 { 9000 } else if level == 3 { 10000 } else if level == 4 { 8000 } else if level == 5 { 1550 } else if level == 6 { 12000 } else if level == 7 { 8500 } else if level == 8 { 35000 } else { 0 }

job_extra : U64 -> U64
job_extra = |level| if level == 3 or level == 4 { 10 } else if level == 7 { 15 } else if level == 5 or level == 6 or level == 8 { 20 } else { 0 }

job_area_variant_h : U64, U64 -> U64
job_area_variant_h = |level, variant| job_area_h(level) * (10 + variant) / 10

trim_hundredths : U64 -> Str
trim_hundredths = |n| if n % 100 == 0 {
    (n / 100).to_str()
} else if n % 10 == 0 {
    "${(n / 100).to_str()}.${((n % 100) / 10).to_str()}"
} else {
    hundredths(n)
}

## Ten-thousandths with trailing zeros trimmed (hint totals).
trim_tt : U64 -> Str
trim_tt = |n| if n % 10000 == 0 {
    (n / 10000).to_str()
} else if n % 1000 == 0 {
    "${(n / 10000).to_str()}.${((n % 10000) / 1000).to_str()}"
} else if n % 100 == 0 {
    "${(n / 10000).to_str()}.${RocText.zero_pad((n % 10000) / 100, 2)}"
} else if n % 10 == 0 {
    "${(n / 10000).to_str()}.${RocText.zero_pad((n % 10000) / 10, 3)}"
} else {
    area_text(n)
}

job_prompt : U64, U64 -> Str
job_prompt = |level, variant| {
    coats = job_coats(level)
    coat_word = if coats == 1 { "coat" } else { "coats" }
    "Job ${level.to_str()}: ${trim_hundredths(job_area_variant_h(level, variant))} sq units, ${coats.to_str()} ${coat_word}, cans cover ${trim_hundredths(job_coverage_h(level))} each, ${job_extra(level).to_str()}% extra. How many cans?"
}

job_answer : U64, U64 -> U64
job_answer = |level, variant| {
    needed = job_area_variant_h(level, variant) * job_coats(level) * (100 + job_extra(level))
    per_can = job_coverage_h(level) * 100
    (needed + per_can - 1) / per_can
}

job_unit : U64 -> Str
job_unit = |level| if level >= 1 and level <= 8 { "cans" } else { "" }

job_hint : U64, U64, U64 -> Str
job_hint = |level, variant, which| {
    area = job_area_variant_h(level, variant)
    coats = job_coats(level)
    extra = job_extra(level)
    needed_tt = area * coats * (100 + extra)
    if which == 1 {
        "Area x coats first: ${trim_hundredths(area)} x ${coats.to_str()}."
    } else if which == 2 {
        if extra == 0 {
            "No extra, so you need ${trim_hundredths(area * coats)} sq units of coverage."
        } else {
            "Add ${extra.to_str()}% extra: ${trim_hundredths(area * coats)} x 1.${RocText.zero_pad(extra, 2)} = ${trim_tt(needed_tt)} sq units."
        }
    } else {
        "Divide ${trim_tt(needed_tt)} by ${trim_hundredths(job_coverage_h(level))} per can and round up - part cans still need a can."
    }
}

paused_text : Model -> Str
paused_text = |m| "The calculator and workspace are paused during job ${m.game_level.to_str()}/8 - answer, hint, undo, or quit first."

tries_for : U64 -> U64
tries_for = |level| if level >= 7 { 2 } else { 3 }

grade_text : U64 -> Str
grade_text = |score| if score >= 1750 { "S" } else if score >= 1450 { "A" } else if score >= 1050 { "B" } else if score >= 700 { "C" } else if score >= 400 { "D" } else { "F" }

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
        refuse(m, "Undo only takes back a pick change (+ / -). Hints, tries, lives, score and results stand.")
    }
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    debt_note = if m.hint_debt > 0 { " Hint debt of ${m.hint_debt.to_str()} points is repaid from your awards." } else { "" }
    if m.game_status == 2 {
        lives = if m.game_lives > 1 { m.game_lives - 1 } else { 1 }
        tries = if m.game_lives > 1 { 3 } else { 2 }
        lives_word = if lives == 1 { "life" } else { "lives" }
        { ..started,
            game_seed: next_variant(m.game_seed),
            game_lives: lives,
            game_tries: tries,
            ok: Bool.True,
            message: "Harder replay: a new set of 8 jobs, only ${lives.to_str()} ${lives_word} this time, score reset to 0.${debt_note} Goal: clear 8/8, S grade at 1750. Job 1/8: + / - sets your pick, answer commits it (or answer <n>).",
        }
    } else if m.game_status == 3 {
        { ..started,
            game_seed: next_variant(m.game_seed),
            ok: Bool.True,
            message: "Retry: a new set of 8 jobs, score reset to 0 (nothing banked), 3 lives restored.${debt_note} Goal: clear 8/8, S grade at 1750. Job 1/8: + / - sets your pick, answer commits it (or answer <n>).",
        }
    } else {
        { ..started,
            ok: Bool.True,
            message: "Goal: clear 8/8 jobs, S grade at 1750.${debt_note} Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
        }
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        refuse(model, "Type play or next on its own to start a campaign.")
    } else if model.game_status == 1 {
        refuse(model, "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss.")
    } else {
        start_campaign(model)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    refuse(m, "Type quit on its own; nothing was left.")
} else if m.game_status == 0 {
    refuse(m, "No game running. Type play to start the 8-job challenge.")
} else {
    debt = cap_debt(m.hint_debt + if m.game_status == 1 { 15 * m.game_hints } else { 0 })
    cleared = { ..Campaign.cleared(m), game_seed: next_variant(m.game_seed), hint_debt: debt }
    debt_note = if debt > m.hint_debt { " Unpaid hints become ${debt.to_str()} points of hint debt, repaid from later awards." } else { "" }
    outcome = if m.game_status == 2 {
        "Won 8/8 with ${m.game_score.to_str()} points, grade ${grade_text(m.game_score)}."
    } else if m.game_status == 3 {
        "Lost on job ${m.game_level.to_str()}/8 with ${m.game_score.to_str()} points, grade ${grade_text(m.game_score)}."
    } else {
        "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}."
    }
    { ..cleared,
        ok: Bool.True,
        message: "${outcome}${debt_note} Your calculation and workspace are kept. Type play for a new set of jobs, or use the calculator.",
    }
}

adjust_pick : Model, List(Str), Bool -> Model
adjust_pick = |model, words, up| {
    if List.len(words) != 1 {
        refuse(model, "Type + or - on its own to move the pick.")
    } else if model.game_status != 1 {
        refuse(model, "Type play first, then + / - sets your pick.")
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            refuse(model, "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999.")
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
        refuse(model, "Type hint on its own.")
    } else if model.game_status != 1 {
        refuse(model, "Type play first; hints belong to a running job.")
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "NOTICE: Hint 3/3: ${job_hint(model.game_level, model.game_seed, 3)} No hints left on this job; re-reading it costs nothing extra." }
    } else {
        hints = model.game_hints + 1
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, model.game_seed, hints)} Each hint takes 15 points off this job's award, even at score 0, stays spent if you lose a life and retry, and becomes hint debt if you quit, reset or lose before clearing it.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        refuse(model, "Type play to start a job, then answer the exact count.")
    } else if List.len(words) > 2 {
        refuse(model, "Answer 1 to 999: answer <n>, or + / - then answer.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            refuse(model, "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used.")
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, model.game_seed)
    if pick == exact {
        tries_note = if level + 1 >= 7 { " and allows only 2 tries" } else { "" }
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        repaid = if model.hint_debt < award { model.hint_debt } else { award }
        gained = award - repaid
        debt_note = if repaid > 0 { " (${repaid.to_str()} points repaid hint debt)" } else { "" }
        score = model.game_score + gained
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                hint_debt: model.hint_debt - repaid,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${gained.to_str()} points${debt_note}. YOU WIN with ${score.to_str()} points, grade ${grade_text(score)}! Type next for a harder replay (one fewer life), quit to keep your calculation, or reset to clear everything.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                hint_debt: model.hint_debt - repaid,
                game_tries: tries_for(level + 1),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${gained.to_str()} points${debt_note}. Job ${(level + 1).to_str()}/8 is harder${tries_note}.",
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
            debt = cap_debt(model.hint_debt + 15 * model.game_hints)
            debt_note = if debt > model.hint_debt { " Unpaid hints become ${debt.to_str()} points of hint debt." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                hint_debt: debt,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} ${deducted_text}. Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points, grade ${grade_text(score)}.${debt_note} Type next to retry a new set of jobs (score resets, nothing banked) or reset to clear everything.",
            }
        }
    }
}

## State-aware Buttons row: bracket text is exactly a live command.
button_row : Model -> Str
button_row = |m| {
    if m.game_status == 1 {
        plus_part = if m.game_pick < 999 { " [+]" } else { "" }
        minus_part = if m.game_pick > 1 { " [-]" } else { "" }
        hint_part = if m.game_hints < 3 { " [hint]" } else { "" }
        undo_part = if undoable(m) { " [undo]" } else { "" }
        "Buttons:${plus_part}${minus_part} [answer]${hint_part}${undo_part} [quit] [help]"
    } else if m.game_status == 2 or m.game_status == 3 {
        "Buttons: [next] [quit] [reset] [help]"
    } else {
        "Buttons: [play] [example] [help] [reset]"
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3  Hint debt: ${m.hint_debt.to_str()}",
            "Goal: clear 8/8 jobs buying the exact cans. Grades: S at 1750, A at 1450, B at 1050, C at 700, D at 400, F below 400.",
            job_prompt(m.game_level, m.game_seed),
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
            "Type next for a harder replay (new jobs, one fewer life), quit to keep your calculation, or reset to clear everything.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Cleared ${(m.game_level - 1).to_str()}/8 jobs. Final score: ${m.game_score.to_str()}. Grade: ${grade_text(m.game_score)} (S at 1750, F below 400).",
            "Type next to retry a new set of jobs (score resets to 0, nothing banked, hint debt carries), quit to keep your calculation, or reset to clear everything.",
        ]
    } else {
        [
            "Goal: clear 8 paint jobs - buy the exact cans, no shortage, no waste. Grades: S at 1750, F below 400.",
            "DANGER: jobs 7-8 allow only 2 tries, the campaign has 3 lives, and unpaid hints become debt that survives quit, reset and loss.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator/workspace rows first while idle, then
## the goal/danger lines and the state-aware Buttons row in every
## state, so the live commands are always visible verbatim.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.append(List.append(List.append(lines(m), Commands.arg(game_lines(m), 0)), Commands.arg(game_lines(m), 1)), button_row(m))
} else {
    List.append(game_lines(m), button_row(m))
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

## Additive snapshot suffix: `seed <0-3>` and/or `debt <0-90>`, each
## omitted at its default, so legacy (seed 0, no debt) snapshots stay
## byte-identical and old strings restore exactly as before. A suffix
## outside those reachable bounds restores nothing.
snapshot : Model -> Str
snapshot = |model| {
    core = Campaign.attach(snapshot_base(model), model)
    seed_part = if model.game_seed != 0 { " seed ${model.game_seed.to_str()}" } else { "" }
    debt_part = if model.hint_debt != 0 { " debt ${model.hint_debt.to_str()}" } else { "" }
    if core == "" {
        if model.game_seed != 0 and model.hint_debt != 0 {
            "seed ${model.game_seed.to_str()} debt ${model.hint_debt.to_str()}"
        } else if model.game_seed != 0 {
            "seed ${model.game_seed.to_str()}"
        } else if model.hint_debt != 0 {
            "debt ${model.hint_debt.to_str()}"
        } else {
            ""
        }
    } else {
        "${core}${seed_part}${debt_part}"
    }
}

join_first : List(Str), U64, U64, Str -> Str
join_first = |words, count, idx, acc| {
    if idx >= count {
        acc
    } else if acc == "" {
        join_first(words, count, idx + 1, Commands.arg(words, idx))
    } else {
        join_first(words, count, idx + 1, "${acc} ${Commands.arg(words, idx)}")
    }
}

parse_snapshot_suffix : Str -> { base : Str, seed : U64, debt : U64, ok : Bool }
parse_snapshot_suffix = |text| {
    words = Str.split_on(text, " ")
    len = List.len(words)
    if len >= 4 and Commands.arg(words, len - 4) == "seed" and Commands.arg(words, len - 2) == "debt" {
        seed = Portions.amount(Commands.arg(words, len - 3), 0)
        debt = Portions.amount(Commands.arg(words, len - 1), 0)
        { base: join_first(words, len - 4, 0, ""), seed, debt, ok: seed <= 3 and debt <= 90 }
    } else if len >= 2 and Commands.arg(words, len - 2) == "seed" {
        seed = Portions.amount(Commands.arg(words, len - 1), 0)
        { base: join_first(words, len - 2, 0, ""), seed, debt: 0, ok: seed <= 3 }
    } else if len >= 2 and Commands.arg(words, len - 2) == "debt" {
        debt = Portions.amount(Commands.arg(words, len - 1), 0)
        { base: join_first(words, len - 2, 0, ""), seed: 0, debt, ok: debt <= 90 }
    } else {
        { base: text, seed: 0, debt: 0, ok: Bool.True }
    }
}

restore : Str -> Model
restore = |text| {
    parsed = parse_snapshot_suffix(text)
    if !parsed.ok {
        { ..init(0), ok: Bool.False, message: "ERROR: snapshot seed/debt suffix out of bounds; nothing restored." }
    } else {
        restored = Campaign.restore(parsed.base, restore_base, game_valid, with_game, init(0))
        { ..restored, game_seed: parsed.seed, hint_debt: parsed.debt }
    }
}

## Test helper: press one verbatim button command n times.
press_cmd : Model, Str, U64 -> Model
press_cmd = |model, cmd, count| {
    if count == 0 {
        model
    } else {
        press_cmd(update(model, 1, cmd), cmd, count - 1)
    }
}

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
        and Str.contains(view(m1), "Buttons: [+] [answer] [hint] [quit] [help]")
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
        and Str.contains(view(lost), "Grade: F")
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
## next replay harder (3 lives, then 2, then 1) on a new job set
## (variant 1 answers), so the memorised set cannot be farmed.
expect {
    job7 = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 3"), 1, "answer 4"), 1, "answer 6"), 1, "answer 9"), 1, "answer 14"), 1, "answer 15")
    won = update(update(job7, 1, "answer 25"), 1, "answer 38")
    harder = update(won, 1, "next")
    won2 = update(update(update(update(update(update(update(update(harder, 1, "answer 4"), 1, "answer 5"), 1, "answer 7"), 1, "answer 10"), 1, "answer 15"), 1, "answer 17"), 1, "answer 27"), 1, "answer 41")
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
        and quit.game_status == 0 and snapshot(quit) == "paint 420.00 2 350.00 10 seed 1"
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

## Button-only playthroughs: only verbatim Buttons commands ([play],
## [+] and [answer] to win; [play] and [answer] to lose) reach both
## endings. Pick starts at 1 each job, so job answers 3,4,6,9,14,15,
## 25,38 need 2,3,5,8,13,14,24,37 presses of [+]. Nine misses at
## pick 1 burn 3 tries x 3 lives on job 1.
expect {
    j1 = update(press_cmd(update(init(0), 1, "play"), "+", 2), 1, "answer")
    j2 = update(press_cmd(j1, "+", 3), 1, "answer")
    j3 = update(press_cmd(j2, "+", 5), 1, "answer")
    j4 = update(press_cmd(j3, "+", 8), 1, "answer")
    j5 = update(press_cmd(j4, "+", 13), 1, "answer")
    j6 = update(press_cmd(j5, "+", 14), 1, "answer")
    j7 = update(press_cmd(j6, "+", 24), 1, "answer")
    won = update(press_cmd(j7, "+", 37), 1, "answer")
    lost = press_cmd(update(init(0), 1, "play"), "answer", 9)
    won.game_status == 2 and won.game_score == 1930
        and Str.contains(view(won), "Grade: S")
        and Str.contains(view(won), "Buttons: [next] [quit] [reset] [help]")
        and !Str.contains(view(won), "[answer]")
        and lost.game_status == 3 and lost.game_score == 0 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade: F")
        and Str.contains(view(lost), "Buttons: [next] [quit] [reset] [help]")
}

## Regression: the Buttons row is state-aware and bracketed - idle
## offers no dead [answer]/[hint], playing offers no [next]/[reset],
## [undo] appears only for a pure pick change, and [hint] disappears
## once hints are exhausted.
expect {
    idle = init(0)
    playing = update(idle, 1, "play")
    picked = update(playing, 1, "+")
    hinted = update(update(update(playing, 1, "hint"), 1, "hint"), 1, "hint")
    Str.contains(view(idle), "Buttons: [play] [example] [help] [reset]")
        and Str.contains(view(idle), "Goal: clear 8 paint jobs")
        and Str.contains(view(idle), "DANGER:")
        and button_row(playing) == "Buttons: [+] [answer] [hint] [quit] [help]"
        and !Str.contains(view(playing), "[next]")
        and !Str.contains(view(playing), "[reset]")
        and button_row(picked) == "Buttons: [+] [-] [answer] [hint] [undo] [quit] [help]"
        and button_row(hinted) == "Buttons: [+] [answer] [quit] [help]"
}

## Regression: the seed deals job-set variants (seed 0 legacy, seed 1
## areas +10% so job 1 needs 4 cans, seed 5 is variant 1 again), the
## variant survives snapshot/restore via the additive suffix, legacy
## snapshots carry no suffix, and forged suffixes restore nothing.
expect {
    seeded = update(init(1), 1, "play")
    missed = update(seeded, 1, "answer 3")
    cleared = update(missed, 1, "answer 4")
    restored = restore(snapshot(seeded))
    seeded.game_seed == 1 and init(5).game_seed == 1 and init(0).game_seed == 0
        and Str.contains(view(seeded), "132 sq units")
        and missed.game_tries == 2 and cleared.game_level == 2
        and Str.contains(snapshot(seeded), "seed 1")
        and !Str.contains(snapshot(update(init(0), 1, "play")), "seed")
        and restored.game_status == 1 and restored.game_seed == 1
        and update(restored, 1, "answer 4").game_level == 2
        and restore("paint 420 2 350 10").game_seed == 0
        and !restore("paint 420.00 2 350.00 10 seed 4").ok
        and restore("paint 420.00 2 350.00 10 seed 4").game_status == 0
        and !restore("debt 91").ok and restore("debt 90").hint_debt == 90
        and !update(init(0), 1, "seed 1").ok
        and Str.starts_with(update(init(0), 1, "seed 1").message, "ERROR:")
}

## Regression: unpaid hints become capped hint debt that survives
## quit, reset and loss, is repaid from the next award, and quitting
## deals a new job set so hinted answers cannot be farmed.
## Quit: 2 hints = 30 debt, variant 1 job 1 award 125-30 = 95.
## Reset/loss: 1 hint = 15 debt, award 125-15 = 110.
expect {
    quit = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "quit")
    quit_cleared = update(update(quit, 1, "play"), 1, "answer 4")
    reset = update(update(update(init(0), 1, "play"), 1, "hint"), 1, "reset")
    reset_cleared = update(update(restore(snapshot(reset)), 1, "play"), 1, "answer 4")
    lost = press_cmd(update(update(init(0), 1, "play"), 1, "hint"), "answer", 9)
    retry_cleared = update(update(lost, 1, "next"), 1, "answer 4")
    capped = update(update(update(restore("debt 90"), 1, "play"), 1, "hint"), 1, "quit")
    quit.hint_debt == 30 and quit.game_seed == 1
        and quit_cleared.game_score == 95 and quit_cleared.hint_debt == 0
        and reset.game_status == 0 and reset.hint_debt == 15
        and snapshot(reset) == "seed 1 debt 15"
        and reset_cleared.game_score == 110 and reset_cleared.hint_debt == 0
        and lost.game_status == 3 and lost.hint_debt == 15
        and retry_cleared.game_score == 110 and retry_cleared.hint_debt == 0
        and capped.hint_debt == 90
}

## Regression: junk input is a loud ERROR and changes nothing beyond
## the message - workspace output lines, tries, pick, hints, score,
## debt and variant all stand.
expect {
    exported = update(example(init(0)), 1, "export csv")
    junk = update(exported, 1, "banana")
    playing = update(update(update(init(0), 1, "play"), 1, "+"), 1, "hint")
    game_junk = update(playing, 1, "banana")
    calc_junk = update(playing, 1, "paint 1 2")
    !junk.ok and Str.starts_with(junk.message, "ERROR:")
        and junk.extra_lines == exported.extra_lines
        and snapshot(junk) == snapshot(exported)
        and !game_junk.ok and Str.starts_with(game_junk.message, "ERROR:")
        and game_junk.game_tries == 3 and game_junk.game_pick == 2
        and game_junk.game_hints == 1 and game_junk.game_score == 0
        and game_junk.hint_debt == 0 and game_junk.game_seed == 0
        and !calc_junk.ok and Str.starts_with(calc_junk.message, "ERROR:")
        and calc_junk.game_tries == 3 and calc_junk.game_status == 1
}

## Regression: S-F grade bands, both ends reachable (perfect win is
## S above; scoreless loss is F above).
expect grade_text(1750) == "S" and grade_text(1749) == "A" and grade_text(1450) == "A" and grade_text(1050) == "B" and grade_text(700) == "C" and grade_text(400) == "D" and grade_text(399) == "F" and grade_text(0) == "F"
