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

Calc : [
    Empty,
    Stair({ total_rise : U64, steps : U64, going : U64 }),
]

Model : {
    calc : Calc,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    challenge : Challenge,
}

## Arcade challenge state. Stage 0 means no game; stages 1-6 are the
## escalating rounds. The scenario for a stage/level pair is fixed (see
## scenario_for), so this record alone fully determines a game in progress.
## Level rises when `next` starts a new run after game over.
Challenge : {
    stage : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
    level : U64,
}

no_challenge : Challenge
no_challenge = { stage: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False, level: 0 }

Template : {
    name : Str,
    command : Str,
    label : Str,
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

display_lines : Model -> List(Str)
display_lines = |model| List.concat(lines(model), challenge_lines(model))

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

title = "Stair Stringer Calculator"
app_id = "stair-stringer"
help = "Enter calc 2600 13 250 for a 2600 mm total rise over 13 steps with a 250 mm going."
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "deck", command: "calc 1800 9 250", label: "1800 mm deck stair, 9 steps, 250 mm going" },
    { name: "storey", command: "calc 2600 13 250", label: "2600 mm storey stair, 13 steps, 250 mm going" },
    { name: "compact", command: "calc 2400 12 240", label: "2400 mm compact stair, 12 steps, 240 mm going" },
    { name: "garden", command: "calc 900 5 280", label: "900 mm garden steps, 5 steps, 280 mm going" },
    { name: "attic", command: "calc 2800 16 220", label: "2800 mm attic stair, 16 steps, 220 mm going" },
    { name: "tall", command: "calc 3000 15 250", label: "3000 mm tall storey, 15 steps, 250 mm going" },
]

init : U64 -> Model
init = |_seed| {
    calc: Empty,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    challenge: no_challenge,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 300, "Plan a staircase. ${help} Challenge: challenge starts 6 rounds; answer with a bare number or answer <n>; hint costs 30 pts; next advances. ${workspace_help}", { reset: init, example, apply: dispatch_submit })

