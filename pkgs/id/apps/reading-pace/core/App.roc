import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceView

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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

button_row = "[Challenge] [Hint] [Next] [Help] [Reset]"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try a two-week reading plan")}\n${button_row}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${button_row}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Enter 0 pages finished for a new book. Update progress and days remaining to replan. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" {
        start_challenge(model)
    } else if cmd == "hint" {
        challenge_hint(model)
    } else if cmd == "next" {
        challenge_next(model)
    } else {
        match handle_workspace(model, words) {
            Handled(handled) => handled
            NotWorkspace => apply_and_score(model, words)
        }
    }
}

apply_and_score : Model, List(Str) -> Model
apply_and_score = |model, words| {
    result = apply(model, words)
    if result.ok and model.challenge_state == 1 and Commands.arg(words, 0) == "read" {
        score_attempt(result)
    } else {
        result
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    pages : U64,
    done : U64,
    days : U64,
    pace : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    challenge_round : U64,
    challenge_score : U64,
    challenge_attempts : U64,
    challenge_state : U64,
}

title = "Reading Pace"
app_id = "reading-pace"
history_cap = 32
help = "Enter book length, pages finished, available days and pages per hour. Try read 320 72 14 30. Or challenge, hint, next."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    pages: 0,
    done: 0,
    days: 0,
    pace: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
    challenge_round: 0,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_state: 0,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, pages: 0, done: 0, days: 0, pace: 0, challenge_round: 0, challenge_score: 0, challenge_attempts: 0, challenge_state: 0 }

