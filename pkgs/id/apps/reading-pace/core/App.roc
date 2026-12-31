import kit.Commands
import kit.Panel
import lib.RocJson
import shared.Portions
import util.Workspace
import util.WorkspaceView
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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

action_tokens : Model -> List(Str)
action_tokens = |m| if m.challenge_state == 1 {
    if m.challenge_hints < 2 { ["hint", "help"] } else { ["help"] }
} else if m.challenge_state == 2 {
    ["next", "help"]
} else {
    ["challenge", "example", "help", "reset"]
}

semantic_actions : Model -> List(Panel.Action)
semantic_actions = |m| List.map(action_tokens(m), |command| { id: command, action: command, label: command })

button_row : Model -> Str
button_row = |m| {
    labels = List.map(action_tokens(m), |token| "[${token}]")
    "Buttons: ${Str.join_with(labels, " ")}"
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), semantic_actions(model))

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${button_row(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, normalize(raw), 160, "Enter 0 pages finished for a new book. Update progress and days remaining to replan. ${help} ${ws_help}", { reset: |_seed| reset_model(model), example: example_guarded, apply: run_words })

## Commands are case-insensitive (button labels, text box and terminal
## alike): lowercase the first two words (command + subcommand, e.g.
## `Preset Load`), preserving preset names and numbers. Over-long or
## multi-line input passes through untouched so dispatch still refuses it.
normalize : Str -> Str
normalize = |raw| {
    bytes = Str.to_utf8(raw)
    trimmed = if (List.last(bytes) ?? 0) == 10 { List.drop_last(bytes, 1) } else { bytes }
    body_bytes = if (List.last(trimmed) ?? 0) == 13 { List.drop_last(trimmed, 1) } else { trimmed }
    if List.len(bytes) > 160 or List.any(body_bytes, |b| b == 10 or b == 13) {
        raw
    } else {
        spaced = List.map(body_bytes, |b| if b == 9 { 32 } else { b })
        words = List.keep_if(Str.split_on(Str.from_utf8_lossy(spaced), " "), |word| word != "")
        lowered = List.map_with_index(words, |word, index| if index < 2 { lower_str(word) } else { word })
        Str.join_with(lowered, " ")
    }
}

lower_str : Str -> Str
lower_str = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

notice : Model, Str -> Model
notice = |model, message| { ..model, ok: Bool.False, workspace_view: Calc, message }

challenge_active : Model -> Bool
challenge_active = |model| model.challenge_state == 1 or model.challenge_state == 2

## Reset clears the plan and any finished challenge but keeps the
## workspace (presets/history) and seed. Mid-challenge it is locked, so
## it cannot wipe attempts, hints or a looming loss.
reset_model : Model -> Model
reset_model = |model| {
    if challenge_active(model) {
        notice(model, "Locked during challenge: reset cannot wipe this run. Finish or lose it first.")
    } else {
        { ..reset_fields(model), workspace_view: Calc, ok: Bool.True, message: "Reset. Presets and history kept. ${help}" }
    }
}

example_guarded : Model -> Model
example_guarded = |model| {
    if challenge_active(model) {
        notice(model, "Locked during challenge: example would be a free plan. Submit a read plan instead.")
    } else {
        example(clear_challenge(model))
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    cmd = Commands.arg(words, 0)
    workspace_cmd = cmd == "preset" or cmd == "presets" or cmd == "history" or cmd == "pin" or cmd == "compare" or cmd == "undo" or cmd == "redo" or cmd == "export"
    if cmd == "challenge" or cmd == "hint" or cmd == "next" {
        if List.len(words) != 1 {
            notice(model, "Use ${cmd} on its own, with no extra words.")
        } else if cmd == "challenge" {
            start_challenge(model)
        } else if cmd == "hint" {
            challenge_hint(model)
        } else {
            challenge_next(model)
        }
    } else if challenge_active(model) and workspace_cmd {
        notice(model, "Locked during challenge: ${cmd} could replay a saved plan or refund attempts. Workspace reopens after the run.")
    } else if model.challenge_state == 2 and cmd == "read" {
        notice(model, "Round cleared: press next before planning again, so probing stays scored.")
    } else {
        match handle_workspace(model, words) {
            Handled(handled) => handled
            NotWorkspace => if cmd == "read" { apply_and_score(model, words) } else if cmd == "" { notice(model, "Enter a command. ${help}") } else { notice(model, "Unknown command '${cmd}'. ${help}") }
        }
    }
}

apply_and_score : Model, List(Str) -> Model
apply_and_score = |model, words| {
    result = apply(model, words)
    if result.ok and model.challenge_state == 1 {
        score_attempt(result)
    } else if result.ok and (model.challenge_state == 3 or model.challenge_state == 4) {
        ## The campaign is over: a fresh calculator plan retires the
        ## won/lost banner instead of leaving it above every result.
        clear_challenge(result)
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
    challenge_hints : U64,
    seed : U64,
}

title = "Reading Pace"
app_id = "reading-pace"
history_cap = 32
help = "Enter book length, pages finished, available days and pages per hour. Try read 320 72 14 30. Or challenge, hint, next."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |seed| {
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
    challenge_hints: 0,
    seed,
}

clear_challenge : Model -> Model
clear_challenge = |model| { ..model, challenge_round: 0, challenge_score: 0, challenge_attempts: 0, challenge_state: 0, challenge_hints: 0 }

## Clears plan + challenge, preserving workspace and seed (spread).
reset_fields : Model -> Model
reset_fields = |model| { ..clear_challenge(model), pages: 0, done: 0, days: 0, pace: 0 }

example : Model -> Model
example = |model| apply(model, ["read", "320", "72", "14", "30"])

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    pages = Portions.amount(Commands.arg(words, 1), 0)
    done = Portions.amount(Commands.arg(words, 2), 0)
    days = Portions.amount(Commands.arg(words, 3), 0)
    pace = Portions.amount(Commands.arg(words, 4), 0)
    if Commands.arg(words, 0) != "read" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: "Use read <pages> <done> <days> <pace> - four whole numbers. Try read 320 72 14 30." }
    } else if !Portions.is_valid(pages) or !Portions.is_valid(done) or !Portions.is_valid(days) or !Portions.is_valid(pace) {
        { ..model, ok: Bool.False, message: "Use whole numbers only: read <pages> <done> <days> <pace>." }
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
        cmd = snapshot(next)
        summary = summary_line(next)
        committed = Workspace.commit(model.workspace, { input: cmd, summary })
        next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

## Challenge: five escalating rounds. Each round asks for a read plan
## meeting book/progress/left/day/today/session-band limits, so a
## one-page or one-minute plan cannot cheese it. State: 0 idle,
## 1 playing, 2 round cleared, 3 won, 4 lost. Three missed plans in a
## round lose the campaign; hints (max 2 per round) and misses are
## charged against the round gain, so neither is free at score 0.
## The seed shifts every goal, so a memorised plan is not an oracle.
## Snapshot format is unchanged and carries no challenge state.
shift_of : Model -> U64
shift_of = |model| model.seed % 3

goal_pages : U64, U64 -> U64
goal_pages = |round, shift| (if round == 1 { 100 } else if round == 2 { 200 } else if round == 3 { 300 } else if round == 4 { 400 } else { 500 }) + shift * 20

goal_done : U64 -> U64
goal_done = |round| if round == 1 { 0 } else if round == 2 { 25 } else if round == 3 { 50 } else if round == 4 { 100 } else { 150 }

goal_days : U64 -> U64
goal_days = |round| if round == 1 { 10 } else if round == 2 { 12 } else if round == 3 { 12 } else if round == 4 { 10 } else { 7 }

goal_today : U64, U64 -> U64
goal_today = |round, shift| (if round == 1 { 15 } else if round == 2 { 20 } else if round == 3 { 25 } else if round == 4 { 35 } else { 55 }) + shift * 2

goal_minutes : U64 -> U64
goal_minutes = |round| if round == 1 { 60 } else if round == 2 { 60 } else if round == 3 { 60 } else if round == 4 { 75 } else { 90 }

## Anti-cheese floors: without them every round falls to leaving one
## page at a huge pace (read <goal> <goal-1> 1 1000). A real plan must
## leave a book's worth of pages and sit for a real session.
goal_left : U64 -> U64
goal_left = |round| if round == 1 { 80 } else if round == 2 { 160 } else if round == 3 { 220 } else if round == 4 { 320 } else { 360 }

goal_min_minutes : U64 -> U64
goal_min_minutes = |round| if round == 1 { 15 } else if round == 2 { 20 } else if round == 3 { 25 } else if round == 4 { 35 } else { 45 }

goal_text : Model, U64 -> Str
goal_text = |model, round| "Goal: book ${goal_pages(round, shift_of(model)).to_str()}+, done ${goal_done(round).to_str()}+, left ${goal_left(round).to_str()}+, days <=${goal_days(round).to_str()}, today <=${goal_today(round, shift_of(model)).to_str()}, session ${goal_min_minutes(round).to_str()}-${goal_minutes(round).to_str()} min. Three misses lose."

## Hints narrow the search but never hand over an exact plan.
hint_text : Model, U64 -> Str
hint_text = |model, which| {
    round = model.challenge_round
    if which == 1 {
        "Hint 1 of 2 (-15 from this round): use close to ${goal_days(round).to_str()} days; today is the remaining pages spread over those days, and pace only sets session minutes."
    } else {
        "Hint 2 of 2 (-15 from this round): book a little above its minimum, done near its minimum, every allowed day, and a pace that keeps the session inside the minute band."
    }
}

grade_text : U64 -> Str
grade_text = |score| if score >= 450 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else { "C" }

start_challenge : Model -> Model
start_challenge = |model| {
    if challenge_active(model) {
        notice(model, "Challenge already running: restarting cannot refund attempts or hints. Finish or lose this run first.")
    } else {
        started = { ..model, challenge_round: 1, challenge_score: 0, challenge_attempts: 0, challenge_state: 1, challenge_hints: 0, ok: Bool.True, workspace_view: Calc, message: "" }
        { ..started, message: "Challenge round 1 of 5. ${goal_text(started, 1)}" }
    }
}

challenge_hint : Model -> Model
challenge_hint = |model| {
    if model.challenge_state == 1 {
        if model.challenge_hints >= 2 {
            notice(model, "No hints left this round. ${goal_text(model, model.challenge_round)}")
        } else {
            used = model.challenge_hints + 1
            { ..model, challenge_hints: used, ok: Bool.True, workspace_view: Calc, message: hint_text(model, used) }
        }
    } else if model.challenge_state == 2 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Round cleared! Press next for the next round." }
    } else if model.challenge_state == 3 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Challenge complete! Press next or challenge to play again." }
    } else if model.challenge_state == 4 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Challenge lost. Press next or challenge to try again." }
    } else {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Start with challenge, then meet each round goal with a read plan." }
    }
}