example : Model -> Model
example = |model| apply(model, ["calc", "2600", "13", "250"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "challenge" => if List.len(words) == 1 { start_challenge(model, 1) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Use challenge with no arguments." } }
    "next" => if List.len(words) == 1 { next_round(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Use next with no arguments." } }
    "hint" => if List.len(words) == 1 { use_hint(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Use hint with no arguments." } }
    "answer" => answer_round(model, words)
    "templates" => handle_templates(model, words)
    "template" => handle_template(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "diagram" => handle_diagram(model, words)
    "ascii" => handle_diagram(model, words)
    "export" => handle_export(model, words)
    _ => if model.challenge.stage > 0 and List.len(words) == 1 and num(Commands.arg(words, 0)) != Portions.invalid {
        answer_value(model, num(Commands.arg(words, 0)))
    } else {
        apply(model, words)
    }
}

parse_calc_words : List(Str) -> Try(Calc, Str)
parse_calc_words = |words| {
    if Commands.arg(words, 0) != "calc" or List.len(words) != 4 {
        Err("Try calc 2600 13 250: total rise in mm, step count, going in mm.")
    } else if num_ok(Commands.arg(words, 1), 100, 10000) and num_ok(Commands.arg(words, 2), 2, 100) and num_ok(Commands.arg(words, 3), 100, 600) and num(Commands.arg(words, 1)) % num(Commands.arg(words, 2)) == 0 {
        Ok(Stair({
            total_rise: num(Commands.arg(words, 1)),
            steps: num(Commands.arg(words, 2)),
            going: num(Commands.arg(words, 3)),
        }))
    } else {
        Err("Use a total rise of 100 to 10000 mm that divides evenly by 2 to 100 steps, and a going of 100 to 600 mm.")
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..model, calc, ok: Bool.True, extra_lines: [], message: "Stair planned." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = legacy_snapshot(next)
    summary = summary_text(next.calc)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_calc_words(Str.split_on(workspace.active.input, " ")) {
            Ok(calc) => { ..model, calc, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_templates : Model, List(Str) -> Model
handle_templates = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use templates with no arguments." }
    } else {
        rows = List.map(templates, |t| "${t.name}: ${t.command} (${t.label})")
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use template <name> to load a built-in stair preset." }
    }
}

find_template : Str -> Try(Template, [NotFound])
find_template = |name|
    List.fold(templates, Err(NotFound), |acc, t| match acc {
        Ok(found) => Ok(found)
        Err(_) => if t.name == name { Ok(t) } else { Err(NotFound) }
    })

handle_template : Model, List(Str) -> Model
handle_template = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Usage: template <name> (see templates)." }
    } else {
        name = Commands.arg(words, 1)
        match find_template(name) {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown template: ${name}. Run templates to list options." }
            Ok(t) => apply(model, Str.split_on(t.command, " "))
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, legacy_snapshot(model), summary_text(model.calc), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        workspace = Workspace.clear_slots(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
    } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
        seq = Portions.amount(Commands.arg(words, 2), 0)
        if seq == Portions.invalid or seq == 0 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Enter a valid positive history sequence number." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            label = if slot == "a" { "A" } else { "B" }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "History entry #${U64.to_str(seq)} not found." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned #${U64.to_str(seq)} to slot ${label}." }
            }
        }
    } else if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a, pin b, pin a <seq>, pin b <seq>, or pin clear." }
    } else {
        current = legacy_snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else {
            entry = active_entry(model, current, summary_text(model.calc))
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
            }
        }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| Workspace.format_slot(label, slot)

signed_delta : U64, U64 -> Str
signed_delta = |a, b| {
    if b > a {
        "+${(b - a).to_str()}"
    } else if a > b {
        "-${(a - b).to_str()}"
    } else {
        "0"
    }
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Comparison: Same input"]
    } else {
        match (parse_calc_words(Str.split_on(input_a, " ")), parse_calc_words(Str.split_on(input_b, " "))) {
            (Ok(Stair(sa)), Ok(Stair(sb))) => {
                ma = stair_metrics(sa.total_rise, sa.steps, sa.going)
                mb = stair_metrics(sb.total_rise, sb.steps, sb.going)
                [
                    "Comparison: Different stairs (B - A)",
                    "Delta rise/step: ${signed_delta(ma.rise, mb.rise)} mm (${ma.rise.to_str()} -> ${mb.rise.to_str()})",
                    "Delta stringer: ${signed_delta(ma.stringer, mb.stringer)} mm (${ma.stringer.to_str()} -> ${mb.stringer.to_str()})",
                    "Delta comfort: ${signed_delta(ma.comfort, mb.comfort)} mm (${ma.comfort.to_str()} -> ${mb.comfort.to_str()})",
                ]
            }
            _ => ["Comparison: Different inputs"]
        }
    }
}

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            deltas = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => compare_delta_lines(a.input, b.input)
                _ => ["Comparison: Incomplete"]
            }
            { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], deltas), message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_diagram : Model, List(Str) -> Model
handle_diagram = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use diagram with no arguments." }
    } else if model.calc == Empty {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before rendering a diagram." }
    } else {
        { ..model, ok: Bool.True, extra_lines: diagram_lines(model.calc), message: "ASCII stair profile diagram." }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## Integer square root by Newton iteration on U64.
isqrt : U64 -> U64
isqrt = |n| isqrt_go(n, n)

isqrt_go : U64, U64 -> U64
isqrt_go = |n, x| {
    if x == 0 {
        0
    } else {
        y = (x + n / x) / 2
        if y >= x { x } else { isqrt_go(n, y) }
    }
}

stair_metrics : U64, U64, U64 -> { rise : U64, run : U64, stringer : U64, comfort : U64, in_range : Bool }
stair_metrics = |total_rise, steps, going| {
    rise = total_rise / steps
    run = going * (steps - 1)
    hyp2 = total_rise * total_rise + run * run
    root = isqrt(hyp2)
    stringer = if (root + 1) * (root + 1) - hyp2 < hyp2 - root * root { root + 1 } else { root }
    comfort = 2 * rise + going
    in_range = comfort >= 600 and comfort <= 650
    { rise, run, stringer, comfort, in_range }
}

## The stringer spans the total rise and the total run, where the run
## is the going times one fewer than the step count (the top step is
## the landing). Its length is the hypotenuse, rounded to the nearest
## millimetre. Comfort is the classic 2R + G rule.
calc_lines : Calc -> List(Str)
calc_lines = |calc| match calc {
    Empty => []
    Stair(s) => {
        m = stair_metrics(s.total_rise, s.steps, s.going)
        verdict = if m.in_range {
            "Within the 600 to 650 mm comfort range."
        } else {
            "Outside the 600 to 650 mm comfort range: adjust the going."
        }
        [
            "Per-step rise: ${m.rise.to_str()} mm",
            "Per-step going: ${s.going.to_str()} mm",
            "Stringer length: ${m.stringer.to_str()} mm",
            "Comfort (2R+G): ${m.comfort.to_str()} mm",
            verdict,
        ]
    }
}

summary_text : Calc -> Str
summary_text = |calc| Str.join_with(calc_lines(calc), " | ")

lines : Model -> List(Str)
lines = |model| {
    if model.ok and !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model.calc)
    }
}

repeat_str : Str, U64 -> Str
repeat_str = |unit, count| repeat_step(unit, count, "")

repeat_step : Str, U64, Str -> Str
repeat_step = |unit, remaining, acc| {
    if remaining == 0 {
        acc
    } else {
        repeat_step(unit, remaining - 1, "${acc}${unit}")
    }
}

comfort_bar : U64 -> Str
comfort_bar = |comfort| {
    pos = if comfort <= 550 {
        0
    } else if comfort >= 700 {
        15
    } else {
        (comfort - 550) / 10
    }
    left = repeat_str("-", pos)
    right = repeat_str("-", 15 - pos)
    "[${left}*${right}] (600..650 ideal)"
}

diagram_lines : Calc -> List(Str)
diagram_lines = |calc| match calc {
    Empty => []
    Stair(s) => {
        m = stair_metrics(s.total_rise, s.steps, s.going)
        shown = if s.steps > 6 { 6 } else { s.steps }
        step_rows = build_step_rows(shown, shown, [])
        base_line = repeat_str("_", shown * 4 + 6)
        status = if m.in_range { "OK" } else { "ADJUST" }
        note = if s.steps > shown {
            "Profile shows ${shown.to_str()} of ${s.steps.to_str()} steps (${m.rise.to_str()}R x ${s.going.to_str()}G mm)"
        } else {
            "${s.steps.to_str()} steps (${m.rise.to_str()} mm rise x ${s.going.to_str()} mm going)"
        }
        header = ["Stair Side Profile (rise ${s.total_rise.to_str()} mm, run ${m.run.to_str()} mm):"]
        footer = [
            "/${base_line}|",
            "Stringer: ${m.stringer.to_str()} mm hypotenuse",
            "Comfort 2R+G = ${m.comfort.to_str()} mm ${comfort_bar(m.comfort)} ${status}",
            note,
        ]
        List.concat(List.concat(header, step_rows), footer)
    }
}

build_step_rows : U64, U64, List(Str) -> List(Str)
build_step_rows = |idx, total, acc| {
    if idx == 0 {
        acc
    } else {
        pad = repeat_str(" ", (idx - 1) * 4)
        row = if idx == total {
            "${pad}+=== landing"
        } else {
            "${pad}+---+"
        }
        riser = if idx == total {
            "${pad}|"
        } else {
            "${pad}|   |"
        }
        build_step_rows(idx - 1, total, List.concat(acc, [row, riser]))
    }
}

## The calculator-only snapshot, also used as the workspace input so
## presets/history/pins keep storing a plain calc command in play.
legacy_snapshot : Model -> Str
legacy_snapshot = |model| match model.calc {
    Empty => ""
    Stair(s) => "calc ${s.total_rise.to_str()} ${s.steps.to_str()} ${s.going.to_str()}"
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
    if model.challenge == no_challenge {
        legacy_snapshot(model)
    } else {
        saved_message = if Str.contains(model.message, "\n") { "" } else { model.message }
        "ss2\n${encode_challenge(model)}\nmsg\t${saved_message}\n${legacy_snapshot(model)}"
    }
}

## Legacy snapshots ("" and "calc ...") restore exactly as before, with
## no challenge. A challenge wraps that same inner snapshot in an "ss2"
## envelope carrying the challenge record, the ok flag and the one-line
## message, so a game survives a round trip exactly.
restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ss2\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        inner_ok = inner == "" or (Str.starts_with(inner, "calc ") and update(init(0), 1, inner).ok and update(init(0), 1, inner).calc != Empty)
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => if List.len(parts) >= 3 and inner_ok {
                base = restore_body(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(stored), 4))
                } else {
                    ""
                }
                { ..base, challenge: saved.challenge, ok: saved.ok, message: if message == "" { challenge_message(saved.challenge) } else { message } }
            } else {
                init(0)
            }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "calc ") {
        restored = update(init(0), 1, text)
        if restored.ok and restored.calc != Empty { restored } else { init(0) }
    } else {
        init(0)
    }
}

