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

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "practice", action: "practice", label: "Practice" },
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Use a 24-hour clock. An earlier end time means the shift crosses midnight. ${help} ${game_help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    start : U64,
    finish : U64,
    pause : U64,
    count : U64,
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

title = "Shift Hours"
app_id = "shift-hours"
help = "Enter start, end, unpaid minutes and shifts. Try shift 22:30 06:15 30 4"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
game_help = "Practice: practice 1-14 [number or hint]. Challenge: play the 8-job arcade campaign (answer <n> or a bare number, + / - sets your pick then answer commits it, hint, undo, next, quit)."

init : U64 -> Model
init = |_seed| {
    start: 0,
    finish: 0,
    pause: 0,
    count: 0,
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
example = |model| apply(model, ["shift", "22:30", "06:15", "30", "4"])

## Game commands route first. Mid-job the calculator (and workspace) is
## paused so a stale result can never answer a job; after a win or loss,
## using the calculator clears the campaign. `undo` is the game's
## one-move undo only while a campaign move exists, else (when no job is
## running) the workspace undo.
dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "challenge" => handle_next(model, words)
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
    "undo" => handle_undo_route(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 9999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        dispatch_calc(model, words)
    } else {
        dispatch_calc(clear_game(model), words)
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) == 1 and model.has_prev and model.game_status != 0 {
        game_undo(model)
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        dispatch_calc(model, words)
    } else {
        dispatch_calc(clear_game(model), words)
    }
}

dispatch_calc : Model, List(Str) -> Model
dispatch_calc = |model, words| match Commands.arg(words, 0) {
    "practice" => practice_job(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = Commands.arg(parts, 0)
    mm = Commands.arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

## Valid clocks are 0..1439, so adding a day before subtraction
## makes the unsigned calculation work on both sides of midnight.
elapsed : U64, U64 -> U64
elapsed = |start, finish| (finish + 1440 - start) % 1440

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    paused(model)
} else {
    start = clock(Commands.arg(words, 1))
    finish = clock(Commands.arg(words, 2))
    pause = Portions.amount(Commands.arg(words, 3), 0)
    count = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "shift" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if start == Portions.invalid or finish == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use two 24-hour times from 00:00 to 23:59." }
    } else if start == finish {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose different start and end times." }
    } else if pause >= elapsed(start, finish) {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use whole unpaid minutes shorter than the shift." }
    } else if count < 1 or count > 31 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 31 identical shifts." }
    } else {
        next = { ..clear_game(model), start, finish, pause, count, ok: Bool.True, extra_lines: [], message: "Uses clock times without daylight saving adjustments." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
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
        start = clock(Commands.arg(words, 1))
        finish = clock(Commands.arg(words, 2))
        pause = Portions.amount(Commands.arg(words, 3), 0)
        count = Portions.amount(Commands.arg(words, 4), 0)
        if Commands.arg(words, 0) == "shift" and List.len(words) == 5 and start != Portions.invalid and finish != Portions.invalid and start != finish and pause < elapsed(start, finish) and count >= 1 and count <= 31 {
            { ..model, start, finish, pause, count, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

time_text : U64 -> Str
time_text = |n| "${RocText.zero_pad(n / 60, 2)}:${RocText.zero_pad(n % 60, 2)}"

duration : U64 -> Str
duration = |n| {
    hours = n / 60
    minutes = n % 60
    hundredths = (n * 100 + 30) / 60
    whole = hundredths / 100
    "${hours.to_str()} h ${minutes.to_str()} min (${whole.to_str()}.${RocText.zero_pad(hundredths % 100, 2)} hours)"
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.count == 0 {
        []
    } else {
        worked = elapsed(m.start, m.finish) - m.pause
        kind = if m.start > m.finish { "Overnight shift" } else { "Same-day shift" }
        [
            "Per shift: ${duration(worked)}",
            "Total: ${duration(worked * m.count)}",
            kind,
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Multiply minutes first. Three 20-minute shifts are 1.00 hours,
## even when each shift displays as 0.33 hours.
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

snapshot_calc : Model -> Str
snapshot_calc = |m| if m.count == 0 { "" } else {
    "shift ${time_text(m.start)} ${time_text(m.finish)} ${m.pause.to_str()} ${m.count.to_str()}"
}

restore_calc : Str -> Model
restore_calc = |text| if Str.starts_with(text, "shift ") { update(init(0), 1, text) } else { init(0) }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating roster jobs, exact answers only, all from this app's
## maths: paid minutes per shift, total paid minutes, total decimal
## hundredths (round(total minutes x 100 / 60), asked as hours x100), and
## shifts needed to reach a paid-minutes goal. Overnight shifts included.
## Three tries per job, three lives per campaign, hints shave the award,
## undo takes back one move. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The calculator is paused mid-job (quit first); using it after a
## win/loss clears the campaign. Button row + Panel actions drive the
## same commands as the text box and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: 09:00-17:00, 30 min unpaid break. Paid minutes per shift?" } else if level == 2 { "Job 2: 08:00-16:30, 30 min break, 5 shifts. Total paid minutes?" } else if level == 3 { "Job 3: overnight 22:00-06:00, 45 min break. Paid minutes/shift?" } else if level == 4 { "Job 4: 09:00-17:10, 30 break, 2 shifts. Hours x100, rounded?" } else if level == 5 { "Job 5: 06:00-14:00, 30 break. Shifts to reach 4000 paid minutes?" } else if level == 6 { "Job 6: overnight 21:45-05:30, 30 break, 6 shifts. Total minutes?" } else if level == 7 { "Job 7: 22:30-06:15, 30 break. Shifts to reach 10000 minutes?" } else if level == 8 { "Job 8: 20:15-04:45, 45 break, 11 shifts. Hours x100, rounded?" } else { "" }

## Hand-checked: 480-30=450; (510-30)x5=2400; overnight 480-45=435;
## (490-30)x2=920 min, round(92000/60)=1533 hundredths (15.33 h);
## 480-30=450/shift, 8x450=3600 < 4000 <= 9x450=4050, so 9 shifts;
## overnight 135+330=465, (465-30)x6=2610; overnight 90+375=465,
## 465-30=435/shift, 22x435=9570 < 10000 <= 23x435=10005, so 23 shifts;
## overnight 225+285=510, (510-45)x11=5115 min,
## round(511500/60)=8525 hundredths (85.25 h).
job_answer : U64 -> U64
job_answer = |level| if level == 1 { 450 } else if level == 2 { 2400 } else if level == 3 { 435 } else if level == 4 { 1533 } else if level == 5 { 9 } else if level == 6 { 2610 } else if level == 7 { 23 } else if level == 8 { 8525 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 4 or level == 8 { "hundredths" } else if level == 5 or level == 7 { "shifts" } else { "minutes" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "09:00 to 17:00 is 8 hours on the clock." } else if level == 2 { "08:00 to 16:30 is 8 h 30 min = 510 minutes." } else if level == 3 { "22:00 to midnight is 2 hours; then 6 more to 06:00." } else if level == 4 { "09:00 to 17:10 is 490 minutes; less the 30 break." } else if level == 5 { "06:00 to 14:00 is 480 minutes; less the 30 break." } else if level == 6 { "21:45 to midnight is 135 minutes; add 330 to 05:30." } else if level == 7 { "22:30 to 06:15 crosses midnight: 90 + 375 minutes." } else if level == 8 { "20:15 to midnight is 225 minutes; add 285 to 04:45." } else { "" }
} else if which == 2 {
    if level == 1 { "8 hours is 480 minutes before the break." } else if level == 2 { "Per shift: 510 - 30 = 480 paid minutes." } else if level == 3 { "That is 8 hours = 480 minutes before the break." } else if level == 4 { "Per shift 460, so 2 shifts total 920 minutes." } else if level == 5 { "Each shift pays 450 minutes toward the 4000." } else if level == 6 { "Elapsed 465, less 30 break, per shift." } else if level == 7 { "Elapsed 465 less 30 break = 435 paid per shift." } else if level == 8 { "Elapsed 510 less 45 = 465 per shift; x11 shifts." } else { "" }
} else {
    if level == 1 { "Subtract the 30 unpaid minutes from 480." } else if level == 2 { "Multiply the per-shift minutes by 5 shifts." } else if level == 3 { "Subtract the 45 unpaid minutes from 480." } else if level == 4 { "Hundredths: round(920 x 100 / 60)." } else if level == 5 { "8 shifts give 3600; check one more shift." } else if level == 6 { "Per shift is 435 minutes; multiply by 6." } else if level == 7 { "22 shifts give 9570 minutes; check one more." } else if level == 8 { "Total 5115 minutes; round(5115 x 100 / 60)." } else { "" }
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

clear_game : Model -> Model
clear_game = |m| { ..m,
    extra_lines: [],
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
    extra_lines: [],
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
    message: "Job 1/8: answer exactly - paid minutes, totals, hours x100, or shifts needed. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, extra_lines: [], message: "No game running. Type play to start the 8-job challenge." }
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
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 9999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 9999." }
        } else {
            saved = Campaign.save_prev(model)
            { ..saved,
                game_pick: pick,
                ok: Bool.True,
                extra_lines: [],
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        saved = Campaign.save_prev(model)
        { ..saved,
            game_hints: hints,
            ok: Bool.True,
            extra_lines: [],
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 9999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 9999 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Answer 1 to 9999: answer <n>, or + / - then answer. That try was not used." }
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
                extra_lines: [],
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
                extra_lines: [],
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
                extra_lines: [],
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
                extra_lines: [],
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
                extra_lines: [],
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
            "Goal: clear 8 roster jobs - exact paid minutes, no rounding drift.",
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
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 9999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 9999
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
        extra_lines: [],
    }
    { ..restored, message: score_text(restored) }
}

split_game : Str -> { calc_text : Str, game_words : List(Str) }
split_game = |text| {
    nl_parts = Str.split_on(text, "\ngame ")
    sp_parts = Str.split_on(text, " game ")
    if List.len(nl_parts) == 2 {
        { calc_text: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }
    } else if Str.starts_with(text, "game ") {
        { calc_text: "", game_words: Str.split_on(text, " ") }
    } else if List.len(sp_parts) == 2 {
        { calc_text: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }
    } else {
        { calc_text: text, game_words: [] }
    }
}

snapshot : Model -> Str
snapshot = |model| {
    calc = snapshot_calc(model)
    if model.game_status == 0 {
        calc
    } else if calc == "" {
        Campaign.text(model)
    } else if Str.contains(calc, "\n") {
        "${calc}\n${Campaign.text(model)}"
    } else {
        "${calc} ${Campaign.text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_calc(parts.calc_text)
    } else if game_valid(parts.game_words) {
        with_game(restore_calc(parts.calc_text), parts.game_words)
    } else {
        init(0)
    }
}

## Oracles: hand-counted minutes crossing midnight and final-only rounding.
expect lines(example(init(0))) == ["Per shift: 7 h 15 min (7.25 hours)", "Total: 29 h 0 min (29.00 hours)", "Overnight shift"]
expect lines(restore("shift 09:00 09:20 0 3")) == ["Per shift: 0 h 20 min (0.33 hours)", "Total: 1 h 0 min (1.00 hours)", "Same-day shift"]
expect lines(restore("shift 23:59 00:00 0 31")) == ["Per shift: 0 h 1 min (0.02 hours)", "Total: 0 h 31 min (0.52 hours)", "Overnight shift"]
expect !restore("shift 15:30 15:30 0 1").ok
expect !restore("shift 09:00 09:30 30 1").ok
expect !restore("shift 9:00 11:30 0 1").ok
expect !restore("shift 23:59 24:00 0 1").ok
expect !restore("shift 09:00 16:60 0 1").ok
expect !restore("shift 09:00 16:00 0.5 1").ok
expect !restore("shift 09:00 16:00 0 32").ok
expect !restore("shift 09:00 16:00 0 0").ok
expect snapshot(restore("shift 00:01 23:59 1 31")) == "shift 00:01 23:59 1 31"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Shift Hours")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "preset save day")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load day")
    m6 = update(m5, 1, "preset del day")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "shift 09:00 17:00 30 5"
        and List.any(lines(m4), |l| Str.contains(l, "day:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load day").ok
        and restore("shift 22:30 06:15 30 4") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 shift 22:30 06:15 30 4")
        and Str.contains(Commands.arg(lines(h), 1), "#1 shift 09:00 17:00 30 5")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "shift 09:00 17:00 30 5"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "shift 09:00 17:00 30 5"
        and r2.ok and snapshot(r2) == "shift 22:30 06:15 30 4"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save night")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:shift-hours:preset:night")
}

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## the calculator then clears the campaign, next restarts it, and the
## campaign snapshot round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 450"), 1, "answer 2400"), 1, "answer 435"), 1, "answer 1533"), 1, "answer 9"), 1, "answer 2610"), 1, "answer 23"), 1, "answer 8525")
    calc = update(won, 1, "shift 09:00 17:00 30 5")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and update(won, 1, "next").game_level == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and calc.game_status == 0 and snapshot(calc) == "shift 09:00 17:00 30 5"
        and lines(calc) == ["Per shift: 7 h 30 min (7.50 hours)", "Total: 37 h 30 min (37.50 hours)", "Same-day shift"]
        and snapshot(example(init(0))) == "shift 22:30 06:15 30 4"
        and restore("shift 22:30 06:15 30 4") == example(init(0))
        and display_lines(example(init(0))) == lines(example(init(0)))
}

## Challenge oracle: a miss costs a try, a hint shaves 15 off the award
## (125 - 15 = 110), undo takes back one move, + / - sets the pick and
## answer commits it, a bare number commits, the calculator is paused
## mid-job, the mid-game snapshot round-trips, and quit returns to the
## calculator with its result intact.
expect {
    m1 = update(example(init(0)), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "answer 450")
    hinted = update(update(m1, 1, "hint"), 1, "answer 450")
    p_up = update(m1, 1, "+")
    p_down = update(p_up, 1, "-")
    pick_commit = update(p_up, 1, "answer")
    bare = update(m1, 1, "450")
    paused_calc = update(m1, 1, "shift 09:00 17:00 30 5")
    quit = update(m1, 1, "quit")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and m5.game_level == 2 and m5.game_score == 100
        and hinted.game_level == 2 and hinted.game_score == 110
        and p_up.game_pick == 2 and p_down.game_pick == 1
        and pick_commit.game_tries == 2 and bare.game_level == 2
        and Str.contains(view(m1), "[Answer]")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and Str.starts_with(snapshot(m2), "shift 22:30 06:15 30 4 game ")
        and !paused_calc.ok and paused_calc.game_status == 1
        and quit.game_status == 0 and lines(quit) == lines(example(init(0)))
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try and the last life); nine misses end
## the campaign, undo after the loss revives the last move, and next
## retries from job 1.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m7 = update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    lost = update(update(update(m7, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    retry = update(lost, 1, "next")
    m3.game_tries == 1 and Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and m7.game_lives == 1 and Str.contains(view(m7), "DANGER: last life")
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and update(lost, 1, "undo").game_status == 1
        and retry.game_status == 1 and retry.game_level == 1 and retry.game_score == 0
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Challenge oracle: undo precedence - while a campaign move exists it
## undoes the game move, mid-job with no move left it stays paused (the
## workspace is untouched), and after quit it is the workspace undo again.
expect {
    m1 = update(init(0), 1, "shift 09:00 17:00 30 5")
    m2 = update(m1, 1, "example")
    g1 = update(m2, 1, "play")
    g2 = update(g1, 1, "answer 1")
    g3 = update(g2, 1, "undo")
    g4 = update(g3, 1, "undo")
    q1 = update(g3, 1, "quit")
    w1 = update(q1, 1, "undo")
    g2.game_tries == 2 and g3.game_status == 1 and g3.game_tries == 3
        and Str.starts_with(snapshot(g3), "shift 22:30 06:15 30 4 game ")
        and !g4.ok and g4.game_status == 1
        and q1.game_status == 0 and snapshot(q1) == "shift 22:30 06:15 30 4"
        and w1.ok and snapshot(w1) == "shift 09:00 17:00 30 5"
}

## Extra paid-minute drills. Keep the active campaign's calculator lock.
practice_job : Model, List(Str) -> Model
practice_job = |model, words| {
    q = if List.len(words) == 1 { 1 } else { Portions.amount(Commands.arg(words, 1), 0) }
    if q < 1 or q > 14 or List.len(words) > 3 {
        { ..model, ok: Bool.False, message: "Use practice 1-14 [number or hint]" }
    } else {
        job = match q {
            1 => { start: "09:00", finish: "17:00", pause: 30, count: 1 }
            2 => { start: "22:30", finish: "06:15", pause: 30, count: 1 }
            3 => { start: "09:00", finish: "17:30", pause: 45, count: 5 }
            4 => { start: "23:45", finish: "00:30", pause: 0, count: 4 }
            5 => { start: "06:15", finish: "18:45", pause: 60, count: 3 }
            6 => { start: "20:00", finish: "04:20", pause: 20, count: 6 }
            7 => { start: "22:45", finish: "06:10", pause: 35, count: 7 }
            8 => { start: "08:20", finish: "16:50", pause: 25, count: 2 }
            9 => { start: "21:15", finish: "05:45", pause: 40, count: 3 }
            10 => { start: "05:30", finish: "19:15", pause: 75, count: 4 }
            11 => { start: "23:50", finish: "01:05", pause: 0, count: 8 }
            12 => { start: "07:45", finish: "15:20", pause: 15, count: 6 }
            13 => { start: "19:30", finish: "03:10", pause: 50, count: 5 }
            _ => { start: "22:10", finish: "06:55", pause: 55, count: 7 }

        }
        gross = elapsed(clock(job.start), clock(job.finish))
        paid = (gross - job.pause) * job.count
        prompt = "Practice ${q.to_str()}/14  ${job.start}-${job.finish}, break ${job.pause.to_str()} min, x${job.count.to_str()} shifts. Total paid minutes?"
        reply = match Commands.arg(words, 2) {
            "" => "${prompt} Use practice ${q.to_str()} <answer> or practice ${q.to_str()} hint"
            "hint" => "${prompt} Hint: gross ${gross.to_str()} min. Subtract the break before multiplying."
            value => match U64.from_str(value) {
                Ok(n) if n == paid => if q == 14 { "Practice correct! Final job. Replay with practice 1" } else { "Practice correct! Next: practice ${(q + 1).to_str()}" }
                Ok(n) => if n < paid { "${prompt} Too low" } else { "${prompt} Too high" }
                Err(_) => "Use practice 1-14 [number or hint]"
            }
        }
        { ..model, message: reply, ok: Bool.True, extra_lines: [] }
    }
}

expect Str.contains(update(update(init(0), 1, "play"), 1, "practice").message, "paused")
expect Str.contains(update(init(0), 1, "practice 11 hint").message, "gross 75")
expect Str.contains(update(init(0), 1, "practice 1 450").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 2 435").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 3 2325").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 4 180").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 5 2070").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 6 2880").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 7 2870").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 8 970").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 9 1410").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 10 3000").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 11 600").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 12 2640").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 13 2050").message, "correct!")
expect Str.contains(update(init(0), 1, "practice 14 3290").message, "correct!")
