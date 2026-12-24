## The workspace commands of utility apps that show their answers in a
## `workspace_view`: `Lines(rows)` for presets, history, compare and export,
## or `Calc` for the calculation. Apps that list rows in `extra_lines` use
## `WorkspaceCommands`, apps that answer in one line `WorkspaceLine`, and apps
## that switch a `mode` `WorkspaceModes`.
##
## `apply` needs a model with `workspace`, `workspace_view`, `ok` and
## `message`, and the app's hooks:
##
## - `app_id`, for graph export.
## - `snapshot(model)`: the current input, empty when there is none.
## - `summary(model)`: the current result in a few words.
## - `entry(model, input)`: the history entry to pin for that input.
## - `restore(model, workspace, input, message)`: re-run the app on a
##   restored input.
##
## It returns `Handled(model)`, or `NotWorkspace` for any other command.
import Workspace

WorkspaceView := {}.{
    apply = |model, words, h| match words {
        ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2), h))
        ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2), h))
        ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2), h))
        ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name>" })
        ["presets"] => Handled(show_presets(model, h))
        ["history"] => Handled(show_history(model, h))
        ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
        ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
        ["pin", "a"] => Handled(pin_slot(model, SlotA, h))
        ["pin", "b"] => Handled(pin_slot(model, SlotB, h))
        ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a | pin b" })
        ["compare"] => Handled(show_compare(model, h))
        ["undo"] => Handled(do_undo(model, h))
        ["redo"] => Handled(do_redo(model, h))
        ["export", "csv"] => Handled(export_workspace(model, Csv, h))
        ["export", "md"] => Handled(export_workspace(model, Md, h))
        ["export", "json"] => Handled(export_workspace(model, Json, h))
        ["export", "graph"] => Handled(export_workspace(model, Graph, h))
        ["export", ..] => Handled({ ..model, ok: Bool.False, message: "Use: export csv | export md | export json | export graph" })
        _ => NotWorkspace
    }
}

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

save_preset = |model, raw_name, h| {
    cmd = (h.snapshot)(model)
    name = Str.trim(raw_name)
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before saving a preset." }
    } else {
        summary = (h.summary)(model)
        match Workspace.save_preset(model.workspace, raw_name, cmd, summary) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset = |model, raw_name, h| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}. Enter presets to list saved presets." }
            Ok(next_ws) => (h.restore)(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset = |model, raw_name, _h| {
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

show_presets = |model, _h| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name>" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${(List.len(saved)).to_str()} preset(s). Use: preset load <name> | preset del <name>" }
    }
}

show_history = |model, _h| {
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

pin_slot = |model, slot, h| {
    cmd = (h.snapshot)(model)
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Calculate a valid result before pinning slot ${slot_label}." }
    } else {
        entry = (h.entry)(model, cmd)
        next_ws = match slot {
            SlotA => Workspace.pin_slot_a(model.workspace, entry)
            SlotB => Workspace.pin_slot_b(model.workspace, entry)
        }
        { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${entry.input} (${entry.summary})." }
    }
}

do_undo = |model, h| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty state." } else { "Undid to ${next_ws.active.input}." }
        (h.restore)(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo = |model, h| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty state." } else { "Redid to ${next_ws.active.input}." }
        (h.restore)(model, next_ws, next_ws.active.input, msg)
    }
}

export_workspace = |model, format, h| match format {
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
        text = Workspace.to_graph_records(model.workspace, h.app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet. Calculate a result or save a preset first." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

show_compare = |model, _h| match (model.workspace.slot_a, model.workspace.slot_b) {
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
