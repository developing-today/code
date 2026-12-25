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
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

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
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter surface area, coats, coverage per can and extra percent. Try paint 420 2 350 10"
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
example = |model| apply(clear_game(model), ["paint", "420", "2", "350", "10"])

## Game commands route first. Mid-job the calculator and workspace are
## paused (game undo takes the `undo` word); after a win/loss, using the
## calculator or workspace clears the campaign, as in the template.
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
    "undo" => if List.len(words) == 1 and model.game_status != 0 and model.has_prev {
        game_undo(model)
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Nothing to undo." }
    } else {
        handle_undo(clear_game(model), words)
    }
    "preset" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_preset(clear_game(model), words) }
    "presets" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_presets(clear_game(model), words) }
    "history" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_history(clear_game(model), words) }
    "pin" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_pin(clear_game(model), words) }
    "compare" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_compare(clear_game(model), words) }
    "redo" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_redo(clear_game(model), words) }
    "export" => if model.game_status == 1 { { ..model, ok: Bool.False, message: paused_text(model) } } else { handle_export(clear_game(model), words) }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        apply(model, words)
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
    } else if Commands.arg(words, 0) != "paint" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use an area and coverage from 0.01 to 999999.99." }
    } else if coats < 1 or coats > 10 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 10 whole coats." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole extra percentage from 0 to 100." }
    } else {
        next = { ..clear_game(model), area, coats, coverage, extra, ok: Bool.True, extra_lines: [], message: "Measure area and coverage in the same square units." }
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
## (1 + extra%) / coverage, rounded up. Three tries per job, three lives
## per campaign, hints shave the award, undo takes back one move.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator and
## workspace are paused mid-job (quit first) so a stale result can never
## answer a job; using them after a win/loss clears the campaign.
## Button row + Panel actions drive the same commands as the text box
## and terminal. Hand-checked answers: 120/40=3, 360/90=4,
## 550/100=5.5->6, 660/80=8.25->9, 202.8/15.5=13.08->14, 1800/120=15,
## 2070/85=24.35->25, 12960/350=37.03->38 (37 cans cover only 12950).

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

paused_text : Model -> Str
paused_text = |m| "The calculator and workspace are paused during job ${m.game_level.to_str()}/8 - answer, hint, undo, or quit first."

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
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact count." }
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
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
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
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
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
            "Goal: clear 8 paint jobs - buy the exact cans, no shortage, no waste.",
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

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game. Workspace
## presets/pins/history keep storing the base command only.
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

## Oracles: exact multiples, the smallest positive excess and maximum inputs.
expect lines(example(init(0))) == ["Buy 3 cans", "Area with extra: 924.00", "Coverage left: 126.00"]
expect lines(restore_body("paint 350 1 350 0")) == ["Buy 1 can", "Area with extra: 350.00", "Coverage left: 0.00"]
expect lines(restore_body("paint 0.01 1 0.01 1")) == ["Buy 2 cans", "Area with extra: 0.0101", "Coverage left: 0.0099"]
expect lines(restore_body("paint 999999.99 10 0.01 100")) == ["Buy 1999999980 cans", "Area with extra: 19999999.80", "Coverage left: 0.00"]
expect !restore_body("paint 0 1 350 0").ok
expect !restore_body("paint 1 1 0 0").ok
expect !restore_body("paint 1 0 1 0").ok
expect !restore_body("paint 1 11 1 0").ok
expect !restore_body("paint 1 1 350 101").ok
expect !restore_body("paint 10.001 1 90 0").ok
expect !restore_body("paint 10 1.5 90 0").ok
expect !restore_body("paint 10 1 90 1.5").ok
expect !restore_body("paint 1000000 1 90 0").ok
expect snapshot_body(restore_body("paint 1.5 1 3 20")) == "paint 1.50 1 3.00 20"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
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
    m2.ok and m5.ok and snapshot_body(m5) == "paint 350.00 1 350.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "bath:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load bath").ok
        and restore_body("paint 420 2 350 10") == example(init(0))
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
    u1.ok and snapshot_body(u1) == "paint 350.00 1 350.00 0"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "paint 350.00 1 350.00 0"
        and r2.ok and snapshot_body(r2) == "paint 420.00 2 350.00 10"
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

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## misses cost tries then lives; hint/undo/next/quit, +/- pick,
## bare-number commit and snapshot restore work; the calculator and
## workspace are paused mid-job and clear the campaign after it.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 3"), 1, "answer 4"), 1, "answer 6"), 1, "answer 9"), 1, "answer 14"), 1, "answer 15"), 1, "answer 25"), 1, "answer 38")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
        and update(won, 1, "paint 420 2 350 10").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    picked = update(update(m1, 1, "+"), 1, "+")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and picked.game_pick == 3 and update(picked, 1, "answer").game_level == 2
        and update(m1, 1, "3").game_level == 2
        and Str.contains(view(m1), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and snapshot_body(restore_body(snapshot_body(m2))) == snapshot_body(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    lost = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and update(lost, 1, "next").game_status == 1
}
expect {
    m1 = update(example(init(0)), 1, "play")
    paused = update(m1, 1, "paint 120 1 40 0")
    ws_paused = update(m1, 1, "history")
    !paused.ok and paused.game_status == 1 and paused.game_level == 1
        and !ws_paused.ok and ws_paused.game_status == 1
        and Str.starts_with(snapshot_body(m1), "paint 420.00 2 350.00 10 game 1 0 3 3 1 0 0 1 ")
        and restore_body(snapshot_body(m1)).game_status == 1
        and snapshot_body(restore_body(snapshot_body(m1))) == snapshot_body(m1)
        and snapshot_body(example(init(0))) == "paint 420.00 2 350.00 10"
        and restore_body("paint 420 2 350 10") == example(init(0))
}
