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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try a 10 by 8 print")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Measure only the printable area. Fit keeps the entire image and fill crops it to the page. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

Model : {
    px : U64,
    py : U64,
    width : U64,
    height : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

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
}

example : Model -> Model
example = |model| apply(model, ["print", "3600", "2400", "10", "8"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match arg(words, 0) {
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

apply : Model, List(Str) -> Model
apply = |model, words| {
    px = Portions.amount(arg(words, 1), 0)
    py = Portions.amount(arg(words, 2), 0)
    width = Portions.amount(arg(words, 3), 2)
    height = Portions.amount(arg(words, 4), 2)
    if arg(words, 0) != "print" or List.len(words) != 5 {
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
        px = Portions.amount(arg(words, 1), 0)
        py = Portions.amount(arg(words, 2), 0)
        width = Portions.amount(arg(words, 3), 2)
        height = Portions.amount(arg(words, 4), 2)
        if arg(words, 0) == "print" and List.len(words) == 5 and px >= 1 and px <= 999999 and py >= 1 and py <= 999999 and width >= 1 and width <= 999999 and height >= 1 and height <= 999999 {
            { ..model, px, py, width, height, workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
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
    if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a or pin b." }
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

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            diff_line = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => if a.input == b.input { "Comparison: Same input" } else { "Comparison: Different inputs" }
                _ => "Comparison: Incomplete"
            }
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b, diff_line], message: "Comparing pinned slots A and B." }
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

snapshot : Model -> Str
snapshot = |m| if m.px == 0 { "" } else {
    "print ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.width)} ${fixed(m.height)}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "print ") { update(init(0), 1, text) } else { init(0) }

## Oracle: 3600 by 2400 fits 10 inches at 360 ppi. Filling 8 inches
## takes 300 ppi and trims 600 of 3600 pixels horizontally.
expect lines(example(init(0))) == [
    "Fit the full photo at 10.00 by 6.67 in", "Fit resolution is 360 ppi",
    "Fill the paper at 10.00 by 8.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image width",
]
expect lines(restore("print 2400 3600 8 10")) == [
    "Fit the full photo at 6.67 by 10.00 in", "Fit resolution is 360 ppi",
    "Fill the paper at 8.00 by 10.00 in", "Fill resolution is 300 ppi",
    "Filling trims 16.67% of the image height",
]
expect arg(lines(restore("print 1200 1800 4 6")), 4) == "No cropping needed"
expect arg(lines(restore("print 999999 1 0.01 9999.99")), 4) == "Filling trims over 99.99% of the image width"
expect arg(lines(restore("print 999999 999998 1 1")), 4) == "Filling trims under 0.01% of the image width"
expect ppi(1, 200) == "under 1 ppi" and ppi(100, 300) == "33 ppi" and size_text(0) == "under 0.01"
expect snapshot(restore("print 1680 1050 8.5 11")) == "print 1680 1050 8.50 11.00"
expect List.all(["print 0 1200 8 10", "print 1200 0 8 10", "print 20.5 20 8 10", "print 1000000 1 1 1", "print 60 50 0.001 2", "print 60 50 0 2", "print 60 50 2 10000", "print 1 1 1"], |text| !restore(text).ok)
## Pixel input is a whole-number token. Exercise decimal normalization
## only in the two fields that take fractional inches.
expect List.all(["1", "13", "157", "999999"], |side| {
    m = restore("print ${side} ${side} 3.5 3.50")
    m.ok and snapshot(m) == "print ${side} ${side} 3.50 3.50" and
        arg(lines(m), 4) == "No cropping needed" and restore(snapshot(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot(rejected) == snapshot(m)
    and restore(snapshot(m)) == m and snapshot(update(m, 1, "reset")) == ""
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
    m2.ok and m5.ok and snapshot(m5) == "print 2400 3600 8.00 10.00"
        and List.any(lines(m4), |l| Str.contains(l, "portrait:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load portrait").ok
        and restore("print 3600 2400 10 8") == example(init(0))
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
        and Str.contains(arg(lines(h), 0), "#2 print 3600 2400 10.00 8.00")
        and Str.contains(arg(lines(h), 1), "#1 print 2400 3600 8.00 10.00")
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
    u1.ok and snapshot(u1) == "print 2400 3600 8.00 10.00"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "print 2400 3600 8.00 10.00"
        and r2.ok and snapshot(r2) == "print 3600 2400 10.00 8.00"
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
