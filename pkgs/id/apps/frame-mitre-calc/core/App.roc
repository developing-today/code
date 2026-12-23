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

Frame : {
    art_w : U64,
    art_h : U64,
    frame_w : U64,
    mat : U64,
}

Model : {
    art_w : U64,
    art_h : U64,
    frame_w : U64,
    mat : U64,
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

title = "Frame & Mitre Calculator"
app_id = "frame-mitre-calc"
help = "Enter artwork width and height, frame width and mat border in cm. Try frame 30 40 3 5"
workspace_help = "Workspace: templates, template <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>], pin clear, compare, undo, redo, diagram, export csv|md|json|graph."

templates : List(Template)
templates = [
    { name: "photo", command: "frame 10 15 2 2.5", label: "10x15 cm photo, 2 cm frame, 2.5 cm mat" },
    { name: "poster", command: "frame 50 70 3 5", label: "50x70 cm poster, 3 cm frame, 5 cm mat" },
    { name: "gallery", command: "frame 30 40 3 5", label: "30x40 cm print, 3 cm frame, 5 cm mat" },
    { name: "square", command: "frame 25 25 2.5 4", label: "25x25 cm square, 2.5 cm frame, 4 cm mat" },
    { name: "canvas", command: "frame 60 80 4 0", label: "60x80 cm canvas, 4 cm frame, no mat" },
    { name: "pano", command: "frame 90 30 3 3.5", label: "90x30 cm panorama, 3 cm frame, 3.5 cm mat" },
]

init : U64 -> Model
init = |_seed| {
    art_w: Portions.invalid,
    art_h: 0,
    frame_w: 0,
    mat: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "All sizes are centimetres. The mat borders the artwork on every side and the frame borders the mat. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

example : Model -> Model
example = |model| apply(model, ["frame", "30", "40", "3", "5"])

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

parse_frame_words : List(Str) -> Try(Frame, Str)
parse_frame_words = |words| {
    art_w = Portions.amount(arg(words, 1), 2)
    art_h = Portions.amount(arg(words, 2), 2)
    frame_w = Portions.amount(arg(words, 3), 2)
    mat = Portions.amount(arg(words, 4), 2)
    if arg(words, 0) != "frame" or List.len(words) != 5 {
        Err(help)
    } else if art_w == Portions.invalid or art_w == 0 or art_w > 999999 {
        Err("Enter an artwork width above 0 and at most 9999.99 cm.")
    } else if art_h == Portions.invalid or art_h == 0 or art_h > 999999 {
        Err("Enter an artwork height above 0 and at most 9999.99 cm.")
    } else if frame_w == Portions.invalid or frame_w == 0 or frame_w > 999999 {
        Err("Enter a frame width above 0 and at most 9999.99 cm.")
    } else if mat == Portions.invalid or mat > 999999 {
        Err("Enter a mat border from 0 to 9999.99 cm.")
    } else {
        Ok({ art_w, art_h, frame_w, mat })
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match parse_frame_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(f) => {
        next = {
            ..model,
            art_w: f.art_w,
            art_h: f.art_h,
            frame_w: f.frame_w,
            mat: f.mat,
            ok: Bool.True,
            extra_lines: [],
            message: "Rails are cut at 45 degrees; lengths are the long (outer) edge of each rail.",
        }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    workspace = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match parse_frame_words(Str.split_on(workspace.active.input, " ")) {
            Ok(f) => {
                ..model,
                art_w: f.art_w,
                art_h: f.art_h,
                frame_w: f.frame_w,
                mat: f.mat,
                workspace,
                ok: Bool.True,
                extra_lines: [],
                message: msg,
            }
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
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use template <name> to load a built-in frame preset." }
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
            match Workspace.save_preset(model.workspace, name, current, summary_text(model)) {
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
            entry = active_entry(model, current, summary_text(model))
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

signed_delta_cm : U64, U64 -> Str
signed_delta_cm = |a, b| {
    if b > a {
        "+${fixed(b - a)}"
    } else if a > b {
        "-${fixed(a - b)}"
    } else {
        "0.00"
    }
}

compare_delta_lines : Str, Str -> List(Str)
compare_delta_lines = |input_a, input_b| {
    if input_a == input_b {
        ["Comparison: Same input"]
    } else {
        match (parse_frame_words(Str.split_on(input_a, " ")), parse_frame_words(Str.split_on(input_b, " "))) {
            (Ok(fa), Ok(fb)) => {
                ow_a = frame_outer_w(fa)
                ow_b = frame_outer_w(fb)
                oh_a = frame_outer_h(fa)
                oh_b = frame_outer_h(fb)
                stock_a = frame_stock(fa)
                stock_b = frame_stock(fb)
                [
                    "Comparison: Different frames (B - A)",
                    "Delta outer W: ${signed_delta_cm(ow_a, ow_b)} cm (${fixed(ow_a)} -> ${fixed(ow_b)})",
                    "Delta outer H: ${signed_delta_cm(oh_a, oh_b)} cm (${fixed(oh_a)} -> ${fixed(oh_b)})",
                    "Delta total stock: ${signed_delta_cm(stock_a, stock_b)} cm",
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
    } else if model.art_w == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before rendering a diagram." }
    } else {
        f = { art_w: model.art_w, art_h: model.art_h, frame_w: model.frame_w, mat: model.mat }
        { ..model, ok: Bool.True, extra_lines: diagram_lines(f), message: "ASCII mitred frame diagram." }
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

## Pad the fraction to exactly two digits (inputs are hundredths).
fixed : U64 -> Str
fixed = |value| {
    whole = value / 100
    tail = 100 + value % 100
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

## Outer edge lengths in hundredths of a centimetre. The long rails
## span the full outer height, the short rails the full outer width.
frame_outer_w : Frame -> U64
frame_outer_w = |f| f.art_w + 2 * f.mat + 2 * f.frame_w

frame_outer_h : Frame -> U64
frame_outer_h = |f| f.art_h + 2 * f.mat + 2 * f.frame_w

frame_stock : Frame -> U64
frame_stock = |f| 2 * (frame_outer_w(f) + frame_outer_h(f))

outer_w : Model -> U64
outer_w = |m| m.art_w + 2 * m.mat + 2 * m.frame_w

outer_h : Model -> U64
outer_h = |m| m.art_h + 2 * m.mat + 2 * m.frame_w

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if model.art_w == Portions.invalid {
        []
    } else {
        [
            "Long rails: 2 x ${fixed(outer_h(model))} cm",
            "Short rails: 2 x ${fixed(outer_w(model))} cm",
            "Mitre angle: 45 degrees",
            "Total stock: ${fixed(2 * (outer_w(model) + outer_h(model)))} cm",
        ]
    }
}

summary_text : Model -> Str
summary_text = |model| Str.join_with(calc_lines(model), " | ")

lines : Model -> List(Str)
lines = |model| {
    if model.ok and !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
    }
}

center_in_box : Str, U64 -> Str
center_in_box = |text, width| {
    len = Str.count_utf8_bytes(text)
    if len >= width {
        Str.from_utf8_lossy(List.take_first(Str.to_utf8(text), width))
    } else {
        pad_total = width - len
        left = pad_total / 2
        right = pad_total - left
        "${repeat_str(" ", left)}${text}${repeat_str(" ", right)}"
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

diagram_lines : Frame -> List(Str)
diagram_lines = |f| {
    ow = frame_outer_w(f)
    oh = frame_outer_h(f)
    mat_label = if f.mat == 0 { "no mat" } else { "mat ${fixed(f.mat)} cm" }
    art_label = "${fixed(f.art_w)}x${fixed(f.art_h)} cm"
    open_label = "${fixed(f.art_w + 2 * f.mat)}x${fixed(f.art_h + 2 * f.mat)} cm"
    [
        "Mitred Frame Plan (45-deg corners, outer edges shown):",
        "   \\================== ${fixed(ow)} cm ==================/" ,
        "   | +----------------------------------------+ |",
        "   | |${center_in_box(mat_label, 40)}| |",
        "   | |   +--------------------------------+   | |",
        "   | |   |${center_in_box(art_label, 32)}|   | | ${fixed(oh)} cm",
        "   | |   +--------------------------------+   | |",
        "   | |${center_in_box("opening: ${open_label}", 40)}| |",
        "   | +----------------------------------------+ |",
        "   /================== frame ${fixed(f.frame_w)} cm ==============\\",
        "Cut: 2x ${fixed(oh)} cm long, 2x ${fixed(ow)} cm short, ${fixed(frame_stock(f))} cm total",
    ]
}

## Store the last valid inputs so a bad edit never overwrites the calculation.
snapshot : Model -> Str
snapshot = |m| if m.art_w == Portions.invalid { "" } else {
    "frame ${fixed(m.art_w)} ${fixed(m.art_h)} ${fixed(m.frame_w)} ${fixed(m.mat)}"
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "frame ") {
        restored = update(init(0), 1, text)
        if restored.ok and restored.art_w != Portions.invalid { restored } else { init(0) }
    } else {
        init(0)
    }
}

ascii_clean_line : Str -> Bool
ascii_clean_line = |line| {
    bytes = Str.to_utf8(line)
    List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
}

## Oracles: the worked example (30x40 artwork, 3 cm frame, 5 cm mat:
## opening 40x50, outer 46x56, stock 204), a no-mat frame, and errors.
expect lines(example(init(0))) == ["Long rails: 2 x 56.00 cm", "Short rails: 2 x 46.00 cm", "Mitre angle: 45 degrees", "Total stock: 204.00 cm"]
expect lines(update(init(0), 1, "frame 10 10 2 0")) == ["Long rails: 2 x 14.00 cm", "Short rails: 2 x 14.00 cm", "Mitre angle: 45 degrees", "Total stock: 56.00 cm"]
expect lines(update(init(0), 1, "frame 20.5 10.25 1.5 2.5")) == ["Long rails: 2 x 18.25 cm", "Short rails: 2 x 28.50 cm", "Mitre angle: 45 degrees", "Total stock: 93.50 cm"]
expect lines(update(init(0), 1, "frame 9999.99 9999.99 9999.99 9999.99")) == ["Long rails: 2 x 49999.95 cm", "Short rails: 2 x 49999.95 cm", "Mitre angle: 45 degrees", "Total stock: 199999.80 cm"]
expect !update(init(0), 1, "frame 0 40 3 5").ok
expect !update(init(0), 1, "frame 30 40 0 5").ok
expect !update(init(0), 1, "frame 30 40 3 -1").ok
expect !update(init(0), 1, "frame 30 40 3").ok
expect !update(init(0), 1, "frame 30.005 40 3 5").ok
expect !update(init(0), 1, "frame 10000 40 3 5").ok
expect snapshot(update(example(init(0)), 1, "frame 0")) == snapshot(example(init(0)))
expect snapshot(restore("frame 30 40 3 5")) == "frame 30.00 40.00 3.00 5.00"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("sale 80 25 5.5") == init(0)
expect restore("frame 0 40 3 5") == init(0)
expect restore("frame 30 40 3") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Frame & Mitre Calculator")
expect Str.contains(records(example(init(0))), "204.00")

## Oracle: built-in frame templates list and load cleanly.
expect {
    tlist = update(init(0), 1, "templates")
    loaded = update(tlist, 1, "template poster")
    tlist.ok and List.len(lines(tlist)) == 6
        and loaded.ok and snapshot(loaded) == "frame 50.00 70.00 3.00 5.00"
        and !update(loaded, 1, "template unknown").ok
}

## Workspace oracle: presets save/load/list/del and error cases.
expect {
    m1 = update(init(0), 1, "frame 10 15 2 2.5")
    m2 = update(m1, 1, "preset save desk")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load desk")
    m6 = update(m5, 1, "preset del desk")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "frame 10.00 15.00 2.00 2.50"
        and List.any(lines(m4), |l| Str.contains(l, "desk:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load desk").ok
}

## Workspace oracle: history newest-first, clear, stable-seq pin, and compare deltas.
expect {
    m1 = update(init(0), 1, "frame 10 10 2 0")
    m2 = update(m1, 1, "frame 30 40 3 5")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 frame 30.00 40.00 3.00 5.00")
        and Str.contains(arg(lines(h), 1), "#1 frame 10.00 10.00 2.00 0.00")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta outer W: +32.00 cm"))
        and List.any(lines(cmp), |l| Str.contains(l, "Delta total stock: +148.00 cm"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
        and Workspace.has_comparison(cleared.workspace)
}

## Workspace oracle: undo/redo restores typed dimensions and guards empty stacks.
expect {
    m1 = update(init(0), 1, "frame 10 10 2 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "frame 10.00 10.00 2.00 0.00"
        and u2.ok and snapshot(u2) == ""
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "frame 10.00 10.00 2.00 0.00"
        and r2.ok and snapshot(r2) == "frame 30.00 40.00 3.00 5.00"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save studio")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:frame-mitre-calc:preset:studio")
}

## Diagram oracle: escape-free ASCII mitred frame fits within 78 columns.
expect {
    d1 = update(example(init(0)), 1, "diagram")
    d2 = update(update(init(0), 1, "frame 60 80 4 0"), 1, "ascii")
    d_empty = update(init(0), 1, "diagram")
    d1.ok and List.all(lines(d1), ascii_clean_line)
        and List.any(lines(d1), |l| Str.contains(l, "46.00 cm"))
        and d2.ok and List.all(lines(d2), ascii_clean_line)
        and List.any(lines(d2), |l| Str.contains(l, "no mat"))
        and !d_empty.ok
}
