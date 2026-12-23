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
    Posts({ run : U64, max_spacing : U64, gate : U64 }),
    Balusters({ width : U64, baluster : U64 }),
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

title = "Fence Post & Railing Spacing Calculator"
app_id = "fence-post-calc"
help = "Enter posts 12 1.8 for fence posts on a run, or balusters 2000 90 for railing balusters in millimetres."
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "privacy", command: "posts 18 2.4", label: "18 m privacy fence, 2.4 m max bay" },
    { name: "garden", command: "posts 12 1.8 1.2", label: "12 m garden fence with 1.2 m gate" },
    { name: "picket", command: "posts 9.6 1.6 0.9", label: "9.6 m picket run with 0.9 m gate" },
    { name: "deck-rail", command: "balusters 2000 90", label: "2000 mm deck rail, 90 mm balusters" },
    { name: "porch-rail", command: "balusters 1500 38", label: "1500 mm porch rail, 38 mm balusters" },
    { name: "stair-rail", command: "balusters 2400 45", label: "2400 mm stair rail, 45 mm balusters" },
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
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Use posts for a fence run or balusters for a railing. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

example : Model -> Model
example = |model| apply(model, ["posts", "12", "1.8"])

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

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "posts" {
        apply_posts(model, words)
    } else if arg(words, 0) == "balusters" {
        apply_balusters(model, words)
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Try posts 12 1.8 or balusters 2000 90." }
    }
}

parse_calc_words : List(Str) -> Try(Calc, Str)
parse_calc_words = |words| {
    verb = arg(words, 0)
    if verb == "posts" {
        run = Portions.amount(arg(words, 1), 2)
        max_spacing = Portions.amount(arg(words, 2), 2)
        gate = if List.len(words) == 4 { Portions.amount(arg(words, 3), 2) } else { 0 }
        if List.len(words) != 3 and List.len(words) != 4 {
            Err("Enter posts, then run and maximum spacing in metres, plus an optional gate width.")
        } else if run == Portions.invalid or run < 1 {
            Err("Enter a run above 0 metres with up to two decimal places.")
        } else if max_spacing == Portions.invalid or max_spacing < 1 {
            Err("Enter a maximum spacing above 0 metres with up to two decimal places.")
        } else if gate == Portions.invalid or gate >= run {
            Err("Enter a gate width below the run, in metres with up to two decimal places.")
        } else {
            Ok(Posts({ run, max_spacing, gate }))
        }
    } else if verb == "balusters" {
        width = Portions.amount(arg(words, 1), 0)
        baluster = Portions.amount(arg(words, 2), 0)
        if List.len(words) != 3 {
            Err("Enter balusters, then the railing width and baluster width in millimetres.")
        } else if width == Portions.invalid or width < 1 {
            Err("Enter a railing width above 0 millimetres, whole numbers only.")
        } else if baluster == Portions.invalid or baluster < 1 or baluster >= width {
            Err("Enter a baluster width above 0 and below the railing width, whole millimetres only.")
        } else {
            Ok(Balusters({ width, baluster }))
        }
    } else {
        Err("Try posts 12 1.8 or balusters 2000 90.")
    }
}

## Lengths are centimetres (Portions with two places): 12 m is 1200 and a
## 1.8 m maximum spacing is 180. Bays are the ceiling of run / spacing, so
## the even spacing never exceeds the maximum.
apply_posts : Model, List(Str) -> Model
apply_posts = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..model, calc, ok: Bool.True, extra_lines: [], message: "Spacing computed." }
        commit_calc(model, next)
    }
}

apply_balusters : Model, List(Str) -> Model
apply_balusters = |model, words| match parse_calc_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(calc) => {
        next = { ..model, calc, ok: Bool.True, extra_lines: [], message: "Balusters computed." }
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
        words = Str.split_on(workspace.active.input, " ")
        match parse_calc_words(words) {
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
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use template <name> to load a built-in carpentry preset." }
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
            (Ok(Posts(pa)), Ok(Posts(pb))) => {
                ma = posts_metrics(pa.run, pa.max_spacing, pa.gate)
                mb = posts_metrics(pb.run, pb.max_spacing, pb.gate)
                [
                    "Comparison: Different fence runs (B - A)",
                    "Delta posts: ${signed_delta(ma.posts, mb.posts)} (${ma.posts.to_str()} -> ${mb.posts.to_str()})",
                    "Delta bays: ${signed_delta(ma.bays, mb.bays)} (${ma.bays.to_str()} -> ${mb.bays.to_str()})",
                    "Delta spacing: ${signed_delta_mm(ma.spacing_mm, mb.spacing_mm)} m",
                ]
            }
            (Ok(Balusters(ba)), Ok(Balusters(bb))) => {
                ma = baluster_metrics(ba.width, ba.baluster)
                mb = baluster_metrics(bb.width, bb.baluster)
                [
                    "Comparison: Different railings (B - A)",
                    "Delta balusters: ${signed_delta(ma.count, mb.count)} (${ma.count.to_str()} -> ${mb.count.to_str()})",
                    "Delta gap: ${signed_delta(ma.gap, mb.gap)} mm (${ma.gap.to_str()} -> ${mb.gap.to_str()})",
                ]
            }
            _ => ["Comparison: Different inputs (fence posts vs balusters)"]
        }
    }
}

