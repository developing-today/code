import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands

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

display_lines : Model -> List(Str)
display_lines = |model| List.concat(lines(model), challenge_lines(model))

## Records keep the calculator rows only, so idle records are unchanged
## by the challenge goal/button rows shown in the view.
records_panel : Model -> Panel.Data
records_panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try a 10 by 8 print")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(records_panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 160, "Measure only the printable area. Fit keeps the entire image and fill crops it to the page. ${help} Challenge: challenge starts 6 rounds; answer with a whole number (or just the number); hint costs 30 pts; next advances. ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    px : U64,
    py : U64,
    width : U64,
    height : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    challenge : Challenge,
}

## Arcade challenge state. Stage 0 means no game; stages 1-6 are the
## escalating rounds. The scenario for a run and stage is fixed (see
## scenario_for), so this record alone fully determines a game.
Challenge : {
    stage : U64,
    run : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
}

no_challenge : Challenge
no_challenge = { stage: 0, run: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False }

title = "Print Fit"
app_id = "print-fit"
help = "Enter width and height in pixels, then paper width and height in inches. Try print 3600 2400 10 8"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    px: 0,
    py: 0,
    width: 0,
    height: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    challenge: no_challenge,
}

example : Model -> Model
example = |model| apply(model, ["print", "3600", "2400", "10", "8"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "challenge" => if List.len(words) == 1 { start_challenge(model) } else { apply(model, words) }
    "next" => if List.len(words) == 1 { next_round(model) } else { apply(model, words) }
    "hint" => if List.len(words) == 1 { use_hint(model) } else { apply(model, words) }
    "answer" => if List.len(words) == 2 { answer_round(model, Commands.arg(words, 1)) } else { { ..model, ok: Bool.False, message: "Answer with a whole number, e.g. answer 360." } }
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => if List.len(words) == 1 and model.challenge.stage > 0 and !model.challenge.done {
        answer_round(model, Commands.arg(words, 0))
    } else {
        apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    px = Portions.amount(Commands.arg(words, 1), 0)
    py = Portions.amount(Commands.arg(words, 2), 0)
    width = Portions.amount(Commands.arg(words, 3), 2)
    height = Portions.amount(Commands.arg(words, 4), 2)
    if Commands.arg(words, 0) != "print" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if px < 1 or px > 999999 or py < 1 or py > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Image dimensions must be 1 to 999999 whole pixels." }
    } else if width < 1 or width > 999999 or height < 1 or height > 999999 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use inches from 0.01 to 9999.99 with up to two decimal places." }
    } else {
        next = { ..model, px, py, width, height, ok: Bool.True, extra_lines: [], message: "Use the printable area after margins. Both layouts preserve the image shape." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = legacy_snapshot(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        px = Portions.amount(Commands.arg(words, 1), 0)
        py = Portions.amount(Commands.arg(words, 2), 0)
        width = Portions.amount(Commands.arg(words, 3), 2)
        height = Portions.amount(Commands.arg(words, 4), 2)
        if Commands.arg(words, 0) == "print" and List.len(words) == 5 and px >= 1 and px <= 999999 and py >= 1 and py <= 999999 and width >= 1 and width <= 999999 and height >= 1 and height <= 999999 {
            { ..model, px, py, width, height, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, legacy_snapshot(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, legacy_snapshot(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

fixed : U64 -> Str
fixed = |value| {
    cents = value % 100
    suffix = if cents < 10 { "0${cents.to_str()}" } else { cents.to_str() }
    "${(value / 100).to_str()}.${suffix}"
}

size_text : U64 -> Str
size_text = |n| if n == 0 { "under 0.01" } else { fixed(n) }

ppi : U64, U64 -> Str
ppi = |pixels, inches| {
    rate = pixels * 100 / inches
    if rate == 0 { "under 1 ppi" } else { "${rate.to_str()} ppi" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.px == 0 { [] }
    else {
        x = m.px * m.height
        y = m.py * m.width
        wide = x > y
        w = if wide { m.width } else { (x + m.py / 2) / m.py }
        h = if wide { (y + m.px / 2) / m.px } else { m.height }
        fit = if wide { ppi(m.px, m.width) } else { ppi(m.py, m.height) }
        fill = if wide { ppi(m.py, m.height) } else { ppi(m.px, m.width) }
        # Report the total loss across both sides relative to the full image.
        larger = if wide { x } else { y }
        smaller = if wide { y } else { x }
        loss = ((larger - smaller) * 10000 + larger / 2) / larger
        amount = if loss == 0 { "under 0.01%" } else if loss == 10000 { "over 99.99%" } else { "${fixed(loss)}%" }
        side = if wide { "width" } else { "height" }
        crop = if x == y { "No cropping needed" } else { "Filling trims ${amount} of the image ${side}" }
        [
            "Fit the full photo at ${size_text(w)} by ${size_text(h)} in",
            "Fit resolution is ${fit}",
            "Fill the paper at ${fixed(m.width)} by ${fixed(m.height)} in",
            "Fill resolution is ${fill}",
            crop,
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Compare aspect ratios before rounding. The limiting dimension for fit
## becomes the cropped dimension for fill. All products stay below 10^16.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok { [] }
    else if !List.is_empty(m.extra_lines) { m.extra_lines }
    else { calc_lines(m) }
}

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.px == 0 { "" } else {
    "print ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.width)} ${fixed(m.height)}"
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
    inner = legacy_snapshot(m)
    if m.challenge == no_challenge {
        inner
    } else {
        saved_message = if Str.contains(m.message, "\n") { "" } else { m.message }
        "pf2\n${encode_challenge(m)}\nmsg\t${saved_message}\n${inner}"
    }
}

## Legacy snapshots ("" or "print ...") restore exactly as before, with
## no challenge. A challenge wraps that same inner snapshot in a "pf2"
## envelope carrying the challenge record, the ok flag and the one-line
## message, so a game survives a round trip.
restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "pf2\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => {
                base = restore_body(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(stored), 4))
                } else {
                    ""
                }
                { ..base, challenge: saved.challenge, ok: saved.ok, extra_lines: [], message: if message == "" { challenge_message(saved.challenge) } else { message } }
            }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "print ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_challenge : Model -> Str
encode_challenge = |m| {
    c = m.challenge
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.stage.to_str()} ${c.run.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(m.ok)}"
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    num = |i| Portions.amount(Commands.arg(words, i), 0)
    stage = num(1)
    run = num(2)
    score = num(3)
    streak = num(4)
    wins = num(5)
    lives = num(6)
    answered = num(7)
    hinted = num(8)
    done = num(9)
    ok_flag = num(10)
    valid = Commands.arg(words, 0) == "ch" and List.len(words) == 11 and
        stage >= 1 and stage <= 6 and run >= 1 and run <= 99 and
        score != Portions.invalid and streak <= 6 and wins <= 6 and
        lives <= 3 and answered <= 1 and hinted <= 1 and done <= 1 and
        ok_flag <= 1
    if valid {
        Ok({
            challenge: { stage, run, score, streak, wins, lives, answered: answered == 1, hinted: hinted == 1, done: done == 1 },
            ok: ok_flag == 1,
        })
    } else {
        Err(BadState)
    }
}

## Challenge mode: six deterministic rounds derived from this app's own
## math (fit ppi, fitted height, crop loss, fill ppi, pixels needed,
## hard fill ppi), answered with a whole number. Correct answers earn
## points plus a streak bonus; wrong answers cost 50 pts and a life
## (three lives); a hint costs 30 pts once per round. Run 2 and later
## (next after game over) use harder numbers. Width/height below are
## hundredths of an inch, as in the calculator; round 5 stores the
## target ppi in py.
Scenario : { px : U64, py : U64, width : U64, height : U64 }

scenario_for : U64, U64 -> Scenario
scenario_for = |run, stage| {
    if run <= 1 {
        match stage {
            1 => { px: 3600, py: 2400, width: 1000, height: 800 }
            2 => { px: 3000, py: 2000, width: 1000, height: 800 }
            3 => { px: 3600, py: 2400, width: 1000, height: 800 }
            4 => { px: 2000, py: 3000, width: 800, height: 1000 }
            5 => { px: 0, py: 300, width: 1200, height: 1000 }
            _ => { px: 5472, py: 3648, width: 1000, height: 800 }
        }
    } else {
        match stage {
            1 => { px: 4928, py: 3264, width: 800, height: 600 }
            2 => { px: 5184, py: 3456, width: 1200, height: 900 }
            3 => { px: 6000, py: 4000, width: 800, height: 1000 }
            4 => { px: 3648, py: 5472, width: 1200, height: 1800 }
            5 => { px: 0, py: 240, width: 1700, height: 1000 }
            _ => { px: 7952, py: 5304, width: 1400, height: 1100 }
        }
    }
}

points_for : U64 -> U64
points_for = |stage| 100 + (stage - 1) * 50

## Exact answers, computed with the same formulas as calc_lines: ppi
## floors, fitted height and crop loss round to hundredths.
answer_for : U64, Scenario -> U64
answer_for = |stage, sc| {
    x = sc.px * sc.height
    y = sc.py * sc.width
    wide = x > y
    fit_rate = if wide { sc.px * 100 / sc.width } else { sc.py * 100 / sc.height }
    fill_rate = if wide { sc.py * 100 / sc.height } else { sc.px * 100 / sc.width }
    fit_h = if wide { (y + sc.px / 2) / sc.px } else { sc.height }
    larger = if wide { x } else { y }
    smaller = if wide { y } else { x }
    loss = ((larger - smaller) * 10000 + larger / 2) / larger
    match stage {
        1 => fit_rate
        2 => fit_h
        3 => loss
        4 => fill_rate
        5 => sc.width * sc.py / 100
        _ => fill_rate
    }
}

scenario_text : U64, U64 -> Str
scenario_text = |run, stage| {
    sc = scenario_for(run, stage)
    photo = "${sc.px.to_str()} by ${sc.py.to_str()} photo"
    paper = "${fixed(sc.width)} by ${fixed(sc.height)} in"
    match stage {
        1 => "Round 1: ${photo} fits ${paper} - fit resolution in ppi?"
        2 => "Round 2: ${photo} fits ${paper} - fitted height in hundredths of an inch (6.67 in = 667)?"
        3 => "Round 3: ${photo} fills ${paper} - crop loss in hundredths of a percent (16.67% = 1667)?"
        4 => "Round 4: ${photo} fills ${paper} - fill resolution in ppi?"
        5 => "Round 5: how many pixels wide for a ${fixed(sc.width)} in print at ${sc.py.to_str()} ppi?"
        _ => "Round 6: ${photo} fills ${paper} - fill resolution in ppi?"
    }
}

hint_text : U64, U64 -> Str
hint_text = |stage, answer| {
    formula = match stage {
        1 => "fit ppi = pixels / inches on the limiting side"
        2 => "fitted height = paper width x photo height / photo width, in hundredths"
        3 => "crop loss = trimmed share of the cropped side, in hundredths of a percent"
        5 => "pixels = inches x ppi"
        _ => "fill ppi = pixels / inches on the cropped side"
    }
    "Formula: ${formula}. Answer is between ${(answer * 3 / 4).to_str()} and ${(answer * 5 / 4).to_str()}."
}

grade_for : U64 -> Str
grade_for = |wins| match wins {
    6 => "S"
    5 => "A"
    4 => "B"
    3 => "C"
    2 => "D"
    _ => "F"
}

verdict_for : Challenge -> Str
verdict_for = |c| if c.wins >= 4 { "You win!" } else { "You lose." }

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.done {
        "Challenge over: ${verdict_for(c)} Score ${c.score.to_str()}, wins ${c.wins.to_str()}/6, grade ${grade_for(c.wins)}. Type next for a harder run."
    } else {
        "${scenario_text(c.run, c.stage)} Answer a whole number (worth ${points_for(c.stage).to_str()} pts)."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    buttons = "[Challenge] [Hint] [Next] [Help] [Reset]"
    if c.stage == 0 {
        ["Goal: challenge = 6 rounds of print math - ppi, fit size, crop loss!", buttons]
    } else if c.done {
        ["Challenge over: ${verdict_for(c)} score ${c.score.to_str()} wins ${c.wins.to_str()}/6 grade ${grade_for(c.wins)} - next starts a harder run!", buttons]
    } else {
        danger = if c.lives == 1 and !c.answered { " DANGER: last life!" } else { "" }
        [
            "Goal: run ${c.run.to_str()} round ${c.stage.to_str()}/6 score ${c.score.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} - answer a whole number!${danger}",
            scenario_text(c.run, c.stage),
            buttons,
        ]
    }
}

start_run : Model, U64 -> Model
start_run = |model, run| {
    fresh = { stage: 1, run, score: 0, streak: 0, wins: 0, lives: 3, answered: Bool.False, hinted: Bool.False, done: Bool.False }
    { ..model, ok: Bool.True, extra_lines: [], challenge: fresh, message: challenge_message(fresh) }
}

start_challenge : Model -> Model
start_challenge = |model| {
    warning = if model.challenge.stage > 0 and !model.challenge.done {
        "Warning: restarting loses your score of ${model.challenge.score.to_str()}. "
    } else {
        ""
    }
    started = start_run(model, 1)
    { ..started, message: "${warning}${started.message}" }
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 {
        start_challenge(model)
    } else if c.done {
        harder = start_run(model, if c.run < 99 { c.run + 1 } else { 99 })
        { ..harder, message: "Harder run ${harder.challenge.run.to_str()}! ${harder.message}" }
    } else if !c.answered {
        { ..model, ok: Bool.False, message: "DANGER: answer round ${c.stage.to_str()} first - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: advanced, message: "Numbers grow, stakes rise. ${challenge_message(advanced)}" }
    }
}

use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    hint = hint_text(c.stage, answer_for(c.stage, scenario_for(c.run, c.stage)))
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if c.hinted {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${hint}" }
    } else {
        charged = { ..c, hinted: Bool.True, score: if c.score >= 30 { c.score - 30 } else { 0 } }
        { ..model, ok: Bool.True, extra_lines: [], challenge: charged, message: "Hint (-30 pts): ${hint} Score ${charged.score.to_str()}." }
    }
}

answer_round : Model, Str -> Model
answer_round = |model, pick| {
    c = model.challenge
    answer = answer_for(c.stage, scenario_for(c.run, c.stage))
    guess = Portions.amount(pick, 0)
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if guess == Portions.invalid {
        { ..model, ok: Bool.False, message: "Answer with a whole number, e.g. answer 360." }
    } else if guess == answer {
        bonus = c.streak * 25
        gained = points_for(c.stage) + bonus
        won = { ..c, score: c.score + gained, streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 6 }
        tail = if won.done {
            "Challenge complete: ${verdict_for(won)} Grade ${grade_for(won.wins)}! Type next for a harder run."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.True, extra_lines: [], challenge: won, message: "Correct! The answer is ${answer.to_str()}. +${gained.to_str()} pts (streak bonus ${bonus.to_str()}). Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        lost = { ..c, score: if c.score >= 50 { c.score - 50 } else { 0 }, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 6 }
        tail = if lives == 0 {
            "Game over: ${verdict_for(lost)} Grade ${grade_for(lost.wins)}. Type next for a harder run."
        } else if lost.done {
            "Challenge complete: ${verdict_for(lost)} Grade ${grade_for(lost.wins)}. Type next for a harder run."
        } else if lives == 1 {
            "DANGER: one life left! Type next for round ${(c.stage + 1).to_str()}."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.False, extra_lines: [], challenge: lost, message: "Wrong! The answer is ${answer.to_str()}. -50 pts. Score ${lost.score.to_str()}. ${tail}" }
    }
}

## Oracle: 3600 by 2400 fits 10 inches at 360 ppi. Filling 8 inches
## takes 300 ppi and trims 600 of 3600 pixels horizontally.
expect lines(example(init(0))) == [
    "Fit the full photo at 10.00 by 6.67 in", "Fit resolution is 360 ppi",
    "Fill the paper at 10.00 by 8.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image width",
]
expect lines(restore_body("print 2400 3600 8 10")) == [
    "Fit the full photo at 6.67 by 10.00 in", "Fit resolution is 360 ppi",
    "Fill the paper at 8.00 by 10.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image height",
]
expect Commands.arg(lines(restore_body("print 1200 1800 4 6")), 4) == "No cropping needed"
expect Commands.arg(lines(restore_body("print 999999 1 0.01 9999.99")), 4) == "Filling trims over 99.99% of the image width"
expect Commands.arg(lines(restore_body("print 999999 999998 1 1")), 4) == "Filling trims under 0.01% of the image width"
expect ppi(1, 200) == "under 1 ppi" and ppi(100, 300) == "33 ppi" and size_text(0) == "under 0.01"
expect snapshot_body(restore_body("print 1680 1050 8.5 11")) == "print 1680 1050 8.50 11.00"
expect List.all(["print 0 1200 8 10", "print 1200 0 8 10", "print 20.5 20 8 10", "print 1000000 1 1 1", "print 60 50 0.001 2", "print 60 50 0 2", "print 60 50 2 10000", "print 1 1 1"], |text| !restore_body(text).ok)
## Pixel input is a whole-number token. Exercise decimal normalization
## only in the two fields that take fractional inches.
expect List.all(["1", "13", "157", "999999"], |side| {
    m = restore_body("print ${side} ${side} 3.5 3.50")
    m.ok and snapshot_body(m) == "print ${side} ${side} 3.50 3.50" and
        Commands.arg(lines(m), 4) == "No cropping needed" and restore_body(snapshot_body(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot_body(rejected) == snapshot_body(m)
    and restore_body(snapshot_body(m)) == m and snapshot_body(update(m, 1, "reset")) == ""
    and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
    and Str.contains(view(m), title) and wants(m) == "{}"
}

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "preset save portrait")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load portrait")
    m6 = update(m5, 1, "preset del portrait")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "print 2400 3600 8.00 10.00"
        and List.any(lines(m4), |l| Str.contains(l, "portrait:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load portrait").ok
        and restore_body("print 3600 2400 10 8") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 print 3600 2400 10.00 8.00")
        and Str.contains(Commands.arg(lines(h), 1), "#1 print 2400 3600 8.00 10.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "print 2400 3600 8 10")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "print 2400 3600 8.00 10.00"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "print 2400 3600 8.00 10.00"
        and r2.ok and snapshot_body(r2) == "print 3600 2400 10.00 8.00"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save frame")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:print-fit:preset:frame")
}

## Challenge oracles: start, bare answer, win, lose, hint, escalation,
## harder restart, snapshot round-trip, legacy restore, calculator after.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.run == 1 and m.challenge.lives == 3 and
        Str.contains(m.message, "Round 1: 3600 by 2400") and
        Str.contains(view(m), "Goal: run 1 round 1/6") and
        Str.contains(view(m), "[Challenge] [Hint] [Next] [Help] [Reset]") and
        Str.contains(view(init(0)), "Goal: challenge = 6 rounds") and
        !Str.contains(records(example(init(0))), "Challenge")
}
expect {
    m1 = update(init(0), 1, "challenge")
    bare = update(m1, 1, "360")
    bare.ok and bare.challenge.score == 100 and bare.challenge.streak == 1 and
        bare.challenge.wins == 1 and Str.contains(bare.message, "Correct! The answer is 360.")
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 360")
    r2 = update(update(r1, 1, "next"), 1, "answer 667")
    r3 = update(update(r2, 1, "next"), 1, "answer 1667")
    r4 = update(update(r3, 1, "next"), 1, "answer 250")
    r5 = update(update(r4, 1, "next"), 1, "answer 3600")
    r6 = update(update(r5, 1, "next"), 1, "answer 456")
    r6.challenge.done and r6.challenge.wins == 6 and r6.challenge.score == 1725 and
        Str.contains(r6.message, "You win!") and Str.contains(r6.message, "Grade S") and
        restore_body(snapshot_body(r6)) == r6
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "answer 1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    !r1.ok and r1.challenge.lives == 2 and r2.challenge.lives == 1 and
        Str.contains(r2.message, "DANGER: one life left!") and
        r3.challenge.done and r3.challenge.lives == 0 and r3.challenge.score == 0 and
        Str.contains(r3.message, "Game over") and Str.contains(r3.message, "You lose.") and
        Str.contains(r3.message, "Grade F")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 360")
    m2 = update(m1, 1, "next")
    h1 = update(m2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h1.ok and h1.challenge.score == 70 and Str.contains(h1.message, "Hint (-30 pts)") and
        Str.contains(h1.message, "Formula:") and h2.challenge.score == 70
}
expect {
    m1 = update(init(0), 1, "challenge")
    blocked = update(m1, 1, "next")
    m2 = update(m1, 1, "answer 360")
    m3 = update(m2, 1, "next")
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "answer 1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    harder = update(r3, 1, "next")
    harder_answer = update(harder, 1, "answer 616")
    !blocked.ok and blocked.challenge.stage == 1 and
        m3.challenge.stage == 2 and Str.contains(m3.message, "Round 2:") and
        harder.challenge.run == 2 and harder.challenge.stage == 1 and
        harder.challenge.score == 0 and harder.challenge.lives == 3 and
        Str.contains(harder.message, "Harder run 2!") and
        harder_answer.ok and harder_answer.challenge.score == 100
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 360")
    m2 = update(m1, 1, "next")
    restore_body(snapshot_body(m2)) == m2 and Str.starts_with(snapshot_body(m2), "pf2\n")
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 360")
    restore_body(snapshot_body(m2)) == m2 and lines(restore_body(snapshot_body(m2))) == lines(m2)
}
expect snapshot_body(init(0)) == "" and snapshot_body(example(init(0))) == "print 3600 2400 10.00 8.00" and restore_body("print 3600 2400 10 8").challenge.stage == 0 and restore_body("print 3600 2400 10 8") == example(init(0))
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 360")
    m2 = update(m1, 1, "print 2400 3600 8 10")
    m3 = update(m2, 1, "example")
    u1 = update(m3, 1, "undo")
    m2.ok and m2.challenge.stage == 1 and m2.challenge.score == 100 and
        Commands.arg(lines(m2), 0) == "Fit the full photo at 6.67 by 10.00 in" and
        u1.ok and Str.contains(snapshot_body(u1), "print 2400 3600 8.00 10.00") and u1.challenge == m1.challenge
}
