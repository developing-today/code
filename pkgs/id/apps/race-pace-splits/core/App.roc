import lib.RocNum
import kit.Commands
import kit.Panel
import util.Workspace
import util.WorkspaceModes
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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
    Challenge,
]

ChallengePhase : [Idle, Playing, Won, Lost]

## Arcade "Pace Call" state. Rounds are derived arithmetically from
## seed + round + difficulty, so a run is fully deterministic and a
## snapshot only needs these counters (see snapshot/restore).
Challenge : {
    phase : ChallengePhase,
    seed : U64,
    difficulty : U64,
    round : U64,
    cleared : U64,
    goal : U64,
    lives : U64,
    tries : U64,
    score : U64,
    streak : U64,
    best_streak : U64,
    hints : U64,
}

PaceParams : {
    secs : U64,
    km : U64,
    label : Str,
    message : Str,
}

Model : {
    secs : U64,
    km : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
    challenge : Challenge,
}

title = "Race Pace & Split Calculator"
app_id = "race-pace-splits"
help = "Enter pace 50:00 10 for the per-kilometre splits of a 50:00 10 km race, or predict 50:00 10 20 for an even-pace 20 km prediction from a 10 km time. Type challenge for Pace Call, an arcade pace-guessing game."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
challenge_help = "Pace Call: challenge starts a run, answer <m:ss> (or bare m:ss/seconds) guesses the pace, hint costs 30 points from the round award (or your score if you lose the round), next starts a harder run after a win and retries the same difficulty after a loss, reset restarts the run keeping your calculation, quit returns to the calculator. Commands are case-insensitive."
button_row = "Buttons: [Hint] [Quit] [Help] [Reset]"
no_hint_button_row = "Buttons: [Quit] [Help] [Reset]"
finished_button_row = "Buttons: [Next] [Challenge] [Quit] [Help] [Reset]"
calc_button_row = "Buttons: [Challenge] [Example] [Help] [Reset]"

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## Reset/example/help are intercepted here (case-insensitively, so the
## declared Buttons row dispatches exactly as typed text does) instead
## of falling to Commands.dispatch, whose reset is init(0): that wiped
## the calculation, workspace, seed, and any live run, and whose
## example overwrote the calculator view mid-round. Here reset
## restarts a run at the same difficulty with a fresh seed while
## keeping the calculation and workspace, example is refused while a
## run is live or finished (it must not become a side door out of the
## round), and help never disturbs the current mode.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    word = lower_ascii(Str.trim(raw))
    if word == "reset" {
        apply_reset(model)
    } else if word == "example" {
        if model.challenge.phase == Idle {
            example(model)
        } else {
            usage_error(model, "Example is paused during Pace Call: answer, hint, next, reset, or quit first.")
        }
    } else if word == "help" or word == "?" {
        { ..model, ok: Bool.True, message: "${help} ${workspace_help} ${challenge_help}" }
    } else {
        Commands.dispatch(model, raw, 4000, "Work out a race pace with pace followed by a finish time and distance in kilometres. ${help} ${workspace_help} ${challenge_help}", { reset: init, example, apply })
    }
}

apply_reset : Model -> Model
apply_reset = |model| {
    c = model.challenge
    if c.phase == Idle {
        { ..model, mode: Calc, ok: Bool.True, message: "Reset - back to the calculator; calculation, workspace, and Pace Call seed kept." }
    } else {
        restarted = start_run(model, c.difficulty, c.seed + 17)
        { ..restarted, message: "Run reset at difficulty ${c.difficulty.to_str()} with fresh rounds - calculation and workspace kept." }
    }
}

## ASCII-lowercase a command word so dispatch is case-insensitive
## (button labels, text box, and terminal all behave the same).
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

init : U64 -> Model
init = |seed| {
    secs: 0,
    km: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
    challenge: initial_challenge(seed),
}

initial_challenge : U64 -> Challenge
initial_challenge = |seed| {
    phase: Idle,
    seed: seed % 10000,
    difficulty: 1,
    round: 1,
    cleared: 0,
    goal: 6,
    lives: 3,
    tries: 3,
    score: 0,
    streak: 0,
    best_streak: 0,
    hints: 0,
}

example : Model -> Model
example = |model| apply(model, ["pace", "50:00", "10"])

## Command words (and workspace subcommands) dispatch
## case-insensitively; arguments such as preset names keep their case.
normalize_words : List(Str) -> List(Str)
normalize_words = |words| {
    first = lower_ascii(Commands.arg(words, 0))
    rest = List.drop_first(words, 1)
    if List.len(words) >= 2 and (first == "preset" or first == "history" or first == "export" or first == "pin" or first == "quit") {
        List.concat([first, lower_ascii(Commands.arg(words, 1))], List.drop_first(words, 2))
    } else {
        List.concat([first], rest)
    }
}

apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = if List.is_empty(raw_words) { raw_words } else { normalize_words(raw_words) }
    match try_challenge(model, words) {
        Ok(next) => next
        Err(NotChallenge) =>
            match try_workspace(model, words) {
                Ok(next) => next
                Err(NotWorkspace) => apply_calc(model, words)
            }
    }
}

parse_pace_cmd : List(Str) -> Try(PaceParams, Str)
parse_pace_cmd = |words| {
    if Commands.arg(words, 0) == "pace" and List.len(words) == 3 {
        match parse_time(Commands.arg(words, 1)) {
            Ok(secs) =>
                match parse_km(Commands.arg(words, 2)) {
                    Ok(km) => Ok({ secs, km, label: "pace", message: "Splits below." })
                    Err(_) => Err("Enter a whole distance in kilometres from 1 to 200 after the finish time.")
                }

            Err(_) => Err("Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00).")
        }
    } else if Commands.arg(words, 0) == "predict" and List.len(words) == 4 {
        match parse_time(Commands.arg(words, 1)) {
            Ok(secs) =>
                match parse_km(Commands.arg(words, 2)) {
                    Ok(from_km) =>
                        match parse_km(Commands.arg(words, 3)) {
                            Ok(to_km) => Ok({ secs: secs * to_km / from_km, km: to_km, label: "predict", message: "Even-pace prediction below." })
                            Err(_) => Err("Enter a whole target distance in kilometres from 1 to 200.")
                        }

                    Err(_) => Err("Enter a whole source distance in kilometres from 1 to 200.")
                }

            Err(_) => Err("Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00).")
        }
    } else {
        Err("Try pace followed by a finish time and kilometres, or predict followed by a time and two distances.")
    }
}

pace_label_for : U64, U64 -> Str
pace_label_for = |secs, km| {
    base = secs / km
    rem = secs % km
    if rem == 0 {
        "${fmt(base)} per km"
    } else {
        "${fmt(base)}-${fmt(base + 1)} per km"
    }
}