signed_delta_mm : U64, U64 -> Str
signed_delta_mm = |a, b| {
    if b > a {
        "+${decimal3(b - a)}"
    } else if a > b {
        "-${decimal3(a - b)}"
    } else {
        "0.000"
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
        { ..model, ok: Bool.True, extra_lines: diagram_lines(model.calc), message: "ASCII elevation diagram." }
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

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

posts_metrics : U64, U64, U64 -> { bays : U64, posts : U64, spacing_mm : U64, effective : U64 }
posts_metrics = |run, max_spacing, gate| {
    effective = run - gate
    bays = (effective + max_spacing - 1) / max_spacing
    spacing_mm = (effective * 10 + bays / 2) / bays
    { bays, posts: bays + 1, spacing_mm, effective }
}

## The smallest baluster count whose n + 1 gaps (both ends included) each
## stay at or under 100 mm: n >= (width - 100) / (baluster + 100).
baluster_count : U64, U64 -> U64
baluster_count = |width, baluster| {
    if width <= 100 {
        0
    } else {
        (width - 100 + baluster + 99) / (baluster + 100)
    }
}

baluster_metrics : U64, U64 -> { count : U64, gaps : U64, gap : U64, clear : U64 }
baluster_metrics = |width, baluster| {
    count = baluster_count(width, baluster)
    clear = width - count * baluster
    gaps = count + 1
    gap = (clear + gaps / 2) / gaps
    { count, gaps, gap, clear }
}

calc_lines : Calc -> List(Str)
calc_lines = |calc| match calc {
    Empty => []
    Posts(p) => {
        m = posts_metrics(p.run, p.max_spacing, p.gate)
        base = ["Posts: ${m.posts.to_str()}", "Bays: ${m.bays.to_str()}", "Even spacing: ${decimal3(m.spacing_mm)} m"]
        if p.gate > 0 {
            List.append(base, "Gate opening deducted: ${decimal2(p.gate)} m; add one post at each side of the gate.")
        } else {
            base
        }
    }
    Balusters(b) => {
        m = baluster_metrics(b.width, b.baluster)
        [
            "Balusters: ${m.count.to_str()}",
            "Even gap: ${m.gap.to_str()} mm",
            "Meets the 100 mm maximum-gap rule.",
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

diagram_lines : Calc -> List(Str)
diagram_lines = |calc| match calc {
    Empty => []
    Posts(p) => {
        m = posts_metrics(p.run, p.max_spacing, p.gate)
        shown_bays = if m.bays > 8 { 8 } else { m.bays }
        bay_w = if shown_bays <= 4 { 8 } else { 5 }
        rail_row = repeat_str("+${repeat_str("=", bay_w)}", shown_bays)
        post_row = repeat_str("|${repeat_str(" ", bay_w)}", shown_bays)
        gate_cap = if p.gate > 0 { "[GATE]" } else { "" }
        top = "${rail_row}+${gate_cap}"
        mid = "${post_row}|${gate_cap}"
        note = if m.bays > shown_bays {
            "Showing ${shown_bays.to_str()} of ${m.bays.to_str()} bays (${m.posts.to_str()} posts total)"
        } else {
            "${m.posts.to_str()} posts, ${m.bays.to_str()} even bays at ${decimal3(m.spacing_mm)} m"
        }
        base = [
            "Fence Elevation (${decimal2(p.run)} m run, max ${decimal2(p.max_spacing)} m):",
            top,
            mid,
            top,
            mid,
            note,
        ]
        if p.gate > 0 {
            List.append(base, "Gate: ${decimal2(p.gate)} m opening (add 1 post on each side)")
        } else {
            base
        }
    }
    Balusters(b) => {
        m = baluster_metrics(b.width, b.baluster)
        shown = if m.count > 12 { 12 } else { m.count }
        gap_w = if shown <= 6 { 4 } else { 2 }
        span = repeat_str("${repeat_str("-", gap_w)}+", shown)
        bars = repeat_str("${repeat_str(" ", gap_w)}|", shown)
        rail = "H+${span}${repeat_str("-", gap_w)}+H"
        body = "H ${bars}${repeat_str(" ", gap_w)} H"
        note = if m.count > shown {
            "Showing ${shown.to_str()} of ${m.count.to_str()} balusters (${m.gaps.to_str()} gaps)"
        } else {
            "${m.count.to_str()} balusters, ${m.gaps.to_str()} gaps at ${m.gap.to_str()} mm"
        }
        [
            "Railing Elevation (${b.width.to_str()} mm width, ${b.baluster.to_str()} mm bar):",
            rail,
            body,
            body,
            rail,
            note,
            "Max-gap check: ${m.gap.to_str()} mm <= 100 mm OK",
        ]
    }
}

snapshot : Model -> Str
snapshot = |model| match model.calc {
    Empty => ""
    Posts(p) => {
        if p.gate > 0 {
            "posts ${decimal2(p.run)} ${decimal2(p.max_spacing)} ${decimal2(p.gate)}"
        } else {
            "posts ${decimal2(p.run)} ${decimal2(p.max_spacing)}"
        }
    }
    Balusters(b) => "balusters ${b.width.to_str()} ${b.baluster.to_str()}"
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "posts ") or Str.starts_with(text, "balusters ") {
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

## Oracles: hand division. 12 m at a 1.8 m maximum: ceil(1200 / 180) = 7
## bays, 8 posts, 12000 mm / 7 = 1714 mm even spacing. A 2000 mm railing
## with 90 mm balusters needs 10 balusters: 1100 mm of clear space over
## 11 gaps is exactly 100 mm per gap.
expect lines(example(init(0))) == ["Posts: 8", "Bays: 7", "Even spacing: 1.714 m"]
expect lines(update(init(0), 1, "posts 10 2")) == ["Posts: 6", "Bays: 5", "Even spacing: 2.000 m"]
expect lines(update(init(0), 1, "posts 12 1.8 3")) == ["Posts: 6", "Bays: 5", "Even spacing: 1.800 m", "Gate opening deducted: 3.00 m; add one post at each side of the gate."]
expect lines(update(init(0), 1, "balusters 2000 90")) == ["Balusters: 10", "Even gap: 100 mm", "Meets the 100 mm maximum-gap rule."]
expect lines(update(init(0), 1, "balusters 1000 90")) == ["Balusters: 5", "Even gap: 92 mm", "Meets the 100 mm maximum-gap rule."]
expect lines(update(init(0), 1, "balusters 80 10")) == ["Balusters: 0", "Even gap: 80 mm", "Meets the 100 mm maximum-gap rule."]
expect !update(init(0), 1, "posts 0 1.8").ok
expect !update(init(0), 1, "posts 12 0").ok
expect !update(init(0), 1, "posts 12 1.8 12").ok
expect !update(init(0), 1, "balusters 90 90").ok
expect !update(init(0), 1, "balusters 2000.5 90").ok
expect !update(init(0), 1, "unknown 1 2").ok
expect snapshot(restore("posts 12 1.8")) == "posts 12.00 1.80"
expect snapshot(restore("posts 12 1.8 0")) == "posts 12.00 1.80"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "balusters 2000 90"))) == update(init(0), 1, "balusters 2000 90")
expect restore("garbage") == init(0)
expect restore("posts 0 1.8") == init(0)
expect restore("posts 12 1.8 12") == init(0)
expect restore("balusters 90 90") == init(0)
expect Str.contains(records(update(init(0), 1, "balusters 2000 90")), "Balusters: 10")
expect Str.contains(view(example(init(0))), "Fence Post & Railing Spacing Calculator")

## Oracle: built-in carpentry templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template garden")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "posts 12.00 1.80 1.20"
        and !update(loaded, 1, "template nonexistent").ok
}

## Workspace oracle: presets save/load/list/del and overwrite semantics.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "preset save yard")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load yard")
    m6 = update(m5, 1, "preset del yard")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "posts 10.00 2.00"
        and List.any(lines(m4), |l| Str.contains(l, "yard:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load yard").ok
}

## Workspace oracle: history newest-first, clear, stable-seq pin, and compare deltas.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "posts 12 1.8")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 posts 12.00 1.80")
        and Str.contains(arg(lines(h), 1), "#1 posts 10.00 2.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta posts: +2"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
        and Workspace.has_comparison(cleared.workspace)
        and !update(cleared, 1, "pin a 99").ok
}

## Workspace oracle: undo/redo restores typed state and handles empty stacks.
expect {
    m1 = update(init(0), 1, "posts 10 2")
    m2 = update(m1, 1, "balusters 2000 90")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "posts 10.00 2.00"
        and u2.ok and snapshot(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "posts 10.00 2.00"
        and r2.ok and snapshot(r2) == "balusters 2000 90"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save back")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:fence-post-calc:preset:back")
}

## Diagram oracle: escape-free ASCII elevation fits within 78 columns for both modes.
expect {
    d_posts = update(update(init(0), 1, "posts 20 1.8 2.0"), 1, "diagram")
    d_bal = update(update(init(0), 1, "balusters 3000 45"), 1, "ascii")
    d_empty = update(init(0), 1, "diagram")
    d_posts.ok and List.all(lines(d_posts), ascii_clean_line)
        and List.any(lines(d_posts), |l| Str.contains(l, "[GATE]"))
        and d_bal.ok and List.all(lines(d_bal), ascii_clean_line)
        and List.any(lines(d_bal), |l| Str.contains(l, "Max-gap check:"))
        and !d_empty.ok
}
