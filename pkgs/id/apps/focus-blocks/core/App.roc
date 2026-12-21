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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try four focus blocks")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use a 24-hour clock and 1 to 12 blocks. Breaks go between blocks only. ${help} ${ws_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => match handle_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    start : U64,
    work : U64,
    rest : U64,
    blocks : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Focus Blocks"
app_id = "focus-blocks"
history_cap = 32
help = "Enter start time, work minutes, break minutes and blocks. Try focus 09:00 25 5 4"
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    start: 0,
    work: 0,
    rest: 0,
    blocks: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, start: 0, work: 0, rest: 0, blocks: 0 }

example : Model -> Model
example = |model| apply(model, ["focus", "09:00", "25", "5", "4"])

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = arg(parts, 0)
    mm = arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    start = clock(arg(words, 1))
    work = Portions.amount(arg(words, 2), 0)
    rest = Portions.amount(arg(words, 3), 0)
    blocks = Portions.amount(arg(words, 4), 0)
    if arg(words, 0) != "focus" or List.len(words) != 5 {
        { ..model, ok: Bool.False, message: help }
    } else if start == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a start time from 00:00 to 23:59." }
    } else if work < 1 or work > 180 {
        { ..model, ok: Bool.False, message: "Choose 1 to 180 minutes per work block." }
    } else if rest > 120 {
        { ..model, ok: Bool.False, message: "Allow 0 to 120 minutes between blocks." }
    } else if blocks < 1 or blocks > 12 {
        { ..model, ok: Bool.False, message: "Choose 1 to 12 blocks." }
    } else {
        { ..model, start, work, rest, blocks, ok: Bool.True, message: "Wall-clock schedule only. No alarms are set." }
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

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| match words {
    ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2)))
    ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2)))
    ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2)))
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name>" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
    ["pin", "a"] => Handled(pin_slot(model, SlotA))
    ["pin", "b"] => Handled(pin_slot(model, SlotB))
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a | pin b" })
    ["compare"] => Handled(show_compare(model))
    ["undo"] => Handled(do_undo(model))
    ["redo"] => Handled(do_redo(model))
    ["export", "csv"] => Handled(export_workspace(model, Csv))
    ["export", "md"] => Handled(export_workspace(model, Md))
    ["export", "json"] => Handled(export_workspace(model, Json))
    ["export", "graph"] => Handled(export_workspace(model, Graph))
    ["export", ..] => Handled({ ..model, ok: Bool.False, message: "Use: export csv | export md | export json | export graph" })
    _ => NotWorkspace
}

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

summary_line : Model -> Str
summary_line = |model| arg(calc_lines(model), 0)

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

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    cmd = snapshot(model)
    name = Str.trim(raw_name)
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before saving a preset." }
    } else {
        summary = summary_line(model)
        match Workspace.save_preset(model.workspace, raw_name, cmd, summary) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}. Enter presets to list saved presets." }
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name>" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${(List.len(saved)).to_str()} preset(s). Use: preset load <name> | preset del <name>" }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} ${e.input} -> ${e.summary}")
        noun = if count == 1 { "entry" } else { "entries" }
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} recent ${noun} (newest first). Use: pin a | pin b | history clear" }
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