encode_challenge : Model -> Str
encode_challenge = |model| {
    c = model.challenge
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${c.level.to_str()} ${flag(model.ok)}"
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    stage = num(Commands.arg(words, 1))
    score = num(Commands.arg(words, 2))
    streak = num(Commands.arg(words, 3))
    wins = num(Commands.arg(words, 4))
    lives = num(Commands.arg(words, 5))
    answered = num(Commands.arg(words, 6))
    hinted = num(Commands.arg(words, 7))
    done = num(Commands.arg(words, 8))
    level = num(Commands.arg(words, 9))
    ok_flag = num(Commands.arg(words, 10))
    valid = Commands.arg(words, 0) == "ch" and List.len(words) == 11 and
        stage >= 1 and stage <= 6 and score != Portions.invalid and
        streak <= 6 and wins <= 6 and lives <= 3 and
        answered <= 1 and hinted <= 1 and done <= 1 and
        level >= 1 and level <= 9 and ok_flag <= 1 and
        (done == 0 or answered == 1) and (lives > 0 or done == 1) and
        (stage < 6 or answered == 0 or done == 1)
    if valid {
        Ok({
            challenge: { stage, score, streak, wins, lives, answered: answered == 1, hinted: hinted == 1, done: done == 1, level },
            ok: ok_flag == 1,
        })
    } else {
        Err(BadState)
    }
}

