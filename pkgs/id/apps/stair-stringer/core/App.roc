import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands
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

## Arcade challenge state. Stage 0 means no game; stages 1-8 are the
## escalating rounds. The scenario for a stage/level pair is fixed (see
## scenario_for), so this record alone fully determines a game in progress.
## Level rises when `next` starts a new run after game over. `banked`
## points are locked in (wrong answers and hints cannot touch them) and
## carry across runs; `best` is the best banked-plus-score total seen.
## `prev_*` snapshots the state before the last answer so `takeback`
## (two per run, 25 pts) can undo exactly that answer. `variant` (0-11,
## seeded by init) shifts every scenario's dimensions and advances on
## retry/restart/quit so memorised answers do not replay for score.
## `debt` is unpaid hint/penalty/takeback/abandon charges: earnings pay
## it first and it survives restart, retry, quit and level-up, so no
## reset path refunds a hint or a miss. `hints_used`/`misses` count this
## run's hints and net wrong answers for the abandon charge.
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
    banked : U64,
    best : U64,
    takebacks : U64,
    prev_score : U64,
    prev_streak : U64,
    prev_wins : U64,
    prev_lives : U64,
    can_undo : Bool,
    variant : U64,
    debt : U64,
    hints_used : U64,
    misses : U64,
    prev_debt : U64,
}

no_challenge : Challenge
no_challenge = { stage: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False, level: 0, banked: 0, best: 0, takebacks: 0, prev_score: 0, prev_streak: 0, prev_wins: 0, prev_lives: 0, can_undo: Bool.False, variant: 0, debt: 0, hints_used: 0, misses: 0, prev_debt: 0 }

Template : {
    name : Str,
    command : Str,
    label : Str,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

display_lines : Model -> List(Str)
display_lines = |model| if live_challenge(model) {
    List.concat(["Calculator locked during a live challenge - no oracle for the current round."], challenge_lines(model))
} else {
    List.concat(lines(model), challenge_lines(model))
}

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
init = |seed| {
    calc: Empty,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    challenge: { ..no_challenge, variant: seed % 12 },
}

live_challenge : Model -> Bool
live_challenge = |model| model.challenge.stage > 0 and !model.challenge.done

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 300, help_text(model), { reset: init, example, apply: dispatch_submit })

## During a live round the help text carries no worked numbers and the
## calculator/workspace are locked (see dispatch_submit), so no oracle
## can compute the current answer.
help_text : Model -> Str
help_text = |model| if live_challenge(model) {
    "Challenge in play: answer with a bare number or answer <n>; hint costs 30 pts (unpaid part becomes debt); bank locks in score after paying debt; takeback undoes your last answer for 25 pts (2 per run); next advances after answering; restart or quit abandons the run but keeps banked points and debt, plus an abandon charge. Calculator and workspace are locked until the run ends."
} else {
    "Plan a staircase. ${help} Challenge: challenge (play) starts 8 rounds; answer with a bare number or answer <n> (guess <n>); hint (clue) costs 30 pts (unpaid part becomes debt that survives restart/retry/quit); bank locks in your score after paying debt; takeback undoes your last answer for 25 pts (2 per run); next (go) advances and, after game over, banks and starts a harder level; restart abandons a run back to level 1 with debt and an abandon charge kept; quit leaves the run the same way. ${workspace_help}"
}

example : Model -> Model
example = |model| if live_challenge(model) {
    { ..model, ok: Bool.False, extra_lines: [], message: "Locked during a live challenge: the calculator cannot work out the current round. Answer it, or restart/quit to abandon the run." }
} else {
    apply(model, ["calc", "2600", "13", "250"])
}

no_args : Model, List(Str), Str, (Model -> Model) -> Model
no_args = |model, words, name, run| if List.len(words) == 1 { run(model) } else { { ..model, ok: Bool.False, extra_lines: [], message: "Use ${name} with no arguments." } }

oracle_commands : List(Str)
oracle_commands = ["calc", "templates", "template", "preset", "presets", "history", "pin", "compare", "undo", "redo", "diagram", "ascii", "export"]

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| if live_challenge(model) and List.contains(oracle_commands, Commands.arg(words, 0)) {
    { ..model, ok: Bool.False, extra_lines: [], message: "Locked during a live challenge: '${Commands.arg(words, 0)}' could work out the current round. Answer it, or restart/quit to abandon the run (debt and abandon charge kept)." }
} else {
    dispatch_open(model, words)
}

