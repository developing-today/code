import lib.Ui
import lib.Line
import lib.RocJson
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

## Titles are presentation only. Two publishers may use the same title.
Entry : { key : Str, name : Str, slot : U64 }
ViewMode : [Catalog, Lines(List(Str))]

Model : {
    rows : List(Entry),
    cursor : U64,
    pending : Str,
    launching : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    message : Str,
    ok : Bool,
}

app_id = "launchpad"
title = "ID Launchpad"
history_cap = 32
max_ascii_cols = 78
ws_help = "Workspace: catalog, preset save|load|del <name>, preset defaults, presets, history [clear], pin a|b [seq], pin clear, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| restore("")

## Remember a preference only. The host must repopulate the catalog before
## the restored selection can be launched. Malformed keys fall back to init.
restore : Str -> Model
restore = |key| {
    safe_pending = if is_valid_restore_key(key) { key } else { "" }
    {
        rows: [],
        cursor: 0,
        pending: safe_pending,
        launching: Bool.False,
        workspace: Workspace.initial(history_cap),
        workspace_view: Catalog,
        message: "",
        ok: Bool.True,
    }
}

is_valid_restore_key : Str -> Bool
is_valid_restore_key = |key| {
    len = Str.count_utf8_bytes(key)
    len > 0
    and len <= 4096
    and Line.sanitize(key) == key
    and !Str.contains(key, "\t")
    and !Str.contains(key, "\n")
    and !Str.contains(key, "\r")
    and !Str.contains(key, " ")
    and !Str.contains(key, "{")
    and !Str.contains(key, "}")
}

snapshot : Model -> Str
snapshot = |m| match List.get(m.rows, m.cursor) {
    Ok(row) => row.key
    Err(_) => ""
}