## Challenge mode: six deterministic rounds drawn from the calculator's
## own math, escalating from riser height to stringer length. Answer
## with a bare number or answer <n> (exact integer, mm where stated).
## Correct answers earn points plus a streak bonus; wrong answers cost
## 50 pts and a life (three lives); a hint costs 30 pts once per round.
## Finishing with at least four wins is a WIN, anything else a LOSE.
## `next` after game over starts a harder run at the next level, whose
## dimensions (and point values) grow; `challenge` retries at level 1.

Scenario : { prompt : Str, answer : U64, hint_text : Str }

scenario_for : U64, U64 -> Scenario
scenario_for = |stage, level| {
    d = if level >= 1 { level - 1 } else { 0 }
    match stage {
        1 => {
            total = 2600 + 260 * d
            { prompt: "Round 1: a stair rises ${total.to_str()} mm over 13 steps. What is each riser height in mm?", answer: total / 13, hint_text: "Riser height = total rise / steps." }
        }
        2 => {
            total = 2700 + 360 * d
            { prompt: "Round 2: a stair rises ${total.to_str()} mm with 180 mm risers. How many steps (risers) are there?", answer: total / 180, hint_text: "Step count = total rise / riser height." }
        }
        3 => {
            steps = 14 + 2 * d
            { prompt: "Round 3: a stair has ${steps.to_str()} steps and the top step is the landing. How many treads are there?", answer: steps - 1, hint_text: "Treads = steps - 1, because the landing is the top step." }
        }
        4 => {
            rise = 170 + 5 * d
            target = 610 + 20 * d
            { prompt: "Round 4: risers are ${rise.to_str()} mm and comfort 2R+G must equal ${target.to_str()} mm. What going G in mm hits it?", answer: target - 2 * rise, hint_text: "Going = comfort target - 2 * riser height." }
        }
        5 => {
            steps = 13 + d
            { prompt: "Round 5: ${steps.to_str()} steps with a 250 mm going and the landing on top. What is the total run in mm?", answer: 250 * (steps - 1), hint_text: "Total run = going * (steps - 1)." }
        }
        _ => {
            total = 1800 + 600 * d
            run = 2400 + 800 * d
            { prompt: "Round 6: a stringer spans a ${total.to_str()} mm total rise and a ${run.to_str()} mm total run. What is its exact length in mm?", answer: 3000 + 1000 * d, hint_text: "Stringer = sqrt(total rise^2 + total run^2); this one is an exact 3-4-5 triangle." }
        }
    }
}