summary_for_pace : U64, U64 -> Str
summary_for_pace = |secs, km|
    "Finish: ${fmt(secs)} for ${km.to_str()} km | Target pace: ${pace_label_for(secs, km)}"

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_pace_cmd(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(p) => {
        input = "pace ${fmt(p.secs)} ${p.km.to_str()}"
        summary = summary_for_pace(p.secs, p.km)
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, p.label, input, summary)
        {
            secs: p.secs,
            km: p.km,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: p.message,
            challenge: model.challenge,
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, secs: 0, km: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_pace_cmd(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { secs: p.secs, km: p.km, workspace: ws, mode: Calc, ok: Bool.True, message: msg, challenge: model.challenge }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceModes.preset(model, words, "Run a pace or predict calculation", load_active_fields)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Run a pace or predict calculation")

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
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
            match (parse_pace_cmd(Str.split_on(a.input, " ")), parse_pace_cmd(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => [
                    slot_a_line,
                    slot_b_line,
                    "Finish: A=${fmt(pa.secs)}, B=${fmt(pb.secs)} | Pace: A=${pace_label_for(pa.secs, pa.km)}, B=${pace_label_for(pb.secs, pb.km)}",
                ]
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

## Parse a whole number from ASCII digits only (no sign, no decimals);
## an empty or non-digit string is an error, never a silent zero.
parse_km : Str -> Try(U64, [Invalid])
parse_km = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value >= 1 and value <= 200 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse one time field: ASCII digits only, zero allowed.
parse_field : Str -> Try(U64, [Invalid])
parse_field = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value <= 9999 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse "mm:ss" or "h:mm:ss" into total seconds; every field must be
## ASCII digits, minutes and seconds fields must be under 60 when a
## larger field precedes them, and the total must be positive.
parse_time : Str -> Try(U64, [Invalid])
parse_time = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) == 2 or List.len(parts) == 3 {
        fields = List.map(parts, |part| parse_field(part))
        if List.any(fields, |field| match field { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            Err(Invalid)
        } else {
            values = List.map(fields, |field| match field { Ok(v) => v, Err(_) => 0 })
            total = List.fold(values, 0, |acc, v| acc * 60 + v)
            tail_ok = List.all(List.drop_first(values, 1), |v| v < 60)
            if total > 0 and tail_ok and total <= 359999 { Ok(total) } else { Err(Invalid) }
        }
    } else {
        Err(Invalid)
    }
}

## Format total seconds as "m:ss" under an hour, else "h:mm:ss".
fmt : U64 -> Str
fmt = |secs| {
    h = secs / 3600
    m = (secs % 3600) / 60
    s = secs % 60
    if h > 0 {
        "${h.to_str()}:${pad2(m)}:${pad2(s)}"
    } else {
        "${m.to_str()}:${pad2(s)}"
    }
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

## Even splits: each kilometre takes secs/km seconds, with the first
## (secs % km) splits one second longer, so the cumulative split times
## sum exactly to the finish time.
lines : Model -> List(Str)
lines = |model| match model.mode {
    Calc => {
        if model.km == 0 {
            [calc_button_row]
        } else {
            base = model.secs / model.km
            rem = model.secs % model.km
            header = [
                "Finish: ${fmt(model.secs)} for ${model.km.to_str()} km",
                "Target pace: ${pace_label_for(model.secs, model.km)}",
            ]
            splits = split_lines(model.km, base, rem, 1, 0, [])
            List.concat(List.concat(header, splits), ["Total: ${fmt(model.secs)}", calc_button_row])
        }
    }
    Presets => {
        presets = Workspace.list_presets(model.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>.", calc_button_row]
        } else {
            List.append(List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}"), calc_button_row)
        }
    }
    History => {
        entries = Workspace.recent_entries(model.workspace)
        if List.is_empty(entries) {
            ["No history entries yet.", calc_button_row]
        } else {
            List.append(List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}"), calc_button_row)
        }
    }
    Compare => List.append(compare_lines(model.workspace), calc_button_row)
    Challenge => challenge_lines(model)
    Export(Csv) => Str.split_on(Workspace.to_csv(model.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(model.workspace), "\n")
    Export(Json) => [Workspace.to_json(model.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(model.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

split_lines : U64, U64, U64, U64, U64, List(Str) -> List(Str)
split_lines = |km, base, rem, k, cum, acc| {
    if k > km {
        acc
    } else {
        step = if k <= rem { base + 1 } else { base }
        next_cum = cum + step
        split_lines(km, base, rem, k + 1, next_cum, List.append(acc, "Km ${k.to_str()}: ${fmt(next_cum)}"))
    }
}

## ---- Pace Call arcade challenge ----
##
## Clear `goal` rounds before 3 lives run out; each round allows 3
## tries, and exhausting them costs a life and moves to a new round.
## Rounds cycle through three question kinds by round number:
##   round % 3 == 1: even pace for a distance + target finish time
##   round % 3 == 2: pace needed for the rest after a slow split
##   round % 3 == 0: negative split - second-half pace given the
##                   first-half pace and the target finish time
## Later rounds (and higher difficulties, via `next`) use longer
## distances, faster paces, and a tighter tolerance. Correct answers
## score 100 + 25 per spare try + 10 per streak + 50 per difficulty
## above the first, minus 30 per hint used that round (so a hint is
## never free, even at score 0: it is charged against the round award,
## floored at 10 points, or against the score if the round is lost);
## a hint narrows the pace to a 60s-wide range, then 20s-wide (at most
## two hints per round), offset from the pace so the range midpoint
## is never the answer. While a run is live or
## finished every other command (pace/predict as an exact-answer
## oracle, undo/preset/example as a refund or escape) is refused with
## a notice; the calculator is untouched underneath and returns on
## quit. Difficulty caps at 5 and grade thresholds scale with goal
## and difficulty, so later runs cannot inflate the grade.

## Words arrive normalized to lowercase (see normalize_words), so a
## single comparison covers every casing of a button label.
cmd_is : Str, Str -> Bool
cmd_is = |word, lower| word == lower

usage_error : Model, Str -> Model
usage_error = |model, msg| { ..model, ok: Bool.False, message: msg }

goal_for : U64 -> U64
goal_for = |difficulty| if difficulty <= 1 { 6 } else if difficulty == 2 { 7 } else { 8 }

start_run : Model, U64, U64 -> Model
start_run = |model, difficulty, seed| {
    ..model,
    mode: Challenge,
    ok: Bool.True,
    message: if difficulty > 1 {
        "Harder run at difficulty ${difficulty.to_str()} - guess the pace!"
    } else {
        "Pace Call: guess the pace to clear ${goal_for(difficulty).to_str()} rounds!"
    },
    challenge: {
        phase: Playing,
        seed: seed % 10000,
        difficulty,
        round: 1,
        cleared: 0,
        goal: goal_for(difficulty),
        lives: 3,
        tries: 3,
        score: 0,
        streak: 0,
        best_streak: 0,
        hints: 0,
    },
}

try_challenge : Model, List(Str) -> Try(Model, [NotChallenge])
try_challenge = |model, words| {
    first = Commands.arg(words, 0)
    if cmd_is(first, "challenge") {
        if List.len(words) == 1 and model.challenge.phase == Playing {
            Ok(usage_error(model, "Run already live: answer, hint, reset to restart it, or quit first."))
        } else if List.len(words) == 1 {
            Ok(start_run(model, 1, model.challenge.seed + 1))
        } else {
            Ok(usage_error(model, "Type challenge on its own to start Pace Call."))
        }
    } else if cmd_is(first, "answer") {
        if List.len(words) == 2 {
            Ok(apply_answer(model, Commands.arg(words, 1)))
        } else {
            Ok(usage_error(model, "Type answer followed by a pace, e.g. answer 5:00."))
        }
    } else if cmd_is(first, "hint") {
        if List.len(words) == 1 {
            Ok(apply_hint(model))
        } else {
            Ok(usage_error(model, "Type hint on its own for a pace range (-30 from the round award)."))
        }
    } else if cmd_is(first, "next") {
        if List.len(words) == 1 {
            Ok(apply_next(model))
        } else {
            Ok(usage_error(model, "Type next on its own after a win or loss."))
        }
    } else if cmd_is(first, "quit") {
        if List.len(words) == 1 or (List.len(words) == 2 and cmd_is(Commands.arg(words, 1), "challenge")) {
            Ok(apply_quit(model))
        } else {
            Ok(usage_error(model, "Type quit to return to the calculator."))
        }
    } else if cmd_is(first, "help") and List.len(words) == 1 {
        Ok({ ..model, ok: Bool.True, message: "${help} ${challenge_help}" })
    } else if model.challenge.phase == Playing and List.len(words) == 1 and is_answer_text(first) {
        # A bare pace (5:00 or 300) is an answer while a round is live;
        # in the calculator it stays an ordinary typed error.
        Ok(apply_answer(model, first))
    } else if model.challenge.phase == Playing {
        Ok(usage_error(model, "Pace Call in progress: answer <m:ss>, hint, or quit."))
    } else if model.challenge.phase != Idle {
        Ok(usage_error(model, "Run over: next to continue, challenge to restart, quit."))
    } else {
        Err(NotChallenge)
    }
}

apply_quit : Model -> Model
apply_quit = |model| {
    if model.challenge.phase == Idle {
        usage_error(model, "Already in the calculator. Type challenge for Pace Call.")
    } else {
        {
            ..model,
            mode: Calc,
            ok: Bool.True,
            message: "Back to the calculator.",
            challenge: { ..model.challenge, phase: Idle },
        }
    }
}

apply_next : Model -> Model
apply_next = |model| {
    c = model.challenge
    if c.phase == Lost {
        # Losing must not escalate: retry the same difficulty with
        # fresh rounds instead of spiralling to the cap.
        retried = start_run(model, c.difficulty, c.seed + 17)
        { ..retried, message: "Retry at difficulty ${c.difficulty.to_str()} - fresh rounds, calculation kept." }
    } else if c.phase == Won {
        if c.difficulty >= 5 {
            capped = start_run(model, 5, c.seed + 17)
            { ..capped, message: "Max difficulty 5 - fresh run with new rounds, calculation kept." }
        } else {
            start_run(model, c.difficulty + 1, c.seed + 17)
        }
    } else if c.phase == Playing {
        usage_error(model, "Finish this round first: answer, hint, or quit.")
    } else {
        usage_error(model, "No finished run. Type challenge to start Pace Call.")
    }
}

apply_hint : Model -> Model
apply_hint = |model| {
    c = model.challenge
    if c.phase != Playing {
        usage_error(model, "Hints need a live round. Type challenge to start Pace Call.")
    } else if c.hints >= 2 {
        usage_error(model, "No hints left this round.")
    } else {
        hinted = { ..c, hints: c.hints + 1 }
        {
            ..model,
            mode: Challenge,
            ok: Bool.True,
            message: "Hint (-30 from this round's award): pace is ${hint_range_text(hinted)}/km.",
            challenge: hinted,
        }
    }
}

hint_range : Challenge -> U64
hint_range = |c| if c.hints >= 2 { 10 } else { 30 }

hint_range_text : Challenge -> Str
hint_range_text = |c| {
    pace = challenge_pace_secs(c)
    span = hint_range(c)
    # Offset the whole range by a seed-derived amount smaller than
    # the span: the pace stays inside, but the midpoint (the obvious
    # guess) is 12-24s (first hint) or 4-7s (second) away from it.
    h = challenge_mix(c.seed + c.hints * 31, c.round, c.difficulty + 7)
    mag = if span >= 30 { 12 + h % 13 } else { 4 + h % 4 }
    low = if h % 2 == 0 { pace - span + mag } else { pace - span - mag }
    high = if h % 2 == 0 { pace + span + mag } else { pace + span - mag }
    "${fmt(low)}-${fmt(high)}"
}

## Answers are a pace as m:ss (5:00) or plain seconds per km (300),
## between 1:00 and 30:00 per km; anything else is a format error
## that does not consume a try.
parse_answer : Str -> Try(U64, [Invalid])
parse_answer = |text| {
    parsed = if Str.contains(text, ":") { parse_time(text) } else { parse_field(text) }
    match parsed {
        Ok(v) => if v >= 60 and v <= 1800 { Ok(v) } else { Err(Invalid) }
        Err(_) => Err(Invalid)
    }
}

is_answer_text : Str -> Bool
is_answer_text = |text| match parse_answer(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

apply_answer : Model, Str -> Model
apply_answer = |model, text| {
    c = model.challenge
    if c.phase != Playing {
        usage_error(model, "No live round. Type challenge to start Pace Call.")
    } else {
        match parse_answer(text) {
            Err(_) => usage_error(model, "Answer as m:ss per km (e.g. 5:00) or seconds (300).")
            Ok(guess) => judge_answer(model, guess)
        }
    }
}

judge_answer : Model, U64 -> Model
judge_answer = |model, guess| {
    c = model.challenge
    pace = challenge_pace_secs(c)
    if RocNum.abs_diff(guess, pace) <= challenge_tolerance(c) {
        spare = if c.tries > 0 { c.tries - 1 } else { 0 }
        level = if c.difficulty > 0 { c.difficulty - 1 } else { 0 }
        gross = 100 + spare * 25 + c.streak * 10 + level * 50
        points = if gross > c.hints * 30 + 10 { gross - c.hints * 30 } else { 10 }
        new_streak = c.streak + 1
        scored = {
            ..c,
            cleared: c.cleared + 1,
            score: c.score + points,
            streak: new_streak,
            best_streak: if new_streak > c.best_streak { new_streak } else { c.best_streak },
        }
        if scored.cleared >= c.goal {
            {
                ..model,
                mode: Challenge,
                ok: Bool.True,
                message: "Correct! +${points.to_str()} points - you win, grade ${challenge_grade(scored)}!",
                challenge: { ..scored, phase: Won },
            }
        } else {
            {
                ..model,
                mode: Challenge,
                ok: Bool.True,
                message: "Correct! +${points.to_str()} points. Round ${(c.round + 1).to_str()} next.",
                challenge: { ..scored, round: c.round + 1, tries: 3, hints: 0 },
            }
        }
    } else if c.tries > 1 {
        direction = if guess < pace { "Too fast - ease off." } else { "Too slow - push harder." }
        {
            ..model,
            mode: Challenge,
            ok: Bool.True,
            message: "${direction} ${(c.tries - 1).to_str()} tries left this round.",
            challenge: { ..c, tries: c.tries - 1, streak: 0 },
        }
    } else if c.lives > 1 {
        # Hints are charged even when the round is lost, so they
        # cannot be spent for free on a round you then throw.
        charged = if c.score > c.hints * 30 { c.score - c.hints * 30 } else { 0 }
        {
            ..model,
            mode: Challenge,
            ok: Bool.True,
            message: "Round lost - pace was ${fmt(pace)}/km. ${(c.lives - 1).to_str()} lives left.",
            challenge: { ..c, round: c.round + 1, lives: c.lives - 1, tries: 3, hints: 0, streak: 0, score: charged },
        }
    } else {
        charged = if c.score > c.hints * 30 { c.score - c.hints * 30 } else { 0 }
        {
            ..model,
            mode: Challenge,
            ok: Bool.True,
            message: "Out of lives - pace was ${fmt(pace)}/km. Type next or quit.",
            challenge: { ..c, phase: Lost, lives: 0, tries: 0, streak: 0, score: charged },
        }
    }
}

## Grade thresholds scale with the goal and the per-round difficulty
## bonus, so a longer/harder run must actually score more for an S.
challenge_grade : Challenge -> Str
challenge_grade = |c| {
    level = if c.difficulty > 0 { c.difficulty - 1 } else { 0 }
    if c.score >= c.goal * 140 + level * c.goal * 50 {
        "S"
    } else if c.score >= c.goal * 110 + level * c.goal * 50 {
        "A"
    } else if c.score >= c.goal * 80 + level * c.goal * 50 {
        "B"
    } else {
        "C"
    }
}

## Escalation index: difficulty shifts a run two stages harder.
challenge_stage : Challenge -> U64
challenge_stage = |c| c.round + (if c.difficulty > 0 { c.difficulty - 1 } else { 0 }) * 2

challenge_tolerance : Challenge -> U64
challenge_tolerance = |c| {
    stage = challenge_stage(c)
    if stage <= 1 {
        5
    } else if stage == 2 {
        4
    } else if stage == 3 {
        3
    } else if stage == 4 {
        2
    } else {
        1
    }
}

challenge_km : Challenge -> U64
challenge_km = |c| {
    stage = challenge_stage(c)
    base = if stage <= 1 {
        5
    } else if stage <= 3 {
        10
    } else if stage == 4 {
        15
    } else if stage <= 6 {
        21
    } else if stage == 7 {
        30
    } else {
        42
    }
    # Negative-split rounds need an even distance for two halves.
    if c.round % 3 == 0 and base % 2 == 1 { base - 1 } else { base }
}

## Nonlinear seed mixing (bounded inputs, so no U64 overflow): a
## revealed pace no longer shifts linearly into the next round's
## pace, and adjacent seeds do not produce adjacent rounds.
challenge_mix : U64, U64, U64 -> U64
challenge_mix = |a, b, c| {
    x = a * 1013 + b * 9176 + c * 131 + 17
    (x * x + x * 37) % 1000003
}

## The pace the player must name, in seconds per km: faster at later
## stages, varied deterministically by seed, rounded to 5 seconds.
challenge_pace_secs : Challenge -> U64
challenge_pace_secs = |c| {
    stage = challenge_stage(c)
    capped = if stage > 6 { 6 } else { stage }
    variation = challenge_mix(c.seed, c.round, c.difficulty) % 61
    raw = 330 - capped * 10 - 30 + variation
    (raw / 5) * 5
}

## How much slower than the answer pace the opening split was run.
challenge_delta : Challenge -> U64
challenge_delta = |c| 15 + (challenge_mix(c.seed, c.round, c.difficulty + 11) % 4) * 5

challenge_split_km : Challenge -> U64
challenge_split_km = |c| challenge_km(c) / 2

challenge_first_pace_secs : Challenge -> U64
challenge_first_pace_secs = |c| challenge_pace_secs(c) + challenge_delta(c)

challenge_elapsed_secs : Challenge -> U64
challenge_elapsed_secs = |c| challenge_split_km(c) * challenge_first_pace_secs(c)

challenge_finish_secs : Challenge -> U64
challenge_finish_secs = |c| {
    if c.round % 3 == 1 {
        challenge_pace_secs(c) * challenge_km(c)
    } else {
        challenge_elapsed_secs(c) + (challenge_km(c) - challenge_split_km(c)) * challenge_pace_secs(c)
    }
}

challenge_question_lines : Challenge -> List(Str)
challenge_question_lines = |c| {
    km = challenge_km(c)
    finish = fmt(challenge_finish_secs(c))
    if c.round % 3 == 1 {
        [
            "Race: ${km.to_str()} km, target finish ${finish}.",
            "What pace per km? Answer m:ss or seconds.",
        ]
    } else if c.round % 3 == 2 {
        [
            "Split check: ${challenge_split_km(c).to_str()} km done in ${fmt(challenge_elapsed_secs(c))} of ${km.to_str()} km.",
            "Target finish ${finish}. Pace for the rest? m:ss/km.",
        ]
    } else {
        [
            "Negative split: first ${challenge_split_km(c).to_str()} km at ${fmt(challenge_first_pace_secs(c))}/km.",
            "Target finish ${finish} for ${km.to_str()} km. Second-half pace?",
        ]
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    match c.phase {
        Idle => ["Type challenge to start Pace Call.", calc_button_row]
        Playing => {
            header = [
                "PACE CALL Round ${c.round.to_str()} | Cleared ${c.cleared.to_str()}/${c.goal.to_str()} | Lives ${c.lives.to_str()}",
                "Score ${c.score.to_str()} | Streak ${c.streak.to_str()} | Tries ${c.tries.to_str()} | Within ${challenge_tolerance(c).to_str()}s/km | Difficulty ${c.difficulty.to_str()}",
            ]
            hint_lines = if c.hints > 0 { ["Hint range: ${hint_range_text(c)} per km."] } else { [] }
            danger_lines = if c.lives == 1 and c.tries == 1 {
                ["DANGER: last life and last try this round!"]
            } else if c.lives == 1 {
                ["DANGER: last life!"]
            } else if c.tries == 1 {
                ["DANGER: last try this round!"]
            } else {
                []
            }
            footer = if c.hints >= 2 {
                ["answer <m:ss> | no hints left | quit", no_hint_button_row]
            } else {
                ["answer <m:ss> | hint (-30 award) | quit", button_row]
            }
            List.concat(
                List.concat(List.concat(header, challenge_question_lines(c)), List.concat(hint_lines, danger_lines)),
                footer,
            )
        }
        Won => [
            "PACE CALL - YOU WIN! Grade ${challenge_grade(c)}",
            "Score ${c.score.to_str()} | Lives left ${c.lives.to_str()} | Best streak ${c.best_streak.to_str()}",
            "Cleared ${c.cleared.to_str()}/${c.goal.to_str()} rounds at difficulty ${c.difficulty.to_str()}.",
            "Type next for a harder run, or quit for the calculator.",
            finished_button_row,
        ]
        Lost => [
            "PACE CALL - OUT OF LIVES - Grade ${challenge_grade(c)}",
            "Score ${c.score.to_str()} | Cleared ${c.cleared.to_str()}/${c.goal.to_str()} | Best streak ${c.best_streak.to_str()}",
            "Difficulty ${c.difficulty.to_str()} run over at round ${c.round.to_str()}.",
            "Type next to retry difficulty ${c.difficulty.to_str()}, or quit for the calculator.",
            finished_button_row,
        ]
    }
}

## Snapshot: the legacy form is exactly "pace <time> <km>" (or empty).
## A live or finished Pace Call run appends an additive positional
## suffix after " | ": challenge <seed> <difficulty> <round> <cleared>
## <goal> <lives> <tries> <score> <streak> <best> <hints> <phase>
## <checksum>.
## With no calculation the suffix stands alone. Legacy snapshots have
## no suffix and restore exactly as before; quitting a run returns
## the snapshot to the legacy form.
snapshot : Model -> Str
snapshot = |model| {
    base = if model.km == 0 { "" } else { "pace ${fmt(model.secs)} ${model.km.to_str()}" }
    if model.challenge.phase == Idle {
        base
    } else {
        c = model.challenge
        suffix = "challenge ${c.seed.to_str()} ${c.difficulty.to_str()} ${c.round.to_str()} ${c.cleared.to_str()} ${c.goal.to_str()} ${c.lives.to_str()} ${c.tries.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.best_streak.to_str()} ${c.hints.to_str()} ${phase_word(c.phase)} ${snapshot_checksum(c).to_str()}"
        if Str.is_empty(base) { suffix } else { "${base} | ${suffix}" }
    }
}

## Integrity tag over every counter and the phase, so a hand-edited
## suffix (e.g. jumping to cleared 5 with a near-max score, which is
## merely "reachable" on paper) is rejected. Bounded counters keep
## the weighted sum far inside U64.
snapshot_checksum : Challenge -> U64
snapshot_checksum = |c| {
    phase_code = match c.phase {
        Idle => 0
        Playing => 1
        Won => 2
        Lost => 3
    }
    (c.seed * 31 + c.difficulty * 101 + c.round * 1009 + c.cleared * 10007 + c.goal * 17 + c.lives * 100003 + c.tries * 1000003 + c.score * 37 + c.streak * 7919 + c.best_streak * 104729 + c.hints * 1299709 + phase_code * 15485863) % 99991
}

phase_word : ChallengePhase -> Str
phase_word = |phase| match phase {
    Idle => "idle"
    Playing => "playing"
    Won => "won"
    Lost => "lost"
}

restore_calc : Str -> Model
restore_calc = |text| if Str.starts_with(text, "pace ") { update(init(0), 1, text) } else { init(0) }

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, " | ")
    if List.len(parts) == 2 {
        base_model = restore_calc(List.get(parts, 0) ?? "")
        match parse_challenge_snapshot(List.get(parts, 1) ?? "") {
            Ok(restored) => { ..base_model, mode: Challenge, ok: Bool.True, message: "Pace Call restored.", challenge: restored }
            Err(_) => base_model
        }
    } else if Str.starts_with(text, "challenge ") {
        match parse_challenge_snapshot(text) {
            Ok(restored) => { ..init(0), mode: Challenge, ok: Bool.True, message: "Pace Call restored.", challenge: restored }
            Err(_) => init(0)
        }
    } else {
        restore_calc(text)
    }
}

## Parse a snapshot counter: ASCII digits only, at most 9 of them.
parse_count : Str -> Try(U64, [Invalid])
parse_count = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 9 or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

snapshot_num : List(Str), U64 -> U64
snapshot_num = |words, index| match parse_count(List.get(words, index) ?? "") {
    Ok(value) => value
    Err(_) => 999999999
}

parse_challenge_snapshot : Str -> Try(Challenge, [Invalid])
parse_challenge_snapshot = |text| {
    words = Str.split_on(text, " ")
    if List.len(words) != 14 or Commands.arg(words, 0) != "challenge" {
        Err(Invalid)
    } else {
        restored = {
            phase: Playing,
            seed: snapshot_num(words, 1),
            difficulty: snapshot_num(words, 2),
            round: snapshot_num(words, 3),
            cleared: snapshot_num(words, 4),
            goal: snapshot_num(words, 5),
            lives: snapshot_num(words, 6),
            tries: snapshot_num(words, 7),
            score: snapshot_num(words, 8),
            streak: snapshot_num(words, 9),
            best_streak: snapshot_num(words, 10),
            hints: snapshot_num(words, 11),
        }
        phase = match List.get(words, 12) ?? "" {
            "playing" => Ok(Playing)
            "won" => Ok(Won)
            "lost" => Ok(Lost)
            _ => Err(Invalid)
        }
        match phase {
            Err(_) => Err(Invalid)
            Ok(parsed_phase) => {
                # Counters must be mutually reachable in a real run,
                # not merely in range: goal is fixed by difficulty,
                # round is cleared + lost rounds (+1 while playing),
                # streaks cannot exceed rounds cleared, and the score
                # cannot exceed the maximum award for rounds cleared.
                # A forged suffix (goal 1, 9 lives, score 999999)
                # therefore falls back to the plain calculator state.
                max_score = if restored.cleared == 0 { 0 } else { restored.cleared * (150 + (if restored.difficulty > 0 { restored.difficulty - 1 } else { 0 }) * 50) + 5 * restored.cleared * (restored.cleared - 1) }
                counts_ok = restored.seed <= 9999 and
                    restored.difficulty >= 1 and restored.difficulty <= 5 and
                    restored.goal == goal_for(restored.difficulty) and
                    restored.cleared <= restored.goal and
                    restored.lives <= 3 and
                    restored.tries <= 3 and
                    restored.score <= max_score and
                    restored.score % 5 == 0 and
                    restored.streak <= restored.cleared and
                    restored.best_streak >= restored.streak and
                    restored.best_streak <= restored.cleared and
                    (restored.cleared == 0 or restored.best_streak >= 1) and
                    restored.hints <= 2
                lost_rounds = if restored.lives <= 3 { 3 - restored.lives } else { 99 }
                phase_ok = match parsed_phase {
                    # A wrong guess this round (tries < 3) zeroes the
                    # streak until the round is cleared.
                    Playing => restored.lives >= 1 and restored.tries >= 1 and restored.cleared < restored.goal and restored.round == restored.cleared + lost_rounds + 1 and (restored.tries == 3 or restored.streak == 0)
                    Won => restored.cleared == restored.goal and restored.lives >= 1 and restored.tries >= 1 and restored.round == restored.cleared + lost_rounds and restored.streak >= 1
                    Lost => restored.lives == 0 and restored.tries == 0 and restored.cleared < restored.goal and restored.round == restored.cleared + 3 and restored.streak == 0
                    Idle => Bool.False
                }
                candidate = { ..restored, phase: parsed_phase }
                if counts_ok and phase_ok and snapshot_num(words, 13) == snapshot_checksum(candidate) {
                    Ok(candidate)
                } else {
                    Err(Invalid)
                }
            }
        }
    }
}

## Oracles: the filed worked example (a 50:00 10K needs 5:00/km even
## splits, all ten kilometre splits listed, summing to 50:00), an
## even-pace prediction (50:00 for 10 km predicts 1:40:00 for 20 km at
## the same 5:00/km), remainder distribution (10 seconds over 3 km is
## 4, 3, 3), typed errors, and the snapshot round-trip.
expect lines(example(init(0))) == ["Finish: 50:00 for 10 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Total: 50:00", calc_button_row]
expect lines(update(init(0), 1, "predict 50:00 10 20")) == ["Finish: 1:40:00 for 20 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Km 11: 55:00", "Km 12: 1:00:00", "Km 13: 1:05:00", "Km 14: 1:10:00", "Km 15: 1:15:00", "Km 16: 1:20:00", "Km 17: 1:25:00", "Km 18: 1:30:00", "Km 19: 1:35:00", "Km 20: 1:40:00", "Total: 1:40:00", calc_button_row]
expect lines(update(init(0), 1, "pace 0:10 3")) == ["Finish: 0:10 for 3 km", "Target pace: 0:03-0:04 per km", "Km 1: 0:04", "Km 2: 0:07", "Km 3: 0:10", "Total: 0:10", calc_button_row]
expect !update(init(0), 1, "pace").ok
expect !update(init(0), 1, "pace ten 10").ok
expect !update(init(0), 1, "pace 50:00 0").ok
expect !update(init(0), 1, "pace 50:99 10").ok
expect !update(init(0), 1, "stroll 50:00 10").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Km 10: 50:00")
expect Str.contains(view(example(init(0))), "Race Pace & Split Calculator")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save tenk")
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load tenk")
    m5 = update(m4, 1, "preset del tenk")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "tenk: pace 50:00 10")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load tenk").ok
}

## Workspace oracle: history newest-first preserves predict label and clear keeps pins/presets.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save goal")
    m4 = update(m3, 1, "predict 50:00 10 20")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 3 and
        List.get(entries, 2) == Ok(calc_button_row) and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 [predict]") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 [pace]") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B compare shows finish times and paces for both slots.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Finish: A=50:00, B=20:00")) and
        List.any(cmp_lines, |l| Str.contains(l, "Pace: A=5:00 per km, B=4:00 per km"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pace 20:00 5")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "pace 50:00 10" and
        snapshot(m4) == "pace 20:00 5" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save easy")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "easy") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:race-pace-splits:preset:easy")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("pace 50:00 10")
    legacy.ok and legacy == example(init(0))
}

## Pace Call oracle: answering every round's derived pace at the
## first try clears all 6 rounds (even, split, and negative-split
## questions), scoring 150+160+170+180+190+200 with streak bonuses.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    m3 = update(m2, 1, "answer ${fmt(challenge_pace_secs(m2.challenge))}")
    m4 = update(m3, 1, "answer ${fmt(challenge_pace_secs(m3.challenge))}")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge))}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge))}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge))}")
    m1.challenge.phase == Playing and
        Str.contains(view(m1), "PACE CALL Round 1") and
        Str.contains(view(m1), button_row) and
        m7.challenge.phase == Won and
        m7.challenge.cleared == 6 and
        m7.challenge.lives == 3 and
        m7.challenge.score == 1050 and
        Str.contains(view(m7), "YOU WIN! Grade S")
}

