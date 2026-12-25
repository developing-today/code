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
panel = |model| { app_id, title, lines: List.append(lines(model), buttons), message: model.message, ok: model.ok }

buttons = "[Challenge] [Hint] [Next] [Help]"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, if model.game_on { game_help } else { "Use a 24-hour clock. An earlier end time means the shift crosses midnight. ${help} ${game_help} ${workspace_help}" }, { reset: init, example: guarded_example, apply: dispatch_submit })

## The worked example would reveal a round answer, so it is
## refused while a challenge run is live.
guarded_example : Model -> Model
guarded_example = |model| if model.game_on { lookup_refused(model) } else { example(model) }

Model : {
    start : U64,
    finish : U64,
    pause : U64,
    count : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    game_on : Bool,
    game_done : Bool,
    game_won : Bool,
    level : U64,
    round : U64,
    score : U64,
    lives : U64,
    tries : U64,
    streak : U64,
    pick : U64,
}

title = "Shift Hours"
app_id = "shift-hours"
help = "Enter start, end, unpaid minutes and shifts. Try shift 22:30 06:15 30 4"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
game_help = "Challenge: challenge starts 7 rounds; answer <paid minutes> or a bare number; pick <n> then answer, + or - adjusts pick by 15; hint costs 30; next after a win or loss; challenge off or quit returns to the tool."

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
    game_on: Bool.False,
    game_done: Bool.False,
    game_won: Bool.False,
    level: 1,
    round: 0,
    score: 0,
    lives: 3,
    tries: 3,
    streak: 0,
    pick: 480,
}

example : Model -> Model
example = |model| apply(model, ["shift", "22:30", "06:15", "30", "4"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" {
        handle_challenge(model, words)
    } else if cmd == "quit" {
        handle_quit(model)
    } else if cmd == "answer" or cmd == "hint" or cmd == "next" or cmd == "pick" or cmd == "+" or cmd == "-" {
        handle_game_cmd(model, words)
    } else if model.game_on and List.len(words) == 1 and Portions.amount(cmd, 0) != Portions.invalid {
        submit_answer(model, Portions.amount(cmd, 0))
    } else if model.game_on {
        lookup_refused(model)
    } else if List.len(words) == 1 and Portions.amount(cmd, 0) != Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Type challenge to start the game, then answer in paid minutes." }
    } else {
        match cmd {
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
    }
}

## --- Arcade challenge: paid-minutes jobs over the shift maths ---
## 7 rounds per level, 3 tries per round, 3 lives. A wrong answer
## burns a try; burning the last try burns a life and refills tries
## on the same round. Score: 100 + 25 per round past the first,
## +25 per spare try, +10 per streak step. Hint costs 30.

lookup_refused : Model -> Model
lookup_refused = |model| { ..model, ok: Bool.False, extra_lines: [], message: "Calculator paused mid-challenge: no lookup. Answer, hint, or quit." }

start_run : Model, U64 -> Model
start_run = |model, level| {
    ..model,
    ok: Bool.True,
    extra_lines: [],
    game_on: Bool.True,
    game_done: Bool.False,
    game_won: Bool.False,
    level,
    round: 1,
    score: 0,
    lives: 3,
    tries: 3,
    streak: 0,
    pick: 480,
    message: "Challenge level ${level.to_str()}: clear 7 rounds. Paid minutes total?",
}

handle_challenge : Model, List(Str) -> Model
handle_challenge = |model, words| {
    if Commands.arg(words, 1) == "off" {
        handle_quit(model)
    } else if model.game_on and !model.game_done {
        { ..model, ok: Bool.False, extra_lines: [], message: "Challenge already running. Answer, hint, or quit first." }
    } else {
        start_run(model, 1)
    }
}

handle_quit : Model -> Model
handle_quit = |model| {
    if !model.game_on {
        { ..model, ok: Bool.False, extra_lines: [], message: "No challenge running. ${help}" }
    } else {
        {
            ..model,
            ok: Bool.True,
            extra_lines: [],
            game_on: Bool.False,
            game_done: Bool.False,
            game_won: Bool.False,
            level: 1,
            round: 0,
            score: 0,
            lives: 3,
            tries: 3,
            streak: 0,
            pick: 480,
            message: "Challenge off. Back to the tool. ${help}",
        }
    }
}