dispatch_open : Model, List(Str) -> Model
dispatch_open = |model, words| match Commands.arg(words, 0) {
    "challenge" => no_args(model, words, "challenge", |m| start_or_refuse(m))
    "play" => no_args(model, words, "play", |m| start_or_refuse(m))
    "game" => no_args(model, words, "game", |m| start_or_refuse(m))
    "restart" => no_args(model, words, "restart", |m| start_challenge(m, 1, Bool.True))
    "abandon" => no_args(model, words, "abandon", |m| start_challenge(m, 1, Bool.True))
    "retry" => no_args(model, words, "retry", |m| start_or_refuse(m))
    "quit" => no_args(model, words, "quit", quit_challenge)
    "next" => no_args(model, words, "next", next_round)
    "go" => no_args(model, words, "go", next_round)
    "continue" => no_args(model, words, "continue", next_round)
    "hint" => no_args(model, words, "hint", use_hint)
    "clue" => no_args(model, words, "clue", use_hint)
    "bank" => no_args(model, words, "bank", bank_score)
    "cash" => no_args(model, words, "cash", bank_score)
    "cashout" => no_args(model, words, "cashout", bank_score)
    "takeback" => no_args(model, words, "takeback", take_back)
    "take-back" => no_args(model, words, "take-back", take_back)
    "answer" => answer_round(model, words)
    "guess" => answer_round(model, words)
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
    total = num(Commands.arg(words, 1))
    steps = num(Commands.arg(words, 2))
    going = num(Commands.arg(words, 3))
    if Commands.arg(words, 0) != "calc" {
        Err("Unknown command '${Commands.arg(words, 0)}'. Try calc <total rise mm> <steps> <going mm>, challenge, templates, diagram, or help.")
    } else if List.len(words) != 4 {
        Err("calc needs exactly 3 numbers: calc <total rise mm> <steps> <going mm> (e.g. calc 2600 13 250); got ${(List.len(words) - 1).to_str()} argument(s). Previous plan kept.")
    } else if !num_ok(Commands.arg(words, 1), 100, 10000) {
        Err("Total rise '${Commands.arg(words, 1)}' is not a whole number from 100 to 10000 mm. Previous plan kept.")
    } else if !num_ok(Commands.arg(words, 2), 2, 100) {
        Err("Step count '${Commands.arg(words, 2)}' is not a whole number from 2 to 100. Previous plan kept.")
    } else if !num_ok(Commands.arg(words, 3), 100, 600) {
        Err("Going '${Commands.arg(words, 3)}' is not a whole number from 100 to 600 mm. Previous plan kept.")
    } else if total % steps != 0 {
        Err("Total rise ${total.to_str()} mm does not divide evenly by ${steps.to_str()} steps, so risers would differ. Previous plan kept.")
    } else {
        Ok(Stair({ total_rise: total, steps, going }))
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
handle_pin = |model, words| WorkspaceCommands.pin_history(model, words, legacy_snapshot(model), |current| active_entry(model, current, summary_text(model.calc)))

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

snapshot : Model -> Str
snapshot = |model| {
    if model.challenge == no_challenge {
        legacy_snapshot(model)
    } else {
        saved_message = if Str.contains(model.message, "\n") { "" } else { model.message }
        "ss3\n${encode_challenge(model)}\nmsg\t${saved_message}\n${legacy_snapshot(model)}"
    }
}

## Legacy snapshots ("" and "calc ...") restore exactly as before, with
## no challenge. A challenge wraps that same inner snapshot in an "ss3"
## envelope carrying the challenge record, the ok flag and the one-line
## message, so a game survives a round trip exactly. First-pass "ss2"
## envelopes still restore, with banked/best at 0 and fresh takebacks;
## 19-word ss3 envelopes restore with variant/debt at 0. The current
## 24-word form appends variant/debt/hints_used/misses/prev_debt. Decoding only
## accepts reachable states (score/banked/best/debt caps, wins/streak/
## lives/takeback consistency), so forged totals fall back to init.
restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ss2\n") or Str.starts_with(text, "ss3\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        inner_ok = inner == "" or (Str.starts_with(inner, "calc ") and update(init(0), 1, inner).ok and update(init(0), 1, inner).calc != Empty)
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => if List.len(parts) >= 3 and inner_ok {
                base = restore(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(stored), 4))
                } else {
                    ""
                }
                if List.len(Str.to_utf8(message)) <= 512 {
                    { ..base, challenge: saved.challenge, ok: saved.ok, message: if message == "" { challenge_message(saved.challenge) } else { message } }
                } else {
                    init(0)
                }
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
    "ch ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${c.level.to_str()} ${flag(model.ok)} ${c.banked.to_str()} ${c.best.to_str()} ${c.takebacks.to_str()} ${c.prev_score.to_str()} ${c.prev_streak.to_str()} ${c.prev_wins.to_str()} ${c.prev_lives.to_str()} ${flag(c.can_undo)} ${c.variant.to_str()} ${c.debt.to_str()} ${c.hints_used.to_str()} ${c.misses.to_str()} ${c.prev_debt.to_str()}"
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
    legacy = List.len(words) == 11
    mid = List.len(words) == 19
    banked = if legacy { 0 } else { num(Commands.arg(words, 11)) }
    best = if legacy { 0 } else { num(Commands.arg(words, 12)) }
    takebacks = if legacy { 2 } else { num(Commands.arg(words, 13)) }
    prev_score = if legacy { 0 } else { num(Commands.arg(words, 14)) }
    prev_streak = if legacy { 0 } else { num(Commands.arg(words, 15)) }
    prev_wins = if legacy { 0 } else { num(Commands.arg(words, 16)) }
    prev_lives = if legacy { 0 } else { num(Commands.arg(words, 17)) }
    can_undo = if legacy { 0 } else { num(Commands.arg(words, 18)) }
    variant = if legacy or mid { 0 } else { num(Commands.arg(words, 19)) }
    debt = if legacy or mid { 0 } else { num(Commands.arg(words, 20)) }
    hints_used = if legacy or mid { hinted } else { num(Commands.arg(words, 21)) }
    answered_rounds = if stage >= 1 { stage - 1 + answered } else { 0 }
    misses = if legacy or mid {
        if answered_rounds > wins { answered_rounds - wins } else { 0 }
    } else {
        num(Commands.arg(words, 22))
    }
    prev_debt = if legacy or mid { debt } else { num(Commands.arg(words, 23)) }
    max_stage = if legacy { 6 } else { 8 }
    ## Reachable-state bounds: a perfect run at this level caps the
    ## unbanked score; banked/best/debt are capped in play (see
    ## bank_score/add_debt), so anything past the caps is forged.
    max_score = 2900 + 200 * (if level >= 1 { level - 1 } else { 0 })
    idle = stage == 0 and score == 0 and streak == 0 and wins == 0 and lives == 0 and
        answered == 0 and hinted == 0 and done == 0 and takebacks == 0 and can_undo == 0 and
        prev_score == 0 and prev_streak == 0 and prev_wins == 0 and prev_lives == 0 and
        hints_used == 0 and misses == 0 and prev_debt == debt and level <= 9
    in_run = stage >= 1 and stage <= max_stage and level >= 1 and level <= 9 and
        streak <= max_stage and wins <= max_stage and streak <= wins and lives <= 3 and
        takebacks <= 2 and prev_streak <= max_stage and prev_wins <= max_stage and prev_lives <= 3 and
        hints_used <= stage and misses <= stage and (hinted == 0 or hints_used >= 1) and
        (if answered == 1 { wins <= stage } else { wins < stage }) and
        (done == 0 or answered == 1) and (lives > 0 or done == 1) and
        (done == 0 or lives == 0 or stage == max_stage) and
        (stage < max_stage or answered == 0 or done == 1) and
        (can_undo == 0 or (answered == 1 and prev_lives >= 1 and
            ((wins == prev_wins + 1 and lives == prev_lives and streak == prev_streak + 1) or
                (wins == prev_wins and lives + 1 == prev_lives and streak == 0))))
    valid = Commands.arg(words, 0) == "ch" and (legacy or mid or List.len(words) == 24) and
        score != Portions.invalid and banked != Portions.invalid and best != Portions.invalid and
        prev_score != Portions.invalid and debt != Portions.invalid and
        answered <= 1 and hinted <= 1 and done <= 1 and can_undo <= 1 and ok_flag <= 1 and
        variant <= 11 and debt <= 9999 and prev_debt <= 9999 and hints_used <= 8 and misses <= 8 and
        score <= max_score and prev_score <= max_score and
        banked <= 90000 and best <= 99999 and best >= banked and
        (idle or in_run)
    if valid {
        Ok({
            challenge: { stage, score, streak, wins, lives, answered: answered == 1, hinted: hinted == 1, done: done == 1, level, banked, best, takebacks, prev_score, prev_streak, prev_wins, prev_lives, can_undo: can_undo == 1, variant, debt, hints_used, misses, prev_debt },
            ok: ok_flag == 1,
        })
    } else {
        Err(BadState)
    }
}