## Pace Call oracle: three wrong tries cost a life and advance the
## round; losing all 3 lives ends the run, with a DANGER warning on
## the last life and last try.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge) + 120)}")
    m3 = update(m2, 1, "answer ${fmt(challenge_pace_secs(m2.challenge) + 120)}")
    m4 = update(m3, 1, "answer ${fmt(challenge_pace_secs(m3.challenge) + 120)}")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge) + 120)}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge) + 120)}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge) + 120)}")
    m8 = update(m7, 1, "answer ${fmt(challenge_pace_secs(m7.challenge) + 120)}")
    m9 = update(m8, 1, "answer ${fmt(challenge_pace_secs(m8.challenge) + 120)}")
    m10 = update(m9, 1, "answer ${fmt(challenge_pace_secs(m9.challenge) + 120)}")
    m2.challenge.tries == 2 and
        Str.contains(m2.message, "Too slow") and
        m4.challenge.lives == 2 and
        m4.challenge.round == 2 and
        m9.challenge.lives == 1 and
        m9.challenge.tries == 1 and
        Str.contains(view(m9), "DANGER: last life and last try") and
        m10.challenge.phase == Lost and
        m10.challenge.lives == 0 and
        Str.contains(view(m10), "OUT OF LIVES")
}

## Pace Call oracle: hints narrow the range, stop after two per
## round, and cost 30 each from the round award -- including at
## score 0, where the old immediate deduction made them free.
expect {
    m1 = update(init(0), 1, "challenge")
    free1 = update(m1, 1, "hint")
    free2 = update(free1, 1, "hint")
    free3 = update(free2, 1, "answer ${fmt(challenge_pace_secs(free2.challenge))}")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge))}")
    free1.ok and
        free3.challenge.score == 90 and
        m2.challenge.score == 150 and
        m3.ok and
        Str.contains(view(m3), "Hint range:") and
        m4.challenge.hints == 2 and
        !m5.ok and
        m6.challenge.score == 250
}

