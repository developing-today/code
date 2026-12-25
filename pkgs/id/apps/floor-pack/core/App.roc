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
    { id: "buy", action: "buy", label: "Buy" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Game: play, then buy <boxes> (or + / - then buy) for the exact count. hint costs 15 award points; undo takes back one move; next restarts after a win or loss; quit leaves the game. Calculator: use 0 for no extra material or 10 for 10% extra. Round the extra percent to a whole number. ${help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    length_ft : U64,
    width_ft : U64,
    coverage : U64,
    price : U64,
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

title = "Floor Pack"
app_id = "floor-pack"
help = "Play the 8-job challenge with play, or enter length and width in feet, sq ft per box, price per box and extra percent. Try floor 15 12 20 36.50 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    length_ft: 0,
    width_ft: 0,
    coverage: 0,
    price: 0,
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
example = |model| apply(model, ["floor", "15", "12", "20", "36.50", "10"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { game_undo(model) } else { handle_undo(model, words) }
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "buy" => handle_buy(model, words)
    "guess" => handle_buy(model, words)
    "order" => handle_buy(model, words)
    "enter" => handle_buy(model, ["buy"])
    "go" => handle_buy(model, ["buy"])
    "submit" => handle_buy(model, ["buy"])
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
    "score" => { ..model, ok: Bool.True, extra_lines: [], message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    _ => if model.game_status == 1 and List.len(words) == 1 and is_pick_word(Commands.arg(words, 0)) {
        handle_buy(model, ["buy", Commands.arg(words, 0)])
    } else {
        apply(model, words)
    }
}

## Word and key aliases above all canonicalise to the same game moves, so
## the tape/history keys (the legacy "floor ..." snapshot) never change.
is_pick_word : Str -> Bool
is_pick_word = |word| {
    n = Portions.amount(word, 0)
    n >= 1 and n <= 99
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - buy, hint, undo, or quit first." }
    } else {
        apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    length_ft = Portions.amount(Commands.arg(words, 1), 2)
    width_ft = Portions.amount(Commands.arg(words, 2), 2)
    coverage = Portions.amount(Commands.arg(words, 3), 2)
    price = Portions.amount(Commands.arg(words, 4), 2)
    extra = Portions.amount(Commands.arg(words, 5), 0)
    if Commands.arg(words, 0) != "floor" or List.len(words) != 6 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if length_ft == 0 or length_ft > 99999 or width_ft == 0 or width_ft > 99999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter each dimension from 0.01 to 999.99 feet." }
    } else if coverage == 0 or coverage > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter 0.01 to 9999.99 square feet per box." }
    } else if price > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter a price between $0 and $9999.99 per box." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole percentage from 0 to 100 for cuts." }
    } else {
        next = { ..model, length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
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
        if Commands.arg(words, 0) == "game" {
            if game_valid(words, 0) {
                restored = with_game({ ..init(0), workspace }, words, 0)
                { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
            }
        } else {
            length_ft = Portions.amount(Commands.arg(words, 1), 2)
            width_ft = Portions.amount(Commands.arg(words, 2), 2)
            coverage = Portions.amount(Commands.arg(words, 3), 2)
            price = Portions.amount(Commands.arg(words, 4), 2)
            extra = Portions.amount(Commands.arg(words, 5), 0)
            if Commands.arg(words, 0) == "floor" and length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 and (List.len(words) == 6 or game_valid(words, 6)) {
                base = { ..model, length_ft, width_ft, coverage, price, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
                if List.len(words) == 6 {
                    cleared = clear_game(base)
                    { ..cleared, message: msg }
                } else {
                    restored = with_game(base, words, 6)
                    { ..restored, workspace, ok: Bool.True, extra_lines: [], message: msg }
                }
            } else {
                { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
            }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot_body(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## --- Floor Pack challenge -------------------------------------------------
## Eight escalating jobs. Buy the exact whole-box count (cut allowance
## included): too few leaves floor uncovered, too many wastes money.
## Three tries per job, three lives per campaign, hints shave the award.
## Status: 0 idle, 1 playing, 2 won, 3 lost.

job_length : U64 -> U64
job_length = |level| if level == 1 { 10 } else if level == 2 { 12 } else if level == 3 { 15 } else if level == 4 { 14 } else if level == 5 { 18 } else if level == 6 { 20 } else if level == 7 { 22 } else { 25 }

job_width : U64 -> U64
job_width = |level| if level == 1 { 8 } else if level == 2 { 10 } else if level == 3 { 12 } else if level == 4 { 11 } else if level == 5 { 13 } else if level == 6 { 14 } else if level == 7 { 16 } else { 18 }

job_coverage : U64 -> U64
job_coverage = |level| if level == 1 { 20 } else if level == 2 { 20 } else if level == 3 { 20 } else if level == 4 { 18 } else if level == 5 { 22 } else if level == 6 { 24 } else if level == 7 { 25 } else { 30 }

## Price per box in cents.
job_price : U64 -> U64
job_price = |level| if level == 1 { 3000 } else if level == 2 { 3500 } else if level == 3 { 3650 } else if level == 4 { 4200 } else if level == 5 { 4800 } else if level == 6 { 5500 } else if level == 7 { 6200 } else { 7500 }

job_extra : U64 -> U64
job_extra = |level| if level == 1 { 0 } else if level == 2 { 10 } else if level == 3 { 10 } else if level == 4 { 15 } else if level == 5 { 10 } else if level == 6 { 15 } else if level == 7 { 20 } else { 20 }

## Budget in cents: always covers the exact buy, with shrinking slack.
job_budget : U64 -> U64
job_budget = |level| if level == 1 { 13500 } else if level == 2 { 26500 } else if level == 3 { 39000 } else if level == 4 { 44500 } else if level == 5 { 60000 } else if level == 6 { 80000 } else if level == 7 { 108000 } else { 138000 }

## Area to cover in hundredths of a square foot, cut allowance included.
job_needed : U64 -> U64
job_needed = |level| job_length(level) * job_width(level) * (100 + job_extra(level))

job_boxes : U64 -> U64
job_boxes = |level| {
    per_box = job_coverage(level) * 100
    (job_needed(level) + per_box - 1) / per_box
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
        extra_lines: [],
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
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
    has_prev: Bool.False,
    ok: Bool.True,
    extra_lines: [],
    message: "Job 1/8: buy the exact boxes - no shortage, no waste. + / - sets your pick, buy commits it.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: buy, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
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
    has_prev: Bool.False,
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
} else {
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        ok: Bool.True,
        extra_lines: [],
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()} box(es); the pick range is 1 to 99." }
        } else {
            cost = pick * job_price(model.game_level)
            budget = job_budget(model.game_level)
            warning = if cost > budget { " Warning: that is over the $${hundredths(budget)} budget." } else { "" }
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                extra_lines: [],
                message: "Pick: ${pick.to_str()} box(es) = $${hundredths(cost)} (budget $${hundredths(budget)}). Buy to commit.${warning}",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    area = job_length(level) * job_width(level)
    if which == 1 {
        "Hint 1/3: the room is ${job_length(level).to_str()} x ${job_width(level).to_str()} = ${area.to_str()} sq ft."
    } else if which == 2 {
        "Hint 2/3: with +${job_extra(level).to_str()}% for cuts you must cover ${hundredths(job_needed(level))} sq ft."
    } else {
        "Hint 3/3: divide ${hundredths(job_needed(level))} sq ft by ${job_coverage(level).to_str()} sq ft per box and round up."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "${hint_text(model, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            extra_lines: [],
            message: "${hint_text(model, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_buy : Model, List(Str) -> Model
handle_buy = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then buy the exact box count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Buy 1 to 99 boxes: buy <n>, or + / - then buy." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 99 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Buy 1 to 99 boxes: buy <n>, or + / - then buy. That try was not used." }
        } else {
            settle_buy(save_prev(model), pick)
        }
    }
}

settle_buy : Model, U64 -> Model
settle_buy = |model, pick| {
    level = model.game_level
    exact = job_boxes(level)
    if pick == exact {
        award = 100 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price(level))}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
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
                extra_lines: [],
                message: "Exact - ${exact.to_str()} boxes for $${hundredths(exact * job_price(level))}! +${award.to_str()} points. The next job is bigger; check the budget and pick.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        covered = pick * job_coverage(level) * 100
        miss = if pick < exact {
            "Too few: ${hundredths(job_needed(level) - covered)} sq ft would stay uncovered."
        } else {
            "Too many: $${hundredths((pick - exact) * job_price(level))} wasted on boxes you do not need."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                extra_lines: [],
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or buy a new count.",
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
                extra_lines: [],
                message: "${miss} Out of tries - the exact count was ${exact.to_str()}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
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
                extra_lines: [],
                message: "${miss} Out of tries and out of lives - the exact count was ${exact.to_str()}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        cost = m.game_pick * job_price(level)
        budget = job_budget(level)
        head = [
            "Job ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Room ${job_length(level).to_str()} x ${job_width(level).to_str()} ft - ${job_coverage(level).to_str()} sq ft/box - $${hundredths(job_price(level))}/box - +${job_extra(level).to_str()}% cuts",
            "Budget $${hundredths(budget)}. Pick: ${m.game_pick.to_str()} box(es) = $${hundredths(cost)}. Buy the exact count!",
        ]
        if cost > budget {
            List.append(head, "Warning: your pick is over budget - trim it with - before you buy.")
        } else if m.game_tries == 1 {
            List.append(head, "Warning: last try on this job - a miss costs a life.")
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
            "Goal: clear 8 jobs - buy the exact boxes, no shortage, no waste.",
            "Type play to start. Calculator: floor 15 12 20 36.50 10",
        ]
    }
}

## What every host shows: game status, then calculator/workspace rows
## (suppressed mid-game so a stale result cannot answer the job), then the
## button row the default-controls deck, text box and terminal all drive.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 and List.is_empty(m.extra_lines) { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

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
        area = m.length_ft * m.width_ft
        per_box = m.coverage * 100
        denominator = per_box * 100
        boxes = (area * (100 + m.extra) + denominator - 1) / denominator
        spare = boxes * per_box - area
        buy = if boxes == 1 { "Buy 1 box" } else { "Buy ${boxes.to_str()} boxes" }
        [
            buy,
            "Total: $${hundredths(boxes * m.price)}",
            "Floor area: ${area_text(area)} sq ft",
            "Extra area: ${area_text(spare)} sq ft",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Retain area in ten-thousandths of a square foot until after the cut allowance.
## Even the maximum price times the most boxes stays below 2e14 cents.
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

## Legacy snapshots stay exactly "floor ..." (or "" with no calculation).
## A running/finished campaign appends one "game ..." record carrying the
## score, lives, tries, pick, hints, streak, status and the one-step undo
## state, so host saves and workspace presets restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = Portions.amount(Commands.arg(words, start + 1), 0)
    score = Portions.amount(Commands.arg(words, start + 2), 0)
    lives = Portions.amount(Commands.arg(words, start + 3), 0)
    tries = Portions.amount(Commands.arg(words, start + 4), 0)
    pick = Portions.amount(Commands.arg(words, start + 5), 0)
    hints = Portions.amount(Commands.arg(words, start + 6), 0)
    streak = Portions.amount(Commands.arg(words, start + 7), 0)
    status = Portions.amount(Commands.arg(words, start + 8), 0)
    List.len(words) == start + 18
        and Commands.arg(words, start) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, start + 9), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, start + 11), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 12), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 13), 0) >= 1
        and Portions.amount(Commands.arg(words, start + 13), 0) <= 99
        and Portions.amount(Commands.arg(words, start + 14), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 15), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 16), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 17), 0) <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or level == 8)
        and (status != 3 or (lives == 0 and tries == 0))
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    applied = { ..m,
        game_level: Portions.amount(Commands.arg(words, start + 1), 0),
        game_score: Portions.amount(Commands.arg(words, start + 2), 0),
        game_lives: Portions.amount(Commands.arg(words, start + 3), 0),
        game_tries: Portions.amount(Commands.arg(words, start + 4), 0),
        game_pick: Portions.amount(Commands.arg(words, start + 5), 0),
        game_hints: Portions.amount(Commands.arg(words, start + 6), 0),
        game_streak: Portions.amount(Commands.arg(words, start + 7), 0),
        game_status: Portions.amount(Commands.arg(words, start + 8), 0),
        prev_level: Portions.amount(Commands.arg(words, start + 9), 0),
        prev_score: Portions.amount(Commands.arg(words, start + 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, start + 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, start + 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, start + 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, start + 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, start + 15), 0),
        prev_status: Portions.amount(Commands.arg(words, start + 16), 0),
        has_prev: Portions.amount(Commands.arg(words, start + 17), 0) == 1,
        ok: Bool.True,
        extra_lines: [],
    }
    { ..applied, message: score_text(applied) }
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
snapshot_body = |m| {
    base = if m.coverage == 0 { "" } else {
        "floor ${hundredths(m.length_ft)} ${hundredths(m.width_ft)} ${hundredths(m.coverage)} ${hundredths(m.price)} ${m.extra.to_str()}"
    }
    if m.game_status == 0 {
        base
    } else if base == "" {
        game_text(m)
    } else {
        "${base} ${game_text(m)}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(text, " ")
    if Str.starts_with(text, "game ") and game_valid(words, 0) {
        with_game(init(0), words, 0)
    } else if Str.starts_with(text, "floor ") and game_valid(words, 6) {
        length_ft = Portions.amount(Commands.arg(words, 1), 2)
        width_ft = Portions.amount(Commands.arg(words, 2), 2)
        coverage = Portions.amount(Commands.arg(words, 3), 2)
        price = Portions.amount(Commands.arg(words, 4), 2)
        extra = Portions.amount(Commands.arg(words, 5), 0)
        if length_ft != 0 and length_ft <= 99999 and width_ft != 0 and width_ft <= 99999 and coverage != 0 and coverage <= 999999 and price <= 999999 and extra <= 100 {
            next = { ..init(0), length_ft, width_ft, coverage, price, extra, ok: Bool.True, extra_lines: [], message: "Extra area includes cuts. Total is before tax." }
            with_game(commit_calc(init(0), next), words, 6)
        } else {
            update(init(0), 1, text)
        }
    } else if Str.starts_with(text, "floor ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: whole packages, exact coverage and one fraction past the boundary.
expect lines(example(init(0))) == ["Buy 10 boxes", "Total: $365.00", "Floor area: 180.00 sq ft", "Extra area: 20.00 sq ft"]
expect lines(restore_body("floor 0.01 0.01 0.01 2 0")) == ["Buy 1 box", "Total: $2.00", "Floor area: 0.0001 sq ft", "Extra area: 0.0099 sq ft"]
expect lines(restore_body("floor 1 1 1 0 0")) == ["Buy 1 box", "Total: $0.00", "Floor area: 1.00 sq ft", "Extra area: 0.00 sq ft"]
expect lines(restore_body("floor 1 1 1 2 1")) == ["Buy 2 boxes", "Total: $4.00", "Floor area: 1.00 sq ft", "Extra area: 1.00 sq ft"]
expect lines(restore_body("floor 1.25 0.80 1.25 2 25")) == ["Buy 1 box", "Total: $2.00", "Floor area: 1.00 sq ft", "Extra area: 0.25 sq ft"]
expect !restore_body("floor 1 1 0 4 0").ok
expect !restore_body("floor 1 1 10000 4 0").ok
expect !restore_body("floor 1 1 1 0.005 0").ok
expect !restore_body("floor 1 1 1 10000 0").ok
expect !restore_body("floor 1000 1 1 2 0").ok
expect !restore_body("floor 1 0 1 2 0").ok
expect !restore_body("floor 1 1 1 2 101").ok
expect !restore_body("floor 1 1 1 2 0.5").ok
expect !restore_body("floor 1 1").ok
expect snapshot_body(restore_body("floor 1 2 3 4 5")) == "floor 1.00 2.00 3.00 4.00 5"
expect snapshot_body(update(example(init(0)), 1, "floor bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "floor bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Floor Pack")
expect Str.contains(records(example(init(0))), "$365.00")
expect Str.contains(stdio_view(example(init(0))), "Buy 10 boxes")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "preset save den")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load den")
    m6 = update(m5, 1, "preset del den")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "floor 10.00 10.00 20.00 30.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "den:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load den").ok
        and restore_body("floor 15 12 20 36.50 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 floor 15.00 12.00 20.00 36.50 10")
        and Str.contains(Commands.arg(lines(h), 1), "#1 floor 10.00 10.00 20.00 30.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "floor 10 10 20 30 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "floor 10.00 10.00 20.00 30.00 0"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "floor 10.00 10.00 20.00 30.00 0"
        and r2.ok and snapshot_body(r2) == "floor 15.00 12.00 20.00 36.50 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save hall")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:floor-pack:preset:hall")
}

## Game oracle: the eight jobs escalate and their exact counts are stable.
expect [job_boxes(1), job_boxes(2), job_boxes(3), job_boxes(4), job_boxes(5), job_boxes(6), job_boxes(7), job_boxes(8)] == [4, 7, 10, 10, 12, 14, 17, 18]

## Game oracle: a clean playthrough wins the campaign, then next restarts.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 4")
    m3 = update(m2, 1, "buy 7")
    m4 = update(m3, 1, "buy 10")
    m5 = update(m4, 1, "buy 10")
    m6 = update(m5, 1, "buy 12")
    m7 = update(m6, 1, "buy 14")
    m8 = update(m7, 1, "buy 17")
    won = update(m8, 1, "buy 18")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Job 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and again.game_lives == 3
}

## Game oracle: nine misses burn three lives and lose; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "buy 1")
    m2 = update(m1, 1, "buy 1")
    m3 = update(m2, 1, "buy 1")
    m4 = update(m3, 1, "buy 1")
    m5 = update(m4, 1, "buy 1")
    m6 = update(m5, 1, "buy 1")
    m7 = update(m6, 1, "buy 1")
    m8 = update(m7, 1, "buy 1")
    lost = update(m8, 1, "buy 1")
    retry = update(lost, 1, "next")
    m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: key/word aliases, hint, one-step undo, bare-number buy,
## refused next mid-job, and invalid buys that do not spend a try.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "w")
    m4 = update(m3, 1, "down")
    m5 = update(m4, 1, "d")
    m6 = update(m5, 1, "left")
    m7 = update(m6, 1, "hint")
    m8 = update(m7, 1, "undo")
    m9 = update(m8, 1, "guess 3")
    m10 = update(m9, 1, "undo")
    bad = update(m10, 1, "buy 0")
    bad2 = update(m10, 1, "buy abc")
    refused = update(m10, 1, "next")
    done = update(m10, 1, "4")
    m6.game_pick == 2 and m7.game_hints == 1 and Str.contains(m7.message, "80 sq ft")
        and m8.game_hints == 0 and m8.game_pick == 2
        and m9.game_tries == 2 and Str.contains(m9.message, "20.00 sq ft")
        and m10.game_tries == 3 and m10.game_score == 0
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !refused.ok and refused.game_level == 1
        and done.game_level == 2 and done.game_score == 150
}

## Game oracle: overbuying warns about waste and budget; hints cap at
## three and shave the award (100 + 25 for the spare try - 45 = 80).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 5")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m5, 1, "hint")
    done = update(m6, 1, "buy 4")
    m2.game_tries == 2 and Str.contains(m2.message, "$30.00 wasted")
        and Str.contains(view(m2), "Warning: your pick is over budget")
        and m6.game_hints == 3 and Str.contains(m6.message, "No hints left")
        and done.game_level == 2 and done.game_score == 80
}

## Game oracle: snapshot round-trips game-only and calculator+game states
## (undo state included); corrupt game records and quit fall back cleanly.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "buy 1")
    g_snap = snapshot_body(g2)
    g_back = restore_body(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "buy 1")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot_body(h3)
    h_back = restore_body(h_snap)
    h_undone = update(h_back, 1, "undo")
    quit = update(h1, 1, "quit")
    Str.starts_with(g_snap, "floor 15.00 12.00 20.00 36.50 10 game 1 ")
        and snapshot_body(g_back) == g_snap and g_back.game_tries == 2
        and Str.starts_with(h_snap, "game 1 ") and snapshot_body(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0
        and restore_body("game 9 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and quit.game_status == 0 and snapshot_body(quit) == ""
        and Str.contains(update(quit, 1, "score").message, "No game running")
}