challenge_next : Model -> Model
challenge_next = |model| {
    if model.challenge_state == 0 or model.challenge_state == 3 or model.challenge_state == 4 {
        start_challenge(model)
    } else if model.challenge_state == 1 {
        { ..model, ok: Bool.True, workspace_view: Calc, message: "Finish round ${model.challenge_round.to_str()} first. ${goal_text(model, model.challenge_round)}" }
    } else if model.challenge_round < 5 {
        round = model.challenge_round + 1
        { ..model, challenge_round: round, challenge_attempts: 0, challenge_hints: 0, challenge_state: 1, ok: Bool.True, workspace_view: Calc, message: "Challenge round ${round.to_str()} of 5. Score ${model.challenge_score.to_str()}. ${goal_text(model, round)}" }
    } else {
        { ..model, challenge_state: 3, ok: Bool.True, workspace_view: Calc, message: "Challenge complete! Score ${model.challenge_score.to_str()}. Grade ${grade_text(model.challenge_score)}. Press next to play again." }
    }
}

score_attempt : Model -> Model
score_attempt = |model| {
    round = model.challenge_round
    shift = shift_of(model)
    left = model.pages - model.done
    today = (left + model.days - 1) / model.days
    minutes = (today * 60 + model.pace - 1) / model.pace
    miss =
        if left == 0 { "Danger: book already finished - leave pages to read." }
        else if model.pages < goal_pages(round, shift) { "Danger: book too small - need ${goal_pages(round, shift).to_str()}+ pages." }
        else if model.done < goal_done(round) { "Danger: progress too low - need done ${goal_done(round).to_str()}+." }
        else if left < goal_left(round) { "Danger: only ${left.to_str()} pages left - leave at least ${goal_left(round).to_str()} to read." }
        else if model.days > goal_days(round) { "Danger: too many days - use ${goal_days(round).to_str()} or fewer." }
        else if today > goal_today(round, shift) { "Danger: today ${today.to_str()} pages exceeds ${goal_today(round, shift).to_str()} - add days or progress." }
        else if minutes > goal_minutes(round) { "Danger: session ${minutes.to_str()} min exceeds ${goal_minutes(round).to_str()} - raise pace or add days." }
        else if minutes < goal_min_minutes(round) { "Danger: session ${minutes.to_str()} min is under ${goal_min_minutes(round).to_str()} - slow the pace; real sessions only." }
        else { "" }
    if miss != "" {
        attempts = model.challenge_attempts + 1
        if attempts >= 3 {
            { ..model, challenge_attempts: attempts, challenge_state: 4, message: "${miss} Third miss - challenge lost in round ${round.to_str()} of 5. Score ${model.challenge_score.to_str()}. Grade F. Press next to try again." }
        } else {
            { ..model, challenge_attempts: attempts, message: "${miss} Miss ${attempts.to_str()} of 3 - ${(3 - attempts).to_str()} left before the run is lost." }
        }
    } else {
        penalty = model.challenge_attempts * 20 + model.challenge_hints * 15
        gain = if penalty >= 90 { 10 } else { 100 - penalty }
        score = model.challenge_score + gain
        { ..model, challenge_score: score, challenge_state: 2, message: "Round ${round.to_str()} cleared! +${gain.to_str()} points. Score ${score.to_str()}. Press next." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_state == 3 {
        ["Challenge complete - Score ${model.challenge_score.to_str()} - Grade ${grade_text(model.challenge_score)}", "Press next or challenge to play again."]
    } else if model.challenge_state == 4 {
        ["Challenge lost in round ${model.challenge_round.to_str()} of 5 - Score ${model.challenge_score.to_str()} - Grade F", "Press next or challenge to try again."]
    } else {
        status = if model.challenge_state == 2 { "Round cleared! Press next." } else { "Misses: ${model.challenge_attempts.to_str()} of 3. Hints used: ${model.challenge_hints.to_str()} of 2. Meet the goal with a read plan." }
        ["Challenge round ${model.challenge_round.to_str()} of 5 - Score ${model.challenge_score.to_str()}", goal_text(model, model.challenge_round), status]
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot, summary: summary_line, entry: current_entry, restore: apply_snapshot })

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
            Calc => if model.challenge_round == 0 { calc_lines(model) } else if model.challenge_state == 1 and model.challenge_attempts == 0 { challenge_lines(model) } else { List.concat(challenge_lines(model), calc_lines(model)) }
        }
    }
}