## Pace Call oracle: next after a win starts a harder run (higher
## difficulty, more rounds to clear, longer distance, tighter
## tolerance, fresh score and lives); next mid-round is refused.
expect {
    m1 = update(init(0), 1, "challenge")
    first_km = challenge_km(m1.challenge)
    first_tol = challenge_tolerance(m1.challenge)
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    m3 = update(m2, 1, "answer ${fmt(challenge_pace_secs(m2.challenge))}")
    m4 = update(m3, 1, "answer ${fmt(challenge_pace_secs(m3.challenge))}")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge))}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge))}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge))}")
    m8 = update(m7, 1, "next")
    !update(m1, 1, "next").ok and
        m7.challenge.phase == Won and
        m8.challenge.phase == Playing and
        m8.challenge.difficulty == 2 and
        m8.challenge.goal == 7 and
        m8.challenge.round == 1 and
        m8.challenge.score == 0 and
        m8.challenge.lives == 3 and
        challenge_km(m8.challenge) > first_km and
        challenge_tolerance(m8.challenge) < first_tol
}

## Pace Call oracle: legacy snapshots restore with no run in
## progress, a live run round-trips through the additive snapshot
## suffix alongside the calculation, and quitting returns the
## snapshot to the exact legacy form.
expect {
    legacy = restore("pace 50:00 10")
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    restored = restore(snapshot(m2))
    quit = update(m2, 1, "quit")
    legacy.challenge.phase == Idle and
        legacy.secs == 3000 and
        legacy.km == 10 and
        Str.contains(snapshot(m2), "pace 50:00 10 | challenge ") and
        restored.challenge == m2.challenge and
        restored.secs == 3000 and
        restored.km == 10 and
        restored.mode == Challenge and
        snapshot(quit) == "pace 50:00 10"
}