handle_game_cmd : Model, List(Str) -> Model
handle_game_cmd = |model, words| {
    cmd = Commands.arg(words, 0)
    if !model.game_on {
        { ..model, ok: Bool.False, extra_lines: [], message: "No challenge running. Type challenge to start." }
    } else if cmd == "next" {
        handle_next(model)
    } else if model.game_done {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run over. Type next for another set, or quit for the tool." }
    } else if cmd == "hint" {
        hinted = if model.score >= 30 { model.score - 30 } else { 0 }
        { ..model, ok: Bool.True, extra_lines: [], score: hinted, message: "${round_hint(model)} (-30 pts)" }
    } else if cmd == "+" {
        { ..model, ok: Bool.True, extra_lines: [], pick: model.pick + 15, message: "Pick ${(model.pick + 15).to_str()} paid minutes. answer submits it." }
    } else if cmd == "-" {
        lowered = if model.pick >= 15 { model.pick - 15 } else { 0 }
        { ..model, ok: Bool.True, extra_lines: [], pick: lowered, message: "Pick ${lowered.to_str()} paid minutes. answer submits it." }
    } else if cmd == "pick" {
        chosen = Portions.amount(Commands.arg(words, 1), 0)
        if chosen == Portions.invalid {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use pick <paid minutes>, then answer." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [], pick: chosen, message: "Pick ${chosen.to_str()} paid minutes. answer submits it." }
        }
    } else if List.len(words) == 1 {
        submit_answer(model, model.pick)
    } else {
        given = Portions.amount(Commands.arg(words, 1), 0)
        if given == Portions.invalid {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use answer <paid minutes>, a whole number." }
        } else {
            submit_answer(model, given)
        }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if !model.game_done {
        { ..model, ok: Bool.False, extra_lines: [], message: "Finish this round first, or quit. No skipping." }
    } else if model.game_won {
        start_run(model, if model.level >= 2 { 1 } else { model.level + 1 })
    } else {
        start_run(model, model.level)
    }
}

grade : U64 -> Str
grade = |score| if score >= 1600 { "S" } else if score >= 1300 { "A" } else if score >= 900 { "B" } else { "C" }

submit_answer : Model, U64 -> Model
submit_answer = |model, given| {
    wanted = round_answer(model)
    if model.game_done {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run over. Type next for another set, or quit for the tool." }
    } else if given == wanted {
        points = 100 + (model.round - 1) * 25 + (model.tries - 1) * 25 + model.streak * 10
        scored = model.score + points
        if model.round >= 7 {
            {
                ..model,
                ok: Bool.True,
                extra_lines: [],
                score: scored,
                streak: model.streak + 1,
                game_done: Bool.True,
                game_won: Bool.True,
                message: "*** YOU WIN *** Grade ${grade(scored)} - ${scored.to_str()} pts. next = harder set, quit = tool.",
            }
        } else {
            {
                ..model,
                ok: Bool.True,
                extra_lines: [],
                score: scored,
                streak: model.streak + 1,
                round: model.round + 1,
                tries: 3,
                pick: 480,
                message: "Correct! +${points.to_str()} pts. Round ${(model.round + 1).to_str()} of 7.",
            }
        }
    } else {
        direction = if given > wanted { "Too high." } else { "Too low." }
        if model.tries > 1 {
            left = model.tries - 1
            warn = if left == 1 or model.lives == 1 { " DANGER: last try or last life!" } else { "" }
            { ..model, ok: Bool.False, extra_lines: [], tries: left, streak: 0, message: "${direction} ${left.to_str()} tries left.${warn}" }
        } else if model.lives > 1 {
            left = model.lives - 1
            warn = if left == 1 { " DANGER: last life!" } else { "" }
            { ..model, ok: Bool.False, extra_lines: [], lives: left, tries: 3, streak: 0, message: "${direction} Out of tries: a life burns. ${left.to_str()} lives left.${warn}" }
        } else {
            {
                ..model,
                ok: Bool.False,
                extra_lines: [],
                lives: 0,
                tries: 0,
                streak: 0,
                game_done: Bool.True,
                game_won: Bool.False,
                message: "*** GAME OVER *** ${direction} It was ${wanted.to_str()}. Score ${model.score.to_str()}. next = retry, quit = tool.",
            }
        }
    }
}

## Fixed job table: index 1..7 is level 1, 8..14 the harder set.
## Answers are (elapsed - break) * shifts, in paid minutes.
job_index : Model -> U64
job_index = |model| (model.level - 1) * 7 + model.round

round_prompt : Model -> Str
round_prompt = |model| match job_index(model) {
    1 => "Job: 09:00-17:00, break 30, x1 shift."
    2 => "Job: 22:30-06:15, break 30, x1 shift."
    3 => "Job: 09:00-17:30, break 45, x5 shifts."
    4 => "Job: 23:45-00:30, break 0, x4 shifts."
    5 => "Job: 06:15-18:45, break 60, x3 shifts."
    6 => "Job: 20:00-04:20, break 20, x6 shifts."
    7 => "Job: 22:45-06:10, break 35, x7 shifts."
    8 => "Job: 08:20-16:50, break 25, x2 shifts."
    9 => "Job: 21:15-05:45, break 40, x3 shifts."
    10 => "Job: 05:30-19:15, break 75, x4 shifts."
    11 => "Job: 23:50-01:05, break 0, x8 shifts."
    12 => "Job: 07:45-15:20, break 15, x6 shifts."
    13 => "Job: 19:30-03:10, break 50, x5 shifts."
    _ => "Job: 22:10-06:55, break 55, x7 shifts."
}

round_answer : Model -> U64
round_answer = |model| match job_index(model) {
    1 => 450
    2 => 435
    3 => 2325
    4 => 180
    5 => 2070
    6 => 2880
    7 => 2870
    8 => 970
    9 => 1410
    10 => 3000
    11 => 600
    12 => 2640
    13 => 2050
    _ => 3290
}

round_hint : Model -> Str
round_hint = |model| match job_index(model) {
    1 => "Hint: gross 480 min, minus 30 break, x1."
    2 => "Hint: gross 465 min overnight, minus 30, x1."
    3 => "Hint: gross 510 min, minus 45, then x5."
    4 => "Hint: gross 45 min overnight, no break, x4."
    5 => "Hint: gross 750 min, minus 60, then x3."
    6 => "Hint: gross 500 min overnight, minus 20, x6."
    7 => "Hint: gross 445 min overnight, minus 35, x7."
    8 => "Hint: gross 510 min, minus 25, then x2."
    9 => "Hint: gross 510 min overnight, minus 40, x3."
    10 => "Hint: gross 825 min, minus 75, then x4."
    11 => "Hint: gross 75 min overnight, no break, x8."
    12 => "Hint: gross 455 min, minus 15, then x6."
    13 => "Hint: gross 460 min overnight, minus 50, x5."
    _ => "Hint: gross 525 min overnight, minus 55, x7."
}

game_lines : Model -> List(Str)
game_lines = |m| {
    danger = if !m.game_done and (m.lives <= 1 or m.tries <= 1) { " DANGER!" } else { "" }
    hud = "Goal: clear 7 rounds | Round ${m.round.to_str()}/7 Score ${m.score.to_str()} Lives ${m.lives.to_str()} Tries ${m.tries.to_str()} Streak ${m.streak.to_str()}${danger}"
    if m.game_done and m.game_won {
        [hud, "*** YOU WIN *** Grade ${grade(m.score)} - ${m.score.to_str()} pts.", "next = harder set, quit = back to the tool."]
    } else if m.game_done {
        [hud, "*** GAME OVER *** Score ${m.score.to_str()} pts.", "next = retry this level, quit = back to the tool."]
    } else {
        [hud, round_prompt(m), "Paid minutes total? answer <n>, bare number, or pick.", "Pick: ${m.pick.to_str()} (+ or - moves it by 15)."]
    }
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
apply = |model, words| {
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
        next = { ..model, start, finish, pause, count, ok: Bool.True, extra_lines: [], message: "Uses clock times without daylight saving adjustments." }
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
    if m.game_on {
        game_lines(m)
    } else if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

## Idle snapshots are byte-identical to the pre-challenge form.
## A live run snapshots its game state plus the paused calculation.
snapshot : Model -> Str
snapshot = |m| {
    if m.game_on {
        calc = if m.count == 0 { "none" } else { "${time_text(m.start)} ${time_text(m.finish)} ${m.pause.to_str()} ${m.count.to_str()}" }
        done = if m.game_done { "1" } else { "0" }
        won = if m.game_won { "1" } else { "0" }
        "challenge ${m.level.to_str()} ${m.round.to_str()} ${m.score.to_str()} ${m.lives.to_str()} ${m.tries.to_str()} ${m.streak.to_str()} ${m.pick.to_str()} ${done} ${won} ${calc}"
    } else if m.count == 0 {
        ""
    } else {
        "shift ${time_text(m.start)} ${time_text(m.finish)} ${m.pause.to_str()} ${m.count.to_str()}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge ") {
        restore_challenge(text)
    } else if Str.starts_with(text, "shift ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

restore_challenge : Str -> Model
restore_challenge = |text| {
    words = Str.split_on(text, " ")
    level = Portions.amount(Commands.arg(words, 1), 0)
    round = Portions.amount(Commands.arg(words, 2), 0)
    score = Portions.amount(Commands.arg(words, 3), 0)
    lives = Portions.amount(Commands.arg(words, 4), 0)
    tries = Portions.amount(Commands.arg(words, 5), 0)
    streak = Portions.amount(Commands.arg(words, 6), 0)
    pick = Portions.amount(Commands.arg(words, 7), 0)
    done = Commands.arg(words, 8) == "1"
    won = Commands.arg(words, 9) == "1"
    start = clock(Commands.arg(words, 10))
    finish = clock(Commands.arg(words, 11))
    pause = Portions.amount(Commands.arg(words, 12), 0)
    count = Portions.amount(Commands.arg(words, 13), 0)
    has_calc = Commands.arg(words, 10) != "none" and start != Portions.invalid and finish != Portions.invalid and start != finish and pause < elapsed(start, finish) and count >= 1 and count <= 31
    if level < 1 or level > 2 or round < 1 or round > 7 or score == Portions.invalid or lives > 3 or tries > 3 or streak == Portions.invalid or pick == Portions.invalid {
        init(0)
    } else {
        {
            ..init(0),
            start: if has_calc { start } else { 0 },
            finish: if has_calc { finish } else { 0 },
            pause: if has_calc { pause } else { 0 },
            count: if has_calc { count } else { 0 },
            ok: Bool.True,
            game_on: Bool.True,
            game_done: done,
            game_won: won,
            level,
            round,
            score,
            lives,
            tries,
            streak,
            pick,
            message: "Challenge restored. Paid minutes total?",
        }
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

## Challenge oracle: a full winning run, exact answers, grade S.
## Score: bases 100..250 step 25, +50 spare-try each, streak 0..60.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 450")
    m2 = update(m1, 1, "435")
    m3 = update(m2, 1, "answer 2325")
    m4 = update(m3, 1, "answer 180")
    m5 = update(m4, 1, "answer 2070")
    m6 = update(m5, 1, "answer 2880")
    m7 = update(m6, 1, "answer 2870")
    m0.game_on and m0.round == 1 and m1.round == 2 and m1.score == 150
        and m7.game_done and m7.game_won and m7.score == 1785 and m7.streak == 7
        and Str.contains(m7.message, "YOU WIN") and Str.contains(m7.message, "Grade S")
        and Str.contains(view(m0), "[Challenge] [Hint] [Next] [Help]")
        and Str.contains(view(m0), "Round 1/7")
        and Str.contains(records(m0), "Score 0")
}

## Challenge oracle: too high/low, DANGER, nine misses lose the run.
expect {
    m0 = update(init(0), 1, "challenge")
    hi = update(m0, 1, "answer 999")
    lo = update(hi, 1, "answer 1")
    m3 = update(lo, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "answer 1")
    m6 = update(m5, 1, "answer 1")
    m7 = update(m6, 1, "answer 1")
    m8 = update(m7, 1, "answer 1")
    m9 = update(m8, 1, "answer 1")
    Str.contains(hi.message, "Too high") and hi.tries == 2
        and Str.contains(lo.message, "Too low") and lo.tries == 1
        and Str.contains(lo.message, "DANGER")
        and m3.lives == 2 and m3.tries == 3 and m6.lives == 1
        and m8.lives == 1 and m8.tries == 1 and Str.contains(m8.message, "DANGER")
        and m9.game_done and !m9.game_won and m9.lives == 0
        and Str.contains(m9.message, "GAME OVER")
}

## Challenge oracle: hint costs 30, pick +/- and bare answer submit.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 450")
    h = update(m1, 1, "hint")
    p1 = update(h, 1, "+")
    p2 = update(p1, 1, "-")
    p3 = update(p2, 1, "pick 435")
    m2 = update(p3, 1, "answer")
    h.score == 120 and Str.contains(h.message, "gross 465")
        and p1.pick == 495 and p2.pick == 480 and p3.pick == 435
        and m2.round == 3 and m2.score == 305
}

## Challenge oracle: next escalates after a win, retries after a loss,
## and refuses to skip a live round.
expect {
    w0 = update(init(0), 1, "challenge")
    skip = update(w0, 1, "next")
    w1 = update(w0, 1, "answer 450")
    w2 = update(w1, 1, "answer 435")
    w3 = update(w2, 1, "answer 2325")
    w4 = update(w3, 1, "answer 180")
    w5 = update(w4, 1, "answer 2070")
    w6 = update(w5, 1, "answer 2880")
    w7 = update(w6, 1, "answer 2870")
    hard = update(w7, 1, "next")
    hard1 = update(hard, 1, "answer 970")
    l0 = update(init(0), 1, "challenge")
    l1 = update(l0, 1, "answer 1")
    l2 = update(l1, 1, "answer 1")
    l3 = update(l2, 1, "answer 1")
    l4 = update(l3, 1, "answer 1")
    l5 = update(l4, 1, "answer 1")
    l6 = update(l5, 1, "answer 1")
    l7 = update(l6, 1, "answer 1")
    l8 = update(l7, 1, "answer 1")
    l9 = update(l8, 1, "answer 1")
    retry = update(l9, 1, "next")
    !skip.ok and skip.round == 1
        and hard.level == 2 and hard.round == 1 and hard.score == 0 and hard.lives == 3
        and Str.contains(Str.join_with(lines(hard), "\n"), "08:20-16:50")
        and hard1.round == 2
        and retry.level == 1 and retry.round == 1 and retry.lives == 3 and !retry.game_done
}

## Challenge oracle: calculator and example are locked mid-round;
## quit and challenge off hand the tool back untouched.
expect {
    m0 = update(example(init(0)), 1, "challenge")
    look = update(m0, 1, "shift 09:00 17:00 30 1")
    ex = update(m0, 1, "example")
    ws = update(m0, 1, "history")
    off = update(m0, 1, "challenge off")
    back = update(off, 1, "shift 09:00 17:00 30 1")
    q = update(m0, 1, "quit")
    !look.ok and look.round == 1 and Str.contains(look.message, "no lookup")
        and !ex.ok and ex.round == 1 and !ws.ok
        and !off.game_on and snapshot(off) == "shift 22:30 06:15 30 4"
        and back.ok and snapshot(back) == "shift 09:00 17:00 30 1"
        and !q.game_on
}

## Challenge oracle: snapshot round-trips mid-run; legacy and idle
## snapshots restore challenge-off and stay byte-identical.
expect {
    m0 = update(example(init(0)), 1, "challenge")
    m1 = update(m0, 1, "answer 450")
    m2 = update(m1, 1, "hint")
    snap = snapshot(m2)
    back = restore(snap)
    legacy = restore("shift 22:30 06:15 30 4")
    snap == "challenge 1 2 120 3 3 1 480 0 0 22:30 06:15 30 4"
        and back.game_on and back.round == 2 and back.score == 120 and back.streak == 1
        and snapshot(back) == snap
        and !legacy.game_on and snapshot(legacy) == "shift 22:30 06:15 30 4"
        and snapshot(example(init(0))) == "shift 22:30 06:15 30 4"
        and snapshot(init(0)) == "" and !restore("").game_on
}