## Challenge mode: eight rounds drawn from the calculator's own math,
## escalating from riser height through the 2R+G comfort rule and total
## run to an exact stringer length, then reversing comfort and run.
## Dimensions shift with level and with the seeded variant, which also
## advances on retry/restart/quit so answers cannot be memorised and
## replayed. Answer with a bare number or answer <n> (exact integer, mm
## where stated). Correct answers earn points plus a streak bonus (debt
## is paid from earnings first); wrong answers cost 50 pts and a life
## (three lives); a hint costs 30 pts once per round. Any charge the
## unbanked score cannot pay becomes debt, which survives restart,
## retry, quit and level-up. `bank` pays debt then locks the rest in so
## penalties cannot touch it; `takeback` undoes the last answer for
## 25 pts, twice per run, restoring the pre-answer debt too. Finishing
## with at least five wins is a WIN, anything else is GAME OVER. `next`
## after game over banks any unbanked score and starts a harder run at
## the next level (level 9 is the cap, a fresh master run with new
## dimensions); `challenge` retries at level 1 once a run is over, and
## refuses mid-run so a stray press cannot wipe a score - `restart` and
## `quit` are the explicit abandons, keeping banked points and debt
## plus an abandon charge for the run's hints and misses. While a run
## is live the calculator, workspace, example and worked-number help
## are locked so nothing can compute the current round.

Scenario : { prompt : Str, answer : U64, hint_text : Str }

scenario_for : U64, U64, U64 -> Scenario
scenario_for = |stage, level, variant| {
    d = if level >= 1 { level - 1 } else { 0 }
    v = variant % 12
    match stage {
        1 => {
            total = 2600 + 260 * d + 130 * v
            { prompt: "Round 1: a stair rises ${total.to_str()} mm over 13 steps. What is each riser height in mm?", answer: total / 13, hint_text: "Riser height = total rise / steps." }
        }
        2 => {
            total = 2700 + 360 * d + 180 * v
            { prompt: "Round 2: a stair rises ${total.to_str()} mm with 180 mm risers. How many steps (risers) are there?", answer: total / 180, hint_text: "Step count = total rise / riser height." }
        }
        3 => {
            steps = 14 + 2 * d + v
            { prompt: "Round 3: a stair has ${steps.to_str()} steps and the top step is the landing. How many treads are there?", answer: steps - 1, hint_text: "Treads = steps - 1, because the landing is the top step." }
        }
        4 => {
            rise = 170 + 5 * d
            target = 610 + 20 * d + 10 * v
            { prompt: "Round 4: risers are ${rise.to_str()} mm and comfort 2R+G must equal ${target.to_str()} mm. What going G in mm hits it?", answer: target - 2 * rise, hint_text: "Going = comfort target - 2 * riser height." }
        }
        5 => {
            steps = 13 + d + v
            { prompt: "Round 5: ${steps.to_str()} steps with a 250 mm going and the landing on top. What is the total run in mm?", answer: 250 * (steps - 1), hint_text: "Total run = going * (steps - 1)." }
        }
        6 => {
            total = 1800 + 600 * d + 300 * v
            run = 2400 + 800 * d + 400 * v
            { prompt: "Round 6: a stringer spans a ${total.to_str()} mm total rise and a ${run.to_str()} mm total run. What is its exact length in mm?", answer: 3000 + 1000 * d + 500 * v, hint_text: "Stringer = sqrt(total rise^2 + total run^2); this one is an exact 3-4-5 triangle." }
        }
        7 => {
            rise = 180 + 5 * d + 2 * v
            { prompt: "Round 7: risers are ${rise.to_str()} mm and the going is 250 mm. What is the comfort value 2R+G in mm?", answer: 2 * rise + 250, hint_text: "Comfort = 2 * riser height + going." }
        }
        _ => {
            steps = 13 + d
            going = 240 + 10 * d + 5 * v
            run = going * (steps - 1)
            { prompt: "Round 8: a stair of ${steps.to_str()} steps (landing on top) has a total run of ${run.to_str()} mm. What is the going in mm?", answer: going, hint_text: "Going = total run / (steps - 1)." }
        }
    }
}

points_for : U64, U64 -> U64
points_for = |stage, level| 100 + (stage - 1) * 50 + (if level >= 1 { level - 1 } else { 0 }) * 25

grade_for : U64 -> Str
grade_for = |wins| match wins {
    8 => "S"
    7 => "A"
    6 => "B"
    5 => "C"
    4 => "D"
    _ => "F"
}