## Pace Call oracle: a bare pace answers a live round but is an
## error in the calculator, and the calculator works as before
## after quitting a run.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, fmt(challenge_pace_secs(m1.challenge)))
    m3 = update(m2, 1, "quit challenge")
    m4 = update(m3, 1, "pace 20:00 5")
    m2.challenge.cleared == 1 and
        !update(init(0), 1, "5:00").ok and
        !update(init(0), 1, "answer 5:00").ok and
        m3.challenge.phase == Idle and
        m3.mode == Calc and
        lines(m4) == ["Finish: 20:00 for 5 km", "Target pace: 4:00 per km", "Km 1: 4:00", "Km 2: 8:00", "Km 3: 12:00", "Km 4: 16:00", "Km 5: 20:00", "Total: 20:00", calc_button_row]
}

## Second-pass oracle: the calculator is not a mid-round oracle and
## workspace/example/challenge cannot refund or escape a live run;
## every refusal is a notice that leaves the run untouched. Undo
## after a loss does not un-lose it.
expect {
    m1 = update(example(init(0)), 1, "challenge")
    oracle = update(m1, 1, "pace ${fmt(challenge_finish_secs(m1.challenge))} ${challenge_km(m1.challenge).to_str()}")
    predict_oracle = update(m1, 1, "predict 50:00 10 20")
    undone = update(m1, 1, "undo")
    exemplified = update(m1, 1, "Example")
    rerolled = update(m1, 1, "challenge")
    skipped = update(m1, 1, "next")
    !oracle.ok and oracle.challenge == m1.challenge and oracle.secs == 3000 and
        !predict_oracle.ok and predict_oracle.challenge == m1.challenge and
        !undone.ok and undone.challenge == m1.challenge and
        !exemplified.ok and exemplified.challenge == m1.challenge and exemplified.mode == Challenge and
        !rerolled.ok and rerolled.challenge == m1.challenge and
        !skipped.ok and skipped.challenge == m1.challenge
}