selected_entry : Model -> Try(Entry, [NoneSelected])
selected_entry = |m| match List.get(m.rows, m.cursor) {
    Ok(row) => Ok(row)
    Err(_) => Err(NoneSelected)
}

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "selected", value: RocJson.String(snapshot(m)) },
    { key: "launch", value: RocJson.String(if m.launching { snapshot(m) } else { "" }) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

record_selection : Model, Str -> Model
record_selection = |m, label| match selected_entry(m) {
    Err(_) => m
    Ok(row) => {
        next_ws = Workspace.finish_calculation(m.workspace, label, { input: row.key, summary: row.name })
        { ..m, workspace: next_ws }
    }
}

move_to : Model, U64 -> Model
move_to = |m, slot| { ..m, cursor: slot, pending: "", workspace_view: Catalog, ok: Bool.True, message: "" }

move_and_record : Model, U64, Str -> Model
move_and_record = |m, slot, label| record_selection(move_to(m, slot), label)

add : Model, Str, Str -> Model
add = |m, key, name| {
    if key == "" or Line.sanitize(key) != key or List.any(m.rows, |r| r.key == key) {
        m
    } else {
        slot = List.len(m.rows)
        row = { key, name: Line.sanitize(name), slot }
        added = { ..m, rows: List.append(m.rows, row) }
        if m.pending == key {
            move_and_record(added, slot, "restore")
        } else if slot == 0 {
            record_selection(added, "add")
        } else {
            added
        }
    }
}

arg : List(Str), U64 -> Str
arg = |parts, index| List.get(parts, index) ?? ""

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

update : Model, U64, Str -> Model
update = |old, _pid, raw| {
    m = { ..old, launching: Bool.False }
    count = List.len(m.rows)
    if raw == "clear" {
        init(0)
    } else if Str.count_utf8_bytes(raw) > 4096 {
        m
    } else if Str.starts_with(raw, "add\t") {
        parts = Str.split_on(raw, "\t")
        if List.len(parts) == 3 { add(m, arg(parts, 1), arg(parts, 2)) } else { m }
    } else if raw == "help" {
        { ..m, workspace_view: Lines([ws_help]), ok: Bool.True, message: "Catalog: add<TAB>id<TAB>title, select<TAB>id, prev/next/home/end/launch/clear." }
    } else if raw == "catalog" or raw == "back" {
        { ..m, workspace_view: Catalog, ok: Bool.True, message: "" }
    } else if Str.starts_with(raw, "select\t") {
        fields = Str.split_on(raw, "\t")
        key = arg(fields, 1)
        match List.find_first(m.rows, |r| r.key == key and List.len(fields) == 2) {
            Ok(row) => move_and_record(m, row.slot, "select")
            Err(_) => m
        }
    } else {
        words = List.drop_if(Str.split_on(Str.trim(raw), " "), |w| w == "")
        match handle_workspace(m, words) {
            Handled(next) => next
            NotWorkspace =>
                if count == 0 {
                    m
                } else if raw == "next" or raw == "j" {
                    move_and_record(m, (m.cursor + 1) % count, "next")
                } else if raw == "prev" or raw == "k" {
                    move_and_record(m, (m.cursor + count - 1) % count, "prev")
                } else if raw == "home" or raw == "g" {
                    move_and_record(m, 0, "home")
                } else if raw == "end" or raw == "G" {
                    move_and_record(m, count - 1, "end")
                } else if raw == "launch" {
                    record_selection({ ..m, launching: Bool.True, pending: "", workspace_view: Catalog, ok: Bool.True, message: "" }, "launch")
                } else {
                    m
                }
        }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| match words {
    ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2)))
    ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2)))
    ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2)))
    ["preset", "defaults"] => Handled(load_default_presets(model))
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name> | preset defaults" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
    ["pin", "a"] => Handled(pin_current(model, SlotA))
    ["pin", "b"] => Handled(pin_current(model, SlotB))
    ["pin", "a", seq_str] => Handled(pin_by_seq(model, SlotA, seq_str))
    ["pin", "b", seq_str] => Handled(pin_by_seq(model, SlotB, seq_str))
    ["pin", "clear"] => Handled({ ..model, workspace: Workspace.clear_slots(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared comparison slots." })
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a|b [seq] | pin clear" })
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

featured_presets : List({ name : Str, key : Str, label : Str })
featured_presets = [
    { name: "sketch", key: "id/sketch", label: "Sketch" },
    { name: "docs", key: "id/docs-viewer", label: "Docs Viewer" },
    { name: "notes", key: "id/atlas-notes", label: "Atlas Notes" },
]

load_default_presets : Model -> Model
load_default_presets = |model| {
    next_ws = List.fold(featured_presets, model.workspace, |ws, item| {
        match Workspace.save_preset(ws, item.name, item.key, item.label) {
            Ok(updated) => updated
            Err(_) => ws
        }
    })
    rows = List.map(Workspace.list_presets(next_ws), |p| "${p.name}: ${p.input} (${p.summary})")
    { ..model, workspace: next_ws, workspace_view: Lines(rows), ok: Bool.True, message: "Loaded ${List.len(featured_presets).to_str()} featured presets." }
}

apply_active_key : Model, Workspace.State, Str, Str -> Model
apply_active_key = |model, next_ws, key, msg| {
    if key == "" {
        { ..model, cursor: 0, pending: "", workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: msg }
    } else {
        match List.find_first(model.rows, |r| r.key == key) {
            Ok(row) => { ..model, cursor: row.slot, pending: "", workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: msg }
            Err(_) => { ..model, pending: key, workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: "${msg} (pending until added)" }
        }
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    match selected_entry(model) {
        Err(_) => { ..model, ok: Bool.False, message: "Select a listing before saving a preset." }
        Ok(row) => match Workspace.save_preset(model.workspace, raw_name, row.key, row.name) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: "Saved preset \"${name}\"." }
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
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => apply_active_key(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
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
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name> | preset defaults" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${List.len(saved).to_str()} preset(s)." }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} (${e.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} history entry/entries (newest first)." }
    }
}

pin_current : Model, [SlotA, SlotB] -> Model
pin_current = |model, slot| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match selected_entry(model) {
        Err(_) => { ..model, ok: Bool.False, message: "Select a listing before pinning slot ${slot_label}." }
        Ok(row) => {
            entry = match List.first(Workspace.recent_entries(model.workspace)) {
                Ok(latest) if latest.input == row.key => latest
                _ => { seq: 0, label: "pin", input: row.key, summary: row.name }
            }
            next_ws = match slot {
                SlotA => Workspace.pin_slot_a(model.workspace, entry)
                SlotB => Workspace.pin_slot_b(model.workspace, entry)
            }
            { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${row.key}." }
        }
    }
}

pin_by_seq : Model, [SlotA, SlotB], Str -> Model
pin_by_seq = |model, slot, seq_str| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match U64.from_str(seq_str) {
        Err(_) => { ..model, ok: Bool.False, message: "Enter a numeric history sequence, like pin a 1." }
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned history #${seq.to_str()} to slot ${slot_label}." }
        }
    }
}

visibility_tag : Model, Str -> Str
visibility_tag = |model, key|
    if List.any(model.rows, |r| r.key == key) { "visible" } else { "missing" }

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = [
            "Slot A: ${a.input} (${a.summary}) [${visibility_tag(model, a.input)}]",
            "Slot B: (empty)",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = [
            "Slot A: (empty)",
            "Slot B: ${b.input} (${b.summary}) [${visibility_tag(model, b.input)}]",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        relation = if a.input == b.input {
            "Same listing ID"
        } else if a.summary == b.summary {
            "Different IDs, same title"
        } else {
            "Different listings"
        }
        out = [
            "Slot A: ${a.input} (${a.summary}) [${visibility_tag(model, a.input)}]",
            "Slot B: ${b.input} (${b.summary}) [${visibility_tag(model, b.input)}]",
            "Status: ${relation}",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty selection." } else { "Undid to ${next_ws.active.input}." }
        apply_active_key(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty selection." } else { "Redid to ${next_ws.active.input}." }
        apply_active_key(model, next_ws, next_ws.active.input, msg)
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
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

catalog_lines : Model -> List(Str)
catalog_lines = |m| {
    if List.is_empty(m.rows) {
        ["No listings. Send add, an ID and a title separated by tabs."]
    } else {
        rows = List.map(m.rows, |r| {
            marker = if r.slot == m.cursor { "> " } else { "  " }
            "${marker}${r.name}  [${r.key}]"
        })
        prompt = if m.launching { "Launch requested: ${snapshot(m)}" } else { "prev / next / launch" }
        List.append(rows, prompt)
    }
}

lines : Model -> List(Str)
lines = |m| match m.workspace_view {
    Catalog => catalog_lines(m)
    Lines(extra) =>
        if m.message == "" {
            extra
        } else if m.ok {
            List.append(extra, m.message)
        } else {
            List.prepend(extra, "Error: ${m.message}")
        }
}

## Strip ANSI escape sequences, convert non-ASCII bytes to '?', and wrap
## every line to at most max_cols printable ASCII characters.
to_ascii_view : Str, U64 -> Str
to_ascii_view = |text, max_cols| {
    wrapped = List.fold(Str.split_on(text, "\n"), [], |acc, line| {
        List.concat(acc, wrap_ascii_line(line, max_cols))
    })
    Str.join_with(wrapped, "\n")
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |line, max_cols| {
    sanitized = strip_esc_and_ascii(line)
    len = List.len(sanitized)
    if len == 0 {
        [""]
    } else {
        chunk_bytes(sanitized, 0, len, max_cols, [])
    }
}

strip_esc_and_ascii : Str -> List(U8)
strip_esc_and_ascii = |text| {
    res = List.fold(Str.to_utf8(text), { out: [], mode: Normal }, |acc, b| match acc.mode {
        Normal =>
            if b == 27 {
                { out: acc.out, mode: Esc }
            } else if b == 9 {
                { out: List.append(acc.out, 32), mode: Normal }
            } else if b == 13 {
                acc
            } else if b >= 32 and b <= 126 {
                { out: List.append(acc.out, b), mode: Normal }
            } else if b >= 192 {
                { out: List.append(acc.out, 63), mode: Normal }
            } else if b >= 128 {
                acc
            } else {
                { out: List.append(acc.out, 63), mode: Normal }
            }
        Esc =>
            if b == 91 {
                { out: acc.out, mode: Csi }
            } else {
                { out: acc.out, mode: Normal }
            }
        Csi =>
            if b >= 64 and b <= 126 {
                { out: acc.out, mode: Normal }
            } else {
                acc
            }
    })
    res.out
}

chunk_bytes : List(U8), U64, U64, U64, List(Str) -> List(Str)
chunk_bytes = |bytes, start, len, width, acc| {
    if start >= len {
        acc
    } else {
        rem = len - start
        take = if rem > width { width } else { rem }
        piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: take }))
        chunk_bytes(bytes, start + take, len, width, List.append(acc, piece))
    }
}

is_escape_free_ascii_78 : Str -> Bool
is_escape_free_ascii_78 = |text| {
    List.all(Str.split_on(text, "\n"), |line| {
        bytes = Str.to_utf8(line)
        List.len(bytes) <= max_ascii_cols and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

stdio_view : Model -> Str
stdio_view = |m| to_ascii_view(Line.format_lines(List.prepend(lines(m), title)), max_ascii_cols)

view : Model -> Str
view = |m| layout(m, 80, 24)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| {
    body = List.concat([Ui.heading(1, title)], List.map(lines(m), |line| Ui.text(line)))
    root = Ui.document([Ui.page("Catalog", body)])
    Ui.render_json(Ui.doc(title, root, [
        Ui.action("prev", "prev", "Previous"),
        Ui.action("next", "next", "Next"),
        Ui.action("launch", "launch", "Launch"),
    ]))
}

## Oracle: stable ID within a circular list, independent of duplicate titles.
pair : Model -> Model
pair = |m| update(update(m, 1, "add\ta\tSketch"), 1, "add\tb\tSketch")

expect snapshot(pair(init(0))) == "a"
expect snapshot(update(pair(init(0)), 1, "prev")) == "b"
expect snapshot(update(pair(init(0)), 1, "end")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "end"), 1, "home")) == "a"
expect snapshot(update(pair(init(0)), 1, "G")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "G"), 1, "g")) == "a"
expect snapshot(update(pair(init(0)), 1, "select\tb")) == "b"
expect snapshot(update(pair(init(0)), 1, "clear")) == ""
expect snapshot(pair(restore("b"))) == "b"
expect snapshot(update(restore("b"), 1, "launch")) == ""
expect Str.contains(stdio_view(pair(init(0))), "> Sketch")
expect Str.contains(view(pair(init(0))), "ID Launchpad")

## Malformed restore fallback oracle: control bytes, whitespace, braces, empty -> init(0).
expect restore("{{bad").pending == ""
expect restore("a\tb").pending == ""
expect restore("a b").pending == ""
expect restore("line1\nline2").pending == ""
expect restore("") == init(0)

## Workspace: presets save, list, load, delete, defaults, and missing error.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "preset save alpha")
    m3 = update(m2, 1, "select\tb")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load alpha")
    deleted = update(loaded, 1, "preset del alpha")
    missing = update(deleted, 1, "preset load alpha")
    defaults = update(deleted, 1, "preset defaults")
    m2.ok
    and Str.starts_with(arg(lines(listed), 0), "alpha: a (Sketch)")
    and loaded.ok
    and snapshot(loaded) == "a"
    and deleted.ok
    and !missing.ok
    and defaults.ok
    and List.len(Workspace.list_presets(defaults.workspace)) == 3
}

## Workspace: history records navigation/selection newest-first and clears cleanly.
expect {
    m1 = update(pair(init(0)), 1, "select\tb")
    m2 = update(m1, 1, "launch")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(Workspace.recent_entries(m2.workspace)) == 3
    and Str.starts_with(arg(lines(hist), 0), "#3 [launch] b")
    and cleared.ok
    and Str.contains(Str.join_with(lines(after_clear), "\n"), "History is empty")
}

## Workspace: pin A/B current and by seq, compare duplicate-title distinct IDs, clear.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "select\tb")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    by_seq = update(m4, 1, "pin b 1")
    cmp_same = update(by_seq, 1, "compare")
    bad_seq = update(m4, 1, "pin a 999")
    cleared = update(m4, 1, "pin clear")
    Workspace.has_comparison(m4.workspace)
    and Str.contains(Str.join_with(lines(cmp), "\n"), "Different IDs, same title")
    and Str.contains(Str.join_with(lines(cmp), "\n"), "[visible]")
    and Str.contains(Str.join_with(lines(cmp_same), "\n"), "Same listing ID")
    and !bad_seq.ok
    and !Workspace.has_comparison(cleared.workspace)
}

## Workspace: undo and redo across catalog navigation and empty boundary.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "select\tb")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    snapshot(u1) == "a"
    and u2.ok
    and !u3.ok
    and snapshot(r1) == "a"
    and snapshot(r2) == "b"
    and !r3.ok
}

## Workspace: JSON, CSV, Markdown, and ID-graph exports.
expect {
    m1 = update(pair(init(0)), 1, "preset save main")
    m2 = update(m1, 1, "pin a")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    json = update(m2, 1, "export json")
    graph = update(m2, 1, "export graph")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:launchpad:preset:main")
}

## Escape-free ASCII stdio_view stays <= 78 columns even with UTF-8, ANSI, and JSON export.
expect {
    m1 = update(init(0), 1, "add\tuser/glider\t\u(001b)[32mDelta\u(001b)[0m Glider")
    m2 = update(m1, 1, "preset save featured")
    json = update(m2, 1, "export json")
    is_escape_free_ascii_78(stdio_view(m1))
    and is_escape_free_ascii_78(stdio_view(json))
    and !Str.contains(stdio_view(m1), "\u(001b)")
}