points_for : U64, U64 -> U64
points_for = |stage, level| 100 + (stage - 1) * 50 + (if level >= 1 { level - 1 } else { 0 }) * 25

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
verdict_for = |c| if c.wins >= 4 { "WIN" } else { "LOSE" }

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.done {
        "${verdict_for(c)}! Challenge over at level ${c.level.to_str()}: score ${c.score.to_str()}, wins ${c.wins.to_str()}/6, grade ${grade_for(c.wins)}. Type next for a harder run or challenge to retry."
    } else {
        "${scenario_for(c.stage, c.level).prompt} Worth ${points_for(c.stage, c.level).to_str()} pts."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    buttons = "[Challenge] [Hint] [Next] [Help] [Reset]"
    if c.stage == 0 {
        ["Goal: challenge = 6 rounds of stair math, exact answers win points!", buttons]
    } else if c.done {
        [
            "Goal: ${verdict_for(c)}! level ${c.level.to_str()} score ${c.score.to_str()} wins ${c.wins.to_str()}/6 grade ${grade_for(c.wins)} - next starts a harder run!",
            buttons,
        ]
    } else {
        goal = "Goal: level ${c.level.to_str()} round ${c.stage.to_str()}/6 score ${c.score.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} - answer with a number!"
        danger = if c.lives == 1 { ["DANGER: one life left!"] } else { [] }
        List.concat(List.concat([goal], danger), [scenario_for(c.stage, c.level).prompt, buttons])
    }
}

start_challenge : Model, U64 -> Model
start_challenge = |model, level| {
    fresh = { stage: 1, score: 0, streak: 0, wins: 0, lives: 3, answered: Bool.False, hinted: Bool.False, done: Bool.False, level }
    warning = if model.challenge.stage > 0 and !model.challenge.done {
        "Warning: restarting loses your score of ${model.challenge.score.to_str()}. "
    } else {
        ""
    }
    { ..model, ok: Bool.True, extra_lines: [], challenge: fresh, message: "${warning}${challenge_message(fresh)}" }
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 {
        start_challenge(model, 1)
    } else if c.done {
        harder = if c.level >= 9 { 9 } else { c.level + 1 }
        start_challenge(model, harder)
    } else if !c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: answer round ${c.stage.to_str()} first (a bare number or answer <n>) - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: advanced, message: "Steps get steeper, stakes rise. ${challenge_message(advanced)}" }
    }
}