## Second-pass oracle: declared Buttons rows are verbatim and every
## label dispatches case-insensitively, exactly as typed text does,
## in the calculator and through a win into next/quit.
expect {
    calc = update(init(0), 1, "EXAMPLE")
    m1 = update(calc, 1, "Challenge")
    m2 = update(m1, 1, "HINT")
    m3 = update(m2, 1, "ANSWER ${fmt(challenge_pace_secs(m2.challenge))}")
    m4 = update(m3, 1, "answer ${fmt(challenge_pace_secs(m3.challenge))}")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge))}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge))}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge))}")
    m8 = update(m7, 1, "answer ${fmt(challenge_pace_secs(m7.challenge))}")
    m9 = update(m8, 1, "Next")
    m10 = update(m9, 1, "Quit")
    helped = update(m10, 1, "HELP")
    List.any(lines(calc), |l| l == "Buttons: [Challenge] [Example] [Help] [Reset]") and
        Str.contains(view(m1), "Buttons: [Hint] [Quit] [Help] [Reset]") and
        m2.challenge.hints == 1 and
        m8.challenge.phase == Won and
        Str.contains(view(m8), "Buttons: [Next] [Challenge] [Quit] [Help] [Reset]") and
        m9.challenge.phase == Playing and m9.challenge.difficulty == 2 and
        m9.secs == 3000 and m9.km == 10 and
        m10.challenge.phase == Idle and m10.mode == Calc and
        helped.ok and helped.mode == Calc and
        update(init(0), 1, "PACE 50:00 10").km == 10
}