verdict_for : Challenge -> Str
verdict_for = |c| if c.wins >= 5 { "WIN" } else { "GAME OVER" }

best_of : U64, U64 -> U64
best_of = |a, b| if a >= b { a } else { b }

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.stage == 0 {
        help
    } else if c.done {
        lose = if c.wins >= 5 { "" } else { " (LOSE)" }
        "${verdict_for(c)}${lose}! Challenge over at level ${c.level.to_str()}: score ${c.score.to_str()} (banked ${c.banked.to_str()}, best ${c.best.to_str()}, debt ${c.debt.to_str()}), wins ${c.wins.to_str()}/8, grade ${grade_for(c.wins)}. Type bank to lock in your score, next for a harder run, or challenge to retry."
    } else {
        "${scenario_for(c.stage, c.level, c.variant).prompt} Worth ${points_for(c.stage, c.level).to_str()} pts."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    if c.stage == 0 {
        [
            "Goal: challenge = 8 rounds of stair math, exact answers win points - 5 wins is a WIN! Wrong answers cost 50 pts and a life (3 lives); hints cost 30 pts; unpaid charges become debt that earnings pay first.",
            "Buttons: challenge | calc 2600 13 250 | templates | diagram | help | reset",
        ]
    } else if c.done {
        [
            "Goal: ${verdict_for(c)}! level ${c.level.to_str()} score ${c.score.to_str()} banked ${c.banked.to_str()} best ${c.best.to_str()} debt ${c.debt.to_str()} wins ${c.wins.to_str()}/8 grade ${grade_for(c.wins)} - bank, then next starts a harder run!",
            "Buttons: next | challenge | bank | takeback | calc 2600 13 250 | help | reset",
        ]
    } else if c.answered {
        goal = "Goal: level ${c.level.to_str()} round ${c.stage.to_str()}/8 score ${c.score.to_str()} banked ${c.banked.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} takebacks ${c.takebacks.to_str()} debt ${c.debt.to_str()} - type next!"
        danger = if c.lives == 1 { ["DANGER: one life left!"] } else { [] }
        List.concat(List.concat([goal], danger), ["Buttons: next | bank | takeback | restart | quit"])
    } else {
        goal = "Goal: level ${c.level.to_str()} round ${c.stage.to_str()}/8 score ${c.score.to_str()} banked ${c.banked.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} takebacks ${c.takebacks.to_str()} debt ${c.debt.to_str()} - answer with a number!"
        danger = if c.lives == 1 { ["DANGER: one life left!"] } else { [] }
        List.concat(List.concat([goal], danger), [scenario_for(c.stage, c.level, c.variant).prompt, "Buttons: answer | hint | bank | takeback | restart | quit"])
    }
}

## Debt is capped so every reachable state stays inside the snapshot
## forgery bounds; banked/best are capped the same way in bank_score.
add_debt : U64, U64 -> U64
add_debt = |debt, charge| if debt + charge > 9999 { 9999 } else { debt + charge }

cap_banked : U64 -> U64
cap_banked = |banked| if banked > 90000 { 90000 } else { banked }

cap_best : U64 -> U64
cap_best = |best| if best > 99999 { 99999 } else { best }

## Abandoning a live run re-charges its hints and misses as debt (the
## score they were paid from is being wiped), on top of existing debt.
abandon_debt : Challenge -> U64
abandon_debt = |c| if c.stage > 0 and !c.done {
    add_debt(c.debt, c.hints_used * 30 + c.misses * 50)
} else {
    c.debt
}

## `advance` moves to the next scenario variant so a retry, restart or
## capped-level repeat cannot replay memorised answers for score.
## Banked/best/debt always carry over; abandoning a live run adds the
## abandon charge to the debt instead of refunding hints and misses.
start_challenge : Model, U64, Bool -> Model
start_challenge = |model, level, advance| {
    old = model.challenge
    variant = if advance and old.stage > 0 { (old.variant + 1) % 12 } else { old.variant }
    debt = if advance { abandon_debt(old) } else { old.debt }
    fresh = { stage: 1, score: 0, streak: 0, wins: 0, lives: 3, answered: Bool.False, hinted: Bool.False, done: Bool.False, level, banked: old.banked, best: old.best, takebacks: 2, prev_score: 0, prev_streak: 0, prev_wins: 0, prev_lives: 0, can_undo: Bool.False, variant, debt, hints_used: 0, misses: 0, prev_debt: debt }
    warning = if old.stage > 0 and !old.done {
        "Restarted: the old run's unbanked score of ${old.score.to_str()} is gone (banked ${old.banked.to_str()} kept, debt ${debt.to_str()} kept including the abandon charge, new dimensions). "
    } else if debt > 0 {
        "Debt ${debt.to_str()} carried over - earnings pay it first. "
    } else {
        ""
    }
    { ..model, ok: Bool.True, extra_lines: [], challenge: fresh, message: "${warning}${challenge_message(fresh)}" }
}

