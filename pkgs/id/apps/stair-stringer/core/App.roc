import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace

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
}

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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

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
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Plan a staircase. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

example : Model -> Model
example = |model| apply(model, ["calc", "2600", "13", "250"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match arg(words, 0) {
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
    _ => apply(model, words)
}

parse_calc_words : List(Str) -> Try(Calc, Str)
parse_calc_words = |words| {
    if arg(words, 0) != "calc" or List.len(words) != 4 {
        Err("Try calc 2600 13 250: total rise in mm, step count, going in mm.")
    } else if num_ok(arg(words, 1), 100, 10000) and num_ok(arg(words, 2), 2, 100) and num_ok(arg(words, 3), 100, 600) and num(arg(words, 1)) % num(arg(words, 2)) == 0 {
        Ok(Stair({
            total_rise: num(arg(words, 1)),
            steps: num(arg(words, 2)),
            going: num(arg(words, 3)),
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
    input = snapshot(next)
    summary = summary_text(next.calc)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_calc_words(Str.split_on(workspace.active.input, " ")) {
            Ok(calc) => { ..model, calc, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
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
        name = arg(words, 1)
        match find_template(name) {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown template: ${name}. Run templates to list options." }
            Ok(t) => apply(model, Str.split_on(t.command, " "))
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "save" {
        current = snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, current, summary_text(model.calc)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, extra_lines: [], message: "Enter a preset name after preset save." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Saved preset ${Str.trim(name)}." }
            }
        }
    } else if sub == "load" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset load <name>" }
        } else {
            match Workspace.load_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => apply_workspace_snapshot(model, workspace, "Loaded preset ${Str.trim(name)}.")
            }
        }
    } else if sub == "del" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset del <name>" }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Deleted preset ${Str.trim(name)}." }
            }
        }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." }
    }
}

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }
    } else {
        saved = Workspace.list_presets(model.workspace)
        if List.is_empty(saved) {
            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current calculation." }
        } else {
            rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        if List.is_empty(recent) {
            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a calculation to record history." }
        } else {
            rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }
        }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        workspace = Workspace.clear_history(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared history." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }
    }
}

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| {
    recent = Workspace.recent_entries(model.workspace)
    match List.get(recent, 0) {
        Ok(latest) if latest.input == current => latest
        _ => { seq: 0, label: current, input: current, summary }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        workspace = Workspace.clear_slots(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
    } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
        seq = Portions.amount(arg(words, 2), 0)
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
        current = snapshot(model)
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
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: (empty)"
    Pinned(e) => "Slot ${label}: #${U64.to_str(e.seq)} ${e.input} -> ${e.summary}"
}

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
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Undid to empty state." } else { "Undid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to redo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Redid to empty state." } else { "Redid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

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
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
    } else {
        match arg(words, 1) {
            "csv" => {
                out = Workspace.to_csv(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as CSV." }
            }
            "md" => {
                out = Workspace.to_markdown(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as Markdown." }
            }
            "json" => {
                out = Workspace.to_json(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as JSON." }
            }
            "graph" => {
                out = Workspace.to_graph_records(model.workspace, app_id)
                rows = if out == "" { ["(no graph records)"] } else { Str.split_on(out, "\n") }
                { ..model, ok: Bool.True, extra_lines: rows, message: "Exported workspace as ID-graph records." }
            }
            _ => { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
        }
    }
}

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

snapshot : Model -> Str
snapshot = |model| match model.calc {
    Empty => ""
    Stair(s) => "calc ${s.total_rise.to_str()} ${s.steps.to_str()} ${s.going.to_str()}"
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "calc ") {
        restored = update(init(0), 1, text)
        if restored.ok and restored.calc != Empty { restored } else { init(0) }
    } else {
        init(0)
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
        and Str.contains(arg(lines(h), 0), "#2 calc 2600 13 250")
        and Str.contains(arg(lines(h), 1), "#1 calc 1800 9 250")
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