## Second-pass oracle: reset restarts a run at the same difficulty
## with fresh rounds while preserving the calculation and workspace;
## reset in the calculator preserves the setup too. Invalid and
## empty input are notices that consume no try.
expect {
    m1 = update(example(init(7)), 1, "preset save tenk")
    m2 = update(m1, 1, "challenge")
    m3 = update(m2, 1, "answer ${fmt(challenge_pace_secs(m2.challenge) + 120)}")
    m4 = update(m3, 1, "RESET")
    m5 = update(m4, 1, "quit")
    m6 = update(m5, 1, "Reset")
    bad = update(m2, 1, "answer banana")
    empty = update(m2, 1, "")
    m3.challenge.tries == 2 and
        m4.challenge.phase == Playing and
        m4.challenge.difficulty == 1 and
        m4.challenge.round == 1 and m4.challenge.tries == 3 and
        m4.challenge.lives == 3 and m4.challenge.score == 0 and
        m4.challenge.seed != m2.challenge.seed and
        m4.secs == 3000 and m4.km == 10 and
        List.len(Workspace.list_presets(m4.workspace)) == 1 and
        m6.secs == 3000 and m6.km == 10 and
        List.len(Workspace.list_presets(m6.workspace)) == 1 and
        !bad.ok and bad.challenge == m2.challenge and
        !empty.ok and empty.challenge == m2.challenge
}

## Second-pass oracle: forged snapshot suffixes (tiny goal, extra
## lives, inflated score, unreachable round/streak, trailing junk)
## are rejected to the plain calculator state, while a genuine run
## still round-trips and legacy snapshots restore exactly.
expect {
    forged_goal = restore("pace 50:00 10 | challenge 1 1 1 0 1 3 3 0 0 0 0 playing")
    forged_lives = restore("challenge 1 1 1 0 6 9 3 0 0 0 0 playing")
    forged_score = restore("challenge 1 1 2 1 6 3 3 999999 1 1 0 playing")
    forged_round = restore("challenge 1 1 3 5 6 3 3 500 5 5 0 playing")
    forged_won = restore("challenge 1 1 6 6 6 3 3 9999 6 6 0 won")
    forged_junk = restore("challenge 1 1 1 0 6 3 3 0 0 0 0 playing extra")
    m1 = update(example(init(0)), 1, "challenge")
    genuine = restore(snapshot(m1))
    forged_goal.challenge.phase == Idle and forged_goal.secs == 3000 and
        forged_lives.challenge.phase == Idle and
        forged_score.challenge.phase == Idle and
        forged_round.challenge.phase == Idle and
        forged_won.challenge.phase == Idle and
        forged_junk.challenge.phase == Idle and
        genuine.challenge == m1.challenge and
        restore("pace 50:00 10") == example(init(0))
}

