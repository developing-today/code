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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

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
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Use the same area units for the surface and each can. Use 0 for no extra paint. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

Model : {
    area : U64,
    coats : U64,
    coverage : U64,
    extra : U64,
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Paint Plan"
app_id = "paint-plan"
help = "Enter surface area, coats, coverage per can and extra percent. Try paint 420 2 350 10"
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    area: 0,
    coats: 0,
    coverage: 0,
    extra: 0,
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["paint", "420", "2", "350", "10"])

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
    area = Portions.amount(arg(words, 1), 2)
    coats = Portions.amount(arg(words, 2), 0)
    coverage = Portions.amount(arg(words, 3), 2)
    extra = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "paint" or List.len(words) != 5 {
        { ..model, ok: Bool.False, extra_lines: [], message: help }
    } else if area == 0 or area == Portions.invalid or coverage == 0 or coverage == Portions.invalid {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use an area and coverage from 0.01 to 999999.99." }
    } else if coats < 1 or coats > 10 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose 1 to 10 whole coats." }
    } else if extra > 100 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Choose a whole extra percentage from 0 to 100." }
    } else {
        next = { ..model, area, coats, coverage, extra, ok: Bool.True, extra_lines: [], message: "Measure area and coverage in the same square units." }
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
        area = Portions.amount(arg(words, 1), 2)
        coats = Portions.amount(arg(words, 2), 0)
        coverage = Portions.amount(arg(words, 3), 2)
        extra = Portions.amount(arg(words, 4), 0)
        if arg(words, 0) == "paint" and List.len(words) == 5 and area != 0 and area != Portions.invalid and coverage != 0 and coverage != Portions.invalid and coats >= 1 and coats <= 10 and extra <= 100 {
            { ..model, area, coats, coverage, extra, workspace, ok: Bool.True, extra_lines: [], message: msg }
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

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

area_text : U64 -> Str
area_text = |n| {
    base = hundredths(n / 100)
    if n % 100 == 0 { base } else { "${base}${pair(n % 100)}" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.coverage == 0 {
        []
    } else {
        needed = m.area * m.coats * (100 + m.extra)
        per_can = m.coverage * 100
        cans = (needed + per_can - 1) / per_can
        left = cans * per_can - needed
        buy = if cans == 1 { "Buy 1 can" } else { "Buy ${cans.to_str()} cans" }
        [
            buy,
            "Area with extra: ${area_text(needed)}",
            "Coverage left: ${area_text(left)}",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Area and coverage enter as hundredths. Retain ten-thousandths through
## the percentage adjustment. The largest requirement is less than 2e11.
lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if !List.is_empty(m.extra_lines) {
        m.extra_lines
    } else {
        calc_lines(m)
    }
}

snapshot : Model -> Str
snapshot = |m| if m.coverage == 0 { "" } else {
    "paint ${hundredths(m.area)} ${m.coats.to_str()} ${hundredths(m.coverage)} ${m.extra.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "paint ") { update(init(0), 1, text) } else { init(0) }

## Oracles: exact multiples, the smallest positive excess and maximum inputs.
expect lines(example(init(0))) == ["Buy 3 cans", "Area with extra: 924.00", "Coverage left: 126.00"]
expect lines(restore("paint 350 1 350 0")) == ["Buy 1 can", "Area with extra: 350.00", "Coverage left: 0.00"]
expect lines(restore("paint 0.01 1 0.01 1")) == ["Buy 2 cans", "Area with extra: 0.0101", "Coverage left: 0.0099"]
expect lines(restore("paint 999999.99 10 0.01 100")) == ["Buy 1999999980 cans", "Area with extra: 19999999.80", "Coverage left: 0.00"]
expect !restore("paint 0 1 350 0").ok
expect !restore("paint 1 1 0 0").ok
expect !restore("paint 1 0 1 0").ok
expect !restore("paint 1 11 1 0").ok
expect !restore("paint 1 1 350 101").ok
expect !restore("paint 10.001 1 90 0").ok
expect !restore("paint 10 1.5 90 0").ok
expect !restore("paint 10 1 90 1.5").ok
expect !restore("paint 1000000 1 90 0").ok
expect snapshot(restore("paint 1.5 1 3 20")) == "paint 1.50 1 3.00 20"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Paint Plan")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "preset save bath")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load bath")
    m6 = update(m5, 1, "preset del bath")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "paint 350.00 1 350.00 0"
        and List.any(lines(m4), |l| Str.contains(l, "bath:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load bath").ok
        and restore("paint 420 2 350 10") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 paint 420.00 2 350.00 10")
        and Str.contains(arg(lines(h), 1), "#1 paint 350.00 1 350.00 0")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "paint 350 1 350 0")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "paint 350.00 1 350.00 0"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "paint 350.00 1 350.00 0"
        and r2.ok and snapshot(r2) == "paint 420.00 2 350.00 10"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save living")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:paint-plan:preset:living")
}