snapshot : Model -> Str
snapshot = |m| if m.pages == 0 { "" } else {
    "read ${m.pages.to_str()} ${m.done.to_str()} ${m.days.to_str()} ${m.pace.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "read ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 248 = 10 * 18 + 4 * 17. The first interval ends after page 252.

semantic_document_ok : Model -> Bool
semantic_document_ok = |m| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_document_ok(init(0))
expect semantic_document_ok(example(init(0)))
expect semantic_document_ok(update(init(0), 1, "challenge"))

expect lines(example(init(0))) == [
    "248 pages left", "Today, read pages 73 to 90", "Estimated time remaining is 8 h 16 min",
    "Days 1 to 10 at 18 pages per day (36 min). Finish page 252.",
    "Days 11 to 14 at 17 pages per day (34 min). Finish page 320.",
]
expect lines(restore("read 50 49 4 20")) == [
    "1 page left", "Today, read page 50", "Estimated time remaining is 3 min",
    "Day 1 at 1 page per day (3 min). Finish page 50.", "Finish early on day 1",
]
expect lines(restore("read 123 123 1 20")) == ["Book finished", "0 pages left"]
expect Commands.arg(lines(restore("read 500 0 2 20")), 3) == "Days 1 to 2 at 250 pages per day (12 h 30 min). Finish page 500."
expect duration(1, 1000) == "1 min" and duration(1, 7) == "9 min"
expect List.all(["read 0 0 10 2", "read 200 201 1 1", "read 50 2 0 5", "read 50 2 366 10", "read 10 0 3 0", "read 10 2 1 1001", "read 1 0 1.5 2", "read 1 0 1"], |text| !restore(text).ok)
expect List.all([1, 2, 5, 17, 42, 365], |days| {
    m = restore("read 999999 1 ${days.to_str()} 1000")
    through(m, 0) == 1 and through(m, days) == 999999 and restore(snapshot(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot(rejected) == snapshot(m)
    and snapshot(restore(snapshot(m))) == snapshot(m) and lines(restore(snapshot(m))) == lines(m)
    and snapshot(update(m, 1, "reset")) == ""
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
    and snapshot(u2) == ""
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
    legacy = restore("read 320 72 14 30")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:reading-pace:preset:base")
    and Commands.arg(lines(legacy), 0) == "248 pages left"
    and snapshot(legacy) == "read 320 72 14 30"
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
    and Str.contains(hinted.message, "Hint 1 of 2") and !Str.contains(hinted.message, "read 120")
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
    s2 = update(hinted, 1, "read 240 40 10 40")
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
    and hinted.challenge_score == 100 and hinted.challenge_hints == 1
    and Str.contains(hinted.message, "Hint 1 of 2")
    and s5.challenge_state == 2
    and done.challenge_state == 3
    and done.challenge_score == 485
    and Str.contains(done.message, "Grade S")
    and Str.contains(Commands.arg(lines(done), 0), "Challenge complete - Score 485 - Grade S")
    and again.challenge_round == 1
    and again.challenge_score == 0
}

## Challenge: button row in view/stdio, legacy snapshot still restores.
expect {
    legacy = restore("read 320 72 14 30")
    Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
    and Str.contains(stdio_view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
    and legacy.challenge_round == 0
    and Commands.arg(lines(legacy), 0) == "248 pages left"
    and snapshot(legacy) == "read 320 72 14 30"
    and restore(snapshot(legacy)) == legacy
}

## Challenge: three misses lose the campaign; next restarts, and the
## calculator is free again once the run is over.
expect {
    s0 = update(init(0), 1, "challenge")
    m1 = update(s0, 1, "read 50 0 10 30")
    m2 = update(m1, 1, "read 50 0 10 30")
    lost = update(m2, 1, "read 50 0 10 30")
    again = update(lost, 1, "next")
    free = update(lost, 1, "read 320 72 14 30")
    m1.challenge_state == 1
    and Str.contains(m2.message, "1 left before the run is lost")
    and lost.challenge_state == 4
    and lost.challenge_attempts == 3
    and Str.contains(lost.message, "challenge lost")
    and Str.contains(Commands.arg(lines(lost), 0), "Challenge lost in round 1 of 5")
    and Str.contains(Commands.arg(lines(lost), 0), "Grade F")
    and again.challenge_state == 1
    and again.challenge_round == 1
    and again.challenge_attempts == 0
    and free.ok
    and free.challenge_state == 0
    and Commands.arg(lines(free), 0) == "248 pages left"
}

## Challenge: hints are capped at two and charged against the round
## gain, so they are never free at score 0 and never exact.
expect {
    s0 = update(init(0), 1, "challenge")
    h1 = update(s0, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    cleared = update(h2, 1, "read 120 0 10 30")
    h1.challenge_hints == 1
    and h2.challenge_hints == 2
    and !Str.contains(h2.message, "read 120 0 10 30")
    and !h3.ok
    and h3.challenge_hints == 2
    and Str.contains(h3.message, "No hints left")
    and cleared.challenge_state == 2
    and cleared.challenge_score == 70
}

## Challenge: restart, reset, every workspace command (saved plans
## are an answer key) and example are locked mid-run, and probing
## after a clear is refused until next.
expect {
    p1 = update(init(0), 1, "read 320 72 14 30")
    p2 = update(p1, 1, "preset save novel")
    s0 = update(p2, 1, "challenge")
    missed = update(s0, 1, "read 50 0 10 30")
    locked = List.map(["challenge", "reset", "undo", "redo", "preset load novel", "preset save x", "preset del novel", "presets", "history", "history clear", "pin a", "compare", "export csv", "example"], |cmd| update(missed, 1, cmd))
    cleared = update(missed, 1, "read 120 0 10 30")
    probe = update(cleared, 1, "read 240 40 10 40")
    advanced = update(cleared, 1, "next")
    List.all(locked, |m| !m.ok and m.challenge_state == 1 and m.challenge_attempts == 1 and m.challenge_score == 0 and m.pages == 50)
    and cleared.challenge_state == 2
    and cleared.challenge_score == 80
    and !probe.ok
    and probe.challenge_state == 2
    and advanced.challenge_round == 2
    and advanced.challenge_attempts == 0
    and advanced.challenge_hints == 0
}

## Buttons and typed commands are case-insensitive; unknown commands
## and extra words get an explicit refusal, not silence.
expect {
    s0 = update(init(0), 1, "Challenge\n")
    h1 = update(s0, 1, "Hint")
    cleared = update(h1, 1, "READ 120 0 10 30")
    round2 = update(cleared, 1, "Next")
    helped = update(round2, 1, "Help")
    locked_reset = update(round2, 1, "Reset")
    unknown = update(init(0), 1, "frobnicate")
    extra = update(init(0), 1, "challenge now")
    s0.challenge_state == 1
    and h1.challenge_hints == 1
    and cleared.challenge_state == 2
    and cleared.challenge_score == 85
    and round2.challenge_round == 2
    and helped.ok
    and !locked_reset.ok
    and locked_reset.challenge_state == 1
    and !unknown.ok
    and Str.contains(unknown.message, "Unknown command 'frobnicate'")
    and !extra.ok
    and extra.challenge_state == 0
}

## Reset outside a run keeps presets and seed; the seed shifts goals;
## snapshots carry no challenge state and cannot forge one.
expect {
    p1 = update(init(2), 1, "read 320 72 14 30")
    p2 = update(p1, 1, "preset save novel")
    wiped = update(p2, 1, "reset")
    listed = update(wiped, 1, "presets")
    seeded = update(wiped, 1, "challenge")
    solved = update(seeded, 1, "read 160 0 10 40")
    forged = restore("challenge 5 500")
    snap = snapshot(solved)
    wiped.ok
    and snapshot(wiped) == ""
    and wiped.seed == 2
    and Str.contains(Commands.arg(lines(listed), 0), "novel:")
    and Str.contains(seeded.message, "book 140+")
    and solved.challenge_state == 2
    and forged.challenge_round == 0
    and forged.challenge_score == 0
    and snap == "read 160 0 10 40"
    and restore(snap).challenge_state == 0
}

## Challenge anti-cheese: leaving one page, or sitting a one-minute
## session at a huge pace, are scored misses - a real plan still clears.
expect {
    s0 = update(init(0), 1, "challenge")
    one_page = update(s0, 1, "read 100 99 1 1000")
    one_minute = update(one_page, 1, "read 120 0 10 1000")
    cleared = update(one_minute, 1, "read 120 0 10 30")
    one_page.challenge_state == 1
    and one_page.challenge_attempts == 1
    and Str.contains(one_page.message, "Danger: only 1 pages left")
    and one_minute.challenge_attempts == 2
    and Str.contains(one_minute.message, "Danger: session 1 min is under 15")
    and cleared.challenge_state == 2
    and cleared.challenge_score == 60
}

## Buttons are state-aware and every advertised label is live in its
## state; a stale pre-challenge plan is hidden until the first attempt
## of a round, then the attempted plan shows as feedback.
expect {
    planned = update(init(0), 1, "read 320 72 14 30")
    s0 = update(planned, 1, "challenge")
    h1 = update(s0, 1, "hint")
    h2 = update(h1, 1, "hint")
    missed = update(h2, 1, "read 50 0 10 30")
    cleared = update(missed, 1, "read 120 0 10 30")
    round2 = update(cleared, 1, "next")
    Str.contains(stdio_view(planned), "Buttons: [challenge] [example] [help] [reset]")
    and Str.contains(stdio_view(s0), "Buttons: [hint] [help]")
    and Str.contains(stdio_view(h2), "Buttons: [help]")
    and Str.contains(stdio_view(cleared), "Buttons: [next] [help]")
    and !Str.contains(Str.join_with(lines(s0), "\n"), "248 pages left")
    and List.len(lines(s0)) == 3
    and Str.contains(Str.join_with(lines(missed), "\n"), "50 pages left")
    and !Str.contains(Str.join_with(lines(round2), "\n"), "120 pages left")
    and round2.challenge_round == 2
}

## Invalid input is never silent: wrong arity, non-numbers and empty
## input explain themselves; tabs separate words like spaces, and a
## tab-separated preset name keeps its case.
expect {
    short = update(init(0), 1, "read 320 72")
    words = update(init(0), 1, "read many 72 14 30")
    empty = update(init(0), 1, "")
    tabbed = update(init(0), 1, "READ\t320 72 14 30")
    saved = update(tabbed, 1, "preset save Novel")
    wiped = update(saved, 1, "read 200 0 10 25")
    loaded = update(wiped, 1, "preset\tload\tNovel")
    !short.ok
    and Str.contains(short.message, "four whole numbers")
    and !words.ok
    and Str.contains(words.message, "whole numbers only")
    and !empty.ok
    and Str.contains(empty.message, "Enter a command")
    and tabbed.ok
    and Commands.arg(lines(tabbed), 0) == "248 pages left"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "248 pages left"
}