start_or_refuse : Model -> Model
start_or_refuse = |model| {
    c = model.challenge
    if c.stage > 0 and !c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "A run is already in play (round ${c.stage.to_str()}/8, score ${c.score.to_str()}, banked ${c.banked.to_str()}, debt ${c.debt.to_str()}). Answer it, or type restart to abandon it for level 1 (debt kept)." }
    } else {
        start_challenge(model, 1, c.done)
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    c = model.challenge
    if c.stage == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "No run in play to quit. Type challenge to start." }
    } else if c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "The run is already over. Type next for a harder run, challenge to retry, or bank to lock in your score." }
    } else {
        debt = abandon_debt(c)
        idle = { ..no_challenge, variant: (c.variant + 1) % 12, banked: c.banked, best: c.best, debt, prev_debt: debt }
        { ..model, ok: Bool.True, extra_lines: [], challenge: idle, message: "Quit: unbanked score ${c.score.to_str()} gone, banked ${c.banked.to_str()} and debt ${debt.to_str()} (including the abandon charge) kept. Type challenge to play again with new dimensions." }
    }
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 {
        start_challenge(model, 1, Bool.False)
    } else if c.done {
        paid = if c.debt >= c.score { c.score } else { c.debt }
        banked = cap_banked(c.banked + (c.score - paid))
        settled = { ..model, challenge: { ..c, score: 0, banked, best: cap_best(best_of(c.best, banked)), debt: c.debt - paid } }
        capped = c.level >= 9
        harder = if capped { 9 } else { c.level + 1 }
        started = start_challenge(settled, harder, capped)
        note = if c.score > 0 { "Banked ${(c.score - paid).to_str()} pts after paying ${paid.to_str()} debt (banked total ${banked.to_str()}). " } else { "" }
        cap_note = if capped { "Level 9 is the cap - a fresh master run with new dimensions. " } else { "" }
        { ..started, message: "${note}${cap_note}${started.message}" }
    } else if !c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: answer round ${c.stage.to_str()} first (a bare number or answer <n>) - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False, can_undo: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: advanced, message: "Steps get steeper, stakes rise. ${challenge_message(advanced)}" }
    }
}

bank_score : Model -> Model
bank_score = |model| {
    c = model.challenge
    if c.stage == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to bank: no run in play. Type challenge to start." }
    } else if c.score == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to bank: unbanked score is 0 (banked ${c.banked.to_str()} is already locked in, debt ${c.debt.to_str()} still owed)." }
    } else {
        paid = if c.debt >= c.score { c.score } else { c.debt }
        banked = cap_banked(c.banked + (c.score - paid))
        locked = { ..c, score: 0, banked, best: cap_best(best_of(c.best, banked)), debt: c.debt - paid, can_undo: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: locked, message: "Banked ${(c.score - paid).to_str()} pts after paying ${paid.to_str()} debt - banked total ${banked.to_str()} is locked in, safe from penalties. Best ${locked.best.to_str()}, debt ${locked.debt.to_str()}." }
    }
}

take_back : Model -> Model
take_back = |model| {
    c = model.challenge
    if c.stage == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to take back: no run in play. Type challenge to start." }
    } else if !c.can_undo {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to take back: only your last answer, before next or bank, can be undone." }
    } else if c.takebacks == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "No takebacks left this run (2 per run). Answer stands." }
    } else {
        from_score = if c.prev_score >= 25 { 25 } else { c.prev_score }
        debt = add_debt(c.prev_debt, 25 - from_score)
        misses = if c.prev_lives > c.lives and c.misses >= 1 { c.misses - 1 } else { c.misses }
        restored = { ..c, score: c.prev_score - from_score, streak: c.prev_streak, wins: c.prev_wins, lives: c.prev_lives, answered: Bool.False, done: Bool.False, takebacks: c.takebacks - 1, can_undo: Bool.False, debt, misses }
        { ..model, ok: Bool.True, extra_lines: [], challenge: restored, message: "Takeback (-25 pts, ${restored.takebacks.to_str()} left, debt ${debt.to_str()}): round ${c.stage.to_str()} is open again. Score ${restored.score.to_str()}, lives ${restored.lives.to_str()}. ${challenge_message(restored)}" }
    }
}

## A hint is always available once per round but never free: score pays
## first and any unpaid part becomes debt that survives every reset path
## short of paying it from earnings.
use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level, c.variant)
    margin = if sc.answer >= 1000 { 250 } else if sc.answer >= 100 { 50 } else { 10 }
    clue = "${sc.hint_text} The answer is between ${(sc.answer - margin).to_str()} and ${(sc.answer + margin).to_str()}."
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next, bank, or takeback." }
    } else if c.hinted {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint (already paid): ${clue}" }
    } else {
        from_score = if c.score >= 30 { 30 } else { c.score }
        debt = add_debt(c.debt, 30 - from_score)
        charged = { ..c, hinted: Bool.True, score: c.score - from_score, debt, hints_used: c.hints_used + 1 }
        { ..model, ok: Bool.True, extra_lines: [], challenge: charged, message: "Hint (-30 pts, debt ${debt.to_str()}): ${clue} Score ${charged.score.to_str()}." }
    }
}

answer_round : Model, List(Str) -> Model
answer_round = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer with a bare number or answer <n> - exactly one exact integer." }
    } else if num(Commands.arg(words, 1)) == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Answer '${Commands.arg(words, 1)}' is not an exact whole number. Try answer <n> with digits only; the round is still open." }
    } else {
        answer_value(model, num(Commands.arg(words, 1)))
    }
}