example : Model -> Model
example = |model| apply(model, ["read", "320", "72", "14", "30"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    pages = Portions.amount(Commands.arg(words, 1), 0)
    done = Portions.amount(Commands.arg(words, 2), 0)
    days = Portions.amount(Commands.arg(words, 3), 0)
    pace = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "read" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if pages == 0 or pages > 999999 {
        { ..model, ok: Bool.False, message: "Use 1 to 999999 pages." }
    } else if done > pages {
        { ..model, ok: Bool.False, message: "Pages finished cannot exceed the book length." }
    } else if days == 0 or days > 365 {
        { ..model, ok: Bool.False, message: "Choose 1 to 365 reading days." }
    } else if pace == 0 or pace > 1000 {
        { ..model, ok: Bool.False, message: "Enter 1 to 1000 pages per hour." }
    } else {
        { ..model, pages, done, days, pace, ok: Bool.True, message: "Update pages finished and days left to make a new plan." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot_body(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

## Challenge: five escalating rounds. Each round asks for a read plan
## meeting book/progress/day/today/session limits. State: 0 idle,
## 1 playing, 2 round cleared, 3 finished. Snapshot format is unchanged.
goal_pages : U64 -> U64
goal_pages = |round| if round == 1 { 100 } else if round == 2 { 200 } else if round == 3 { 300 } else if round == 4 { 400 } else { 500 }

goal_done : U64 -> U64
goal_done = |round| if round == 1 { 0 } else if round == 2 { 25 } else if round == 3 { 50 } else if round == 4 { 100 } else { 150 }

goal_days : U64 -> U64
goal_days = |round| if round == 1 { 10 } else if round == 2 { 12 } else if round == 3 { 12 } else if round == 4 { 10 } else { 7 }

goal_today : U64 -> U64
goal_today = |round| if round == 1 { 15 } else if round == 2 { 20 } else if round == 3 { 25 } else if round == 4 { 35 } else { 55 }

goal_minutes : U64 -> U64
goal_minutes = |round| if round == 1 { 60 } else if round == 2 { 60 } else if round == 3 { 60 } else if round == 4 { 75 } else { 90 }

goal_text : U64 -> Str
goal_text = |round| "Goal: book ${goal_pages(round).to_str()}+, done ${goal_done(round).to_str()}+, days <=${goal_days(round).to_str()}, today <=${goal_today(round).to_str()}, session <=${goal_minutes(round).to_str()} min."

hint_text : U64 -> Str
hint_text = |round|
    if round == 1 { "Hint: try read 120 0 10 30 (-10 score)." }
    else if round == 2 { "Hint: try read 240 40 10 40 (-10 score)." }
    else if round == 3 { "Hint: try read 320 72 10 30 (-10 score)." }
    else if round == 4 { "Hint: try read 450 100 10 40 (-10 score)." }
    else { "Hint: try read 560 175 7 40 (-10 score)." }

grade_text : U64 -> Str
grade_text = |score| if score >= 450 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else { "C" }

start_challenge : Model -> Model
start_challenge = |model| {
    ..model,
    challenge_round: 1,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_state: 1,
    ok: Bool.True,
    workspace_view: Calc,
    message: "Challenge round 1 of 5. ${goal_text(1)}",
}

challenge_hint : Model -> Model
challenge_hint = |model| {
    if model.challenge_state == 1 {
        score = if model.challenge_score >= 10 { model.challenge_score - 10 } else { 0 }
        { ..model, challenge_score: score, ok: Bool.True, workspace_view: Calc, message: hint_text(model.challenge_round) }
    } else if model.challenge_state == 2 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Round cleared! Press next for the next round." }
    } else if model.challenge_state == 3 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Challenge complete! Press next or challenge to play again." }
    } else {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Start with challenge, then meet each round goal with a read plan." }
    }
}

challenge_next : Model -> Model
challenge_next = |model| {
    if model.challenge_state == 0 or model.challenge_state == 3 {
        start_challenge(model)
    } else if model.challenge_state == 1 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Finish round ${model.challenge_round.to_str()} first. ${goal_text(model.challenge_round)}" }
    } else if model.challenge_round < 5 {
        round = model.challenge_round + 1
        { ..model, challenge_round: round, challenge_attempts: 0, challenge_state: 1, ok: Bool.True, workspace_view: Calc, message: "Challenge round ${round.to_str()} of 5. Score ${model.challenge_score.to_str()}. ${goal_text(round)}" }
    } else {
        { ..model, challenge_state: 3, ok: Bool.True, workspace_view: Calc, message: "Challenge complete! Score ${model.challenge_score.to_str()}. Grade ${grade_text(model.challenge_score)}. Press next to play again." }
    }
}

score_attempt : Model -> Model
score_attempt = |model| {
    round = model.challenge_round
    left = model.pages - model.done
    today = (left + model.days - 1) / model.days
    minutes = (today * 60 + model.pace - 1) / model.pace
    miss =
        if left == 0 { "Danger: book already finished - leave pages to read." }
        else if model.pages < goal_pages(round) { "Danger: book too small - need ${goal_pages(round).to_str()}+ pages." }
        else if model.done < goal_done(round) { "Danger: progress too low - need done ${goal_done(round).to_str()}+." }
        else if model.days > goal_days(round) { "Danger: too many days - use ${goal_days(round).to_str()} or fewer." }
        else if today > goal_today(round) { "Danger: today ${today.to_str()} pages exceeds ${goal_today(round).to_str()} - add days or progress." }
        else if minutes > goal_minutes(round) { "Danger: session ${minutes.to_str()} min exceeds ${goal_minutes(round).to_str()} - raise pace or add days." }
        else { "" }
    if miss != "" {
        { ..model, challenge_attempts: model.challenge_attempts + 1, message: miss }
    } else {
        gain = if model.challenge_attempts >= 5 { 50 } else { 100 - model.challenge_attempts * 10 }
        score = model.challenge_score + gain
        { ..model, challenge_score: score, challenge_state: 2, message: "Round ${round.to_str()} cleared! +${gain.to_str()} points. Score ${score.to_str()}. Press next." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_state == 3 {
        ["Challenge complete - Score ${model.challenge_score.to_str()} - Grade ${grade_text(model.challenge_score)}", "Press next or challenge to play again."]
    } else {
        status = if model.challenge_state == 2 { "Round cleared! Press next." } else { "Attempts: ${model.challenge_attempts.to_str()}. Meet the goal with a read plan." }
        ["Challenge round ${model.challenge_round.to_str()} of 5 - Score ${model.challenge_score.to_str()}", goal_text(model.challenge_round), status]
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: snapshot_body, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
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

duration : U64, U64 -> Str
duration = |count, pace| {
    minutes = (count * 60 + pace - 1) / pace
    if minutes < 60 { "${minutes.to_str()} min" }
    else { "${(minutes / 60).to_str()} h ${(minutes % 60).to_str()} min" }
}

pages_text : U64 -> Str
pages_text = |n| if n == 1 { "1 page" } else { "${n.to_str()} pages" }

## The first remainder days get one extra page each. The cumulative
## target includes the already-finished prefix of the book.
through : Model, U64 -> U64
through = |m, day| {
    left = m.pages - m.done
    extra = left % m.days
    m.done + (left / m.days) * day + (if day < extra { day } else { extra })
}

segment : Model, U64, U64 -> Str
segment = |m, first, last| {
    per = through(m, first) - through(m, first - 1)
    label = if first == last { "Day ${first.to_str()}" } else { "Days ${first.to_str()} to ${last.to_str()}" }
    "${label} at ${pages_text(per)} per day (${duration(per, m.pace)}). Finish page ${through(m, last).to_str()}."
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.pages == 0 or !m.ok { [] }
    else if m.pages == m.done { ["Book finished", "0 pages left"] }
    else {
        left = m.pages - m.done
        first = m.done + 1
        target = through(m, 1)
        today = if first == target { "Today, read page ${first.to_str()}" }
            else { "Today, read pages ${first.to_str()} to ${target.to_str()}" }
        extra = left % m.days
        plan =
            if extra == 0 { [segment(m, 1, m.days)] }
            else if left < m.days { [segment(m, 1, left), "Finish early on day ${left.to_str()}"] }
            else { [segment(m, 1, extra), segment(m, extra + 1, m.days)] }
        List.concat(["${pages_text(left)} left", today, "Estimated time remaining is ${duration(left, m.pace)}"], plan)
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => if model.challenge_round == 0 { calc_lines(model) } else { List.concat(challenge_lines(model), calc_lines(model)) }
        }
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
snapshot_body = |m| if m.pages == 0 { "" } else {
    "read ${m.pages.to_str()} ${m.done.to_str()} ${m.days.to_str()} ${m.pace.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "read ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 248 = 10 * 18 + 4 * 17. The first interval ends after page 252.
expect lines(example(init(0))) == [
    "248 pages left", "Today, read pages 73 to 90", "Estimated time remaining is 8 h 16 min",
    "Days 1 to 10 at 18 pages per day (36 min). Finish page 252.",
    "Days 11 to 14 at 17 pages per day (34 min). Finish page 320.",
]
expect lines(restore_body("read 50 49 4 20")) == [
    "1 page left", "Today, read page 50", "Estimated time remaining is 3 min",
    "Day 1 at 1 page per day (3 min). Finish page 50.", "Finish early on day 1",
]
expect lines(restore_body("read 123 123 1 20")) == ["Book finished", "0 pages left"]
expect Commands.arg(lines(restore_body("read 500 0 2 20")), 3) == "Days 1 to 2 at 250 pages per day (12 h 30 min). Finish page 500."
expect duration(1, 1000) == "1 min" and duration(1, 7) == "9 min"
expect List.all(["read 0 0 10 2", "read 200 201 1 1", "read 50 2 0 5", "read 50 2 366 10", "read 10 0 3 0", "read 10 2 1 1001", "read 1 0 1.5 2", "read 1 0 1"], |text| !restore_body(text).ok)
expect List.all([1, 2, 5, 17, 42, 365], |days| {
    m = restore_body("read 999999 1 ${days.to_str()} 1000")
    through(m, 0) == 1 and through(m, days) == 999999 and restore_body(snapshot_body(m)) == m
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

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "preset save novel")
    m3 = update(m2, 1, "read 200 0 10 25")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load novel")
    deleted = update(loaded, 1, "preset del novel")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load novel")
    m2.ok
    and Commands.arg(lines(listed), 0) == "novel: read 320 72 14 30 (248 pages left)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "248 pages left"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "read 200 0 10 25")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 read 200 0 10 25")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 read 320 72 14 30")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "read 200 0 10 25")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: read 320 72 14 30 -> 248 pages left"
    and Commands.arg(lines(cmp), 1) == "Slot B: read 200 0 10 25 -> 200 pages left"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "read 200 0 10 25")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot_body(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "read 320 72 14 30")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("read 320 72 14 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:reading-pace:preset:base")
    and Commands.arg(lines(legacy), 0) == "248 pages left"
    and snapshot_body(legacy) == "read 320 72 14 30"
}

## Challenge: starts, hint works, a missed goal warns, next is gated.
expect {
    started = update(init(0), 1, "challenge")
    hinted = update(started, 1, "hint")
    missed = update(hinted, 1, "read 50 0 10 30")
    gated = update(missed, 1, "next")
    started.ok
    and started.challenge_round == 1
    and started.challenge_state == 1
    and Str.contains(Commands.arg(lines(started), 0), "Challenge round 1 of 5 - Score 0")
    and Str.contains(hinted.message, "Hint: try read 120 0 10 30")
    and missed.ok
    and missed.challenge_attempts == 1
    and Str.contains(missed.message, "Danger: book too small")
    and gated.challenge_round == 1
    and Str.contains(gated.message, "Finish round 1 first")
}

## Challenge: known-good sequence clears all five rounds for grade S,
## next advances between rounds, and next after finishing restarts.
expect {
    s0 = update(init(0), 1, "challenge")
    s1 = update(s0, 1, "read 120 0 10 30")
    n1 = update(s1, 1, "next")
    hinted = update(n1, 1, "hint")
    s2 = update(n1, 1, "read 240 40 10 40")
    n2 = update(s2, 1, "next")
    s3 = update(n2, 1, "read 320 72 10 30")
    n3 = update(s3, 1, "next")
    s4 = update(n3, 1, "read 450 100 10 40")
    n4 = update(s4, 1, "next")
    s5 = update(n4, 1, "read 560 175 7 40")
    done = update(s5, 1, "next")
    again = update(done, 1, "next")
    s1.challenge_state == 2
    and s1.challenge_score == 100
    and n1.challenge_round == 2
    and hinted.challenge_score == 90
    and Str.contains(hinted.message, "Hint: try read 240 40 10 40")
    and s5.challenge_state == 2
    and done.challenge_state == 3
    and done.challenge_score == 500
    and Str.contains(done.message, "Grade S")
    and Str.contains(Commands.arg(lines(done), 0), "Challenge complete - Score 500 - Grade S")
    and again.challenge_round == 1
    and again.challenge_score == 0
}

## Challenge: button row in view/stdio, legacy snapshot still restores.
expect {
    legacy = restore_body("read 320 72 14 30")
    Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
    and Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
    and legacy.challenge_round == 0
    and Commands.arg(lines(legacy), 0) == "248 pages left"
    and snapshot_body(legacy) == "read 320 72 14 30"
    and restore_body(snapshot_body(legacy)) == legacy
}