use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level)
    margin = if sc.answer >= 1000 { 250 } else if sc.answer >= 100 { 50 } else { 10 }
    clue = "${sc.hint_text} The answer is between ${(sc.answer - margin).to_str()} and ${(sc.answer + margin).to_str()}."
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if c.hinted {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint (already paid): ${clue}" }
    } else {
        charged = { ..c, hinted: Bool.True, score: if c.score >= 30 { c.score - 30 } else { 0 } }
        { ..model, ok: Bool.True, extra_lines: [], challenge: charged, message: "Hint (-30 pts): ${clue} Score ${charged.score.to_str()}." }
    }
}

answer_round : Model, List(Str) -> Model
answer_round = |model, words| {
    if List.len(words) != 2 or num(Commands.arg(words, 1)) == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer with a bare number or answer <n>, an exact integer." }
    } else {
        answer_value(model, num(Commands.arg(words, 1)))
    }
}

answer_value : Model, U64 -> Model
answer_value = |model, guess| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level)
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if guess == sc.answer {
        bonus = c.streak * 25
        gained = points_for(c.stage, c.level) + bonus
        won = { ..c, score: c.score + gained, streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 6 }
        tail = if won.done {
            "${verdict_for(won)}! Challenge complete: grade ${grade_for(won.wins)}! Type next for a harder run or challenge to retry."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.True, extra_lines: [], challenge: won, message: "Correct! The answer is ${sc.answer.to_str()}. +${gained.to_str()} pts (streak bonus ${bonus.to_str()}). Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        lost = { ..c, score: if c.score >= 50 { c.score - 50 } else { 0 }, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 6 }
        tail = if lives == 0 {
            "${verdict_for(lost)}! Game over: grade ${grade_for(lost.wins)}. Type next for a harder run or challenge to retry."
        } else if lost.done {
            "${verdict_for(lost)}! Challenge complete: grade ${grade_for(lost.wins)}. Type next for a harder run or challenge to retry."
        } else if lives == 1 {
            "DANGER: one life left! Type next for round ${(c.stage + 1).to_str()}."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.False, extra_lines: [], challenge: lost, message: "Wrong! The answer is ${sc.answer.to_str()}. -50 pts. Score ${lost.score.to_str()}. ${tail}" }
    }
}

ascii_clean_line : Str -> Bool
ascii_clean_line = |line| {
    bytes = Str.to_utf8(line)
    List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
}

## Oracles: the filed fixture by hand — 2600 mm over 13 steps is a
## 200 mm rise; the run is 250 * 12 = 3000 mm, so the stringer is
## sqrt(2600^2 + 3000^2) = sqrt(15760000) which rounds to 3970 mm;
## comfort is 2 * 200 + 250 = 650 mm, the top of the comfort range.
expect lines(example(init(0))) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 3970 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
expect lines(update(init(0), 1, "calc 1000 5 250")) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 1414 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
expect lines(update(init(0), 1, "calc 2800 16 220")) == ["Per-step rise: 175 mm", "Per-step going: 220 mm", "Stringer length: 4328 mm", "Comfort (2R+G): 570 mm", "Outside the 600 to 650 mm comfort range: adjust the going."]
expect lines(update(init(0), 1, "calc 1800 10 240")) == ["Per-step rise: 180 mm", "Per-step going: 240 mm", "Stringer length: 2812 mm", "Comfort (2R+G): 600 mm", "Within the 600 to 650 mm comfort range."]
expect !update(init(0), 1, "calc 2601 13 250").ok
expect !update(init(0), 1, "calc 2600 1 250").ok
expect !update(init(0), 1, "calc 2600 13 99").ok
expect !update(init(0), 1, "calc 2600 13 601").ok
expect !update(init(0), 1, "calc 10001 10 250").ok
expect !update(init(0), 1, "calc 90 3 250").ok
expect !update(init(0), 1, "unknown 1 2 3").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("garbage") == init(0)
expect restore_body("calc 2601 13 250") == init(0)
expect restore_body("calc 2600 1 250") == init(0)
expect restore_body("calc 2600 13") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(records(example(init(0))), "3970 mm")
expect Str.contains(view(example(init(0))), "Stair Stringer Calculator")