answer_value : Model, U64 -> Model
answer_value = |model, guess| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level, c.variant)
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start, or next for a harder run." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next, bank, or takeback." }
    } else if guess == sc.answer {
        bonus = c.streak * 25
        gained = points_for(c.stage, c.level) + bonus
        paid = if c.debt >= gained { gained } else { c.debt }
        won = { ..c, score: c.score + (gained - paid), streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 8, prev_score: c.score, prev_streak: c.streak, prev_wins: c.wins, prev_lives: c.lives, can_undo: Bool.True, debt: c.debt - paid, prev_debt: c.debt }
        settled = { ..won, best: cap_best(best_of(won.best, won.banked + won.score)) }
        tail = if settled.done {
            "${challenge_message(settled)}"
        } else {
            "Type next for round ${(c.stage + 1).to_str()}, bank to lock it in, or takeback to undo."
        }
        debt_note = if paid > 0 { " ${paid.to_str()} pts paid debt (${settled.debt.to_str()} left)." } else { "" }
        { ..model, ok: Bool.True, extra_lines: [], challenge: settled, message: "Correct! The answer is ${sc.answer.to_str()}. +${gained.to_str()} pts (streak bonus ${bonus.to_str()}).${debt_note} Score ${settled.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        from_score = if c.score >= 50 { 50 } else { c.score }
        debt = add_debt(c.debt, 50 - from_score)
        lost = { ..c, score: c.score - from_score, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 8, prev_score: c.score, prev_streak: c.streak, prev_wins: c.wins, prev_lives: c.lives, can_undo: Bool.True, debt, misses: c.misses + 1, prev_debt: c.debt }
        tail = if lost.done {
            "${challenge_message(lost)}"
        } else if lives == 1 {
            "DANGER: one life left! Type next for round ${(c.stage + 1).to_str()}, or takeback to undo."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}, or takeback to undo."
        }
        { ..model, ok: Bool.False, extra_lines: [], challenge: lost, message: "Wrong! The answer is ${sc.answer.to_str()}. -50 pts (debt ${debt.to_str()}). Score ${lost.score.to_str()}. ${tail}" }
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("garbage") == init(0)
expect restore("calc 2601 13 250") == init(0)
expect restore("calc 2600 1 250") == init(0)
expect restore("calc 2600 13") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(records(example(init(0))), "3970 mm")
expect Str.contains(view(example(init(0))), "Stair Stringer Calculator")

## Oracle: built-in stair templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template deck")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "calc 1800 9 250"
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
    m2.ok and m5.ok and snapshot(m5) == "calc 1800 9 250"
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
    u1.ok and snapshot(u1) == "calc 1800 9 250"
        and u2.ok and snapshot(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "calc 1800 9 250"
        and r2.ok and snapshot(r2) == "calc 2600 13 250"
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
## stringer; comfort 2*180 + 250 = 610 mm; going 2880 / (13 - 1) = 240 mm.
## A perfect run scores 100+150+200+250+300+350+400+450 points plus streak
## bonuses 0+25+50+75+100+125+150+175, for 2900.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.level == 1 and m.challenge.lives == 3
        and m.challenge.takebacks == 2
        and Str.contains(m.message, "Round 1")
        and Str.contains(view(m), "Goal: level 1 round 1/8 score 0 banked 0 streak 0 lives 3 takebacks 2")
        and Str.contains(view(m), "Buttons: answer | hint | bank | takeback | restart | quit")
        and Str.contains(view(init(0)), "Buttons: challenge | calc 2600 13 250 | templates | diagram | help | reset")
        and update(init(0), 1, "play").challenge.stage == 1
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "200")
    r2 = update(update(r1, 1, "next"), 1, "answer 15")
    r3 = update(update(r2, 1, "next"), 1, "13")
    r4 = update(update(r3, 1, "next"), 1, "answer 270")
    r5 = update(update(r4, 1, "next"), 1, "3000")
    r6 = update(update(r5, 1, "next"), 1, "answer 3000")
    r7 = update(update(r6, 1, "go"), 1, "guess 610")
    r8 = update(update(r7, 1, "next"), 1, "240")
    banked = update(r8, 1, "bank")
    harder = update(banked, 1, "next")
    answered = update(harder, 1, "220")
    r1.ok and r1.challenge.score == 100 and r1.challenge.streak == 1
        and r8.challenge.done and r8.challenge.wins == 8 and r8.challenge.lives == 3
        and r8.challenge.score == 2900 and Str.contains(r8.message, "WIN!")
        and Str.contains(r8.message, "grade S")
        and Str.contains(view(r8), "Goal: WIN! level 1 score 2900 banked 0 best 2900 debt 0 wins 8/8 grade S")
        and banked.ok and banked.challenge.score == 0 and banked.challenge.banked == 2900
        and harder.challenge.level == 2 and harder.challenge.banked == 2900 and harder.challenge.best == 2900
        and answered.ok and answered.challenge.score == 125
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    !r1.ok and r1.challenge.lives == 2 and r1.challenge.score == 0
        and Str.contains(r1.message, "-50 pts") and r1.challenge.debt == 50
        and r2.challenge.lives == 1 and Str.contains(r2.message, "DANGER: one life left!")
        and Str.contains(view(r2), "DANGER: one life left!")
        and r3.challenge.done and r3.challenge.lives == 0 and r3.challenge.wins == 0
        and Str.contains(r3.message, "GAME OVER (LOSE)!") and Str.contains(r3.message, "grade F")
}
expect {
    broke = update(update(init(0), 1, "challenge"), 1, "hint")
    m1 = update(update(init(0), 1, "challenge"), 1, "200")
    m2 = update(m1, 1, "next")
    h1 = update(m2, 1, "clue")
    h2 = update(h1, 1, "hint")
    broke.ok and broke.challenge.hinted and broke.challenge.debt == 30 and broke.challenge.score == 0
        and Str.contains(broke.message, "Hint (-30 pts, debt 30)")
        and h1.ok and h1.challenge.score == 70 and h1.challenge.hinted
        and Str.contains(h1.message, "Hint (-30 pts, debt 0)")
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
        and harder.challenge.debt == 150
        and Str.contains(harder.message, "Debt 150 carried over")
        and Str.contains(harder.message, "2860 mm")
        and answered.ok and answered.challenge.score == 0 and answered.challenge.debt == 25
        and Str.contains(answered.message, "125 pts paid debt (25 left)")
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "200")
    m2 = update(update(m1, 1, "bank"), 1, "next")
    m3 = update(example(init(0)), 1, "challenge")
    m4 = update(m3, 1, "answer 200")
    legacy = restore("ss2\nch 2 100 1 1 3 0 0 0 1 1\nmsg\tRound 2\n")
    impossible = restore("ss3\nch 1 0 0 5 3 0 0 0 1 1 0 0 2 0 0 0 0 0\nmsg\tx\n")
    restore(snapshot(m2)) == m2 and Str.starts_with(snapshot(m2), "ss3\n")
        and m2.challenge.banked == 100
        and restore(snapshot(m4)) == m4 and lines(restore(snapshot(m4))) == lines(m4)
        and legacy.challenge.stage == 2 and legacy.challenge.score == 100
        and legacy.challenge.banked == 0 and legacy.challenge.takebacks == 2
        and impossible == init(0)
}
expect snapshot(init(0)) == "" and snapshot(example(init(0))) == "calc 2600 13 250"
    and restore("").challenge == no_challenge
    and restore("calc 2600 13 250").challenge == no_challenge
    and restore("calc 2600 13 250") == example(init(0))
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "1")
    r2 = update(update(r1, 1, "next"), 1, "1")
    r3 = update(update(r2, 1, "next"), 1, "1")
    after = update(r3, 1, "calc 2600 13 250")
    during = update(update(init(0), 1, "challenge"), 1, "calc 1800 9 250")
    answered = update(during, 1, "200")
    after.ok and after.challenge.done
        and lines(after) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 3970 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
        and !during.ok and Str.contains(during.message, "Locked during a live challenge")
        and during.challenge.stage == 1 and !during.challenge.answered and during.calc == Empty
        and answered.ok and answered.challenge.score == 100
        and !update(init(0), 1, "200").ok
}
expect {
    m1 = update(init(0), 1, "calc 1800 9 250")
    m2 = update(m1, 1, "challenge")
    u1 = update(m2, 1, "undo")
    r1 = update(u1, 1, "redo")
    !u1.ok and Str.contains(u1.message, "Locked during a live challenge")
        and legacy_snapshot(u1) == "calc 1800 9 250" and u1.challenge.stage == 1
        and !r1.ok and legacy_snapshot(r1) == "calc 1800 9 250" and r1.challenge.stage == 1
}
## Bank locks points against later penalties and ends takeback eligibility;
## takeback restores the pre-answer state for 25 pts.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "200")
    banked = update(r1, 1, "cash")
    refused = update(banked, 1, "takeback")
    r2 = update(update(banked, 1, "next"), 1, "1")
    undone = update(r2, 1, "takeback")
    fixed = update(undone, 1, "15")
    banked.ok and banked.challenge.banked == 100 and banked.challenge.score == 0
        and !refused.ok and Str.contains(refused.message, "Nothing to take back")
        and r2.challenge.lives == 2 and r2.challenge.banked == 100
        and undone.ok and undone.challenge.lives == 3 and undone.challenge.takebacks == 1
        and !undone.challenge.answered
        and fixed.ok and fixed.challenge.score == 150 and fixed.challenge.debt == 0 and fixed.challenge.banked == 100
        and !update(init(0), 1, "bank").ok
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "200")
    r2 = update(update(r1, 1, "next"), 1, "1")
    undone = update(r2, 1, "take-back")
    fixed = update(undone, 1, "15")
    dead1 = update(update(init(0), 1, "challenge"), 1, "1")
    dead2 = update(update(dead1, 1, "next"), 1, "1")
    dead3 = update(update(dead2, 1, "next"), 1, "1")
    revived = update(dead3, 1, "takeback")
    saved = update(revived, 1, "13")
    r2.challenge.score == 50 and r2.challenge.lives == 2
        and undone.ok and undone.challenge.score == 75 and undone.challenge.lives == 3
        and undone.challenge.streak == 1 and Str.contains(undone.message, "Takeback (-25 pts, 1 left, debt 0)")
        and fixed.ok and fixed.challenge.score == 250
        and dead3.challenge.done and revived.ok and !revived.challenge.done
        and revived.challenge.lives == 1 and Str.contains(view(revived), "DANGER: one life left!")
        and saved.ok and saved.challenge.wins == 1
}
## Invalid input names the problem and keeps state; a stray challenge
## press cannot wipe a run, restart is the explicit abandon.
expect {
    planned = update(init(0), 1, "calc 2600 13 250")
    bad_rise = update(planned, 1, "calc abc 13 250")
    bad_steps = update(planned, 1, "calc 2600 1 250")
    bad_going = update(planned, 1, "calc 2600 13 601")
    uneven = update(planned, 1, "calc 2601 13 250")
    short = update(planned, 1, "calc 2600 13")
    unknown = update(planned, 1, "frobnicate")
    game = update(update(init(0), 1, "challenge"), 1, "200")
    stray = update(game, 1, "challenge")
    restarted = update(game, 1, "restart")
    bad_answer = update(update(init(0), 1, "challenge"), 1, "answer abc")
    !bad_rise.ok and Str.contains(bad_rise.message, "Total rise 'abc'")
        and Str.contains(bad_steps.message, "Step count '1'")
        and Str.contains(bad_going.message, "Going '601'")
        and Str.contains(uneven.message, "does not divide evenly by 13 steps")
        and Str.contains(short.message, "calc needs exactly 3 numbers")
        and Str.contains(unknown.message, "Unknown command 'frobnicate'")
        and snapshot(bad_rise) == snapshot(planned)
        and !stray.ok and stray.challenge.score == 100
        and Str.contains(stray.message, "already in play")
        and restarted.ok and restarted.challenge.stage == 1 and restarted.challenge.score == 0
        and !bad_answer.ok and !bad_answer.challenge.answered
        and Str.contains(bad_answer.message, "not an exact whole number")
}
## Six wins with two wrong answers still wins (grade B); level 9 next is
## an honest capped master run that auto-banks first.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "200")
    r2 = update(update(r1, 1, "next"), 1, "15")
    r3 = update(update(r2, 1, "next"), 1, "1")
    r4 = update(update(r3, 1, "next"), 1, "270")
    r5 = update(update(r4, 1, "next"), 1, "3000")
    r6 = update(update(r5, 1, "next"), 1, "1")
    r7 = update(update(r6, 1, "next"), 1, "610")
    r8 = update(update(r7, 1, "next"), 1, "240")
    capped = update(restore("ss3\nch 8 500 0 5 1 1 0 1 9 1 100 600 0 400 0 5 1 0\nmsg\tx\n"), 1, "next")
    r8.challenge.done and r8.challenge.wins == 6 and r8.challenge.lives == 1
        and Str.contains(r8.message, "WIN!") and Str.contains(r8.message, "grade B")
        and capped.challenge.level == 9 and capped.challenge.stage == 1
        and capped.challenge.banked == 600 and capped.challenge.score == 0
        and Str.contains(capped.message, "Banked 500 pts")
        and Str.contains(capped.message, "Level 9 is the cap")
}