pin_slot : Model, [SlotA, SlotB] -> Model
pin_slot = |model, slot| {
    cmd = snapshot(model)
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before pinning slot ${slot_label}." }
    } else {
        entry = current_entry(model, cmd)
        next_ws = match slot {
            SlotA => Workspace.pin_slot_a(model.workspace, entry)
            SlotB => Workspace.pin_slot_b(model.workspace, entry)
        }
        { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${entry.input} (${entry.summary})." }
    }
}

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = ["Slot A: ${a.input} -> ${a.summary}", "Slot B: (empty)"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = ["Slot A: (empty)", "Slot B: ${b.input} -> ${b.summary}"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        relation = if a.input == b.input { "Same inputs" } else { "Different inputs" }
        out = [
            "Slot A: ${a.input} -> ${a.summary}",
            "Slot B: ${b.input} -> ${b.summary}",
            "Status: ${relation}",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty state." } else { "Undid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty state." } else { "Redid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as CSV." }
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as Markdown." }
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        { ..model, workspace_view: Lines([text]), ok: Bool.True, message: "Exported workspace as JSON." }
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet. Calculate a result or save a preset first." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

stamp : U64 -> Str
stamp = |n| {
    day = n / 1440
    text = "${pair((n / 60) % 24)}:${pair(n % 60)}"
    if day == 0 { text }
    else if day == 1 { "${text} (+1 day)" }
    else { "${text} (+${day.to_str()} days)" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.blocks == 0 or !m.ok {
        []
    } else {
        work = m.work * m.blocks
        rest = m.rest * (m.blocks - 1)
        timeline = List.map_with_index(List.repeat("", m.blocks), |_slot, i| {
            start = m.start + (m.work + m.rest) * i
            "Block ${(i + 1).to_str()} from ${stamp(start)} to ${stamp(start + m.work)}"
        })
        List.concat([
            "Finish at ${stamp(m.start + work + rest)}",
            "Focus for ${work.to_str()} min and rest for ${rest.to_str()} min",
        ], timeline)
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => calc_lines(model)
        }
    }
}

snapshot : Model -> Str
snapshot = |m| if m.blocks == 0 { "" } else {
    "focus ${stamp(m.start)} ${m.work.to_str()} ${m.rest.to_str()} ${m.blocks.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "focus ") { update(init(0), 1, text) } else { init(0) }

## Oracle: four sessions have three breaks, with no rest after the last.
expect lines(example(init(0))) == [
    "Finish at 10:55",
    "Focus for 100 min and rest for 15 min",
    "Block 1 from 09:00 to 09:25", "Block 2 from 09:30 to 09:55",
    "Block 3 from 10:00 to 10:25", "Block 4 from 10:30 to 10:55",
]
expect lines(restore("focus 23:50 10 5 2")) == [
    "Finish at 00:15 (+1 day)", "Focus for 20 min and rest for 5 min",
    "Block 1 from 23:50 to 00:00 (+1 day)", "Block 2 from 00:05 (+1 day) to 00:15 (+1 day)",
]
expect lines(restore("focus 00:00 1 120 1")) == [
    "Finish at 00:01", "Focus for 1 min and rest for 0 min", "Block 1 from 00:00 to 00:01",
]
expect stamp(4919) == "09:59 (+3 days)"
expect arg(lines(restore("focus 23:59 180 120 12")), 0) == "Finish at 09:59 (+3 days)"
expect List.all(["focus 1:30 1 0 1", "focus 24:00 1 0 1", "focus 00:60 1 0 1", "focus 00:00 181 0 1", "focus 00:00 1 121 1", "focus 00:00 1 0 13", "focus 00:00 0 0 1", "focus 00:00 1 0 0", "focus 00:00 1 0 3 x"], |text| !restore(text).ok)
expect List.all([1, 2, 3, 6, 12], |n| {
    m = restore("focus 07:30 25 0 ${n.to_str()}")
    List.len(lines(m)) == n + 2 and restore(snapshot(m)) == m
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

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save morning")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load morning")
    deleted = update(loaded, 1, "preset del morning")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load morning")
    m2.ok
    and arg(lines(listed), 0) == "morning: focus 09:00 25 5 4 (Finish at 10:55)"
    and loaded.ok
    and arg(lines(loaded), 0) == "Finish at 10:55"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(arg(lines(hist), 0), "#2 focus 14:00 50 10 2")
    and Str.starts_with(arg(lines(hist), 1), "#1 focus 09:00 25 5 4")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and arg(lines(cmp), 0) == "Slot A: focus 09:00 25 5 4 -> Finish at 10:55"
    and arg(lines(cmp), 1) == "Slot B: focus 14:00 50 10 2 -> Finish at 15:50"
    and arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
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
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore("focus 09:00 25 5 4")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:focus-blocks:preset:base")
    and arg(lines(legacy), 0) == "Finish at 10:55"
    and snapshot(legacy) == "focus 09:00 25 5 4"
}