## Second-pass oracle: the init seed actually varies the rounds, a
## loss offers next (retry, not escalation)/reset/quit, and
## difficulty caps at 5 with grade thresholds scaled to the run.
expect {
    seed_a = update(init(0), 1, "challenge")
    seed_b = update(init(1), 1, "challenge")
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge) + 120)}")
    m3 = update(m2, 1, "answer ${fmt(challenge_pace_secs(m2.challenge) + 120)}")
    m4 = update(m3, 1, "answer ${fmt(challenge_pace_secs(m3.challenge) + 120)}")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge) + 120)}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge) + 120)}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge) + 120)}")
    m8 = update(m7, 1, "answer ${fmt(challenge_pace_secs(m7.challenge) + 120)}")
    m9 = update(m8, 1, "answer ${fmt(challenge_pace_secs(m8.challenge) + 120)}")
    m10 = update(m9, 1, "answer ${fmt(challenge_pace_secs(m9.challenge) + 120)}")
    undone = update(m10, 1, "undo")
    nxt = update(m10, 1, "next")
    capped = apply_next({ ..m10, challenge: { ..m10.challenge, difficulty: 5, goal: goal_for(5) } })
    challenge_pace_secs(seed_a.challenge) != challenge_pace_secs(seed_b.challenge) and
        m10.challenge.phase == Lost and
        !undone.ok and undone.challenge.phase == Lost and
        nxt.challenge.phase == Playing and nxt.challenge.difficulty == 1 and
        nxt.secs == 3000 and nxt.km == 10 and
        capped.challenge.difficulty == 5 and capped.challenge.phase == Playing and
        challenge_grade({ ..m10.challenge, difficulty: 5, goal: 8, score: 900 }) == "C"
}

## Arcade oracle: a hint range is offset, so its midpoint is never
## the pace (the old centred range gave the exact answer for -30,
## and hinting every round still earned an S); after two hints the
## Buttons row drops the dead Hint label.
expect {
    m1 = update(init(0), 1, "Challenge")
    pace = challenge_pace_secs(m1.challenge)
    m2 = update(m1, 1, "Hint")
    m3 = update(m2, 1, "Hint")
    dead = update(m3, 1, "Hint")
    hint_range_text(m2.challenge) != "${fmt(pace - 30)}-${fmt(pace + 30)}" and
        hint_range_text(m3.challenge) != "${fmt(pace - 10)}-${fmt(pace + 10)}" and
        Str.contains(view(m2), button_row) and
        Str.contains(view(m3), no_hint_button_row) and
        !dead.ok and dead.challenge == m3.challenge
}

## Arcade oracle: hint costs are charged against the score when the
## round is lost, not only against a winning award.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "answer ${fmt(challenge_pace_secs(m4.challenge) + 120)}")
    m6 = update(m5, 1, "answer ${fmt(challenge_pace_secs(m5.challenge) + 120)}")
    m7 = update(m6, 1, "answer ${fmt(challenge_pace_secs(m6.challenge) + 120)}")
    m2.challenge.score == 150 and
        m7.challenge.lives == 2 and
        m7.challenge.round == 3 and
        m7.challenge.score == 90
}

## Arcade oracle: a merely-reachable forged snapshot (cleared 5 of 6
## with a high score) is rejected without/with a wrong checksum,
## while a genuine checksummed run and the legacy form restore.
expect {
    forged_old = restore("challenge 1 1 6 5 6 3 3 850 5 5 0 playing")
    forged_bad_check = restore("challenge 1 1 6 5 6 3 3 850 5 5 0 playing 0")
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer ${fmt(challenge_pace_secs(m1.challenge))}")
    genuine = restore(snapshot(m2))
    forged_old.challenge.phase == Idle and
        forged_bad_check.challenge.phase == Idle and
        genuine.challenge == m2.challenge and
        restore("pace 50:00 10") == example(init(0))
}

## Arcade oracle: win and lose played to completion through the
## verbatim Buttons labels (answers are typed, as no button can
## carry a pace guess); Next escalates after a win and retries the
## same difficulty after a loss, Reset/Quit always land somewhere.
expect {
    w0 = update(init(0), 1, "Example")
    w1 = update(w0, 1, "Challenge")
    w2 = update(w1, 1, "answer ${fmt(challenge_pace_secs(w1.challenge))}")
    w3 = update(w2, 1, "answer ${fmt(challenge_pace_secs(w2.challenge))}")
    w4 = update(w3, 1, "answer ${fmt(challenge_pace_secs(w3.challenge))}")
    w5 = update(w4, 1, "answer ${fmt(challenge_pace_secs(w4.challenge))}")
    w6 = update(w5, 1, "answer ${fmt(challenge_pace_secs(w5.challenge))}")
    w7 = update(w6, 1, "answer ${fmt(challenge_pace_secs(w6.challenge))}")
    w8 = update(w7, 1, "Next")
    w9 = update(w8, 1, "Quit")
    l0 = update(init(3), 1, "Example")
    l1 = update(l0, 1, "Challenge")
    l2 = update(l1, 1, "answer ${fmt(challenge_pace_secs(l1.challenge) + 120)}")
    l3 = update(l2, 1, "answer ${fmt(challenge_pace_secs(l2.challenge) + 120)}")
    l4 = update(l3, 1, "answer ${fmt(challenge_pace_secs(l3.challenge) + 120)}")
    l5 = update(l4, 1, "answer ${fmt(challenge_pace_secs(l4.challenge) + 120)}")
    l6 = update(l5, 1, "answer ${fmt(challenge_pace_secs(l5.challenge) + 120)}")
    l7 = update(l6, 1, "answer ${fmt(challenge_pace_secs(l6.challenge) + 120)}")
    l8 = update(l7, 1, "answer ${fmt(challenge_pace_secs(l7.challenge) + 120)}")
    l9 = update(l8, 1, "answer ${fmt(challenge_pace_secs(l8.challenge) + 120)}")
    l10 = update(l9, 1, "answer ${fmt(challenge_pace_secs(l9.challenge) + 120)}")
    l11 = update(l10, 1, "Next")
    l12 = update(l11, 1, "Reset")
    l13 = update(l12, 1, "Quit")
    w7.challenge.phase == Won and
        Str.contains(view(w7), finished_button_row) and
        w8.challenge.phase == Playing and w8.challenge.difficulty == 2 and
        w9.challenge.phase == Idle and snapshot(w9) == "pace 50:00 10" and
        l10.challenge.phase == Lost and
        Str.contains(view(l10), "next to retry difficulty 1") and
        l11.challenge.phase == Playing and l11.challenge.difficulty == 1 and
        l12.challenge.phase == Playing and l12.challenge.difficulty == 1 and
        l13.challenge.phase == Idle and snapshot(l13) == "pace 50:00 10"
}