## Seed/variant oracle: init(1) shifts every dimension (variant 1 answers
## by hand: 2730/13=210, 2880/180=16, 15 steps -> 14 treads, 620-340=280,
## 250*13=3250, sqrt(2100^2+2800^2)=3500, 2*182+250=614, 2940/12=245),
## a perfect seeded run still scores 2900, and the seeded idle state
## round-trips through its snapshot.
expect {
    m = update(init(1), 1, "challenge")
    r1 = update(m, 1, "210")
    r2 = update(update(r1, 1, "next"), 1, "16")
    r3 = update(update(r2, 1, "next"), 1, "14")
    r4 = update(update(r3, 1, "next"), 1, "280")
    r5 = update(update(r4, 1, "next"), 1, "3250")
    r6 = update(update(r5, 1, "next"), 1, "3500")
    r7 = update(update(r6, 1, "next"), 1, "614")
    r8 = update(update(r7, 1, "next"), 1, "245")
    Str.contains(m.message, "2730 mm") and m.challenge.variant == 1
        and r8.challenge.done and r8.challenge.wins == 8 and r8.challenge.score == 2900
        and Str.contains(r8.message, "WIN!") and Str.contains(r8.message, "grade S")
        and restore(snapshot(init(5))) == init(5)
        and init(13).challenge.variant == 1
}
## Oracle lock: every calculator/workspace/example path refuses by name
## during a live round with no state change, the view masks the plan,
## and everything unlocks when the run ends.
expect {
    planned = update(init(0), 1, "calc 1800 9 250")
    game = update(planned, 1, "challenge")
    locked_calc = update(game, 1, "calc 2600 13 250")
    locked_template = update(game, 1, "template deck")
    locked_diagram = update(game, 1, "diagram")
    locked_example = update(game, 1, "example")
    locked_export = update(game, 1, "export csv")
    dead1 = update(game, 1, "1")
    dead2 = update(update(dead1, 1, "next"), 1, "1")
    dead3 = update(update(dead2, 1, "next"), 1, "1")
    unlocked = update(dead3, 1, "calc 2600 13 250")
    !locked_calc.ok and !locked_template.ok and !locked_diagram.ok
        and !locked_example.ok and !locked_export.ok
        and locked_calc.challenge == game.challenge and locked_calc.calc == game.calc
        and Str.contains(view(game), "Calculator locked during a live challenge")
        and !Str.contains(view(game), "Stringer length")
        and Str.contains(view(game), "Buttons: answer | hint | bank | takeback | restart | quit")
        and unlocked.ok and dead3.challenge.done and dead3.challenge.debt == 150
}
## Anti-farming: hint debt is paid from earnings, takeback restores the
## pre-answer debt, restart/quit/retry keep debt plus the abandon charge
## and advance the variant so memorised answers miss.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    paid = update(hinted, 1, "200")
    undone = update(paid, 1, "takeback")
    restarted = update(hinted, 1, "restart")
    replay = update(restarted, 1, "200")
    quit = update(hinted, 1, "quit")
    rejoined = update(quit, 1, "challenge")
    hinted.challenge.debt == 30 and paid.challenge.score == 70 and paid.challenge.debt == 0
        and Str.contains(paid.message, "30 pts paid debt")
        and undone.challenge.debt == 55 and undone.challenge.score == 0
        and restarted.challenge.variant == 1 and restarted.challenge.debt == 60
        and Str.contains(restarted.message, "2730 mm")
        and !replay.ok and replay.challenge.lives == 2
        and quit.challenge.stage == 0 and quit.challenge.debt == 60 and quit.challenge.variant == 1
        and restore(snapshot(quit)) == quit
        and rejoined.challenge.variant == 1 and rejoined.challenge.debt == 60
        and !update(init(0), 1, "quit").ok
}
## Forgery bounds: inflated score/banked/best/debt, best below banked,
## impossible takeback bookkeeping and over-long messages all fall back
## to init, while a reachable 19-word ss3 envelope still restores.
expect {
    rich = restore("ss3\nch 1 999999 0 0 3 0 0 0 1 1 0 0 2 0 0 0 0 0\nmsg\tx\n")
    banked_forge = restore("ss3\nch 1 0 0 0 3 0 0 0 1 1 999999 999999 2 0 0 0 0 0\nmsg\tx\n")
    best_forge = restore("ss3\nch 1 0 0 0 3 0 0 0 1 1 500 100 2 0 0 0 0 0\nmsg\tx\n")
    undo_forge = restore("ss3\nch 2 100 1 1 3 1 0 0 1 1 0 100 2 0 0 1 3 1\nmsg\tx\n")
    debt_forge = restore("ss3\nch 1 0 0 0 3 0 0 0 1 1 0 0 2 0 0 0 0 0 0 99999 0 0 0\nmsg\tx\n")
    mid = restore("ss3\nch 2 100 1 1 3 0 0 0 1 1 0 100 2 0 0 0 0 0\nmsg\tRound 2\n")
    rich == init(0) and banked_forge == init(0) and best_forge == init(0)
        and undo_forge == init(0) and debt_forge == init(0)
        and mid.challenge.stage == 2 and mid.challenge.score == 100 and mid.challenge.variant == 0
}
## Button-row play: every declared button command gives named feedback
## in the state that declares it, and junk input changes nothing.
expect {
    idle = init(0)
    game = update(idle, 1, "challenge")
    junk = update(game, 1, "frobnicate")
    junk2 = update(game, 1, "hint please")
    answered = update(game, 1, "200")
    !update(idle, 1, "diagram").ok
        and update(idle, 1, "templates").ok
        and !junk.ok and junk.challenge == game.challenge
        and !junk2.ok and junk2.challenge == game.challenge
        and Str.contains(view(answered), "Buttons: next | bank | takeback | restart | quit")
        and update(answered, 1, "bank").challenge.banked == 100
        and !update(game, 1, "answer").ok
}