## Oracle: built-in stair templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template deck")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot_body(loaded) == "calc 1800 9 250"
        and !update(loaded, 1, "template spiral").ok
}

## Workspace oracle: presets save/load/list/del and error cases.
expect {
    m1 = update(init(0), 1, "calc 1800 9 250")
    m2 = update(m1, 1, "preset save porch")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load porch")
    m6 = update(m5, 1, "preset del porch")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "calc 1800 9 250"
        and List.any(lines(m4), |l| Str.contains(l, "porch:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load porch").ok
}

## Workspace oracle: history newest-first, clear, stable-seq pin, and compare deltas.
expect {
    m1 = update(init(0), 1, "calc 1800 9 250")
    m2 = update(m1, 1, "calc 2600 13 250")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 calc 2600 13 250")
        and Str.contains(Commands.arg(lines(h), 1), "#1 calc 1800 9 250")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta rise/step: 0 mm"))
        and List.any(lines(cmp), |l| Str.contains(l, "Delta stringer: +1279 mm"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
        and Workspace.has_comparison(cleared.workspace)
}

## Workspace oracle: undo/redo restores typed stair fields and guards empty stacks.
expect {
    m1 = update(init(0), 1, "calc 1800 9 250")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "calc 1800 9 250"
        and u2.ok and snapshot_body(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "calc 1800 9 250"
        and r2.ok and snapshot_body(r2) == "calc 2600 13 250"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save main")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:stair-stringer:preset:main")
}

## Diagram oracle: escape-free ASCII stair profile fits within 78 columns.
expect {
    d1 = update(example(init(0)), 1, "diagram")
    d2 = update(update(init(0), 1, "calc 900 5 280"), 1, "ascii")
    d_empty = update(init(0), 1, "diagram")
    d1.ok and List.all(lines(d1), ascii_clean_line)
        and List.any(lines(d1), |l| Str.contains(l, "3970 mm hypotenuse"))
        and d2.ok and List.all(lines(d2), ascii_clean_line)
        and List.any(lines(d2), |l| Str.contains(l, "Comfort 2R+G = 640 mm"))
        and !d_empty.ok
}

## Challenge oracles. Level 1 answers by hand: 2600/13 = 200 mm risers;
## 2700/180 = 15 steps; 14 steps means 13 treads; 610 - 2*170 = 270 mm
## going; 250 * (13 - 1) = 3000 mm run; sqrt(1800^2 + 2400^2) = 3000 mm
## stringer. A perfect run scores 100+150+200+250+300+350 points plus
## streak bonuses 0+25+50+75+100+125, for 1725.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.level == 1 and m.challenge.lives == 3
        and Str.contains(m.message, "Round 1")
        and Str.contains(view(m), "Goal: level 1 round 1/6 score 0 streak 0 lives 3")
        and Str.contains(view(m), "[Challenge] [Hint] [Next] [Help] [Reset]")
        and Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "200")
    r2 = update(update(r1, 1, "next"), 1, "answer 15")
    r3 = update(update(r2, 1, "next"), 1, "13")
    r4 = update(update(r3, 1, "next"), 1, "answer 270")
    r5 = update(update(r4, 1, "next"), 1, "3000")
    r6 = update(update(r5, 1, "next"), 1, "answer 3000")
    r1.ok and r1.challenge.score == 100 and r1.challenge.streak == 1
        and r6.challenge.done and r6.challenge.wins == 6 and r6.challenge.lives == 3
        and r6.challenge.score == 1725 and Str.contains(r6.message, "WIN!")
        and Str.contains(r6.message, "grade S")
        and Str.contains(view(r6), "Goal: WIN! level 1 score 1725 wins 6/6 grade S")
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    !r1.ok and r1.challenge.lives == 2 and r1.challenge.score == 0
        and r2.challenge.lives == 1 and Str.contains(r2.message, "DANGER: one life left!")
        and Str.contains(view(r2), "DANGER: one life left!")
        and r3.challenge.done and r3.challenge.lives == 0 and r3.challenge.wins == 0
        and Str.contains(r3.message, "LOSE!") and Str.contains(r3.message, "Game over")
        and Str.contains(r3.message, "grade F")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "200")
    m2 = update(m1, 1, "next")
    h1 = update(m2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h1.ok and h1.challenge.score == 70 and h1.challenge.hinted
        and Str.contains(h1.message, "Hint (-30 pts)")
        and Str.contains(h1.message, "Step count = total rise / riser height.")
        and Str.contains(h1.message, "between 5 and 25")
        and h2.challenge.score == 70 and Str.contains(h2.message, "already paid")
}
expect {
    m1 = update(init(0), 1, "challenge")
    blocked = update(m1, 1, "next")
    m2 = update(m1, 1, "200")
    m3 = update(m2, 1, "next")
    lost1 = update(update(init(0), 1, "challenge"), 1, "1")
    lost2 = update(update(lost1, 1, "next"), 1, "1")
    lost3 = update(update(lost2, 1, "next"), 1, "1")
    harder = update(lost3, 1, "next")
    answered = update(harder, 1, "220")
    !blocked.ok and blocked.challenge.stage == 1
        and m3.challenge.stage == 2 and Str.contains(m3.message, "Round 2")
        and harder.challenge.level == 2 and harder.challenge.stage == 1
        and harder.challenge.lives == 3 and harder.challenge.score == 0
        and Str.contains(harder.message, "2860 mm")
        and answered.ok and answered.challenge.score == 125
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "200")
    m2 = update(m1, 1, "next")
    m3 = update(example(init(0)), 1, "challenge")
    m4 = update(m3, 1, "answer 200")
    restore_body(snapshot_body(m2)) == m2 and Str.starts_with(snapshot_body(m2), "ss2\n")
        and restore_body(snapshot_body(m4)) == m4 and lines(restore_body(snapshot_body(m4))) == lines(m4)
}
expect snapshot_body(init(0)) == "" and snapshot_body(example(init(0))) == "calc 2600 13 250"
    and restore_body("").challenge == no_challenge
    and restore_body("calc 2600 13 250").challenge == no_challenge
    and restore_body("calc 2600 13 250") == example(init(0))
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "1")
    r2 = update(update(r1, 1, "next"), 1, "1")
    r3 = update(update(r2, 1, "next"), 1, "1")
    after = update(r3, 1, "calc 2600 13 250")
    during = update(update(init(0), 1, "challenge"), 1, "calc 1800 9 250")
    answered = update(during, 1, "200")
    after.ok and after.challenge.done
        and lines(after) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 3970 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
        and during.ok and during.challenge.stage == 1 and !during.challenge.answered
        and answered.ok and answered.challenge.score == 100
        and !update(init(0), 1, "200").ok
}
expect {
    m1 = update(init(0), 1, "calc 1800 9 250")
    m2 = update(m1, 1, "challenge")
    u1 = update(m2, 1, "undo")
    r1 = update(u1, 1, "redo")
    u1.ok and legacy_snapshot(u1) == "" and u1.challenge.stage == 1
        and r1.ok and legacy_snapshot(r1) == "calc 1800 9 250" and r1.challenge.stage == 1
}
